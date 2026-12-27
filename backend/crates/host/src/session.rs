use crate::{
    collectors::{
        uia,
        win32::{Hook, native},
        xaml,
    },
    targets::{NodeHit, available, matches, now, resolve, title, window_at},
};
use crate::{outline::Outline, targets::visible_rect};
use inspector_core::{CollectionCounts, Tree};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, POINT, RECT};
enum Collector {
    Win32(Option<Hook>),
    Uia(uia::Watcher),
    Xaml(xaml::Watcher),
}
pub struct Session {
    hwnd: HWND,
    id: String,
    collector: Collector,
    last: Instant,
    outline: Outline,
    selection: Option<(String, u32)>,
}
const GONE: &str = "Window is no longer available";
impl Session {
    pub fn open(id: &str, source: &str) -> Result<Self, String> {
        let (hwnd, pid) = resolve(id)?.ok_or(GONE)?;
        if !available(hwnd) {
            return Err(GONE.into());
        }
        let collector = match source {
            "Win32" => Collector::Win32(Hook::new(pid)),
            "UIA" => {
                Collector::Uia(uia::Watcher::new(hwnd).map_err(|_| "UI Automation unavailable")?)
            }
            "XAML" => Collector::Xaml(
                xaml::Watcher::new(hwnd, pid, || matches(hwnd, id)).map_err(|error| {
                    if error == GONE && matches(hwnd, id) && available(hwnd) {
                        "XAML stream closed".to_owned()
                    } else {
                        error
                    }
                })?,
            ),
            _ => return Err("Unsupported collector".into()),
        };
        Ok(Self {
            hwnd,
            id: id.to_owned(),
            collector,
            last: Instant::now(),
            outline: Outline::default(),
            selection: None,
        })
    }

    fn check_target(&self) -> Result<(), &'static str> {
        if !matches(self.hwnd, &self.id) || !available(self.hwnd) {
            return Err(GONE);
        }
        if matches!(&self.collector, Collector::Xaml(w) if !w.owner.valid(self.hwnd)) {
            return Err("XAML stream closed");
        }
        Ok(())
    }

    pub fn highlight(&mut self, selection: Option<(String, u32)>, tree: &Tree) {
        self.selection = selection;
        self.refresh_outline(tree);
    }

    pub fn refresh_outline(&mut self, tree: &Tree) {
        let Some((id, rgb)) = &self.selection else {
            if let Collector::Xaml(w) = &mut self.collector {
                w.clear_outline();
            }
            self.outline.clear();
            return;
        };
        let mut measuring = false;
        let bounds = self.check_target().ok().and_then(|_| {
            let frame = visible_rect(self.hwnd)?;
            let node = find_node(&tree.root, id)?;
            let r = match &mut self.collector {
                Collector::Win32(_) => {
                    let h = HWND(usize::from_str_radix(id.strip_prefix("0x")?, 16).ok()? as *mut _);
                    if h == self.hwnd {
                        frame
                    } else {
                        use windows::Win32::UI::WindowsAndMessaging::{
                            GetWindowThreadProcessId, IsChild,
                        };
                        if !unsafe { IsChild(self.hwnd, h) }.as_bool()
                            || node.thread_id != Some(unsafe { GetWindowThreadProcessId(h, None) })
                            || crate::targets::class(h) != node.r#type
                        {
                            return None;
                        }
                        clip_to_frame(visible_rect(h)?, frame)?
                    }
                }
                // ElementFromHandle supplies this exact root. Its UIA bounds
                // may include invisible resize borders outside the DWM frame.
                Collector::Uia(w) if id == &tree.root.id => {
                    let rect = w.bounds(id)?;
                    clip_to_frame(rect, frame)?
                }
                Collector::Uia(w) => clip_to_frame(w.bounds(id)?, frame)?,
                Collector::Xaml(w) => {
                    measuring = true;
                    return w.bounds(id, self.hwnd, *rgb, frame);
                }
            };
            Some([r.left, r.top, r.right, r.bottom])
        });
        if !measuring && let Collector::Xaml(w) = &mut self.collector {
            w.clear_outline();
        }
        self.outline.update(bounds, *rgb);
    }

    pub fn reveal_uia(
        &mut self,
        tree: &Tree,
        x: i32,
        y: i32,
        node: &str,
    ) -> Result<bool, &'static str> {
        self.check_target()?;
        let Collector::Uia(watcher) = &self.collector else {
            return Err("No active UIA session");
        };
        let point = POINT { x, y };
        let Some(window) = window_at(point, self.hwnd) else {
            return Ok(false);
        };
        let Some(path) = watcher.path_at(&tree.root, point, node) else {
            return Ok(false);
        };
        self.check_target()?;
        if window_at(point, self.hwnd) != Some(window) {
            return Ok(false);
        }
        if let Collector::Uia(watcher) = &mut self.collector {
            watcher.reveal(path);
        }
        Ok(true)
    }

    pub fn pick_xaml(&mut self, x: i32, y: i32) -> Result<Vec<NodeHit>, &'static str> {
        self.check_target()?;
        let Collector::Xaml(watcher) = &mut self.collector else {
            return Err("No active XAML session");
        };
        let point = POINT { x, y };
        let Some(window) = window_at(point, self.hwnd) else {
            return Ok(Vec::new());
        };
        let candidates = watcher.pick(x, y, window.0 as usize, self.hwnd.0 as usize)?;
        self.check_target()?;
        if window_at(point, self.hwnd) != Some(window) {
            return Ok(Vec::new());
        }
        Ok(candidates)
    }

    pub fn next(&mut self, previous: Option<&Tree>) -> Result<Option<Tree>, String> {
        let result = self.collect(previous);
        // Some providers fail or return no change as the target closes.
        self.check_target()?;
        result
    }
    fn collect(&mut self, previous: Option<&Tree>) -> Result<Option<Tree>, String> {
        let first = previous.is_none();
        if !first {
            std::thread::sleep(Duration::from_millis(180));
        }
        self.check_target()?;
        // Periodically reconcile missed events, including providers with incomplete support.
        let refresh = first || self.last.elapsed() >= Duration::from_secs(3);
        let mut partial = false;
        let (source, root, stats) = match &mut self.collector {
            Collector::Win32(hook) => {
                // If WinEvent registration fails, keep the periodic snapshot path.
                partial |= hook.is_none();
                if !hook.as_ref().is_some_and(Hook::dirty) && !refresh {
                    return Ok(None);
                }
                observed_tree("Win32", native(self.hwnd, title(self.hwnd), &mut partial))
            }
            Collector::Uia(watcher) => {
                if !watcher.dirty() && !refresh {
                    return Ok(None);
                }
                observed_tree(
                    "UIA",
                    watcher
                        .snapshot(first, &mut partial)
                        .map_err(|_| "UI Automation unavailable")?,
                )
            }
            Collector::Xaml(watcher) => {
                let Some((root, stats)) = watcher.next(first, &mut partial)? else {
                    return Ok(None);
                };
                ("XAML", root, stats)
            }
        };
        self.last = Instant::now();
        let tree = Tree {
            source,
            root,
            partial,
            counts: Some(stats),
            observed_ms: now(),
            sequence: previous.map_or(1, |old| old.sequence + 1),
        };
        // An unchanged rescan is a heartbeat, not a new revision.
        Ok(changed(previous, tree))
    }
}

