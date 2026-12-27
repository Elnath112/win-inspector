//! Windows App SDK ABI prefixes, from Microsoft.UI[.Xaml].winmd. These
//! interfaces have different IIDs and layouts from Windows.UI.Xaml.
use super::*;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};

#[repr(C)]
pub struct QueuePrefix {
    base: IInspectable_Vtbl,
    timer: *const c_void,
    enqueue: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut u8) -> HRESULT,
}
define_interface!(
    Queue,
    QueuePrefix,
    0xf6ebf8fa_be1c_5bf6_a467_73da28738ae8,
    inspectable
);
#[interface("2E0872A9-4E29-5F14-B688-FB96D5F9D5F8")]
unsafe trait QueueHandler: IUnknown {
    fn Invoke(&self) -> HRESULT;
}
#[implement(QueueHandler)]
struct Work(Box<dyn Fn() -> Result<()> + Send + Sync>);
impl QueueHandler_Impl for Work_Impl {
    unsafe fn Invoke(&self) -> HRESULT {
        (self.0)().into()
    }
}
pub(super) fn enqueue(
    queue: &AgileReference<Queue>,
    task: impl Fn() -> Result<()> + Send + Sync + 'static,
) -> Option<()> {
    let queue = queue.resolve().ok()?;
    let work: QueueHandler = Work(Box::new(task)).into();
    let mut accepted = 0;
    unsafe {
        (queue.vtable().enqueue)(queue.as_raw(), work.as_raw(), &mut accepted)
            .ok()
            .ok()?;
    }
    (accepted != 0).then_some(())
}

#[repr(C)]
pub struct DependencyPrefix {
    base: IInspectable_Vtbl,
    before_queue: [*const c_void; 8],
    queue: Getter,
}
define_interface!(
    Dependency,
    DependencyPrefix,
    0xe7beaee7_160e_50f7_8789_d63463f979fa,
    inspectable
);
#[repr(C)]
pub struct WindowPrefix {
    base: IInspectable_Vtbl,
    bounds_visible: [*const c_void; 2],
    content: Getter,
    before_queue: [*const c_void; 4],
    queue: Getter,
}
define_interface!(
    Window,
    WindowPrefix,
    0x61f0ec79_5d52_56b5_86fb_40fa4af288b0,
    inspectable
);
pub(super) fn dispatcher(object: &IInspectable) -> Option<AgileReference<Queue>> {
    let queue: Queue = if let Ok(window) = object.cast::<Window>() {
        unsafe { get(&window, window.vtable().queue)? }
    } else {
        let dep = object.cast::<Dependency>().ok()?;
        unsafe { get(&dep, dep.vtable().queue)? }
    };
    AgileReference::new(&queue).ok()
}

#[repr(C)]
pub struct SourcePrefix {
    base: IInspectable_Vtbl,
    content: Getter,
    before_bridge: [*const c_void; 4],
    bridge: Getter,
}
define_interface!(
    Source,
    SourcePrefix,
    0x553af92c_1381_51d6_bee0_f34beb042ea8,
    inspectable
);
type WindowIdGetter = unsafe extern "system" fn(*mut c_void, *mut u64) -> HRESULT;
#[repr(C)]
pub struct BridgePrefix {
    base: IInspectable_Vtbl,
    enabled_visible: [*const c_void; 2],
    window_id: WindowIdGetter,
}
define_interface!(
    Bridge,
    BridgePrefix,
    0xf0ae8750_905c_50a2_8a12_4545c6245bb4,
    inspectable
);

#[repr(C)]
pub struct ElementPrefix {
    base: IInspectable_Vtbl,
    before_size: [*const c_void; 19],
    size: unsafe extern "system" fn(*mut c_void, *mut Size) -> HRESULT,
    before_root: [*const c_void; 83],
    pub(super) root: Getter,
    before_transform: [*const c_void; 107],
    transform: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT,
}
define_interface!(
    Element,
    ElementPrefix,
    0xc3c01020_320c_5cf6_9d24_d396bbfa4d8b,
    inspectable
);
impl RuntimeName for Element {
    const NAME: &'static str = "Microsoft.UI.Xaml.UIElement";
}
impl RuntimeType for Element {
    const SIGNATURE: imp::ConstBuffer = imp::ConstBuffer::for_class::<Self, Self>();
}
define_interface!(
    Transform,
    TransformPrefix,
    0x04eedeeb_31e5_54c0_ae3f_8bd06645d339,
    inspectable
);
define_interface!(
    Helper,
    VisualTreePrefix,
    0x5aece43c_7651_5bb5_855c_2198496e455e,
    inspectable
);
#[repr(C)]
pub struct RootPrefix {
    base: IInspectable_Vtbl,
    environment: Getter,
}
define_interface!(
    Root2,
    RootPrefix,
    0xbdee0f42_71cb_50c5_829b_4614d98c5794,
    inspectable
);
#[repr(C)]
pub struct EnvironmentPrefix {
    base: IInspectable_Vtbl,
    app_window: WindowIdGetter,
}
define_interface!(
    Environment,
    EnvironmentPrefix,
    0xc334236d_da88_566d_811d_74aef2eba978,
    inspectable
);

