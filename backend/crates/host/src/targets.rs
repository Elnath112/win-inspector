mod native;
mod pick;
pub(crate) use pick::{NodeHit, pick_node, pick_window, visible_rect, window_at};

use inspector_core::Target;
pub(crate) use native::{available, class, descendants, title};
use serde::Serialize;
use std::{
    collections::HashSet,
    time::{SystemTime, UNIX_EPOCH},
};
use windows::Win32::Foundation::HWND;

pub(crate) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

struct Window {
    hwnd: HWND,
    pid: u32,
    tid: u32,
    class: String,
}

impl Window {
    fn id(&self, host: Option<&Window>) -> String {
        // Class names can contain punctuation. Keep the host boundary unambiguous.
        let own = format!(
            "{:p}-{}-{}-{}:{}",
            self.hwnd.0,
            self.pid,
            self.tid,
            self.class.len(),
            self.class
        );
        match host {
            Some(frame) => format!("{own}@{}", frame.id(None)),
            None => own,
        }
    }
}

// Promote the root of each embedded process, not its individual controls.
fn is_hosted(root_pid: u32, parent_pid: u32, pid: u32) -> bool {
    pid != root_pid && pid != parent_pid
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Placement {
    Normal,
    Minimized,
    Hidden,
    Cloaked,
    Empty,
}

impl Placement {
    fn classify(cloaked: bool, minimized: bool, empty: bool) -> Self {
        if cloaked {
            Self::Cloaked
        } else if minimized {
            Self::Minimized
        } else if empty {
            Self::Empty
        } else {
            Self::Normal
        }
    }
}

#[derive(Serialize)]
struct Host {
    pid: u32,
    class: String,
    executable: Option<String>,
}

#[derive(Serialize)]
pub struct ListedTarget {
    #[serde(flatten)]
    target: Target,
    executable: Option<String>,
    placement: Placement,
    #[serde(skip_serializing_if = "Option::is_none")]
    host: Option<Host>,
}

impl ListedTarget {
    fn top_level(frame: Window, title: String, placement: Placement, observed_ms: u64) -> Self {
        Self {
            target: Target {
                id: frame.id(None),
                pid: frame.pid,
                title,
                class: frame.class,
                observed_ms,
            },
            executable: None,
            placement,
            host: None,
        }
    }
}

// No receiver-supplied handle is used to open a session. Resolve only windows
// found through a fresh desktop enumeration, including verified process roots.
pub(crate) fn resolve(id: &str) -> Result<Option<(HWND, u32)>, &'static str> {
    let Some(address) = id
        .split_once('-')
        .and_then(|(h, _)| h.strip_prefix("0x"))
        .and_then(|hex| usize::from_str_radix(hex, 16).ok())
    else {
        return Ok(None);
    };
    let desktop = native::desktop()?;
    let by_address = |h: &HWND| h.0 as usize == address;
    let selected = desktop
        .iter()
        .copied()
        .find(by_address)
        .or_else(|| desktop.into_iter().flat_map(descendants).find(by_address));
    Ok(selected.and_then(|hwnd| verified_pid(hwnd, id).map(|pid| (hwnd, pid))))
}

// Opening and polling must agree on ownership, even after reparenting.
fn verified_pid(hwnd: HWND, id: &str) -> Option<u32> {
    let (current, pid) = identity(hwnd)?;
    (current == id).then_some(pid)
}

fn identity(hwnd: HWND) -> Option<(String, u32)> {
    let root = native::root(hwnd);
    let frame = native::window(root, None)?;
    if root == hwnd {
        Some((frame.id(None), frame.pid))
    } else {
        let child = native::window(hwnd, Some(&frame))?;
        Some((child.id(Some(&frame)), child.pid))
    }
}

pub(crate) fn matches(hwnd: HWND, id: &str) -> bool {
    verified_pid(hwnd, id).is_some()
}

pub fn list(include_hidden: bool) -> Result<Vec<ListedTarget>, &'static str> {
    Ok(list_windows(native::desktop()?, include_hidden))
}

fn list_windows(roots: impl IntoIterator<Item = HWND>, include_hidden: bool) -> Vec<ListedTarget> {
    let mut seen = HashSet::new();
    let mut items = Vec::new();
    let observed_ms = now();
    for hwnd in roots {
        let Some((frame, placement)) = native::listed_window(hwnd, None, include_hidden) else {
            continue;
        };
        if !seen.insert(hwnd.0 as usize) {
            continue;
        }
        let caption = title(hwnd);
        for child in descendants(hwnd) {
            let Some((content, child_placement)) =
                native::listed_window(child, Some((&frame, placement)), include_hidden)
            else {
                continue;
            };
            if !seen.insert(child.0 as usize) {
                continue;
            }
            items.push(ListedTarget {
                target: Target {
                    id: content.id(Some(&frame)),
                    pid: content.pid,
                    class: content.class,
                    title: caption.clone(),
                    observed_ms,
                },
                executable: None,
                placement: child_placement,
                host: Some(Host {
                    pid: frame.pid,
                    class: frame.class.clone(),
                    executable: None,
                }),
            });
        }
        items.push(ListedTarget::top_level(
            frame,
            caption,
            placement,
            observed_ms,
        ));
    }
    // Each host is also listed as a top-level target.
    let names = native::executables(items.iter().map(|item| item.target.pid).collect());
    for item in &mut items {
        item.executable = names.get(&item.target.pid).cloned();
        if let Some(host) = &mut item.host {
            host.executable = names.get(&host.pid).cloned();
        }
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_foreign_process_boundaries_are_targets() {
        assert!(is_hosted(1, 1, 2));
        assert!(!is_hosted(1, 2, 2));
        assert!(!is_hosted(1, 2, 1));
        assert!(!is_hosted(1, 1, 1));
        assert!(is_hosted(1, 2, 3));
    }

    #[test]
    fn changing_host_invalidates_the_content_id() {
        let window = |handle: usize, pid| Window {
            hwnd: HWND(handle as *mut _),
            pid,
            tid: 42,
            class: "Example@Frame:1".into(),
        };
        let content = window(1, 10);
        let frame = window(2, 20);
        let id = content.id(Some(&frame));
        assert_eq!(id, content.id(Some(&window(2, 20))));
        assert_ne!(id, content.id(None));
        assert_ne!(id, content.id(Some(&window(3, 20))));
        assert_ne!(id, content.id(Some(&window(2, 21))));
        assert_ne!(id, window(4, 10).id(Some(&frame)));
    }

    #[test]
    fn minimized_windows_are_not_filtered_as_empty() {
        assert_eq!(Placement::classify(false, false, false), Placement::Normal);
        assert_eq!(Placement::classify(false, false, true), Placement::Empty);
        assert_eq!(Placement::classify(false, true, true), Placement::Minimized);
        assert_eq!(Placement::classify(true, true, true), Placement::Cloaked);
    }
}
