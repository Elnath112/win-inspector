//! Use the diagnostics layer or a separate composition target. Never replace
//! the inspected element's child visual or add controls to its XAML tree.
use super::*;
use windows::UI::{
    Color,
    Composition::{
        Compositor, ContainerVisual, Desktop::DesktopWindowTarget, Visual as CompositionVisual,
    },
};
use windows::Win32::{
    System::WinRT::Composition::ICompositorDesktopInterop,
    UI::WindowsAndMessaging::GetWindowThreadProcessId,
};

#[repr(C)]
pub struct PreviewPrefix {
    base: IInspectable_Vtbl,
    visual: VisualGetter,
    child: VisualGetter,
    set_child: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void) -> HRESULT,
}
type VisualGetter =
    unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT;

fn preview() -> Option<Preview> {
    unsafe { RoGetActivationFactory(h!("Windows.UI.Xaml.Hosting.ElementCompositionPreview")).ok() }
}
fn root(element: &Element) -> Option<SystemRoot> {
    let e = element.cast::<Element10>().ok()?;
    unsafe { get(&e, e.vtable().root) }
}
fn read(api: &Preview, layer: &Element, getter: VisualGetter) -> Result<Option<CompositionVisual>> {
    let mut out = std::ptr::null_mut();
    unsafe {
        getter(api.as_raw(), layer.as_raw(), &mut out).ok()?;
        Ok((!out.is_null()).then(|| CompositionVisual::from_raw(out)))
    }
}
define_interface!(
    Preview,
    PreviewPrefix,
    0x08c92b38_ec99_4c55_bc85_a1c180b27646,
    inspectable
);

pub(crate) struct Overlay {
    dispatcher: Dispatcher,
    layer: Layer,
    group: ContainerVisual,
    edges: [i32; 4],
    scale: f32,
    rgb: u32,
}
enum Layer {
    Diagnostics(AgileReference<Element>),
    Window {
        hwnd: usize,
        target: DesktopWindowTarget,
    },
}
impl Drop for Overlay {
    fn drop(&mut self) {
        let group = self.group.clone();
        let layer = match &self.layer {
            Layer::Diagnostics(layer) => layer.clone(),
            Layer::Window { target, .. } => {
                let target = target.clone();
                self.dispatcher.post(move || {
                    let _ = group.SetIsVisible(false);
                    // Replacing the outline reuses this target. Only the last
                    // group still attached to it may close it.
                    if let Ok(current) = target.Root()
                        && group
                            .cast::<CompositionVisual>()
                            .is_ok_and(|own| own == current)
                    {
                        let _ = target.Close();
                    }
                    Ok(())
                });
                return;
            }
        };
        self.dispatcher.post(move || {
            // Hide our own sprites even if the diagnostics layer was detached
            // or its child slot can no longer be queried.
            let _ = group.SetIsVisible(false);
            // A later selection or another diagnostics tool may already own this slot.
            if let Ok(layer) = layer.resolve()
                && let Some(api) = preview()
                && let Ok(Some(current)) = read(&api, &layer, api.vtable().child)
                && group
                    .cast::<CompositionVisual>()
                    .is_ok_and(|own| own == current)
            {
                unsafe {
                    let _ = (api.vtable().set_child)(
                        api.as_raw(),
                        layer.as_raw(),
                        std::ptr::null_mut(),
                    );
                }
            }
            Ok(())
        });
    }
}

fn strips([x, y, r, b]: [i32; 4]) -> [[i32; 4]; 4] {
    [
        [x, y, r - x, 1],
        [x, b - 1, r - x, 1],
        [x, y, 1, b - y],
        [r - 1, y, 1, b - y],
    ]
}

