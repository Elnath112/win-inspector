use super::{ListedTarget, Placement, native, now, title, verified_pid};
use crate::collectors::uia;
use std::collections::HashSet;
use windows::Win32::{
    Foundation::{E_ACCESSDENIED, HWND, POINT, RECT},
    Graphics::{
        Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
        Gdi::{CreateRectRgn, DeleteObject, GetWindowRgn, NULLREGION, PtInRegion},
    },
    UI::WindowsAndMessaging::{
        GA_PARENT, GW_HWNDNEXT, GWL_EXSTYLE, GetAncestor, GetLayeredWindowAttributes, GetTopWindow,
        GetWindow, GetWindowLongW, GetWindowRect, IsChild, IsWindowVisible, LWA_ALPHA,
        WS_EX_LAYERED, WS_EX_TRANSPARENT, WindowFromPhysicalPoint,
    },
};

#[derive(serde::Serialize)]
pub(crate) struct NodeHit {
    pub id: String,
    pub bounds: Option<[i32; 4]>,
}

// Apply Electron's physical pixel coordinates only on this worker thread.
fn in_physical_pixels<T>(read: impl FnOnce() -> Option<T>) -> Option<T> {
    use windows::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        SetThreadDpiAwarenessContext,
    };
    struct Restore(DPI_AWARENESS_CONTEXT);
    impl Drop for Restore {
        fn drop(&mut self) {
            unsafe {
                let _ = SetThreadDpiAwarenessContext(self.0);
            }
        }
    }
    let old = unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    if old.0.is_null() {
        return None;
    }
    let _restore = Restore(old);
    read()
}

fn window_rect(hwnd: HWND) -> Option<RECT> {
    let mut rect = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut rect) }.ok()?;
    Some(rect)
}

pub(crate) fn visible_rect(hwnd: HWND) -> Option<RECT> {
    use windows::Win32::{Graphics::Dwm::DWMWA_CLOAKED, UI::WindowsAndMessaging::IsIconic};
    in_physical_pixels(|| unsafe {
        let root = native::root(hwnd);
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(root).as_bool() {
            return None;
        }
        let mut cloaked = 0u32;
        if DwmGetWindowAttribute(
            root,
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast(),
            size_of::<u32>() as u32,
        )
        .is_ok()
            && cloaked != 0
        {
            return None;
        }
        let mut frame = RECT::default();
        if hwnd == root
            && DwmGetWindowAttribute(
                root,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                (&raw mut frame).cast(),
                size_of::<RECT>() as u32,
            )
            .is_ok()
            && frame.left < frame.right
            && frame.top < frame.bottom
        {
            return Some(frame);
        }
        window_rect(hwnd).filter(|r| r.left < r.right && r.top < r.bottom)
    })
}

fn contains(rect: RECT, p: POINT) -> bool {
    (rect.left..rect.right).contains(&p.x) && (rect.top..rect.bottom).contains(&p.y)
}

fn covers(hwnd: HWND, point: POINT) -> bool {
    if !unsafe { IsWindowVisible(hwnd) }.as_bool() {
        return false;
    }
    let Some(rect) = window_rect(hwnd).filter(|r| contains(*r, point)) else {
        return false;
    };
    unsafe {
        let style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if style & WS_EX_LAYERED.0 != 0 {
            let mut alpha = 255;
            let mut flags = Default::default();
            if style & WS_EX_TRANSPARENT.0 != 0
                || (GetLayeredWindowAttributes(hwnd, None, Some(&mut alpha), Some(&mut flags))
                    .is_ok()
                    && flags.contains(LWA_ALPHA)
                    && alpha == 0)
            {
                return false;
            }
        }
        // Exclude invisible resize borders. A window region is relative to
        // the original window rectangle, not the DWM frame or the client area.
        let mut frame = RECT::default();
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut frame).cast(),
            size_of::<RECT>() as u32,
        )
        .is_ok()
            && frame.left < frame.right
            && frame.top < frame.bottom
            && !contains(frame, point)
        {
            return false;
        }
        let region = CreateRectRgn(0, 0, 0, 0);
        if region.is_invalid() {
            return false;
        }
        let kind = GetWindowRgn(hwnd, region);
        // No custom region (ERROR) means a regular rectangular window.
        let inside = kind.0 == 0
            || (kind != NULLREGION
                && PtInRegion(region, point.x - rect.left, point.y - rect.top).as_bool());
        let _ = DeleteObject(region.into());
        inside
    }
}

