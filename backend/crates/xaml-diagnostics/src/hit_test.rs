//! Resolve a physical point against the XAML content of its owning window.
//! Only dispatchers and diagnostic handles cross apartment boundaries.
mod mux;
mod outline;
use crate::bindings::{Diagnostics, inspectable};
pub(crate) use outline::Overlay;
use std::sync::Arc;
use std::{
    ffi::c_void,
    sync::mpsc,
    time::{Duration, Instant},
};
use windows::{
    Foundation::{Collections::IIterable, Rect, Size},
    UI::Core::{CoreDispatcher, CoreDispatcherPriority, DispatchedHandler},
    Win32::{
        Foundation::{HWND, POINT, RECT},
        Graphics::Gdi::{ClientToScreen, ScreenToClient},
        System::{
            Threading::GetCurrentThreadId,
            WinRT::{ICoreWindowInterop, RoGetActivationFactory},
        },
        UI::{
            HiDpi::{
                GetDpiForWindow, LogicalToPhysicalPointForPerMonitorDPI,
                PhysicalToLogicalPointForPerMonitorDPI,
            },
            WindowsAndMessaging::{
                GA_PARENT, GetAncestor, GetClientRect, IsChild, IsWindowVisible,
            },
        },
    },
};
use windows_core::{imp::define_interface, *};
use xaml_bridge::{Hit, MAX_HITS};

// Windows.UI.Xaml is absent from windows-rs. These are the ABI prefixes from
// windows.ui.xaml[.hosting|.media].h and desktopwindowxamlsource.h.
type Getter = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT;
#[repr(C)]
pub struct DependencyPrefix {
    base: IInspectable_Vtbl,
    values: [*const c_void; 5],
    dispatcher: Getter,
}
define_interface!(
    Dependency,
    DependencyPrefix,
    0x5c526665_f60e_4912_af59_5fe0680f089d,
    inspectable
);

#[repr(C)]
pub struct IslandPrefix {
    base: IInspectable_Vtbl,
    content: Getter,
}
define_interface!(
    Island,
    IslandPrefix,
    0xd585bfe1_00ff_51be_ba1d_a1329956ea0a,
    inspectable
);

#[repr(C)]
pub struct NativePrefix {
    base: IUnknown_Vtbl,
    attach: *const c_void,
    window: unsafe extern "system" fn(*mut c_void, *mut HWND) -> HRESULT,
}
define_interface!(
    IslandNative,
    NativePrefix,
    0x3cbcf1bf_2f76_4e9c_96ab_e84b37972554
);

#[repr(C)]
pub struct WindowPrefix {
    base: IInspectable_Vtbl,
    bounds_visible: [*const c_void; 2],
    content: Getter,
    set_content: *const c_void,
    core: Getter,
    dispatcher: Getter,
}
define_interface!(
    Window,
    WindowPrefix,
    0x3276167d_c9f6_462d_9de2_ae4c1fd8c2e5,
    inspectable
);

#[repr(C)]
pub struct WindowStaticsPrefix {
    base: IInspectable_Vtbl,
    current: Getter,
}
define_interface!(
    WindowStatics,
    WindowStaticsPrefix,
    0x93328409_4ea1_4afa_83dc_0c4e73e88bb1,
    inspectable
);

// IUIElement slots 23 and 98 in windows.ui.xaml.h (including IInspectable).
#[repr(C)]
pub struct ElementPrefix {
    base: IInspectable_Vtbl,
    before_size: [*const c_void; 17],
    render_size: unsafe extern "system" fn(*mut c_void, *mut Size) -> HRESULT,
    before_transform: [*const c_void; 74],
    transform_to_visual:
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT,
}
define_interface!(
    Element,
    ElementPrefix,
    0x676d0be9_b65c_41c6_ba40_58cf87f201c1,
    inspectable
);
impl RuntimeName for Element {
    const NAME: &'static str = "Windows.UI.Xaml.UIElement";
}
impl RuntimeType for Element {
    const SIGNATURE: imp::ConstBuffer = imp::ConstBuffer::for_class::<Self, Self>();
}
#[repr(C)]
pub struct TransformPrefix {
    base: IInspectable_Vtbl,
    inverse_and_points: [*const c_void; 3],
    bounds: unsafe extern "system" fn(*mut c_void, Rect, *mut Rect) -> HRESULT,
}
define_interface!(
    Transform,
    TransformPrefix,
    0xa06798b7_a2ec_415f_ade2_eade9333f2c7,
    inspectable
);
#[repr(C)]
pub struct VisualTreePrefix {
    base: IInspectable_Vtbl,
    find_point_rect_and_all_point: [*const c_void; 3],
    find_all_rect:
        unsafe extern "system" fn(*mut c_void, Rect, *mut c_void, u8, *mut *mut c_void) -> HRESULT,
}
define_interface!(
    VisualTree,
    VisualTreePrefix,
    0xe75758c4_d25d_4b1d_971f_596f17f12baa,
    inspectable
);