fn layer_edges(size: Size, scale: f32, rect: Option<Rect>) -> Option<[i32; 4]> {
    let physical = [size.Width * scale, size.Height * scale];
    if !physical
        .iter()
        .all(|n| n.is_finite() && (0.5..=32768.).contains(n))
    {
        return None;
    }
    let [right, bottom] = physical.map(|n| n.round() as i32);
    let viewport = RECT {
        right,
        bottom,
        ..Default::default()
    };
    match rect {
        Some(rect) => client_edges(rect, scale, viewport),
        None => Some([0, 0, right, bottom]),
    }
}

pub(super) enum Area {
    Host([i32; 4]),
    Element(Option<[i32; 4]>),
}

pub(super) fn draw(
    diag: &Diagnostics,
    visual_root: &Element,
    dispatcher: &Dispatcher,
    area: Area,
    scale: f32,
    rgb: u32,
    previous: Option<&Arc<Overlay>>,
) -> Option<Arc<Overlay>> {
    let layer = unsafe {
        let mut ptr = std::ptr::null_mut();
        diag.GetUiLayer(&mut ptr).ok().ok()?;
        if ptr.is_null() {
            return None;
        }
        IInspectable::from_raw(ptr).cast::<Element>().ok()?
    };
    // Window.Current can refer to a different window on island dispatchers.
    // Compare COM identities instead of requiring a particular HWND class.
    if root(&layer)?.cast::<IUnknown>().ok()? != root(visual_root)?.cast::<IUnknown>().ok()? {
        return None;
    }
    // The diagnostic layer can be inset within the host. Draw in its own
    // coordinate space, preserving the actual edges of partially visible elements.
    // Some hosts expose an unmeasured layer, in which case keep client edges.
    let edges = match (render_size(&layer), area) {
        (Some(size), Area::Host(_)) => layer_edges(size, scale, None)?,
        (Some(size), Area::Element(_)) => {
            let local = relative_bounds(visual_root, Some(&layer))?;
            layer_edges(size, scale, Some(local))?
        }
        (None, Area::Host(edges)) => edges,
        (None, Area::Element(edges)) => edges?,
    };
    let api = preview()?;
    if let Some(existing) = read(&api, &layer, api.vtable().child).ok()? {
        let old = previous?;
        if old.group.cast::<CompositionVisual>().ok()? != existing {
            return None;
        }
        if old.edges == edges && old.scale == scale && old.rgb == rgb {
            return Some(old.clone());
        }
    }
    let reference = AgileReference::new(&layer).ok()?;
    let visual = read(&api, &layer, api.vtable().visual).ok()??;
    let compositor = visual.Compositor().ok()?;
    let group = make_group(&compositor, edges, scale, rgb)?;
    // Use the supported child slot on the diagnostics root, never the
    // framework-owned children collection of a XAML handout visual.
    let child = group.cast::<CompositionVisual>().ok()?;
    unsafe {
        (api.vtable().set_child)(api.as_raw(), layer.as_raw(), child.as_raw())
            .ok()
            .ok()?;
    }
    Some(Arc::new(Overlay {
        dispatcher: dispatcher.clone(),
        layer: Layer::Diagnostics(reference),
        group,
        edges,
        scale,
        rgb,
    }))
}

// Desktop islands do not always have a Window.Current diagnostics layer.
// A new topmost composition target draws above the window's children in
// physical client pixels. If the application owns that slot, creation fails.
pub(super) fn draw_window(
    hwnd: HWND,
    screen: [i32; 4],
    dispatcher: &Dispatcher,
    rgb: u32,
    previous: Option<&Arc<Overlay>>,
) -> Option<Arc<Overlay>> {
    if unsafe { GetWindowThreadProcessId(hwnd, None) != GetCurrentThreadId() } {
        return None;
    }
    let edges = window_edges(screen, screen_origin(hwnd)?)?;
    let key = hwnd.0 as usize;
    let target = if let Some(old) = previous
        && let Layer::Window {
            hwnd: prior,
            target,
        } = &old.layer
        && *prior == key
        && target.Root().ok()? == old.group.cast::<CompositionVisual>().ok()?
    {
        if old.edges == edges && old.rgb == rgb {
            return Some(old.clone());
        }
        target.clone()
    } else {
        let compositor = Compositor::new().ok()?;
        let interop = compositor.cast::<ICompositorDesktopInterop>().ok()?;
        unsafe { interop.CreateDesktopWindowTarget(hwnd, true).ok()? }
    };
    let group = make_group(&target.Compositor().ok()?, edges, 1., rgb)?;
    target.SetRoot(&group).ok()?;
    Some(Arc::new(Overlay {
        dispatcher: dispatcher.clone(),
        layer: Layer::Window { hwnd: key, target },
        group,
        edges,
        scale: 1.,
        rgb,
    }))
}