fn front_frame(
    frames: impl IntoIterator<Item = HWND>,
    point: POINT,
    own_pid: u32,
    covers: impl Fn(HWND, POINT) -> bool,
    lookup: impl Fn(HWND) -> Option<(super::Window, Placement)>,
) -> Option<super::Window> {
    // Walk only top-level windows, front to back. A z-order change can cause
    // a repeated handle. Stop instead of looping or picking through our own UI.
    let mut seen = HashSet::new();
    for hwnd in frames {
        if !seen.insert(hwnd.0) {
            break;
        }
        if covers(hwnd, point)
            && let Some((frame, Placement::Normal)) = lookup(hwnd)
        {
            return (frame.pid != own_pid).then_some(frame);
        }
    }
    None
}

fn frame_by_bounds(point: POINT, own_pid: u32) -> Option<super::Window> {
    let frames = std::iter::successors(unsafe { GetTopWindow(None) }.ok(), |&hwnd| {
        unsafe { GetWindow(hwnd, GW_HWNDNEXT) }.ok()
    });
    front_frame(frames, point, own_pid, covers, |hwnd| {
        native::listed_window(hwnd, None, false)
    })
}

struct PointHit {
    frame: super::Window,
    leaf: HWND,
}

// Input routing can disagree with rectangle order on composed surfaces. A
// verified input hit wins, including when another frame covers the same pixels.
// An Inspector hit is a stop condition, never a request to look behind it.
fn resolve_hit(
    leaf: HWND,
    own_pid: u32,
    input_frame: impl FnOnce(HWND) -> Option<super::Window>,
    fallback: impl FnOnce() -> Option<super::Window>,
) -> Option<PointHit> {
    if !leaf.0.is_null()
        && let Some(frame) = input_frame(leaf)
    {
        return (frame.pid != own_pid).then_some(PointHit { frame, leaf });
    }
    let frame = fallback()?;
    Some(PointHit {
        leaf: frame.hwnd,
        frame,
    })
}

fn point_hit(point: POINT, own_pid: u32) -> Option<PointHit> {
    resolve_hit(
        unsafe { WindowFromPhysicalPoint(point) },
        own_pid,
        |leaf| {
            let root = native::root(leaf);
            let (frame, placement) = native::listed_window(root, None, false)?;
            (placement == Placement::Normal).then_some(frame)
        },
        || frame_by_bounds(point, own_pid),
    )
}

pub(crate) fn window_at(point: POINT, selected: HWND) -> Option<HWND> {
    in_physical_pixels(|| {
        let hit = point_hit(point, std::process::id())?.leaf;
        (hit == selected || unsafe { IsChild(selected, hit) }.as_bool()).then_some(hit)
    })
}

pub(crate) fn pick_window(x: i32, y: i32, own_pid: u32) -> Option<ListedTarget> {
    in_physical_pixels(|| {
        let frame = point_hit(POINT { x, y }, own_pid)?.frame;
        let root = frame.hwnd;
        let pid = frame.pid;
        let mut item = ListedTarget::top_level(frame, title(root), Placement::Normal, now());
        item.executable = native::executables(HashSet::from([pid])).remove(&pid);
        verified_pid(root, &item.target.id)?;
        Some(item)
    })
}

// Node detection can be scoped to either a frame or a manually chosen host child.
fn ancestry(hit: HWND, root: HWND, parent: impl Fn(HWND) -> HWND) -> Option<Vec<HWND>> {
    let mut path = Vec::new();
    let mut visited = HashSet::new();
    let mut hwnd = hit;
    while !hwnd.0.is_null() && visited.insert(hwnd.0) {
        path.push(hwnd);
        if hwnd == root {
            return Some(path);
        }
        hwnd = parent(hwnd);
    }
    None
}

fn scoped_hit(point: POINT, own_pid: u32, id: &str) -> Option<(HWND, HWND)> {
    let PointHit { leaf: hit, frame } = point_hit(point, own_pid)?;
    let path = ancestry(hit, frame.hwnd, |hwnd| unsafe {
        GetAncestor(hwnd, GA_PARENT)
    })?;
    let selected = path.into_iter().find(|&h| verified_pid(h, id).is_some())?;
    Some((hit, selected))
}