// The getter must belong to this interface and return an owned T.
unsafe fn get<T: Interface>(object: &impl Interface, getter: Getter) -> Option<T> {
    let mut out = std::ptr::null_mut();
    unsafe {
        getter(object.as_raw(), &mut out).ok().ok()?;
        (!out.is_null()).then(|| T::from_raw(out))
    }
}

#[derive(Clone)]
pub(crate) enum Dispatcher {
    System(CoreDispatcher),
    AppSdk(AgileReference<mux::Queue>),
}
impl Dispatcher {
    fn post(&self, task: impl Fn() -> Result<()> + Send + Sync + 'static) -> Option<()> {
        match self {
            Self::System(d) => d
                .RunAsync(
                    CoreDispatcherPriority::Normal,
                    &DispatchedHandler::new(task),
                )
                .ok()
                .map(|_| ()),
            Self::AppSdk(q) => mux::enqueue(q, task),
        }
    }
}
pub(crate) fn dispatcher(object: &IInspectable) -> Option<Dispatcher> {
    if let Ok(window) = object.cast::<Window>() {
        return unsafe { get(&window, window.vtable().dispatcher) }.map(Dispatcher::System);
    }
    if let Ok(dep) = object.cast::<Dependency>() {
        return unsafe { get(&dep, dep.vtable().dispatcher) }.map(Dispatcher::System);
    }
    mux::dispatcher(object).map(Dispatcher::AppSdk)
}

// An island may have a different rasterization scale from the window
// containing it. Query the XAML root for both picking and projection.
#[repr(C)]
pub struct Element10Prefix {
    base: IInspectable_Vtbl,
    before_root: [*const c_void; 2],
    root: Getter,
}
define_interface!(
    Element10,
    Element10Prefix,
    0xd531c629_ad2c_5f6b_adcf_fb87287d18d7,
    inspectable
);
#[repr(C)]
pub struct ScalePrefix {
    base: IInspectable_Vtbl,
    content_size: [*const c_void; 2],
    scale: unsafe extern "system" fn(*mut c_void, *mut f64) -> HRESULT,
}
define_interface!(
    SystemRoot,
    ScalePrefix,
    0x34b50756_1696_5b6d_8e9b_c71464ccad5a,
    inspectable
);
define_interface!(
    SdkRoot,
    ScalePrefix,
    0x60cb215a_ad15_520a_8b01_4416824f0441,
    inspectable
);

