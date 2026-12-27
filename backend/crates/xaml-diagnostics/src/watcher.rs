use crate::bindings::*;
use crate::hit_test::{self, Group};
use std::collections::HashMap;
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use windows::Win32::Foundation::*;
use windows_core::*;
use xaml_bridge::{Batch, Exchange, Row};

// Keep the wire representation flat but avoid scanning all rows for each Add callback.
#[derive(Default)]
struct LiveRows {
    batch: Batch,
    dispatchers: HashMap<u32, hit_test::Dispatcher>,
    positions: HashMap<u64, usize>,
    pending_layout: HashMap<u64, u64>,
    // Count and one past the last occupied child index for each parent.
    spans: HashMap<u64, (u32, u32)>,
}
impl LiveRows {
    fn visual_root(&self, id: u64) -> Option<(u32, u64)> {
        let first = self.batch.rows.get(*self.positions.get(&id)?)?;
        let mut row = first;
        for _ in 0..self.batch.rows.len() {
            if row.thread != first.thread || row.kind.ends_with("PasswordBox") {
                return None;
            }
            if row.parent == 0 {
                return Some((row.thread, row.id));
            }
            row = self.batch.rows.get(*self.positions.get(&row.parent)?)?;
        }
        None
    }

    fn hit_groups(&self) -> Vec<Group> {
        let mut roots = HashMap::new();
        for row in &self.batch.rows {
            // A callback may precede its visual root. Window.Current can still
            // supply the correct UWP content for this dispatcher.
            let group = roots.entry(row.thread).or_insert_with(Vec::new);
            if row.parent == 0 {
                group.push(row.id);
            }
        }
        roots
            .into_iter()
            .filter_map(|(thread, roots)| {
                Some(Group {
                    thread,
                    dispatcher: self.dispatchers.get(&thread)?.clone(),
                    roots,
                })
            })
            .collect()
    }