pub(crate) fn pick_node(
    x: i32,
    y: i32,
    own_pid: u32,
    id: &str,
    source: &str,
) -> Result<Option<NodeHit>, &'static str> {
    // Apply the same DPI context to both hit testing and rectangle lookup.
    let point = POINT { x, y };
    in_physical_pixels(|| {
        let (hit, selected) = scoped_hit(point, own_pid, id)?;
        let (node_id, rect) = match source {
            "Win32" => (format!("{:p}", hit.0), visible_rect(hit)),
            "UIA" => match uia::node_at(point) {
                Ok(node) => node,
                Err(e) if e.code() == E_ACCESSDENIED => return Some(Err("UIA access denied")),
                Err(_) => return Some(Err("UIA point query failed")),
            },
            _ => return Some(Err("Invalid pick source")),
        };
        verified_pid(selected, id)?;
        Some(Ok(NodeHit {
            id: node_id,
            bounds: rect.map(|r| [r.left, r.top, r.right, r.bottom]),
        }))
    })
    .transpose()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::targets::{Placement, Window};

    fn window(id: usize) -> HWND {
        HWND(std::ptr::without_provenance_mut(id))
    }

    fn frame(hwnd: HWND) -> Window {
        Window {
            hwnd,
            pid: 10,
            tid: 20,
            class: "Frame".into(),
        }
    }

    #[test]
    fn input_surface_wins_over_overlapping_frames_and_retains_leaf_for_node_picks() {
        for leaf in [window(3), window(4)] {
            let input = resolve_hit(
                leaf,
                99,
                |_| Some(frame(window(3))),
                || panic!("must not replace the input surface"),
            )
            .unwrap();
            assert_eq!(input.frame.hwnd, window(3));
            assert_eq!(input.leaf, leaf);
        }
        assert!(
            resolve_hit(
                window(1),
                10,
                |_| Some(frame(window(1))),
                || panic!("own window")
            )
            .is_none()
        );
    }

    #[test]
    fn missing_or_stale_input_hit_uses_the_visible_frame_as_the_leaf() {
        for hit in [HWND::default(), window(5)] {
            let fallback = resolve_hit(hit, 99, |_| None, || Some(frame(window(2)))).unwrap();
            assert_eq!(fallback.frame.hwnd, window(2));
            assert_eq!(fallback.leaf, window(2));
        }
    }

    #[test]
    fn physical_coordinates_are_scoped_to_a_pick_even_on_a_miss() {
        use windows::Win32::UI::HiDpi::{
            AreDpiAwarenessContextsEqual, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            DPI_AWARENESS_CONTEXT_UNAWARE, GetThreadDpiAwarenessContext,
            SetThreadDpiAwarenessContext,
        };
        unsafe {
            let original = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_UNAWARE);
            assert!(!original.0.is_null());
            let mut during = false;
            let miss: Option<()> = in_physical_pixels(|| {
                during = AreDpiAwarenessContextsEqual(
                    GetThreadDpiAwarenessContext(),
                    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
                )
                .as_bool();
                None
            });
            let after = SetThreadDpiAwarenessContext(original);
            assert!(miss.is_none() && during);
            assert!(AreDpiAwarenessContextsEqual(after, DPI_AWARENESS_CONTEXT_UNAWARE).as_bool());
        }
    }

    #[test]
    fn target_is_the_same_over_controls_and_empty_space_on_a_negative_monitor() {
        let root = window(1);
        let bounds = RECT {
            left: -500,
            right: 100,
            top: 20,
            bottom: 420,
        };
        for (x, y) in [(-500, 20), (-100, 120), (99, 419)] {
            let target = front_frame(
                [root, window(2)],
                POINT { x, y },
                99,
                |_, p| contains(bounds, p),
                |hwnd| Some((frame(hwnd), Placement::Normal)),
            )
            .unwrap();
            assert_eq!(target.id(None), frame(root).id(None));
        }
        assert!(!contains(bounds, POINT { x: 100, y: 20 }));
        assert!(!contains(bounds, POINT { x: 0, y: 420 }));
    }

    #[test]
    fn target_skips_holes_and_cloaked_frames_but_never_picks_through_own_ui_or_cycles() {
        let pick = |frames: &[usize], own| {
            front_frame(
                frames.iter().copied().map(window),
                POINT::default(),
                own,
                |h, _| h != window(1),
                |h| {
                    let placement = if h == window(2) {
                        Placement::Cloaked
                    } else {
                        Placement::Normal
                    };
                    let mut f = frame(h);
                    f.pid = h.0 as u32;
                    Some((f, placement))
                },
            )
        };
        assert_eq!(pick(&[1, 2, 3, 4], 99).unwrap().hwnd, window(3));
        assert!(pick(&[1, 2, 3, 4], 3).is_none());
        assert!(pick(&[1, 2, 1, 3], 99).is_none());
    }

    #[test]
    fn hit_path_is_nearest_first_and_never_follows_an_owner_past_the_root() {
        let path = ancestry(window(3), window(1), |h| {
            assert_ne!(h, window(1));
            window(h.0 as usize - 1)
        });
        assert_eq!(path.unwrap(), [window(3), window(2), window(1)]);
        assert_eq!(ancestry(window(3), window(1), |h| h), None);
        assert_eq!(ancestry(window(3), window(1), |_| HWND::default()), None);
    }
}