enum Visual {
    System(Element),
    AppSdk(mux::Element),
}
impl Visual {
    fn from_object(obj: &IInspectable) -> Option<Self> {
        if let Ok(element) = obj.cast::<Element>() {
            Some(Self::System(element))
        } else {
            obj.cast().ok().map(Self::AppSdk)
        }
    }
    fn raw(&self) -> *mut c_void {
        match self {
            Self::System(e) => e.as_raw(),
            Self::AppSdk(e) => e.as_raw(),
        }
    }
    fn scale(&self, hwnd: HWND) -> f32 {
        self.root_scale()
            .filter(|s| s.is_finite() && *s > 0.)
            .unwrap_or_else(|| unsafe { GetDpiForWindow(hwnd) } as f32 / 96.)
    }
    // Compare COM identity on the dispatcher. Multiple islands can share a
    // thread, and Window.Current alone cannot identify the selected visual.
    fn root_identity(&self) -> Option<IUnknown> {
        unsafe {
            match self {
                Self::System(e) => {
                    let e = e.cast::<Element10>().ok()?;
                    let root: SystemRoot = get(&e, e.vtable().root)?;
                    root.cast().ok()
                }
                Self::AppSdk(e) => {
                    let root: SdkRoot = get(e, e.vtable().root)?;
                    root.cast().ok()
                }
            }
        }
    }
    fn root_scale(&self) -> Option<f32> {
        unsafe {
            let mut scale = 0.0;
            match self {
                Self::System(e) => {
                    let e = e.cast::<Element10>().ok()?;
                    let root: SystemRoot = get(&e, e.vtable().root)?;
                    (root.vtable().scale)(root.as_raw(), &mut scale).ok().ok()?;
                }
                Self::AppSdk(e) => {
                    let root: SdkRoot = get(e, e.vtable().root)?;
                    (root.vtable().scale)(root.as_raw(), &mut scale).ok().ok()?;
                }
            }
            Some(scale as f32)
        }
    }
    fn rect(&self) -> Option<Rect> {
        match self {
            Self::System(e) => root_bounds(e),
            Self::AppSdk(e) => mux::bounds(e),
        }
    }
    fn find(&self, rect: Rect) -> Option<Vec<Self>> {
        let subtree = match self {
            Self::System(e) => e,
            Self::AppSdk(e) => return mux::find(e, rect),
        };
        unsafe {
            let helper: VisualTree =
                RoGetActivationFactory(h!("Windows.UI.Xaml.Media.VisualTreeHelper")).ok()?;
            let mut out = std::ptr::null_mut();
            (helper.vtable().find_all_rect)(helper.as_raw(), rect, subtree.as_raw(), 1, &mut out)
                .ok()
                .ok()?;
            if out.is_null() {
                return None;
            }
            let hits = IIterable::<Element>::from_raw(out);
            Some(
                hits.First()
                    .ok()?
                    .take(MAX_HITS)
                    .map(Self::System)
                    .collect(),
            )
        }
    }
}

// UWP diagnostics can enumerate visual roots (PopupRoot, RootScrollViewer,
// etc.) without a Window node. Resolve Window.Current only on their dispatcher.
fn current_content() -> Option<(HWND, Visual)> {
    unsafe {
        let factory: WindowStatics = RoGetActivationFactory(h!("Windows.UI.Xaml.Window")).ok()?;
        let window: Window = get(&factory, factory.vtable().current)?;
        window_content(&window)
    }
}

fn window_content(window: &Window) -> Option<(HWND, Visual)> {
    unsafe {
        let core: IInspectable = get(window, window.vtable().core)?;
        let hwnd = core
            .cast::<ICoreWindowInterop>()
            .ok()?
            .WindowHandle()
            .ok()?;
        Some((hwnd, Visual::System(get(window, window.vtable().content)?)))
    }
}

fn content(root: &IInspectable) -> Option<(HWND, Visual)> {
    unsafe {
        if let Ok(island) = root.cast::<Island>() {
            let native = root.cast::<IslandNative>().ok()?;
            let mut hwnd = HWND::default();
            (native.vtable().window)(native.as_raw(), &mut hwnd)
                .ok()
                .ok()?;
            return Some((hwnd, Visual::System(get(&island, island.vtable().content)?)));
        }
        if let Ok(window) = root.cast::<Window>() {
            window_content(&window)
        } else {
            mux::content(root)
        }
    }
}

fn dip_rect(point: POINT, scale: f32) -> Option<Rect> {
    if !scale.is_finite() || scale <= 0. || point.x < 0 || point.y < 0 {
        return None;
    }
    Some(Rect {
        X: point.x as f32 / scale,
        Y: point.y as f32 / scale,
        Width: 1.,
        Height: 1.,
    })
}

fn root_bounds(element: &Element) -> Option<Rect> {
    relative_bounds(element, None)
}

fn render_size(element: &Element) -> Option<Size> {
    unsafe {
        let mut size = Size::default();
        (element.vtable().render_size)(element.as_raw(), &mut size)
            .ok()
            .ok()?;
        (size.Width.is_finite() && size.Height.is_finite() && size.Width > 0. && size.Height > 0.)
            .then_some(size)
    }
}

fn relative_bounds(element: &Element, reference: Option<&Element>) -> Option<Rect> {
    let size = render_size(element)?;
    unsafe {
        // A null reference uses the XAML root, otherwise the result is local
        // to the supplied visual (including offsets and ancestor transforms).
        let mut out = std::ptr::null_mut();
        (element.vtable().transform_to_visual)(
            element.as_raw(),
            reference.map_or(std::ptr::null_mut(), Interface::as_raw),
            &mut out,
        )
        .ok()
        .ok()?;
        if out.is_null() {
            return None;
        }
        let transform = Transform::from_raw(out);
        let local = Rect {
            X: 0.,
            Y: 0.,
            Width: size.Width,
            Height: size.Height,
        };
        let mut result = Rect::default();
        (transform.vtable().bounds)(transform.as_raw(), local, &mut result)
            .ok()
            .ok()?;
        Some(result)
    }
}

