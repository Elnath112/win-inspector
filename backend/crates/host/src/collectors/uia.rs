use super::DEPTH;
use inspector_core::Node;
use std::{
    collections::HashMap,
    fmt::Write,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{E_POINTER, HWND, POINT, RECT},
        System::Com::*,
        UI::Accessibility::*,
    },
    core::Result,
};

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use windows::Win32::System::Ole::*;
use windows_core::{Ref, implement};

#[implement(IUIAutomationStructureChangedEventHandler)]
struct Changes(Arc<AtomicBool>);
impl IUIAutomationStructureChangedEventHandler_Impl for Changes_Impl {
    fn HandleStructureChangedEvent(
        &self,
        _: Ref<IUIAutomationElement>,
        _: StructureChangeType,
        _: *const SAFEARRAY,
    ) -> Result<()> {
        self.0.store(true, Ordering::Release);
        Ok(())
    }
}
struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}
fn control_at(client: &IUIAutomation, point: POINT) -> Result<IUIAutomationElement> {
    unsafe {
        let hit = client.ElementFromPoint(point)?;
        if hit.CurrentIsPassword()?.as_bool() {
            return Err(windows::Win32::Foundation::E_ACCESSDENIED.into());
        }
        // ElementFromPoint can return a raw visual that the Control View
        // walker never enumerates. Match the same view as the live tree.
        let hit = if hit.CurrentIsControlElement()?.as_bool() {
            hit
        } else {
            let control = client.ControlViewWalker()?.NormalizeElement(&hit)?;
            if control.CurrentIsPassword()?.as_bool() {
                return Err(windows::Win32::Foundation::E_ACCESSDENIED.into());
            }
            control
        };
        Ok(hit)
    }
}

// A one-shot picker runs in its own worker without a second tree subscription.
pub(crate) fn node_at(point: POINT) -> Result<(String, Option<RECT>)> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let _apartment = Apartment;
        let client: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        let hit = control_at(&client, point)?;
        let id = runtime_id(&hit).ok_or_else(|| windows::core::Error::from(E_POINTER))?;
        Ok((id, hit.CurrentBoundingRectangle().ok()))
    }
}

const PICK_DEPTH: usize = 96;

// Only authorize further traversal on the verified Control View path. The
// regular scan still supplies the nodes, their metadata and sibling order.
fn picked_path(
    root: &Node,
    expected: &str,
    ancestors: impl Iterator<Item = String>,
    known: impl Fn(&str) -> bool,
) -> Option<Vec<String>> {
    fn append_prefix(node: &Node, id: &str, path: &mut Vec<String>) -> bool {
        if node.id == id
            || node
                .children
                .iter()
                .any(|child| append_prefix(child, id, path))
        {
            path.push(node.id.clone());
            return true;
        }
        false
    }
    let mut path = Vec::new();
    for id in ancestors.take(PICK_DEPTH + 1) {
        if (path.is_empty() && id != expected) || path.contains(&id) {
            return None;
        }
        // Stop making provider calls at the first trusted ancestor. Retrieve
        // its prefix once from the current tree and verify it on the next scan.
        if known(&id) {
            if !append_prefix(root, &id, &mut path) || path.len() > PICK_DEPTH + 1 {
                return None;
            }
            path.reverse();
            return Some(path);
        }
        path.push(id);
    }
    None
}

// Once a parent changes, do not accept a previously seen ID farther down
// that branch as evidence that it is still the picked path.
fn remaining_path<'a>(path: &'a [String], id: &str) -> &'a [String] {
    match path.split_first() {
        Some((head, tail)) if head == id => tail,
        _ => &[],
    }
}

