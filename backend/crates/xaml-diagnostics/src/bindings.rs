use std::ffi::c_void;
use windows::Win32::Foundation::RECT;
use windows_core::*;
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Relation {
    pub(crate) parent: u64,
    pub(crate) child: u64,
    pub(crate) index: u32,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct SourceInfo {
    pub(crate) file: *const u16,
    pub(crate) line: u32,
    pub(crate) column: u32,
    pub(crate) position: u32,
    pub(crate) hash: *const u16,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Element {
    pub(crate) handle: u64,
    pub(crate) source: SourceInfo,
    pub(crate) kind: *const u16,
    pub(crate) name: *const u16,
    pub(crate) children: u32,
}

#[interface("AA7A8931-80E4-4FEC-8F3B-553F87B4966E")]
pub(crate) unsafe trait Callback: IUnknown {
    fn OnVisualTreeChange(&self, relation: Relation, element: Element, change: i32) -> HRESULT;
}
#[interface("BAD9EB88-AE77-4397-B948-5FA2DB0A19EA")]
pub(crate) unsafe trait Callback2: Callback {
    fn OnElementStateChanged(&self, element: u64, state: i32, context: *const u16) -> HRESULT;
}
#[interface("A593B11A-D17F-48BB-8F66-83910731C8A5")]
pub(crate) unsafe trait Service: IUnknown {
    pub(crate) fn AdviseVisualTreeChange(&self, callback: *mut c_void) -> HRESULT;
    pub(crate) fn UnadviseVisualTreeChange(&self, callback: *mut c_void) -> HRESULT;
}
// Only the inherited Advise/Unadvise prefix of IVisualTreeService3 is used.
#[interface("0E79C6E0-85A0-4BE8-B41A-655CF1FD19BD")]
pub(crate) unsafe trait Service3: Service {}
#[interface("18C9E2B6-3F43-4116-9F2B-FF935D7770D2")]
pub(crate) unsafe trait Diagnostics: IUnknown {
    fn GetDispatcher(&self, out: *mut *mut c_void) -> HRESULT;
    pub(crate) fn GetUiLayer(&self, out: *mut *mut c_void) -> HRESULT;
    fn GetApplication(&self, out: *mut *mut c_void) -> HRESULT;
    fn GetIInspectableFromHandle(&self, id: u64, out: *mut *mut c_void) -> HRESULT;
    pub(crate) fn GetHandleFromIInspectable(&self, obj: *mut c_void, out: *mut u64) -> HRESULT;
    fn HitTest(&self, rect: RECT, count: *mut u32, ids: *mut *mut u64) -> HRESULT;
    fn RegisterInstance(&self, obj: *mut c_void, out: *mut u64) -> HRESULT;
    pub(crate) fn GetInitializationData(&self, out: *mut BSTR) -> HRESULT;
}

// windows.ui.xaml.h, IFrameworkElement: after IInspectable come Triggers,
// Resources (get/put), Tag (get/put) and Language (get/put). Never call these.
#[repr(C)]
pub struct FrameworkPrefix {
    pub(crate) base: IInspectable_Vtbl,
    pub(crate) unused: [*const c_void; 7],
    pub(crate) width: unsafe extern "system" fn(*mut c_void, *mut f64) -> HRESULT,
    pub(crate) height: unsafe extern "system" fn(*mut c_void, *mut f64) -> HRESULT,
}
windows_core::imp::define_interface!(
    Framework,
    FrameworkPrefix,
    0xa391d09b_4a99_4b7c_9d8d_6fa5d01f6fbf
);

pub(crate) fn inspectable(diag: &Diagnostics, id: u64) -> Option<IInspectable> {
    let mut ptr = std::ptr::null_mut();
    unsafe {
        diag.GetIInspectableFromHandle(id, &mut ptr).ok().ok()?;
        (!ptr.is_null()).then(|| IInspectable::from_raw(ptr))
    }
}

// Both FrameworkElement interfaces expose ActualWidth/ActualHeight in
// slots 13/14, but the Windows App SDK uses a distinct interface ID.
windows_core::imp::define_interface!(
    SdkFramework,
    FrameworkPrefix,
    0xfe08f13d_dc6a_5495_ad44_c2d8d21863b0
);

pub(crate) fn layout(object: &IInspectable) -> Option<[f64; 2]> {
    if let Ok(element) = object.cast::<Framework>() {
        return actual_size(&element);
    }
    actual_size(&object.cast::<SdkFramework>().ok()?)
}
fn actual_size(element: &impl Interface<Vtable = FrameworkPrefix>) -> Option<[f64; 2]> {
    unsafe {
        let mut size = [0.; 2];
        (element.vtable().width)(element.as_raw(), &mut size[0])
            .ok()
            .ok()?;
        (element.vtable().height)(element.as_raw(), &mut size[1])
            .ok()
            .ok()?;
        Some(size)
    }
}
