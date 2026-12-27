//! Share only newly created per-session objects with the selected AppContainer.
//! Keep the worker's existing access (including restricted desktop tokens).
use std::{fs::File, os::windows::io::AsRawHandle};
use windows::{
    Win32::{
        Foundation::{E_ACCESSDENIED, HANDLE, HLOCAL},
        Security::{Authorization::*, *},
        Storage::FileSystem::{FILE_GENERIC_EXECUTE, FILE_GENERIC_READ},
        System::{
            Memory::{FILE_MAP_READ, FILE_MAP_WRITE},
            Threading::{OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION},
        },
    },
    core::{Owned, Result, w},
};

// GetTokenInformation returns a pointer into the same buffer. Keep it stable.
#[repr(C)]
struct TokenInfo {
    header: TOKEN_APPCONTAINER_INFORMATION,
    sid: [u8; SECURITY_MAX_SID_SIZE as usize],
}
pub struct PackageAccess(Box<TokenInfo>);

impl PackageAccess {
    pub fn for_process(pid: u32) -> Result<Option<Self>> {
        unsafe {
            let process = Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)?);
            let mut token = HANDLE::default();
            OpenProcessToken(*process, TOKEN_QUERY, &mut token)?;
            let token = Owned::new(token);
            let mut info = Box::new(TokenInfo {
                header: Default::default(),
                sid: [0; SECURITY_MAX_SID_SIZE as usize],
            });
            let mut written = 0;
            GetTokenInformation(
                *token,
                TokenAppContainerSid,
                Some(std::ptr::from_mut(&mut *info).cast()),
                size_of::<TokenInfo>() as u32,
                &mut written,
            )?;
            Ok((!info.header.TokenAppContainer.0.is_null()).then_some(Self(info)))
        }
    }

    pub fn share_copy(&self, copy: &File) -> Result<()> {
        self.grant(
            HANDLE(copy.as_raw_handle()),
            SE_FILE_OBJECT,
            FILE_GENERIC_READ.0 | FILE_GENERIC_EXECUTE.0,
        )
    }

    pub(super) fn share_channel(&self, handle: HANDLE) -> Result<()> {
        self.grant(handle, SE_KERNEL_OBJECT, FILE_MAP_READ.0 | FILE_MAP_WRITE.0)
    }

    fn grant(&self, handle: HANDLE, kind: SE_OBJECT_TYPE, rights: u32) -> Result<()> {
        unsafe {
            let mut sd = PSECURITY_DESCRIPTOR::default();
            let mut original = std::ptr::null_mut();
            GetSecurityInfo(
                handle,
                kind,
                DACL_SECURITY_INFORMATION,
                None,
                None,
                Some(&mut original),
                None,
                Some(&mut sd),
            )
            .ok()?;
            let _sd = Owned::new(HLOCAL(sd.0));
            if original.is_null() {
                return Err(E_ACCESSDENIED.into());
            }
            let mut entry = EXPLICIT_ACCESS_W {
                grfAccessPermissions: rights,
                grfAccessMode: GRANT_ACCESS,
                ..Default::default()
            };
            BuildTrusteeWithSidW(&mut entry.Trustee, Some(self.0.header.TokenAppContainer));
            let mut acl = std::ptr::null_mut();
            SetEntriesInAclW(Some(&[entry]), Some(original), &mut acl).ok()?;
            let _acl = Owned::new(HLOCAL(acl.cast()));
            SetSecurityInfo(
                handle,
                kind,
                DACL_SECURITY_INFORMATION,
                None,
                None,
                Some(acl),
                None,
            )
            .ok()
        }
    }
}

// Only the transient mapping, never the DLL or a directory, accepts writes
// from a low-integrity AppContainer. Access still requires a matching DACL.
pub(super) fn channel_label() -> Result<Owned<HLOCAL>> {
    let mut sd = PSECURITY_DESCRIPTOR::default();
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            w!("S:(ML;;NW;;;LW)"),
            SDDL_REVISION_1,
            &mut sd,
            None,
        )?;
        Ok(Owned::new(HLOCAL(sd.0)))
    }
}

#[test]
fn querying_our_own_token_does_not_require_elevation() {
    PackageAccess::for_process(std::process::id()).unwrap();
}

#[test]
fn sharing_session_objects_preserves_the_creators_access() {
    use crate::Exchange;
    use std::os::windows::fs::OpenOptionsExt;
    use windows::Win32::{
        Foundation::GENERIC_WRITE,
        Storage::FileSystem::{READ_CONTROL, WRITE_DAC},
    };
    use windows::core::GUID;
    let mut sid = PSID::default();
    unsafe { ConvertStringSidToSidW(w!("S-1-15-2-123-456-789-21-22-23-24"), &mut sid).unwrap() };
    let _sid = unsafe { Owned::new(HLOCAL(sid.0)) };
    let access = PackageAccess(Box::new(TokenInfo {
        header: TOKEN_APPCONTAINER_INFORMATION {
            TokenAppContainer: sid,
        },
        sid: [0; SECURITY_MAX_SID_SIZE as usize],
    }));
    let token = format!("{:032x}", GUID::new().unwrap().to_u128());
    let path = std::env::temp_dir().join(format!("inspector-test-{token}.tmp"));
    let file = File::options()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .access_mode(GENERIC_WRITE.0 | READ_CONTROL.0 | WRITE_DAC.0)
        .open(&path)
        .unwrap();
    let result = access.share_copy(&file);
    drop(file);
    let read = std::fs::read(&path);
    std::fs::remove_file(path).unwrap();
    result.unwrap();
    assert!(read.unwrap().is_empty());
    let host = Exchange::create(&token, Some(&access)).unwrap();
    let observer = Exchange::open(&token, false).unwrap();
    observer.pulse(false);
    assert_eq!(host.pulse(true), 1);
    observer.fail(E_ACCESSDENIED);
    assert!(host.stopped());
    assert_eq!(host.failure(), Some(E_ACCESSDENIED));
}