pub(crate) struct Watcher {
    client: IUIAutomation,
    root: IUIAutomationElement,
    walker: IUIAutomationTreeWalker,
    cache: Option<IUIAutomationCacheRequest>,
    handler: Option<IUIAutomationStructureChangedEventHandler>,
    dirty: Arc<AtomicBool>,
    elements: HashMap<String, Option<IUIAutomationElement>>,
    path: Vec<String>,
    _apartment: Apartment,
}
impl Watcher {
    pub(crate) fn new(hwnd: HWND) -> Result<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            let apartment = Apartment;
            let client: IUIAutomation =
                CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            let walker = client.ControlViewWalker()?;
            let root = client.ElementFromHandle(hwnd)?;
            let cache = metadata_cache(&client).ok();
            let dirty = Arc::new(AtomicBool::new(false));
            let handler: IUIAutomationStructureChangedEventHandler = Changes(dirty.clone()).into();
            let handler = client
                .AddStructureChangedEventHandler(&root, TreeScope_Subtree, None, &handler)
                .ok()
                .map(|_| handler);
            Ok(Self {
                client,
                root,
                walker,
                cache,
                handler,
                dirty,
                elements: HashMap::new(),
                path: Vec::new(),
                _apartment: apartment,
            })
        }
    }
    pub(crate) fn path_at(&self, root: &Node, point: POINT, expected: &str) -> Option<Vec<String>> {
        let deadline = Instant::now() + Duration::from_millis(650);
        let mut current = control_at(&self.client, point).ok()?;
        let mut first = true;
        let ids = std::iter::from_fn(|| unsafe {
            if Instant::now() >= deadline {
                return None;
            }
            if !first {
                current = self.walker.GetParentElement(&current).ok()?;
            }
            first = false;
            if current.CurrentIsPassword().ok()?.as_bool() {
                return None;
            }
            let id = runtime_id(&current)?;
            if matches!(self.elements.get(&id), Some(None)) {
                return None;
            }
            Some(id)
        });
        picked_path(root, expected, ids, |id| self.elements.contains_key(id))
    }

    pub(crate) fn reveal(&mut self, path: Vec<String>) {
        if path.len() > DEPTH + 1 {
            self.path = path;
        }
        self.dirty.store(true, Ordering::Release);
    }
    pub(crate) fn bounds(&self, id: &str) -> Option<RECT> {
        let element = self.elements.get(id)?.as_ref()?;
        unsafe {
            if element.CurrentIsPassword().ok()?.as_bool()
                || element.CurrentIsOffscreen().ok()?.as_bool()
                || runtime_id(element)? != id
            {
                return None;
            }
            element.CurrentBoundingRectangle().ok()
        }
    }
    pub(crate) fn dirty(&self) -> bool {
        self.dirty.swap(false, Ordering::AcqRel)
    }
    pub(crate) fn snapshot(&mut self, first: bool, partial: &mut bool) -> Result<(Node, usize)> {
        *partial |= self.handler.is_none();
        unsafe {
            self.root.CurrentProcessId()?;
        }
        let mut scan = Scan {
            received: 1,
            seen: HashMap::new(),
            started: Instant::now(),
            cache: self.cache.as_ref(),
            preview: first,
            deferred: false,
        };
        let root = read(
            &self.walker,
            &self.root,
            0,
            false,
            &self.path,
            &mut scan,
            partial,
        )
        .ok_or(windows::Win32::Foundation::E_FAIL)?;
        // The next poll completes a slow preview without waiting for the renderer.
        if scan.deferred {
            self.dirty.store(true, Ordering::Release);
        }
        self.elements = scan.seen;
        Ok((root, scan.received))
    }
}
impl Drop for Watcher {
    fn drop(&mut self) {
        if let Some(handler) = &self.handler {
            unsafe {
                let _ = self
                    .client
                    .RemoveStructureChangedEventHandler(&self.root, handler);
            }
        }
    }
}

// TreeScope_Element avoids caching a whole subtree before we can check
// protection and the scan deadline. Never request input values or text patterns.
fn metadata_cache(client: &IUIAutomation) -> Result<IUIAutomationCacheRequest> {
    unsafe {
        let request = client.CreateCacheRequest()?;
        request.SetTreeScope(TreeScope_Element)?;
        for property in [
            UIA_IsPasswordPropertyId,
            UIA_LocalizedControlTypePropertyId,
            UIA_ClassNamePropertyId,
        ] {
            request.AddProperty(property)?;
        }
        Ok(request)
    }
}

fn runtime_id(element: &IUIAutomationElement) -> Option<String> {
    unsafe {
        let array = element.GetRuntimeId().ok()?;
        if array.is_null() {
            return None;
        }
        let result = (|| {
            if SafeArrayGetDim(array) != 1 || SafeArrayGetElemsize(array) != 4 {
                return None;
            }
            let lo = SafeArrayGetLBound(array, 1).ok()?;
            let hi = SafeArrayGetUBound(array, 1).ok()?;
            if !(0..64).contains(&hi.checked_sub(lo)?) {
                return None;
            }
            let mut id = String::from("uia");
            for i in lo..=hi {
                let mut value = 0i32;
                SafeArrayGetElement(array, &i, (&mut value as *mut i32).cast()).ok()?;
                write!(id, ":{value}").ok()?;
            }
            Some(id)
        })();
        let _ = SafeArrayDestroy(array);
        result
    }
}

struct Scan<'a> {
    received: usize,
    seen: HashMap<String, Option<IUIAutomationElement>>,
    started: Instant,
    cache: Option<&'a IUIAutomationCacheRequest>,
    preview: bool,
    deferred: bool,
}
impl Scan<'_> {
    fn defer(&mut self, depth: usize) -> bool {
        // Never postpone deeper branches after the initial preview.
        if self.preview && depth >= 3 && self.started.elapsed() >= Duration::from_millis(350) {
            self.deferred = true;
            return true;
        }
        false
    }

    fn expired(&self) -> bool {
        self.started.elapsed() >= Duration::from_secs(6)
    }

    fn navigate(
        &mut self,
        walker: &IUIAutomationTreeWalker,
        from: &IUIAutomationElement,
        first: bool,
    ) -> Result<IUIAutomationElement> {
        unsafe {
            if let Some(cache) = self.cache {
                let result = if first {
                    walker.GetFirstChildElementBuildCache(from, cache)
                } else {
                    walker.GetNextSiblingElementBuildCache(from, cache)
                };
                match result {
                    Err(err) if err.code() != E_POINTER => self.cache = None,
                    other => return other,
                }
            }
            if first {
                walker.GetFirstChildElement(from)
            } else {
                walker.GetNextSiblingElement(from)
            }
        }
    }
}

