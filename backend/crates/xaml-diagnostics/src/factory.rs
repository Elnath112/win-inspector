use crate::{bindings::Diagnostics, watcher::observe};
use std::ffi::c_void;
use windows::Win32::{
    Foundation::*,
    System::{Com::*, Ole::*},
};
use windows_core::*;
use xaml_bridge::CLSID;
#[implement(IObjectWithSite)]
struct Tap;
impl IObjectWithSite_Impl for Tap_Impl {
    fn SetSite(&self, site: Ref<IUnknown>) -> Result<()> {
        let Some(site) = site.as_ref() else {
            return Ok(());
        };
        let diag = site.cast::<Diagnostics>()?;
        let mut data = BSTR::new();
        unsafe { diag.GetInitializationData(&mut data).ok()? };
        let token = String::from_utf16_lossy(&data);
        let agile = AgileReference::new(site)?;
        std::thread::Builder::new()
            .spawn(move || unsafe {
                if CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() {
                    let _ = observe(agile, token);
                    CoUninitialize();
                }
            })
            .map_err(|_| Error::from(E_FAIL))?;
        Ok(())
    }
    fn GetSite(&self, _: *const GUID, out: *mut *mut c_void) -> Result<()> {
        if !out.is_null() {
            unsafe { *out = std::ptr::null_mut() }
        }
        Err(E_NOINTERFACE.into())
    }
}

#[implement(IClassFactory)]
struct Factory;
impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<IUnknown>,
        iid: *const GUID,
        out: *mut *mut c_void,
    ) -> Result<()> {
        if out.is_null() || iid.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe { *out = std::ptr::null_mut() }
        if outer.as_ref().is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let tap: IObjectWithSite = Tap.into();
        unsafe { tap.query(iid, out).ok() }
    }
    fn LockServer(&self, _: BOOL) -> Result<()> {
        Ok(())
    }
}

/// # Safety
/// Called by COM with valid CLSID, IID and writable interface output pointers.
#[cfg_attr(target_env = "msvc", unsafe(export_name = "InspectorClassFactory"))]
#[cfg_attr(not(target_env = "msvc"), unsafe(no_mangle))]
pub unsafe extern "system" fn DllGetClassObject(
    class: *const GUID,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    if class.is_null() || iid.is_null() || out.is_null() {
        return E_POINTER;
    }
    unsafe {
        *out = std::ptr::null_mut();
        if *class != CLSID {
            return CLASS_E_CLASSNOTAVAILABLE;
        }
        let factory: IClassFactory = Factory.into();
        factory.query(iid, out)
    }
}
