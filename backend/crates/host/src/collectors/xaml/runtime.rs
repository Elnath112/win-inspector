//! Resolve the content owner and its runtime before staging a diagnostics module.
use super::{Initialize, failure};
use crate::targets::{class, descendants};
use std::{
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
};
use windows::{
    Win32::{
        Foundation::{ERROR_BAD_LENGTH, HWND},
        System::{
            Diagnostics::ToolHelp::*, LibraryLoader::*,
            SystemInformation::GetSystemWindowsDirectoryW,
        },
        UI::WindowsAndMessaging::{GetWindowThreadProcessId, IsChild, IsWindowVisible},
    },
    core::{HSTRING, Owned, PCWSTR, s, w},
};

const UDK: &str = "Microsoft.Internal.FrameworkUdk.dll";

#[derive(Clone, Copy, Default)]
pub(crate) struct Owner {
    pub pid: u32,
    pub window: HWND,
    thread: u32,
}

impl Owner {
    fn read(window: HWND) -> Option<Self> {
        let mut pid = 0;
        let thread = unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
        (thread != 0 && pid != 0).then_some(Self {
            pid,
            window,
            thread,
        })
    }
    pub fn valid(self, selected: HWND) -> bool {
        (selected == self.window || unsafe { IsChild(selected, self.window) }.as_bool())
            && Self::read(self.window)
                .is_some_and(|now| (now.thread, now.pid) == (self.thread, self.pid))
    }
}

#[derive(Default)]
struct Modules {
    system: bool,
    xaml: bool,
    udk: Option<PathBuf>,
}

impl Modules {
    fn ready(&self) -> bool {
        self.system || (self.xaml && self.udk.is_some())
    }
}

fn modules(pid: u32) -> windows::core::Result<Modules> {
    unsafe {
        let mut snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE, pid);
        for _ in 0..2 {
            if !snapshot
                .as_ref()
                .is_err_and(|e| e.code() == ERROR_BAD_LENGTH.to_hresult())
            {
                break;
            }
            snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE, pid);
        }
        let snapshot = Owned::new(snapshot?);
        let mut entry = MODULEENTRY32W {
            dwSize: size_of::<MODULEENTRY32W>() as u32,
            ..Default::default()
        };
        Module32FirstW(*snapshot, &mut entry)?;
        let mut found = Modules::default();
        loop {
            let name = String::from_utf16_lossy(
                entry.szModule.split(|&c| c == 0).next().unwrap_or_default(),
            );
            if name.eq_ignore_ascii_case("Windows.UI.Xaml.dll") {
                found.system = true;
            }
            if name.eq_ignore_ascii_case("Microsoft.UI.Xaml.dll") {
                found.xaml = true;
            }
            if name.eq_ignore_ascii_case(UDK) {
                found.udk = Some(
                    OsString::from_wide(
                        entry
                            .szExePath
                            .split(|&c| c == 0)
                            .next()
                            .unwrap_or_default(),
                    )
                    .into(),
                );
            }
            if Module32NextW(*snapshot, &mut entry).is_err() {
                break;
            }
        }
        Ok(found)
    }
}

// A target process can load arbitrary DLLs. Only use an installed Windows
// App Runtime package, never an app-local library or a target search path.
fn packaged(path: &Path, root: &Path) -> bool {
    path.file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case(UDK))
        && path.parent().is_some_and(|dir| {
            dir.parent() == Some(root)
                && dir.file_name().and_then(|n| n.to_str()).is_some_and(|s| {
                    let name = s.to_ascii_lowercase();
                    name.starts_with("microsoft.windowsappruntime.")
                        && name.ends_with("_8wekyb3d8bbwe")
                })
        })
}
fn installed(path: &Path) -> Option<PathBuf> {
    let mut buf = [0; 260];
    let len = unsafe { GetSystemWindowsDirectoryW(Some(&mut buf)) } as usize;
    if len == 0 || len >= buf.len() {
        return None;
    }
    let system = PathBuf::from(OsString::from_wide(&buf[..len])).join("SystemApps");
    let apps = std::env::var_os("ProgramFiles").map(|p| PathBuf::from(p).join("WindowsApps"));
    // Reject unrelated paths before touching the filesystem.
    for dir in [Some(system), apps].into_iter().flatten() {
        if packaged(path, &dir) {
            let actual = path.canonicalize().ok()?;
            if packaged(&actual, &dir.canonicalize().ok()?) {
                return Some(actual);
            }
        }
    }
    None
}

#[derive(Debug, PartialEq)]
pub(super) enum Runtime {
    System,
    AppSdk(PathBuf),
}

impl Runtime {
    pub fn prefix(&self) -> &'static str {
        match self {
            Self::System => "VisualDiagConnection",
            Self::AppSdk(_) => "WinUIVisualDiagConnection",
        }
    }
    pub fn load(&self) -> Result<Initialize, String> {
        // The dedicated session process keeps its runtime loaded until exit.
        unsafe {
            let library = match self {
                Self::System => LoadLibraryExW(
                    w!("Windows.UI.Xaml.dll"),
                    None,
                    LOAD_LIBRARY_SEARCH_SYSTEM32,
                )
                .map_err(|e| failure("Windows.UI.Xaml.dll", e.code()))?,
                Self::AppSdk(path) => {
                    let path = installed(path).ok_or("XAML unsupported runtime location")?;
                    let wide = HSTRING::from(path.as_os_str());
                    LoadLibraryExW(
                        PCWSTR(wide.as_ptr()),
                        None,
                        LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
                    )
                    .map_err(|e| failure("FrameworkUdk", e.code()))?
                }
            };
            let entry = GetProcAddress(library, s!("InitializeXamlDiagnosticsEx"))
                .ok_or("XAML API unavailable")?;
            Ok(std::mem::transmute::<
                unsafe extern "system" fn() -> isize,
                Initialize,
            >(entry))
        }
    }
}

