mod runtime;
mod staging;
use crate::targets::NodeHit;
use inspector_core::Node;
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};
use windows::{
    Win32::Foundation::HWND,
    core::{GUID, HRESULT, HSTRING, PCWSTR, w},
};
use xaml_bridge::*;

type Initialize = unsafe extern "system" fn(PCWSTR, u32, PCWSTR, PCWSTR, GUID, PCWSTR) -> HRESULT;

use inspector_core::CollectionCounts;
pub(crate) struct Watcher {
    pub owner: runtime::Owner,
    channel: Exchange,
    _module: staging::Module,
    beat: u32,
    last: Instant,
}
impl Drop for Watcher {
    fn drop(&mut self) {
        self.channel.stop();
    }
}
const MISSING: HRESULT = HRESULT(0x80070490u32 as i32); // HRESULT_FROM_WIN32(ERROR_NOT_FOUND)
const ENDPOINT_WAIT: Duration = Duration::from_secs(3);
const ENDPOINT_LIMIT: u16 = 10_000;
const INITIAL_WAIT: Duration = Duration::from_secs(6);
// Diagnostics already delivered the flat rows. Preserve deep template
// children for search, selection and picking. Bound the recursive tree
// and its JSON representation independently of native provider traversal.
const XAML_DEPTH: usize = 96;

// A mixed process may have unrelated XAML trees at different connection
// numbers. Exhaust the selected host's preferred namespace before falling
// back. Reserve time for the other route without extending the total wait.
fn connect_routes<T>(
    routes: &[T],
    mut attempt: impl FnMut(&T, u16) -> HRESULT,
    mut wait: impl FnMut(Duration),
    budget: Duration,
) -> Result<(), String> {
    let started = Instant::now();
    let mut truncated = false;
    for (delay, limit) in [(0, ENDPOINT_LIMIT), (120, 64), (360, 64)] {
        if delay != 0 {
            wait(Duration::from_millis(delay).min(budget.saturating_sub(started.elapsed())))
        }
        for (index, route) in routes.iter().enumerate() {
            let remaining = budget.saturating_sub(started.elapsed());
            let deadline = budget - remaining + remaining / (routes.len() - index) as u32;
            for number in 1..=limit {
                if started.elapsed() >= deadline {
                    truncated = true;
                    break;
                }
                let result = attempt(route, number);
                if result.is_ok() {
                    return Ok(());
                }
                if result != MISSING {
                    return Err(failure("InitializeXamlDiagnosticsEx", result));
                }
            }
        }
    }
    if truncated {
        Err("XAML endpoint search timed out".into())
    } else {
        Err(failure("InitializeXamlDiagnosticsEx", MISSING))
    }
}