fn client_edges(rect: Rect, scale: f32, client: RECT) -> Option<[i32; 4]> {
    if !scale.is_finite() || scale <= 0. {
        return None;
    }
    let edges = [rect.X, rect.Y, rect.X + rect.Width, rect.Y + rect.Height].map(|n| n * scale);
    if !edges.iter().all(|n| n.is_finite()) || rect.Width <= 0. || rect.Height <= 0. {
        return None;
    }
    // Require intersection, but never turn the edge of the viewport
    // into an artificial edge of the selected visual.
    let left = edges[0].floor() as i32;
    let top = edges[1].floor() as i32;
    let right = edges[2].ceil() as i32;
    let bottom = edges[3].ceil() as i32;
    (left < client.right
        && top < client.bottom
        && right > client.left
        && bottom > client.top
        && (1..=32768).contains(&right.checked_sub(left)?)
        && (1..=32768).contains(&bottom.checked_sub(top)?))
    .then_some([left, top, right, bottom])
}

fn bounds(element: &Visual, hwnd: HWND, scale: f32, client: RECT) -> Option<[i32; 4]> {
    screen_edges(hwnd, client_edges(element.rect()?, scale, client)?)
}
fn screen_edges(hwnd: HWND, [left, top, right, bottom]: [i32; 4]) -> Option<[i32; 4]> {
    // The corners can be outside the HWND, where Windows may refuse
    // the DPI conversion. Project the scaled offsets from the client origin.
    let origin = screen_origin(hwnd)?;
    Some([
        origin.x.checked_add(left)?,
        origin.y.checked_add(top)?,
        origin.x.checked_add(right)?,
        origin.y.checked_add(bottom)?,
    ])
}

fn screen_origin(hwnd: HWND) -> Option<POINT> {
    let mut origin = POINT::default();
    unsafe {
        ClientToScreen(hwnd, &mut origin).ok().ok()?;
        LogicalToPhysicalPointForPerMonitorDPI(Some(hwnd), &mut origin)
            .ok()
            .ok()?;
    }
    Some(origin)
}

fn elements(diag: &Diagnostics, hwnd: HWND, subtree: Visual, mut point: POINT) -> Option<Vec<Hit>> {
    unsafe {
        PhysicalToLogicalPointForPerMonitorDPI(Some(hwnd), &mut point)
            .ok()
            .ok()?;
        ScreenToClient(hwnd, &mut point).ok().ok()?;
        let mut client = RECT::default();
        GetClientRect(hwnd, &mut client).ok()?;
        if point.x >= client.right || point.y >= client.bottom {
            return None;
        }
        let scale = subtree.scale(hwnd);
        let rect = dip_rect(point, scale)?;
        let mut candidates = Vec::new();
        for element in subtree.find(rect)? {
            let mut id = 0;
            if diag
                .GetHandleFromIInspectable(element.raw(), &mut id)
                .is_ok()
                && id != 0
            {
                candidates.push(Hit {
                    id,
                    bounds: bounds(&element, hwnd, scale, client),
                });
            }
        }
        (!candidates.is_empty()).then_some(candidates)
    }
}

pub(crate) struct Group {
    pub thread: u32,
    pub dispatcher: Dispatcher,
    pub roots: Vec<u64>,
}

fn target_path(
    window: usize,
    selected: usize,
    parent: impl Fn(usize) -> usize,
) -> Option<Vec<usize>> {
    let mut path = Vec::new();
    let mut hit = window;
    while hit != 0 && !path.contains(&hit) {
        path.push(hit);
        if hit == selected {
            return Some(path);
        }
        hit = parent(hit);
    }
    None
}

fn host_rank(path: &[usize], hwnd: HWND, child: impl FnOnce(HWND, HWND) -> bool) -> Option<usize> {
    if hwnd.0.is_null() {
        return None;
    }
    if let Some(index) = path.iter().position(|&h| h == hwnd.0 as usize) {
        return Some(index);
    }
    let selected = HWND(*path.last()? as *mut _);
    child(selected, hwnd).then_some(path.len())
}