fn window_edges([l, t, r, b]: [i32; 4], POINT { x, y }: POINT) -> Option<[i32; 4]> {
    Some([
        l.checked_sub(x)?,
        t.checked_sub(y)?,
        r.checked_sub(x)?,
        b.checked_sub(y)?,
    ])
}

#[test]
fn island_edges_use_the_selected_windows_physical_origin() {
    let origin = POINT { x: -1500, y: 25 };
    assert_eq!(
        window_edges([-1501, 30, -1421, 70], origin),
        Some([-1, 5, 79, 45])
    );
    assert!(window_edges([0, i32::MIN, 10, i32::MIN + 1], origin).is_none());
}

fn make_group(
    compositor: &Compositor,
    edges: [i32; 4],
    scale: f32,
    rgb: u32,
) -> Option<ContainerVisual> {
    let group = compositor.CreateContainerVisual().ok()?;
    group.SetIsHitTestVisible(false).ok()?;
    let brush = compositor
        .CreateColorBrushWithColor(Color {
            A: 255,
            R: (rgb >> 16) as u8,
            G: (rgb >> 8) as u8,
            B: rgb as u8,
        })
        .ok()?;
    let parts = group.Children().ok()?;
    for [x, y, w, h] in strips(edges) {
        let line = compositor.CreateSpriteVisual().ok()?;
        let mut size = line.Size().ok()?;
        size.x = w as f32 / scale;
        size.y = h as f32 / scale;
        let mut offset = line.Offset().ok()?;
        offset.x = x as f32 / scale;
        offset.y = y as f32 / scale;
        line.SetOffset(offset).ok()?;
        line.SetSize(size).ok()?;
        line.SetBrush(&brush).ok()?;
        parts.InsertAtTop(&line).ok()?;
    }
    Some(group)
}

#[test]
fn preserve_real_edges_on_an_inset_layer_at_fractional_scale() {
    let size = Size {
        Width: 101.,
        Height: 51.,
    };
    assert_eq!(layer_edges(size, 1.5, None), Some([0, 0, 152, 77]));
    let local = Rect {
        X: -5.,
        Y: 2.5,
        Width: 120.,
        Height: 50.,
    };
    assert_eq!(layer_edges(size, 1.5, Some(local)), Some([-8, 3, 173, 79]));
    assert!(layer_edges(size, 1.5, Some(Rect { X: 125., ..local })).is_none());
    assert!(layer_edges(size, f32::NAN, None).is_none());
}

#[test]
fn edges_do_not_fill_the_middle_or_extend_outside_the_selection() {
    for [w, h] in [[1, 1], [1, 20], [3, 2], [80, 80]] {
        let parts = strips([7, 9, 7 + w, 9 + h]);
        for x in 6..=7 + w {
            for y in 8..=9 + h {
                let painted = parts
                    .iter()
                    .any(|[a, b, c, d]| (*a..a + c).contains(&x) && (*b..b + d).contains(&y));
                let perimeter = (7..7 + w).contains(&x)
                    && (9..9 + h).contains(&y)
                    && (x == 7 || y == 9 || x == 6 + w || y == 8 + h);
                assert_eq!(painted, perimeter);
            }
        }
    }
}