fn read(
    walker: &IUIAutomationTreeWalker,
    element: &IUIAutomationElement,
    depth: usize,
    cached: bool,
    path: &[String],
    scan: &mut Scan,
    partial: &mut bool,
) -> Option<Node> {
    // Do not query Name, Value or Text patterns. Skip protected subtrees.
    let mut node = Node {
        id: runtime_id(element).unwrap_or_else(|| {
            static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            *partial = true;
            format!("transient-{}", NEXT.fetch_add(1, Ordering::Relaxed))
        }),
        r#type: "UIA".into(),
        deferred: false,
        thread_id: None,
        layout_size_dip: None,
        name: String::new(),
        children: vec![],
    };
    if scan.seen.contains_key(&node.id) {
        *partial = true;
        return None;
    }
    let slot = scan.seen.entry(node.id.clone()).or_default();
    unsafe {
        let protected = if cached {
            element
                .CachedIsPassword()
                .or_else(|_| element.CurrentIsPassword())
        } else {
            element.CurrentIsPassword()
        };
        if !matches!(protected, Ok(v) if !v.as_bool()) {
            *partial = true;
            return Some(node);
        }
        *slot = Some(element.clone());
        let kind = if cached {
            element
                .CachedLocalizedControlType()
                .or_else(|_| element.CurrentLocalizedControlType())
        } else {
            element.CurrentLocalizedControlType()
        };
        match kind {
            Ok(kind) => node.r#type = String::from_utf16_lossy(&kind),
            Err(_) => *partial = true,
        }
        let class = if cached {
            element
                .CachedClassName()
                .or_else(|_| element.CurrentClassName())
        } else {
            element.CurrentClassName()
        };
        match class {
            Ok(class) => node.name = String::from_utf16_lossy(&class),
            Err(_) => *partial = true,
        }
        if scan.expired() {
            *partial = true;
            return Some(node);
        }
        let tail = remaining_path(path, &node.id);
        let mut next = scan.navigate(walker, element, true);
        loop {
            let child = match next {
                Ok(child) => child,
                // windows-rs represents a successful null COM interface as E_POINTER.
                Err(e) => {
                    *partial |= e.code() != E_POINTER;
                    break;
                }
            };
            // Count the provider result even if the traversal budget stops here.
            scan.received += 1;
            if (depth >= DEPTH && tail.is_empty()) || scan.expired() {
                *partial = true;
                break;
            }
            if scan.defer(depth) {
                node.deferred = true;
                break;
            }
            // A repeated runtime ID can indicate a provider returning a cyclic sibling list.
            let Some(child_node) = read(
                walker,
                &child,
                depth + 1,
                scan.cache.is_some(),
                tail,
                scan,
                partial,
            ) else {
                break;
            };
            node.children.push(child_node);
            if scan.expired() {
                *partial = true;
                break;
            }
            next = scan.navigate(walker, &child, false);
        }
    }
    Some(node)
}

#[test]
fn point_extension_must_join_the_current_tree_without_crossing_branches() {
    let node = |id: &str, children| Node {
        id: id.into(),
        r#type: "Button".into(),
        name: "same".into(),
        thread_id: None,
        layout_size_dip: None,
        deferred: false,
        children,
    };
    let anchor = node("2", vec![]);
    let root = node("0", vec![node("1", vec![]), anchor]);
    let trace = |ids: &[&str]| {
        picked_path(&root, "4", ids.iter().map(|id| id.to_string()), |id| {
            matches!(id, "0" | "1" | "2")
        })
    };
    let path = trace(&["4", "3", "2"]).unwrap();
    assert_eq!(path, ["0", "2", "3", "4"]);
    let children = remaining_path(&path, "0");
    assert_eq!(remaining_path(children, "2"), ["3", "4"]);
    let sibling = remaining_path(children, "1");
    assert!(remaining_path(sibling, "3").is_empty());
    assert!(trace(&["5", "2"]).is_none());
    assert!(trace(&["4", "3", "4", "2"]).is_none());
    assert!(trace(&["4", "3"]).is_none());
    let deep = |depth: usize| {
        picked_path(
            &root,
            &depth.to_string(),
            (2..=depth).rev().map(|id| id.to_string()),
            |id| id == "2",
        )
    };
    assert_eq!(deep(PICK_DEPTH + 1).unwrap().len(), PICK_DEPTH + 1);
    assert!(deep(PICK_DEPTH + 2).is_none());
}

#[test]
fn only_slow_initial_scans_defer_deep_branches() {
    let mut scan = Scan {
        received: 1,
        seen: HashMap::new(),
        started: Instant::now(),
        cache: None,
        preview: true,
        deferred: false,
    };
    assert!(!scan.defer(4));
    scan.started -= Duration::from_secs(1);
    assert!(!scan.defer(2));
    assert!(!scan.deferred);
    assert!(scan.defer(3));
    assert!(scan.deferred);
    scan.preview = false;
    assert!(!scan.defer(3));
    scan.started -= Duration::from_secs(6);
    assert!(scan.expired());
}