fn on_ui_thread(
    site: &AgileReference<IUnknown>,
    roots: &[u64],
    point: POINT,
    path: &[usize],
) -> Option<(usize, Vec<Hit>)> {
    let diag = site.resolve().ok()?.cast::<Diagnostics>().ok()?;
    // Input and XAML can live in sibling windows under the selected target.
    // Prefer the input path. elements() also checks each host's client area.
    let rank = |hwnd| {
        host_rank(path, hwnd, |selected, candidate| unsafe {
            IsWindowVisible(candidate).as_bool() && IsChild(selected, candidate).as_bool()
        })
    };
    let mut hosts = roots
        .iter()
        .filter_map(|&id| content(&inspectable(&diag, id)?))
        .filter_map(|(hwnd, subtree)| Some((rank(hwnd)?, hwnd, subtree)))
        .collect::<Vec<_>>();
    if let Some((hwnd, subtree)) = current_content()
        && let Some(index) = rank(hwnd)
        && !hosts
            .iter()
            .any(|(_, h, v)| *h == hwnd && v.raw() == subtree.raw())
    {
        hosts.push((index, hwnd, subtree));
    }
    hosts.sort_by_key(|entry| entry.0);
    let diag = &diag;
    combine_hits(
        point,
        hosts
            .into_iter()
            .map(|(rank, hwnd, subtree)| (rank, move || elements(diag, hwnd, subtree, point))),
    )
}

// Compare physical areas before applying the bridge limit. The window
// accepting input can be an outer panel over a separate content island.
fn hit_area(hit: &Hit, point: POINT) -> Option<u64> {
    let [x, y, r, b] = hit.bounds?;
    if !(x..r).contains(&point.x) || !(y..b).contains(&point.y) {
        return None;
    }
    Some(u64::from(r.abs_diff(x)) * u64::from(b.abs_diff(y)))
}
fn combine_hits<F: FnOnce() -> Option<Vec<Hit>>>(
    point: POINT,
    hosts: impl Iterator<Item = (usize, F)>,
) -> Option<(usize, Vec<Hit>)> {
    let mut ranked = Vec::new();
    for (rank, read) in hosts {
        let Some(group) = read() else { continue };
        for hit in group {
            let area = hit_area(&hit, point);
            if hit.bounds.is_some() && area.is_none() {
                continue;
            }
            ranked.push((area.unwrap_or(u64::MAX), rank, hit));
        }
    }
    ranked.sort_by_key(|(area, rank, _)| (*area, *rank));
    let rank = ranked.first()?.1;
    let mut seen = std::collections::HashSet::new();
    let hits = ranked
        .into_iter()
        .map(|(_, _, hit)| hit)
        .filter(|h| seen.insert(h.id))
        .take(MAX_HITS)
        .collect();
    Some((rank, hits))
}

#[test]
fn sibling_roots_share_a_pick_with_input_path_first_on_equal_areas() {
    let roots = [(0, vec![]), (1, vec![4, 3]), (1, vec![3, 1]), (2, vec![5])];
    let (rank, hits) = combine_hits(
        POINT::default(),
        roots.into_iter().map(|(rank, ids)| {
            (rank, move || {
                Some(ids.into_iter().map(|id| Hit { id, bounds: None }).collect())
            })
        }),
    )
    .unwrap();
    assert_eq!(rank, 1);
    assert_eq!(hits.iter().map(|h| h.id).collect::<Vec<_>>(), [4, 3, 1, 5]);
}

#[test]
fn a_small_icon_in_another_host_beats_the_input_panel() {
    let point = POINT { x: 22, y: 22 };
    let groups = [
        (0, 1, [0, 0, 600, 600]),
        (1, 2, [20, 20, 40, 40]),
        (2, 3, [22, 10, 23, 22]),
    ];
    let (rank, hits) = combine_hits(
        point,
        groups.into_iter().map(|(rank, id, edges)| {
            (rank, move || {
                Some(vec![Hit {
                    id,
                    bounds: Some(edges),
                }])
            })
        }),
    )
    .unwrap();
    assert_eq!(rank, 1);
    assert_eq!(hits.iter().map(|h| h.id).collect::<Vec<_>>(), [2, 1]);
}

