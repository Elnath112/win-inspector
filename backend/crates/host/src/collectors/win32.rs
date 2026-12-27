use super::DEPTH;
use crate::targets::{class, descendants};
use inspector_core::Node;
use std::{
    collections::HashMap,
    sync::atomic::{AtomicBool, Ordering},
};
use windows::Win32::{
    Foundation::HWND,
    UI::{Accessibility::*, WindowsAndMessaging::*},
};
// One collector per worker process. Events invalidate a snapshot, never queue trees.
static DIRTY: AtomicBool = AtomicBool::new(false);
unsafe extern "system" fn changed(
    _: HWINEVENTHOOK,
    event: u32,
    _: HWND,
    object: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    if affects_tree(event, object, child) {
        DIRTY.store(true, Ordering::Release);
    }
}

// Native trees contain window handles, not accessible items, focus or bounds.
fn affects_tree(event: u32, object: i32, child: i32) -> bool {
    object == OBJID_WINDOW.0
        && child == 0
        && matches!(
            event,
            EVENT_OBJECT_CREATE
                | EVENT_OBJECT_DESTROY
                | EVENT_OBJECT_REORDER
                | EVENT_OBJECT_NAMECHANGE
                | EVENT_OBJECT_PARENTCHANGE
        )
}

pub(crate) struct Hook(HWINEVENTHOOK);
impl Drop for Hook {
    fn drop(&mut self) {
        unsafe {
            let _ = UnhookWinEvent(self.0);
        }
    }
}
impl Hook {
    pub(crate) fn new(pid: u32) -> Option<Self> {
        unsafe {
            let hook = SetWinEventHook(
                EVENT_OBJECT_CREATE,
                EVENT_OBJECT_PARENTCHANGE,
                None,
                Some(changed),
                pid,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
            if hook.0.is_null() {
                None
            } else {
                Some(Self(hook))
            }
        }
    }
    pub(crate) fn dirty(&self) -> bool {
        unsafe {
            let mut msg = MSG::default();
            for _ in 0..64 {
                if !PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    break;
                }
                DispatchMessageW(&msg);
            }
        }
        DIRTY.swap(false, Ordering::AcqRel)
    }
}

pub(crate) fn native(hwnd: HWND, title: String, partial: &mut bool) -> (Node, usize) {
    let handles = descendants(hwnd);
    let mut seen = std::collections::HashSet::from([hwnd.0 as usize]);
    let mut children: HashMap<usize, Vec<HWND>> = HashMap::new();
    for child in handles {
        if !seen.insert(child.0 as usize) {
            *partial = true;
            continue;
        }
        let parent = unsafe { GetAncestor(child, GA_PARENT) };
        if parent.0.is_null() || parent == child {
            *partial = true;
            continue;
        }
        children.entry(parent.0 as usize).or_default().push(child);
    }
    let root = assemble(hwnd, title, children, partial, |h| {
        (
            class(h),
            Some(unsafe { GetWindowThreadProcessId(h, None) }).filter(|id| *id != 0),
        )
    });
    (root, seen.len())
}

fn assemble(
    hwnd: HWND,
    title: String,
    mut children: HashMap<usize, Vec<HWND>>,
    partial: &mut bool,
    describe: fn(HWND) -> (String, Option<u32>),
) -> Node {
    fn build(
        h: HWND,
        map: &mut HashMap<usize, Vec<HWND>>,
        depth: usize,
        describe: fn(HWND) -> (String, Option<u32>),
        partial: &mut bool,
    ) -> Node {
        let (kind, thread_id) = describe(h);
        *partial |= kind.is_empty() || thread_id.is_none();
        let mut node = Node {
            id: format!("{:p}", h.0),
            deferred: false,
            thread_id,
            r#type: kind,
            layout_size_dip: None,
            name: String::new(),
            children: vec![],
        };
        if depth < DEPTH {
            node.children = map
                .remove(&(h.0 as usize))
                .unwrap_or_default()
                .into_iter()
                .map(|c| build(c, map, depth + 1, describe, partial))
                .collect();
        }
        node
    }
    let mut root = build(hwnd, &mut children, 0, describe, partial);
    *partial |= !children.is_empty();
    root.name = title;
    root
}
#[test]
fn wide_tree_and_unreachable_parent() {
    let handle = |i: usize| HWND(i as *mut _);
    let mut partial = false;
    let children = HashMap::from([
        (1, (2..2002).map(handle).collect()),
        (9999, vec![handle(10000)]),
    ]);
    let tree = assemble(handle(1), String::new(), children, &mut partial, |_| {
        ("Window".into(), Some(1))
    });
    assert_eq!(tree.children.len(), 2000);
    assert!(partial);
}

#[test]
fn only_window_structure_and_names_invalidate_the_snapshot() {
    assert!(affects_tree(EVENT_OBJECT_CREATE, OBJID_WINDOW.0, 0));
    assert!(affects_tree(EVENT_OBJECT_PARENTCHANGE, OBJID_WINDOW.0, 0));
    assert!(!affects_tree(EVENT_OBJECT_FOCUS, OBJID_WINDOW.0, 0));
    assert!(!affects_tree(EVENT_OBJECT_NAMECHANGE, OBJID_CLIENT.0, 0));
    assert!(!affects_tree(
        EVENT_OBJECT_LOCATIONCHANGE,
        OBJID_WINDOW.0,
        0
    ));
}

#[test]
fn incomplete_metadata_does_not_hide_accessible_siblings() {
    let hwnd = |id: usize| HWND(id as *mut _);
    let mut partial = false;
    let tree = assemble(
        hwnd(1),
        "Example".into(),
        HashMap::from([(1, vec![hwnd(2), hwnd(3)])]),
        &mut partial,
        |h| {
            if h.0 as usize == 2 {
                (String::new(), None)
            } else {
                ("Window".into(), Some(1))
            }
        },
    );
    assert!(partial);
    assert_eq!(tree.children.len(), 2);
    assert_eq!(tree.children[1].r#type, "Window");
}