fn clip_to_frame(rect: RECT, frame: RECT) -> Option<RECT> {
    let clipped = RECT {
        left: rect.left.max(frame.left),
        top: rect.top.max(frame.top),
        right: rect.right.min(frame.right),
        bottom: rect.bottom.min(frame.bottom),
    };
    (clipped.left < clipped.right && clipped.top < clipped.bottom).then_some(clipped)
}

#[test]
fn root_outline_stays_inside_visible_frame_on_negative_monitors() {
    let frame = RECT {
        left: -960,
        top: 34,
        right: -25,
        bottom: 900,
    };
    let oversized = RECT {
        left: -968,
        top: 34,
        right: -17,
        bottom: 908,
    };
    assert_eq!(clip_to_frame(oversized, frame), Some(frame));
    let content = RECT {
        left: -945,
        top: 82,
        right: -40,
        bottom: 895,
    };
    assert_eq!(clip_to_frame(content, frame), Some(content));
    assert_eq!(
        clip_to_frame(
            RECT {
                left: 0,
                right: 100,
                ..content
            },
            frame
        ),
        None
    );
}

fn observed_tree(
    source: &'static str,
    (root, received): (inspector_core::Node, usize),
) -> (&'static str, inspector_core::Node, CollectionCounts) {
    fn included(node: &inspector_core::Node) -> usize {
        1 + node.children.iter().map(included).sum::<usize>()
    }
    let stats = CollectionCounts {
        received,
        included: included(&root),
        roots: 1,
        ..Default::default()
    };
    (source, root, stats)
}

fn find_node<'a>(node: &'a inspector_core::Node, id: &str) -> Option<&'a inspector_core::Node> {
    if node.id == id {
        Some(node)
    } else {
        node.children.iter().find_map(|n| find_node(n, id))
    }
}

fn changed(previous: Option<&Tree>, tree: Tree) -> Option<Tree> {
    if previous.is_some_and(|old| {
        old.source == tree.source
            && old.partial == tree.partial
            && old.counts == tree.counts
            && old.root == tree.root
    }) {
        return None;
    }
    Some(tree)
}

#[test]
fn stable_scans_skip_diffs_but_keep_partial_and_title_changes() {
    let sample = |name: &str, partial| Tree {
        sequence: 1,
        observed_ms: 0,
        source: "Win32",
        counts: None,
        partial,
        root: inspector_core::Node {
            id: "1".into(),
            r#type: "Window".into(),
            name: name.into(),
            children: vec![],
            thread_id: None,
            layout_size_dip: None,
            deferred: false,
        },
    };
    let old = sample("a", false);
    assert!(changed(None, sample("a", false)).is_some());
    assert!(changed(Some(&old), sample("a", false)).is_none());
    assert!(changed(Some(&old), sample("a", true)).is_some());
    assert!(changed(Some(&old), sample("b", false)).is_some());
}