fn window_handle(id: u64) -> Option<HWND> {
    // Windows App SDK Microsoft.UI.Interop.h. Use only an already loaded
    // module, and let the runtime translate its opaque WindowId.
    unsafe {
        let module = GetModuleHandleW(w!("Microsoft.Internal.FrameworkUdk.dll")).ok()?;
        let f = GetProcAddress(module, s!("Windowing_GetWindowFromWindowId"))?;
        let convert: unsafe extern "system" fn(u64, *mut HWND) -> HRESULT = std::mem::transmute(f);
        let mut hwnd = HWND::default();
        convert(id, &mut hwnd).ok().ok()?;
        (!hwnd.0.is_null()).then_some(hwnd)
    }
}

pub(super) fn content(obj: &IInspectable) -> Option<(HWND, Visual)> {
    unsafe {
        let mut id = 0;
        let element: Element = if let Ok(source) = obj.cast::<Source>() {
            let bridge: IInspectable = get(&source, source.vtable().bridge)?;
            let bridge = bridge.cast::<Bridge>().ok()?;
            (bridge.vtable().window_id)(bridge.as_raw(), &mut id)
                .ok()
                .ok()?;
            get(&source, source.vtable().content)?
        } else {
            let element: Element = if let Ok(window) = obj.cast::<Window>() {
                get(&window, window.vtable().content)?
            } else {
                obj.cast().ok()?
            };
            let root: IInspectable = get(&element, element.vtable().root)?;
            let root = root.cast::<Root2>().ok()?;
            let env: Environment = get(&root, root.vtable().environment)?;
            (env.vtable().app_window)(env.as_raw(), &mut id).ok().ok()?;
            element
        };
        Some((window_handle(id)?, Visual::AppSdk(element)))
    }
}

pub(super) fn bounds(element: &Element) -> Option<Rect> {
    unsafe {
        let mut size = Size::default();
        (element.vtable().size)(element.as_raw(), &mut size)
            .ok()
            .ok()?;
        if !(size.Width > 0. && size.Height > 0.) {
            return None;
        }
        let mut out = std::ptr::null_mut();
        (element.vtable().transform)(element.as_raw(), std::ptr::null_mut(), &mut out)
            .ok()
            .ok()?;
        if out.is_null() {
            return None;
        }
        let transform = Transform::from_raw(out);
        let local = Rect {
            Width: size.Width,
            Height: size.Height,
            ..Default::default()
        };
        let mut result = Rect::default();
        (transform.vtable().bounds)(transform.as_raw(), local, &mut result)
            .ok()
            .ok()?;
        Some(result)
    }
}

pub(super) fn find(subtree: &Element, rect: Rect) -> Option<Vec<Visual>> {
    unsafe {
        let helper: Helper =
            RoGetActivationFactory(h!("Microsoft.UI.Xaml.Media.VisualTreeHelper")).ok()?;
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
                .map(Visual::AppSdk)
                .collect(),
        )
    }
}

#[test]
fn sdk_abi_slots_match_winmd() {
    use std::mem::{offset_of, size_of};
    let ptr = size_of::<usize>();
    assert_eq!(offset_of!(ElementPrefix, size), 25 * ptr);
    assert_eq!(offset_of!(ElementPrefix, root), 109 * ptr);
    assert_eq!(offset_of!(ElementPrefix, transform), 217 * ptr);
    assert_eq!(offset_of!(WindowPrefix, queue), 13 * ptr);
    assert_eq!(offset_of!(SourcePrefix, bridge), 11 * ptr);
    assert_eq!(offset_of!(QueuePrefix, enqueue), 7 * ptr);
}
