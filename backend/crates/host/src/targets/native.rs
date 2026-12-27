use super::{Placement, Window};
use std::collections::{HashMap, HashSet};
use windows::Win32::{
    Foundation::{HWND, LPARAM, RECT},
    Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
    System::StationsAndDesktops::EnumDesktopWindows,
    UI::WindowsAndMessaging::*,
};
use windows::core::BOOL;

pub(crate) fn class(hwnd: HWND) -> String {
    let mut buf = [0; 256];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..len as usize])
}

pub(crate) fn title(hwnd: HWND) -> String {
    // Only read captions of top-level windows, never child control text.
    if root(hwnd) != hwnd {
        return String::new();
    }
    let mut buf = [0; 512];
    let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..len as usize])
}

pub(super) fn root(hwnd: HWND) -> HWND {
    unsafe { GetAncestor(hwnd, GA_ROOT) }
}

fn owner(hwnd: HWND) -> Option<(u32, u32)> {
    let mut pid = 0;
    let tid = unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    (tid != 0 && pid != 0).then_some((pid, tid))
}

pub(super) fn window(hwnd: HWND, host: Option<&Window>) -> Option<Window> {
    let (pid, tid) = owner(hwnd)?;
    if let Some(host) = host {
        if pid == host.pid {
            return None;
        }
        let parent = unsafe { GetAncestor(hwnd, GA_PARENT) };
        let (parent_pid, _) = owner(parent)?;
        if !super::is_hosted(host.pid, parent_pid, pid) {
            return None;
        }
    }
    // The window may have been destroyed or reparented during enumeration.
    if root(hwnd) != host.map_or(hwnd, |w| w.hwnd) {
        return None;
    }
    let class = class(hwnd);
    (!class.is_empty() && class != crate::outline::CLASS).then_some(Window {
        hwnd,
        pid,
        tid,
        class,
    })
}

// Visibility limits discovery, never the lifetime of a window identity.
pub(super) fn listed_window(
    hwnd: HWND,
    host: Option<(&Window, Placement)>,
    include_hidden: bool,
) -> Option<(Window, Placement)> {
    let visible = unsafe { IsWindowVisible(hwnd) }.as_bool();
    if !visible && !include_hidden {
        return None;
    }
    let window = window(hwnd, host.map(|(frame, _)| frame))?;
    let placement = if !visible {
        Placement::Hidden
    } else {
        match host {
            Some((_, parent)) if parent != Placement::Normal => parent,
            _ => placement(hwnd),
        }
    };
    Some((window, placement))
}

// Closing a shell panel can leave the HWND alive and cloaked. A minimized
// application, including hosted content, remains a valid analysis target.
pub(crate) fn available(hwnd: HWND) -> bool {
    if !unsafe { IsWindowVisible(hwnd) }.as_bool() {
        return false;
    }
    let frame = root(hwnd);
    match placement(frame) {
        Placement::Minimized => true,
        Placement::Normal => frame == hwnd || placement(hwnd) == Placement::Normal,
        _ => false,
    }
}

fn placement(hwnd: HWND) -> Placement {
    let mut cloak = 0u32;
    let mut rect = RECT::default();
    unsafe {
        let cloaked = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&raw mut cloak).cast(),
            size_of::<u32>() as u32,
        )
        .is_ok()
            && cloak != 0;
        let empty = GetWindowRect(hwnd, &mut rect).is_ok()
            && (rect.right <= rect.left || rect.bottom <= rect.top);
        Placement::classify(cloaked, IsIconic(hwnd).as_bool(), empty)
    }
}

unsafe extern "system" fn append(hwnd: HWND, data: LPARAM) -> BOOL {
    // All callers pass a live vector to a synchronous enumerator.
    let handles = unsafe { &mut *(data.0 as *mut Vec<HWND>) };
    handles.push(hwnd);
    BOOL::from(true)
}

pub(super) fn desktop() -> Result<Vec<HWND>, &'static str> {
    let mut handles = Vec::new();
    let data = LPARAM(&mut handles as *mut _ as isize);
    unsafe {
        if EnumDesktopWindows(None, Some(append), data).is_err() {
            handles.clear();
            EnumWindows(Some(append), data).map_err(|_| "Window enumeration failed")?;
        }
    }
    // Both enumerators can omit shell windows during a Start menu transition.
    // Use the actual desktop as the parent to exclude message-only windows.
    let desktop = unsafe { GetDesktopWindow() };
    if !desktop.0.is_null() {
        supplement_desktop(
            &mut handles,
            |after| unsafe { FindWindowExW(Some(desktop), after, None, None).ok() },
            |hwnd| unsafe { IsWindow(Some(hwnd)).as_bool() },
        );
    }
    Ok(handles)
}