    fn rebuild(&mut self) {
        self.positions.clear();
        self.spans.clear();
        for (i, row) in self.batch.rows.iter().enumerate() {
            self.positions.insert(row.id, i);
            let span = self.spans.entry(row.parent).or_default();
            span.0 += 1;
            span.1 = span.1.max(row.index.saturating_add(1));
        }
    }
    fn insert(&mut self, mut row: Row) {
        // A parent may be reported after some of its children.
        if let Some(&(count, _)) = self.spans.get(&row.id) {
            row.children = row.children.max(count);
        }
        if let Some(&index) = self.positions.get(&row.id) {
            let old = &self.batch.rows[index];
            if (old.parent, old.index) == (row.parent, row.index) {
                self.batch.rows[index] = row;
                return;
            }
            // Moving a node closes its old slot but keeps its descendants.
            let old = self.batch.rows.remove(index);
            close_slot(&mut self.batch.rows, &old);
            self.rebuild();
        }
        let (count, end) = self.spans.entry(row.parent).or_default();
        if row.parent != 0
            && row.index < *end
            && (*count == *end
                || self
                    .batch
                    .rows
                    .iter()
                    .any(|item| item.parent == row.parent && item.index == row.index))
        {
            for item in &mut self.batch.rows {
                if item.parent == row.parent && item.index >= row.index {
                    item.index = item.index.saturating_add(1);
                }
            }
            *end = end.saturating_add(1);
        }
        *count += 1;
        *end = (*end).max(row.index.saturating_add(1));
        if let Some(&index) = self.positions.get(&row.parent) {
            let parent = &mut self.batch.rows[index];
            parent.children = parent.children.max(*count);
        }
        self.positions.insert(row.id, self.batch.rows.len());
        self.batch.rows.push(row);
    }
    fn remove(&mut self, id: u64) {
        let index = self.positions.get(&id).copied();
        let has_children = self.spans.contains_key(&id);
        if index.is_none() && !has_children {
            return;
        }

        if let Some(index) = index {
            let old = self.batch.rows.remove(index);
            close_slot(&mut self.batch.rows, &old);
            if old.parent == 0
                && !self
                    .batch
                    .rows
                    .iter()
                    .any(|row| row.parent == 0 && row.thread == old.thread)
            {
                self.dispatchers.remove(&old.thread);
            }
        }
        self.pending_layout.remove(&id);
        // Most Remove callbacks are leaves. Do not build a reverse index for them.
        // Also retire a detached branch when its parent's Add was never received.
        if has_children {
            let mut by_parent: HashMap<u64, Vec<u64>> = HashMap::new();
            for row in &self.batch.rows {
                by_parent.entry(row.parent).or_default().push(row.id);
            }
            let mut removed = std::collections::HashSet::new();
            let mut work = vec![id];
            while let Some(parent) = work.pop() {
                if removed.insert(parent)
                    && let Some(children) = by_parent.remove(&parent)
                {
                    work.extend(children);
                }
            }
            self.batch.rows.retain(|r| !removed.contains(&r.id));
            self.pending_layout.retain(|id, _| !removed.contains(id));
        }
        self.rebuild();
    }
    fn finish_layout(&mut self, id: u64, revision: u64, size: Option<[f64; 2]>) {
        if self.pending_layout.get(&id) != Some(&revision) {
            return;
        }
        self.pending_layout.remove(&id);
        if let Some(size) = size
            && let Some(&index) = self.positions.get(&id)
        {
            self.batch.rows[index].size = Some(size);
            self.batch.revision = self.batch.revision.wrapping_add(1);
        }
    }
}
fn close_slot(rows: &mut [Row], old: &Row) {
    for row in rows {
        if old.parent != 0 && row.parent == old.parent && row.index > old.index {
            row.index -= 1;
        }
        if row.id == old.parent {
            row.children = row.children.saturating_sub(1);
        }
    }
}
#[implement(Callback2)]
struct Listener(Arc<Mutex<Option<LiveRows>>>, AgileReference<IUnknown>);
impl Callback2_Impl for Listener_Impl {
    unsafe fn OnElementStateChanged(&self, _: u64, _: i32, _: *const u16) -> HRESULT {
        // State diagnostics are not structural mutations. Do not read their context.
        S_OK
    }
}
impl Callback_Impl for Listener_Impl {
    unsafe fn OnVisualTreeChange(&self, r: Relation, e: Element, change: i32) -> HRESULT {
        let Ok(mut state) = self.0.lock() else {
            return E_FAIL;
        };
        let Some(live) = state.as_mut() else {
            return S_OK;
        };
        live.batch.revision = live.batch.revision.wrapping_add(1);
        if e.handle == 0 {
            live.batch.partial = true;
            return S_OK;
        }
        if change == 1 {
            live.remove(e.handle);
            return S_OK;
        }
        if change != 0 {
            live.batch.partial = true;
            return S_OK;
        }
        // Borrow callback BSTRs only during this call. Never request Text or Value.
        let string = |p: *const u16| {
            if p.is_null() {
                return String::new();
            }
            let len = unsafe { p.cast::<u32>().sub(1).read_unaligned() } as usize / 2;
            String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, len.min(128)) })
        };
        let kind = string(e.kind);
        let name = if kind.ends_with("PasswordBox") {
            String::new()
        } else {
            string(e.name)
        };
        let thread = unsafe { windows::Win32::System::Threading::GetCurrentThreadId() };
        live.insert(Row {
            size: None,
            id: e.handle,
            thread,
            parent: r.parent,
            index: r.index,
            kind,
            name,
            children: e.children,
        });
        // A getter can re-enter and replace this handle, even on the same thread.
        let revision = live.batch.revision;
        live.pending_layout.insert(e.handle, revision);
        let need_dispatcher = !live.dispatchers.contains_key(&thread);
        drop(state);
        let object = self
            .1
            .resolve()
            .and_then(|site| site.cast::<Diagnostics>())
            .ok()
            .and_then(|diag| inspectable(&diag, e.handle));
        let dispatcher = object
            .as_ref()
            .filter(|_| need_dispatcher)
            .and_then(hit_test::dispatcher);
        let size = object.as_ref().and_then(layout);
        if let Ok(mut state) = self.0.lock()
            && let Some(live) = state.as_mut()
        {
            if let Some(dispatcher) = dispatcher {
                live.dispatchers.entry(thread).or_insert(dispatcher);
            }
            live.finish_layout(e.handle, revision, size);
        }
        S_OK
    }
}

fn settled(live: &LiveRows, elapsed: Duration, idle: Duration) -> bool {
    elapsed >= Duration::from_millis(1500)
        && idle >= Duration::from_millis(450)
        && live.spans.contains_key(&0)
        && live.pending_layout.is_empty()
        && live.batch.rows.iter().all(|row| {
            (row.parent == 0 || live.positions.contains_key(&row.parent))
                && live.spans.get(&row.id).map_or(0, |span| span.0) >= row.children
        })
}

pub(crate) fn observe(site: AgileReference<IUnknown>, token: String) -> Result<()> {
    let mut mapping = Exchange::open(&token, false)?;
    if mapping.stopped() {
        return Ok(());
    }
    let result = stream(site, &mut mapping);
    match &result {
        Err(error) => mapping.fail(error.code()),
        Ok(()) => mapping.stop(),
    }
    result
}