fn plan(found: Modules, prefer_sdk: bool) -> Vec<Runtime> {
    // WinUI 2 also loads Microsoft.UI.Xaml.dll but uses the system endpoint.
    let mut result = vec![];
    if found.xaml
        && let Some(path) = found.udk
    {
        result.push(Runtime::AppSdk(path));
    }
    if found.system || result.is_empty() {
        if prefer_sdk {
            result.push(Runtime::System)
        } else {
            result.insert(0, Runtime::System)
        }
    }
    result
}

fn content_class(name: &str) -> bool {
    matches!(
        name,
        "Windows.UI.Core.CoreWindow"
            | "Microsoft.UI.Content.DesktopChildSiteBridge"
            | "Windows.UI.Composition.DesktopWindowContentBridge"
    )
}
fn unique_child(candidates: impl IntoIterator<Item = Owner>) -> Result<Option<Owner>, String> {
    let mut choice: Option<Owner> = None;
    for owner in candidates {
        if choice.is_some_and(|first| first.pid != owner.pid) {
            return Err("XAML multiple content owners".into());
        }
        choice.get_or_insert(owner);
    }
    Ok(choice)
}

pub(super) fn resolve(selected: HWND, pid: u32) -> Result<(Owner, Vec<Runtime>), String> {
    let frame = Owner::read(selected)
        .filter(|o| o.pid == pid)
        .ok_or("Window is no longer available")?;
    let children = descendants(selected);
    let class_name = class(selected);
    let inventory = modules(pid);
    let is_frame = class_name == "ApplicationFrameWindow";
    let has_runtime = inventory.as_ref().is_ok_and(|m| m.system || m.xaml);
    let mut owner = frame;
    // Use only a single verified, visible XAML content process below the frame.
    // With several independent apps the user must choose a hosted target.
    if is_frame || (!has_runtime && !content_class(&class_name)) {
        let embedded = unique_child(children.iter().filter_map(|&child| {
            let candidate = Owner::read(child)?;
            (candidate.pid != pid
                && unsafe { IsWindowVisible(child) }.as_bool()
                && content_class(&class(child)))
            .then_some(candidate)
        }))?;
        if let Some(child) = embedded {
            owner = child;
        }
    }
    let mut snapshot = if owner.pid == pid {
        inventory
    } else {
        modules(owner.pid)
    };
    // The first frame can appear before its XAML framework has loaded.
    // Recheck actual module state before deciding on an endpoint namespace.
    for delay in [80, 160, 320] {
        if !snapshot.as_ref().is_ok_and(|m| !m.ready()) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(delay));
        if !owner.valid(selected) {
            return Err("Window is no longer available".into());
        }
        snapshot = modules(owner.pid);
    }
    let prefer_sdk = class_name == "WinUIDesktopWin32WindowClass"
        || children.iter().any(|&h| {
            Owner::read(h).is_some_and(|c| c.pid == owner.pid)
                && class(h) == "Microsoft.UI.Content.DesktopChildSiteBridge"
                && unsafe { IsWindowVisible(h) }.as_bool()
        });
    // Module enumeration can be restricted even when the system diagnostics
    // API is available. Preserve the system route in that case.
    Ok((owner, plan(snapshot.unwrap_or_default(), prefer_sdk)))
}

pub(super) fn missing_runtime(pid: u32) -> Option<&'static str> {
    // Only report an absent runtime when enumeration actually succeeded.
    let m = modules(pid).ok()?;
    (!m.system && !m.xaml).then_some("XAML runtime not detected")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn winui2_and_winui3_use_different_entry_points() {
        let inventory = |system| Modules {
            system,
            xaml: true,
            udk: Some("mock".into()),
        };
        let sdk = || Runtime::AppSdk("mock".into());
        assert_eq!(
            plan(
                Modules {
                    xaml: true,
                    ..Default::default()
                },
                true
            ),
            [Runtime::System]
        );
        assert_eq!(plan(inventory(false), false), [sdk()]);
        assert_eq!(plan(inventory(true), true), [sdk(), Runtime::System]);
        assert_eq!(plan(inventory(true), false), [Runtime::System, sdk()]);
        assert_eq!(sdk().prefix(), "WinUIVisualDiagConnection");
    }
    #[test]
    fn hosted_content_must_have_one_owner() {
        let owner = |pid| Owner {
            pid,
            thread: 2,
            window: HWND::default(),
        };
        assert!(unique_child([]).unwrap().is_none());
        assert_eq!(unique_child([owner(1), owner(1)]).unwrap().unwrap().pid, 1);
        assert!(unique_child([owner(1), owner(2)]).is_err());
    }
    #[test]
    fn reject_untrusted_runtime_paths() {
        let root = Path::new(r"C:\Windows\SystemApps");
        let name = "Microsoft.WindowsAppRuntime.CBS_8wekyb3d8bbwe";
        assert!(packaged(&root.join(name).join(UDK), root));
        for bad in [
            root.join("Other").join(UDK),
            root.join(name).join("sub").join(UDK),
            Path::new(r"C:\Temp").join(name).join(UDK),
        ] {
            assert!(!packaged(&bad, root));
        }
    }
}