fn supplement_desktop(
    handles: &mut Vec<HWND>,
    mut next: impl FnMut(Option<HWND>) -> Option<HWND>,
    exists: impl Fn(HWND) -> bool,
) {
    let mut known: HashSet<_> = handles.iter().map(|hwnd| hwnd.0).collect();
    let mut visited = HashSet::with_capacity(handles.len());
    // A moving or destroyed window can cut the walk short. Restart once,
    // retaining the handles found so far, and revalidate them before use.
    'pass: for _ in 0..2 {
        visited.clear();
        let mut after = None;
        while let Some(hwnd) = next(after) {
            if !visited.insert(hwnd.0) {
                continue 'pass;
            }
            if known.insert(hwnd.0) {
                handles.push(hwnd);
            }
            after = Some(hwnd);
        }
        if after.is_none_or(&exists) {
            return;
        }
    }
}

pub(crate) fn descendants(hwnd: HWND) -> Vec<HWND> {
    let mut handles = Vec::new();
    unsafe {
        let _ = EnumChildWindows(
            Some(hwnd),
            Some(append),
            LPARAM(&mut handles as *mut _ as isize),
        );
    }
    handles
}

pub(super) fn executables(mut pids: HashSet<u32>) -> HashMap<u32, String> {
    use windows::Win32::{Foundation::CloseHandle, System::Diagnostics::ToolHelp::*};
    let mut names = HashMap::with_capacity(pids.len());
    pids.retain(|&pid| {
        if let Some(name) = executable(pid) {
            names.insert(pid, name);
            false
        } else {
            true
        }
    });
    if pids.is_empty() {
        return names;
    }
    // Some owners cannot be opened for a path query. Use only the base names
    // of unresolved window owners from one process snapshot per refresh.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return names;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut result = Process32FirstW(snapshot, &mut entry);
        while result.is_ok() {
            if pids.remove(&entry.th32ProcessID) {
                let name = entry
                    .szExeFile
                    .split(|&c| c == 0)
                    .next()
                    .unwrap_or_default();
                if !name.is_empty() {
                    names.insert(entry.th32ProcessID, String::from_utf16_lossy(name));
                }
                if pids.is_empty() {
                    break;
                }
            }
            result = Process32NextW(snapshot, &mut entry);
        }
        let _ = CloseHandle(snapshot);
    }
    names
}

fn executable(pid: u32) -> Option<String> {
    use windows::Win32::{Foundation::CloseHandle, System::Threading::*};
    let mut buffer = [0u16; 1024];
    let mut size = buffer.len() as u32;
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let result = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_FORMAT(0),
            windows::core::PWSTR(buffer.as_mut_ptr()),
            &mut size,
        );
        let _ = CloseHandle(handle);
        result.ok()?;
    }
    let path = String::from_utf16_lossy(&buffer[..size as usize]);
    Some(path.rsplit('\\').next()?.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(id: usize) -> HWND {
        HWND(id as *mut _)
    }

    #[test]
    fn direct_desktop_children_fill_gaps_without_duplicating_existing_windows() {
        let mut handles = vec![window(1), window(3)];
        supplement_desktop(
            &mut handles,
            |after| match after {
                None => Some(window(3)),
                Some(h) if h == window(3) => Some(window(2)),
                Some(h) if h == window(2) => Some(window(1)),
                _ => None,
            },
            |_| true,
        );
        assert_eq!(handles, [window(1), window(3), window(2)]);
    }

    #[test]
    fn a_reordered_desktop_cannot_loop_or_erase_primary_results() {
        let mut handles = vec![window(1)];
        let mut steps = [2, 3, 2, 3, 4, 3].into_iter().map(window);
        supplement_desktop(
            &mut handles,
            |_| Some(steps.next().expect("cycle not stopped")),
            |_| true,
        );
        assert_eq!(handles, [window(1), window(2), window(3), window(4)]);
    }

    #[test]
    fn destroyed_cursor_does_not_mask_later_windows() {
        let mut handles = vec![window(1)];
        let mut starts = 0;
        supplement_desktop(
            &mut handles,
            |after| {
                if after.is_none() {
                    starts += 1;
                    Some(window(starts + 1))
                } else {
                    None
                }
            },
            |h| h != window(2),
        );
        assert_eq!(starts, 2);
        assert!(handles.contains(&window(3)));
    }
}