pub(crate) struct Selection {
    pub roots: Vec<u64>,
    pub id: u64,
    pub selected: usize,
    pub rgb: u32,
    pub previous: Option<Arc<Overlay>>,
}
pub(crate) enum Mark {
    Layer(Arc<Overlay>, Option<[i32; 4]>),
    Desktop([i32; 4]),
}
// Resolve a manual selection on the same dispatcher and visual root that
// reported it. No COM object or application text leaves the UI thread.
pub(crate) fn measure(
    site: &AgileReference<IUnknown>,
    dispatcher: Dispatcher,
    thread: u32,
    root: u64,
    selection: Selection,
) -> Option<Mark> {
    let Selection {
        roots,
        id,
        selected,
        rgb,
        previous,
    } = selection;
    let site = site.clone();
    let (tx, rx) = mpsc::sync_channel(1);
    let deadline = Instant::now() + Duration::from_millis(250);
    let system = matches!(dispatcher, Dispatcher::System(_));
    let owner = dispatcher.clone();
    // A dispatcher can retain the completed handler. Keep ownership on the
    // observer so a cleared selection does not live as long as that handler.
    let prior = previous.as_ref().map(Arc::downgrade);
    dispatcher.post(move || {
        let result = (|| {
            if Instant::now() >= deadline || unsafe { GetCurrentThreadId() } != thread {
                return None;
            }
            let diag = site.resolve().ok()?.cast::<Diagnostics>().ok()?;
            let root_object = (id != 0).then(|| inspectable(&diag, root)).flatten();
            let element = if id == 0 {
                None
            } else if id == root {
                Visual::from_object(root_object.as_ref()?)
            } else {
                Some(Visual::from_object(&inspectable(&diag, id)?)?)
            };
            let valid_host = |host: &(HWND, Visual)| {
                let hwnd = host.0;
                unsafe {
                    IsWindowVisible(hwnd).as_bool()
                        && (hwnd.0 as usize == selected
                            || IsChild(HWND(selected as *mut _), hwnd).as_bool())
                }
            };
            // A diagnostic root can be a popup or a scroll viewer rather than
            // the host. Resolve it only via a matching XamlRoot on this thread.
            let direct = root_object.as_ref().and_then(content).filter(valid_host);
            let (hwnd, subtree) = direct.or_else(|| {
                let identity = element.as_ref().and_then(Visual::root_identity);
                let current = system.then(current_content).flatten().filter(valid_host);
                if id == 0 {
                    return current;
                }
                let identity = identity?;
                current
                    .into_iter()
                    .chain(roots.iter().filter_map(|&candidate| {
                        if candidate == root || Instant::now() >= deadline {
                            return None;
                        }
                        content(&inspectable(&diag, candidate)?).filter(valid_host)
                    }))
                    .find(|(_, surface)| surface.root_identity().as_ref() == Some(&identity))
            })?;
            let host = element.is_none();
            let visual = element.unwrap_or(subtree);
            let mut client = RECT::default();
            unsafe {
                GetClientRect(hwnd, &mut client).ok()?;
            }
            let scale = visual.scale(hwnd);
            if !scale.is_finite() || scale <= 0. || client.right <= 0 || client.bottom <= 0 {
                return None;
            }
            let edges = if host {
                Some([0, 0, client.right, client.bottom])
            } else {
                visual
                    .rect()
                    .and_then(|rect| client_edges(rect, scale, client))
            };
            let desktop = edges.and_then(|edges| screen_edges(hwnd, edges));
            if Instant::now() >= deadline {
                return None;
            }
            let previous = prior.as_ref().and_then(std::sync::Weak::upgrade);
            // Keep the same physical outline above ordinary popup windows.
            // The in-process layer also covers shells above the topmost band.
            // A dispatcher may also serve unrelated desktop XAML islands.
            if let Visual::System(element) = &visual
                && let Some(mark) = outline::draw(
                    &diag,
                    element,
                    &owner,
                    if host {
                        outline::Area::Host(edges?)
                    } else {
                        outline::Area::Element(edges)
                    },
                    scale,
                    rgb,
                    previous.as_ref(),
                )
            {
                return Some(Mark::Layer(mark, desktop));
            }
            let screen = desktop?;
            let frame = HWND(selected as *mut _);
            for window in std::iter::once(frame).chain((hwnd != frame).then_some(hwnd)) {
                if let Some(mark) =
                    outline::draw_window(window, screen, &owner, rgb, previous.as_ref())
                {
                    return Some(Mark::Layer(mark, desktop));
                }
            }
            Some(Mark::Desktop(screen))
        })();
        let _ = tx.try_send(result);
        Ok(())
    })?;
    rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .ok()?
}