fn failure(stage: &str, hr: HRESULT) -> String {
    let reason = if hr == windows::Win32::Foundation::E_ACCESSDENIED {
        "XAML access denied"
    } else if stage == "InitializeXamlDiagnosticsEx" && hr == MISSING {
        "XAML endpoint missing"
    } else {
        "XAML connection failed"
    };
    format!("{reason} [{stage} 0x{:08X}]", hr.0)
}
impl Watcher {
    pub fn clear_outline(&mut self) {
        self.channel.set_outline(None);
    }
    pub fn bounds(
        &mut self,
        node: &str,
        selected: HWND,
        rgb: u32,
        frame: windows::Win32::Foundation::RECT,
    ) -> Option<[i32; 4]> {
        let fallback =
            (node == "xaml-scope").then_some([frame.left, frame.top, frame.right, frame.bottom]);
        let (thread, handle) = if fallback.is_some() {
            (
                unsafe {
                    windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(
                        selected, None,
                    )
                },
                0,
            )
        } else if let Some((t, h)) = node
            .strip_prefix("xaml-")
            .and_then(|s| s.split_once('-'))
            .and_then(|(t, h)| Some((t.parse::<u32>().ok()?, h.parse::<u64>().ok()?)))
        {
            (t, h)
        } else {
            self.clear_outline();
            return None;
        };
        self.channel.set_outline(Some(rgb));
        if !self.channel.request_bounds(handle, selected.0 as usize) {
            self.clear_outline();
            return fallback;
        }
        let start = Instant::now();
        while !self.channel.stopped() && start.elapsed() < Duration::from_millis(550) {
            if let Some((owner, hits)) = self.channel.take_pick() {
                return match hits.first().filter(|h| owner == thread && h.id == handle) {
                    Some(hit) => hit.bounds,
                    None => fallback,
                };
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        self.clear_outline();
        fallback
    }

    pub(crate) fn pick(
        &mut self,
        x: i32,
        y: i32,
        window: usize,
        selected: usize,
    ) -> Result<Vec<NodeHit>, &'static str> {
        if !self.channel.request_pick(x, y, window, selected) {
            return Err("XAML pick unavailable");
        }
        let start = Instant::now();
        while !self.channel.stopped() && start.elapsed() < Duration::from_millis(650) {
            if let Some((thread, hits)) = self.channel.take_pick() {
                return Ok(hits
                    .into_iter()
                    .filter(|hit| hit.id != 0 && thread != 0)
                    .map(|hit| NodeHit {
                        id: node_id(thread, hit.id),
                        bounds: hit.bounds,
                    })
                    .collect());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        Err("XAML pick timeout")
    }

    pub(crate) fn new(selected: HWND, pid: u32, valid: impl Fn() -> bool) -> Result<Self, String> {
        let (owner, routes) = runtime::resolve(selected, pid)?;
        let pid = owner.pid;
        let valid = || valid() && owner.valid(selected);
        if !valid() {
            return Err("Window is no longer available".into());
        }
        let mut starts = Vec::new();
        let mut load_error = None;
        for route in routes {
            match route.load() {
                Ok(start) => starts.push((route.prefix(), start)),
                Err(e) => load_error = Some(e),
            }
        }
        if starts.is_empty() {
            return Err(load_error.unwrap_or_else(|| "XAML API unavailable".into()));
        }

        let dll = std::env::current_exe()
            .map_err(|_| "XAML module missing")?
            .with_file_name("win_inspector_xaml_stream.dll");
        if !dll.is_file() {
            return Err("XAML module missing".into());
        }
        let token = format!(
            "{:032x}",
            GUID::new().map_err(|_| "XAML unavailable")?.to_u128()
        );
        let access = PackageAccess::for_process(pid)
            .map_err(|e| failure("TokenAppContainerSid", e.code()))?;
        let channel = Exchange::create(&token, access.as_ref()).map_err(|e| {
            format!(
                "XAML channel unavailable [CreateFileMapping 0x{:08X}]",
                e.code().0
            )
        })?;
        let module = staging::Module::prepare(&dll, access.as_ref())
            .map_err(|_| "XAML module copy failed")?;
        let name = HSTRING::from(module.path().as_os_str());
        let data = HSTRING::from(token);
        let connection = connect_routes(
            &starts,
            |&(prefix, start), number| {
                if !valid() {
                    return windows::Win32::Foundation::E_ABORT;
                }
                let endpoint = HSTRING::from(format!("{prefix}{number}"));
                unsafe {
                    start(
                        PCWSTR(endpoint.as_ptr()),
                        pid,
                        w!(""),
                        PCWSTR(name.as_ptr()),
                        CLSID,
                        PCWSTR(data.as_ptr()),
                    )
                }
            },
            std::thread::sleep,
            ENDPOINT_WAIT,
        );
        if !valid() {
            channel.stop();
            return Err("Window is no longer available".into());
        }
        if let Err(error) = connection {
            channel.stop();
            if error.starts_with("XAML endpoint") {
                if let Some(reason) = load_error {
                    return Err(reason);
                }
                if let Some(reason) = runtime::missing_runtime(pid) {
                    return Err(reason.into());
                }
            }
            return Err(error);
        }
        Ok(Self {
            owner,
            channel,
            _module: module,
            beat: 0,
            last: Instant::now(),
        })
    }
    pub(crate) fn next(
        &mut self,
        first: bool,
        partial: &mut bool,
    ) -> Result<Option<(Node, CollectionCounts)>, String> {
        let started = Instant::now();
        let mut empty = false;
        loop {
            let beat = self.channel.pulse(true);
            if self.beat != beat {
                self.beat = beat;
                self.last = Instant::now();
            }
            if self.channel.stopped() {
                return Err(self.channel.failure().map_or_else(
                    || "XAML stream closed".into(),
                    |hr| failure("VisualTree", hr),
                ));
            }
            if self.last.elapsed() > INITIAL_WAIT || (first && started.elapsed() > INITIAL_WAIT) {
                return Err(if empty {
                    "XAML tree unavailable"
                } else {
                    "XAML timeout"
                }
                .into());
            }
            if let Some(batch) = self.channel.read().map_err(|_| "Invalid XAML data")? {
                if first && batch.received == 0 && batch.rows.is_empty() {
                    // The first enumeration can precede creation of the actual window content.
                    // Leave the subscription alive, but do not reset the initial deadline.
                    empty = true;
                    continue;
                }
                if !first
                    && batch.received == 0
                    && batch.rows.is_empty()
                    && !batch.partial
                    && !batch.timed_out
                {
                    return Ok(Some((
                        scope(vec![]),
                        CollectionCounts {
                            elapsed_ms: batch.elapsed_ms,
                            ..Default::default()
                        },
                    )));
                }
                return Ok(Some(summarize(batch, partial)?));
            }
            if !first {
                return Ok(None);
            }
            std::thread::sleep(Duration::from_millis(40));
        }
    }
}

fn node_id(thread: u32, id: u64) -> String {
    format!("xaml-{thread}-{id}")
}

// Only a missing parent starts a detached branch. Descendants of filtered
// nodes must never be mistaken for independent roots.
fn summarize(batch: Batch, partial: &mut bool) -> Result<(Node, CollectionCounts), &'static str> {
    if batch.received != batch.rows.len() {
        return Err("Invalid XAML counts");
    }
    let mut stats = CollectionCounts {
        received: batch.received,
        elapsed_ms: batch.elapsed_ms,
        timed_out: batch.timed_out,
        ..Default::default()
    };
    *partial = batch.partial || batch.timed_out;
    let mut ids = HashSet::new();
    for row in &batch.rows {
        if row.id == 0 || !ids.insert(row.id) || row.kind.len() > 512 || row.name.len() > 512 {
            return Err("Invalid XAML data");
        }
    }
    let mut edges: HashMap<u64, Vec<Row>> = HashMap::new();
    let mut missing = Vec::new();
    for row in batch.rows {
        if row.parent != 0 && !ids.contains(&row.parent) {
            missing.push(row.parent)
        }
        edges.entry(row.parent).or_default().push(row);
    }
    missing.sort_unstable();
    missing.dedup();
    fn exclude(parent: u64, edges: &mut HashMap<u64, Vec<Row>>) -> usize {
        let mut stack = vec![parent];
        let mut count = 0;
        while let Some(id) = stack.pop() {
            if let Some(children) = edges.remove(&id) {
                count += children.len();
                stack.extend(children.into_iter().map(|row| row.id));
            }
        }
        count
    }
    fn walk(
        parent: u64,
        depth: usize,
        edges: &mut HashMap<u64, Vec<Row>>,
        stats: &mut CollectionCounts,
        partial: &mut bool,
    ) -> Vec<Node> {
        if depth >= XAML_DEPTH {
            stats.depth_limited += exclude(parent, edges);
            return vec![];
        }
        let mut rows = edges.remove(&parent).unwrap_or_default();
        rows.sort_by_key(|row| row.index);
        rows.into_iter()
            .map(|r| {
                let password = r.kind.ends_with("PasswordBox");
                // Compare before filtering so depth and protected branches are not
                // reported as missing callbacks.
                if !password && edges.get(&r.id).map_or(0, Vec::len) < r.children as usize {
                    stats.incomplete_parents += 1;
                }
                let nested = if password {
                    stats.protected += exclude(r.id, edges);
                    vec![]
                } else {
                    walk(r.id, depth + 1, edges, stats, partial)
                };
                *partial |= nested.len() != r.children as usize;
                stats.included += 1;
                Node {
                    id: node_id(r.thread, r.id),
                    deferred: false,
                    thread_id: Some(r.thread),
                    name: if password { String::new() } else { r.name },
                    r#type: r.kind,
                    layout_size_dip: r
                        .size
                        .filter(|xy| xy.iter().all(|v| v.is_finite() && *v >= 0.0)),
                    children: nested,
                }
            })
            .collect()
    }
    let mut roots = walk(0, 0, &mut edges, &mut stats, partial);
    stats.roots = roots.len();
    let attached = stats.included;
    let mut detached = Vec::new();
    for parent in missing {
        detached.extend(walk(parent, 1, &mut edges, &mut stats, partial));
    }
    stats.detached = stats.included - attached;
    if !detached.is_empty() {
        roots.push(Node {
            id: "xaml-detached".into(),
            r#type: "Unknown parent · Temporary group".into(),
            children: detached,
            deferred: false,
            thread_id: None,
            layout_size_dip: None,
            name: String::new(),
        });
    }
    stats.cyclic = edges.values().map(Vec::len).sum();
    *partial |= stats.detached > 0 || stats.received != stats.included;
    if roots.is_empty() {
        return Err("XAML tree unavailable");
    }
    Ok((scope(roots), stats))
}
fn scope(roots: Vec<Node>) -> Node {
    Node {
        id: "xaml-scope".into(),
        deferred: false,
        thread_id: None,
        layout_size_dip: None,
        r#type: "XAML · Process scope".into(),
        name: String::new(),
        children: roots,
    }
}

#[cfg(test)]
mod tests;