fn stream(site: AgileReference<IUnknown>, mapping: &mut Exchange) -> Result<()> {
    let resolved = site.resolve()?;
    let service: Service = match resolved.cast::<Service3>() {
        // Service3 inherits the Service vtable prefix. Transfer the owned reference
        // without re-querying the site for the legacy service.
        Ok(extended) => unsafe { Service::from_raw(extended.into_raw()) },
        Err(err) if err.code() == E_NOINTERFACE => resolved.cast()?,
        Err(err) => return Err(err),
    };
    let state = Arc::new(Mutex::new(Some(LiveRows::default())));
    let callback: Callback2 = Listener(state.clone(), site.clone()).into();
    unsafe { service.AdviseVisualTreeChange(callback.as_raw()).ok()? };
    let start = Instant::now();
    // Initial enumeration is asynchronous. Never wait on the target's UI thread.
    let mut last = start;
    let mut heartbeat = 0;
    let mut alive = start;
    let mut previous = 0;
    let mut published = None;
    let mut overlay = None;
    let result = loop {
        std::thread::sleep(Duration::from_millis(100));
        let pulse = mapping.pulse(false);
        if heartbeat != pulse {
            heartbeat = pulse;
            alive = Instant::now();
        }
        if mapping.stopped() || alive.elapsed() > Duration::from_secs(8) {
            break Ok(());
        }
        if mapping.outline().is_none() {
            overlay = None;
        }
        if let Some((id, selected)) = mapping.pending_bounds() {
            let lookup = state.lock().ok().and_then(|guard| {
                let live = guard.as_ref()?;
                let (thread, root) = if id == 0 {
                    (
                        unsafe {
                            windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(
                                HWND(selected as *mut _),
                                None,
                            )
                        },
                        0,
                    )
                } else {
                    live.visual_root(id)?
                };
                let roots = if id == 0 {
                    Vec::new()
                } else {
                    live.batch
                        .rows
                        .iter()
                        .filter(|row| {
                            row.thread == thread
                                && row.parent == 0
                                && row.id != root
                                && !row.kind.ends_with("PasswordBox")
                        })
                        .map(|row| row.id)
                        .collect()
                };
                Some((thread, root, roots, live.dispatchers.get(&thread)?.clone()))
            });
            let previous = overlay.take();
            let result = lookup.and_then(|(thread, root, roots, dispatcher)| {
                let rgb = mapping.outline()?;
                let mark = hit_test::measure(
                    &site,
                    dispatcher,
                    thread,
                    root,
                    hit_test::Selection {
                        roots,
                        id,
                        selected,
                        rgb,
                        previous,
                    },
                )?;
                if mapping.outline() != Some(rgb) {
                    return None;
                }
                let bounds = match mark {
                    hit_test::Mark::Desktop(b) => Some(b),
                    hit_test::Mark::Layer(layer, desktop) => {
                        overlay = Some(layer);
                        desktop
                    }
                };
                Some((thread, xaml_bridge::Hit { id, bounds }))
            });
            if let Some((thread, hit)) = result {
                mapping.answer_pick(thread, &[hit]);
            } else {
                mapping.answer_pick(0, &[]);
            }
        } else if let Some((x, y, window, selected)) = mapping.pending_pick() {
            // Do not hold the callback lock across a dispatcher or XAML call.
            let groups = state
                .lock()
                .ok()
                .and_then(|guard| guard.as_ref().map(LiveRows::hit_groups))
                .unwrap_or_default();
            let (thread, ids) = hit_test::pick(&site, groups, POINT { x, y }, window, selected);
            mapping.answer_pick(thread, &ids);
        }
        if !mapping.ready() {
            continue;
        }
        match mapping.flush() {
            Ok(true) => continue,
            Err(err) => break Err(err),
            Ok(false) => {}
        }
        let mut batch = {
            let Ok(guard) = state.lock() else {
                break Err(E_FAIL.into());
            };
            let Some(live) = guard.as_ref() else {
                break Err(E_FAIL.into());
            };
            let current = &live.batch;
            if published == Some(current.revision) {
                continue;
            }
            if previous != current.revision {
                previous = current.revision;
                last = Instant::now();
            }
            let elapsed = start.elapsed();
            let waiting = published.is_none() && !settled(live, elapsed, last.elapsed());
            if waiting && elapsed < Duration::from_millis(3500) {
                continue;
            }
            let mut snapshot = current.clone();
            snapshot.elapsed_ms = elapsed.as_millis() as u64;
            snapshot.timed_out = waiting;
            snapshot
        };
        batch.received = batch.rows.len();

        if let Err(e) = mapping.publish(&batch) {
            break Err(e);
        }
        published = Some(batch.revision);
    };
    // Queue removal while the diagnostics service is still attached.
    drop(overlay);
    if let Ok(mut guard) = state.lock() {
        guard.take();
    }
    unsafe { service.UnadviseVisualTreeChange(callback.as_raw()).ok()? };
    result
}

#[cfg(test)]
mod tests;