pub(crate) fn pick(
    site: &AgileReference<IUnknown>,
    groups: Vec<Group>,
    point: POINT,
    window: usize,
    selected: usize,
) -> (u32, Vec<Hit>) {
    // The host validates the physical point and selected target before and
    // after dispatch. Do not hit-test the desktop again from the app container.
    let Some(path) = target_path(window, selected, |hit| unsafe {
        GetAncestor(HWND(hit as *mut _), GA_PARENT).0 as usize
    }) else {
        return Default::default();
    };
    let deadline = Instant::now() + Duration::from_millis(300);
    let (send, receive) = mpsc::channel();
    for Group {
        thread,
        dispatcher,
        roots,
    } in groups
    {
        let path = path.clone();
        let site = site.clone();
        let reply = send.clone();
        let _ = dispatcher.post(move || {
            if Instant::now() < deadline
                && unsafe { GetCurrentThreadId() } == thread
                && let Some((rank, ids)) = on_ui_thread(&site, &roots, point, &path)
            {
                let _ = reply.send((rank, thread, ids));
            }
            Ok(())
        });
    }
    drop(send);
    // A slow UI thread cannot hold up another thread or reply to a later pick.
    let mut best = None;
    while let Ok((rank, thread, ids)) =
        receive.recv_timeout(deadline.saturating_duration_since(Instant::now()))
    {
        // A bridge reply carries a single dispatcher ID. Compare its best
        // match with the other dispatchers instead of taking the fastest.
        let area = ids
            .first()
            .and_then(|h| hit_area(h, point))
            .unwrap_or(u64::MAX);
        let key = (area, rank, thread);
        if best.as_ref().is_none_or(|(old, _, _)| key < *old) {
            best = Some((key, thread, ids));
        }
    }
    best.map(|(_, thread, ids)| (thread, ids))
        .unwrap_or_default()
}

#[test]
fn native_path_stops_at_selected_window_and_rejects_reparenting() {
    assert_eq!(target_path(3, 1, |hit| hit - 1), Some(vec![3, 2, 1]));
    assert_eq!(target_path(3, 3, |_| unreachable!()), Some(vec![3]));
    assert_eq!(target_path(3, 1, |_| 0), None);
    assert_eq!(target_path(3, 1, |hit| 5 - hit), None);
}

#[test]
fn uwp_host_must_match_the_pointer_even_on_a_shared_dispatcher() {
    let hwnd = |n| HWND(std::ptr::without_provenance_mut(n));
    let path = [20, 10];
    assert_eq!(host_rank(&path, hwnd(20), |_, _| false), Some(0));
    assert_eq!(host_rank(&path, hwnd(10), |_, _| false), Some(1));
    assert_eq!(host_rank(&path, hwnd(30), |_, _| false), None);
    assert_eq!(
        host_rank(&path, hwnd(30), |p, c| p == hwnd(10) && c == hwnd(30)),
        Some(2)
    );
    assert_eq!(host_rank(&path, HWND::default(), |_, _| true), None);
}

#[test]
fn projected_bounds_preserve_partial_edges_and_round_outwards() {
    let client = RECT {
        left: 0,
        top: 0,
        right: 100,
        bottom: 80,
    };
    let rect = Rect {
        X: -4.,
        Y: 1.5,
        Width: 16.25,
        Height: 58.,
    };
    assert_eq!(client_edges(rect, 1.5, client), Some([-6, 2, 19, 90]));
    assert!(client_edges(Rect { X: 100., ..rect }, 1., client).is_none());
    assert!(
        client_edges(
            Rect {
                Width: f32::NAN,
                ..rect
            },
            1.,
            client
        )
        .is_none()
    );
    assert!(client_edges(Rect { Width: 0., ..rect }, 1., client).is_none());
}

#[test]
fn hit_rect_is_in_host_dips() {
    let rect = dip_rect(POINT { x: 60, y: 15 }, 1.5).unwrap();
    assert_eq!(
        (rect.X, rect.Y, rect.Width, rect.Height),
        (40., 10., 1., 1.)
    );
    assert!(dip_rect(POINT { x: -1, y: 2 }, 1.).is_none());
    assert!(dip_rect(POINT::default(), 0.).is_none());
}
