use crate::{Batch, PackageAccess};
use std::sync::atomic::{AtomicU32, Ordering};
use windows::{
    Win32::{Foundation::*, System::Memory::*},
    core::*,
};

const SIZE: usize = 2 * 1024 * 1024;
// One random local mapping per analysis session. No files, paths or persistent server.
// The mapping name disappears when the last handle closes, even with a live view.
// One extra single-flight slot. Only the observer writes replies, including
// timeouts. A late reply is discarded before the host posts the next point.
pub const MAX_HITS: usize = 64;
// Two words for a handle and four physical screen edges. Empty rectangles
// denote unavailable geometry, independently of whether the handle is valid.
const HIT_WORDS: usize = 6;
const OUTLINE: usize = 11;
const HIT_START: usize = OUTLINE + 1;
const HEADER: usize = (HIT_START + HIT_WORDS * MAX_HITS) * size_of::<u32>();
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    pub id: u64,
    pub bounds: Option<[i32; 4]>,
}
const REQUESTED: u32 = 1;
const ANSWERED: u32 = 2;
const MEASURE: u32 = 3;
const MORE: u32 = 1 << 31;
// Bound untrusted serialized input independently of node count.
const MAX_FRAME: usize = 64 * 1024 * 1024;
pub struct Exchange {
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    handle: HANDLE,
    buffer: Vec<u8>,
    offset: usize,
}
impl Exchange {
    pub fn open(token: &str, create: bool) -> Result<Self> {
        Self::mapping(token, create, None)
    }

    pub fn create(token: &str, access: Option<&PackageAccess>) -> Result<Self> {
        Self::mapping(token, true, access)
    }

    fn mapping(token: &str, create: bool, access: Option<&PackageAccess>) -> Result<Self> {
        if token.len() != 32 || !token.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err(E_INVALIDARG.into());
        }
        let name = HSTRING::from(format!("Local\\WinInspectorStream-v7-{token}"));
        unsafe {
            let handle = if create {
                let label = access.map(|_| crate::access::channel_label()).transpose()?;
                let attributes =
                    label
                        .as_ref()
                        .map(|sd| windows::Win32::Security::SECURITY_ATTRIBUTES {
                            nLength: size_of::<windows::Win32::Security::SECURITY_ATTRIBUTES>()
                                as u32,
                            lpSecurityDescriptor: sd.0,
                            bInheritHandle: false.into(),
                        });
                let h = CreateFileMappingW(
                    INVALID_HANDLE_VALUE,
                    attributes.as_ref().map(std::ptr::from_ref),
                    PAGE_READWRITE,
                    0,
                    SIZE as u32,
                    &name,
                )?;
                if GetLastError() == ERROR_ALREADY_EXISTS {
                    let _ = CloseHandle(h);
                    return Err(E_FAIL.into());
                }
                if let Some(access) = access
                    && let Err(error) = access.share_channel(h)
                {
                    let _ = CloseHandle(h);
                    return Err(error);
                }
                h
            } else {
                OpenFileMappingW(FILE_MAP_WRITE.0, false, &name)?
            };
            let view = MapViewOfFile(handle, FILE_MAP_WRITE, 0, 0, SIZE);
            if view.Value.is_null() {
                let _ = CloseHandle(handle);
                return Err(E_FAIL.into());
            }
            Ok(Self {
                view,
                handle,
                buffer: Vec::new(),
                offset: 0,
            })
        }
    }

    // One producer, one consumer. Release the occupied slot only after copying.
    // Header words: payload length, host heartbeat, observer heartbeat, stop.
    fn word(&self, i: usize) -> &AtomicU32 {
        unsafe { &*self.view.Value.cast::<AtomicU32>().add(i) }
    }
    pub fn pulse(&self, host: bool) -> u32 {
        let index = if host { 1 } else { 2 };
        self.word(index).fetch_add(1, Ordering::Release);
        self.word(3 - index).load(Ordering::Acquire)
    }
    pub fn stop(&self) {
        self.word(3).store(1, Ordering::Release);
    }
    // Negative HRESULTs double as a terminal status. No error text or data
    // from the inspected process is passed to the host.
    pub fn fail(&self, code: HRESULT) {
        self.word(3).store(
            if code.is_err() { code.0 as u32 } else { 1 },
            Ordering::Release,
        );
    }
    pub fn failure(&self) -> Option<HRESULT> {
        let status = HRESULT(self.word(3).load(Ordering::Acquire) as i32);
        status.is_err().then_some(status)
    }
    pub fn stopped(&self) -> bool {
        self.word(3).load(Ordering::Acquire) != 0
    }
    pub fn ready(&self) -> bool {
        self.word(0).load(Ordering::Acquire) == 0
    }

    // Words 4..11 hold state, physical x/y, native hit and selected window.
    // The reply replaces the native hit with the XAML thread and result count.
    // This slot stays independent of tree chunks and their acknowledgements.
    pub fn request_pick(&mut self, x: i32, y: i32, window: usize, selected: usize) -> bool {
        if window == 0
            || selected == 0
            || self.stopped()
            || matches!(self.word(4).load(Ordering::Acquire), REQUESTED | MEASURE)
        {
            return false;
        }
        self.word(5).store(x as u32, Ordering::Relaxed);
        self.word(6).store(y as u32, Ordering::Relaxed);
        for (base, handle) in [(7, window), (9, selected)] {
            self.word(base).store(handle as u32, Ordering::Relaxed);
            self.word(base + 1)
                .store(((handle as u64) >> 32) as u32, Ordering::Relaxed);
        }
        self.word(4).store(REQUESTED, Ordering::Release);
        true
    }

    // Clearing must work independently of an outstanding pick or tree chunk.
    pub fn set_outline(&mut self, rgb: Option<u32>) {
        self.word(OUTLINE)
            .store(rgb.map_or(0, |v| (v & 0xffffff) + 1), Ordering::Release);
    }
    pub fn outline(&self) -> Option<u32> {
        self.word(OUTLINE)
            .load(Ordering::Acquire)
            .checked_sub(1)
            .filter(|v| *v <= 0xffffff)
    }

    // Selection and pointer queries are serialized by the session worker.
    // The state word distinguishes an element handle from physical x/y.
    pub fn request_bounds(&mut self, id: u64, selected: usize) -> bool {
        if selected == 0
            || self.stopped()
            || matches!(self.word(4).load(Ordering::Acquire), REQUESTED | MEASURE)
        {
            return false;
        }
        self.word(5).store(id as u32, Ordering::Relaxed);
        self.word(6).store((id >> 32) as u32, Ordering::Relaxed);
        self.word(9).store(selected as u32, Ordering::Relaxed);
        self.word(10)
            .store(((selected as u64) >> 32) as u32, Ordering::Relaxed);
        self.word(4).store(MEASURE, Ordering::Release);
        true
    }
    pub fn pending_bounds(&self) -> Option<(u64, usize)> {
        (self.word(4).load(Ordering::Acquire) == MEASURE)
            .then(|| (self.pair(5), self.pair(9) as usize))
    }
    fn pair(&self, base: usize) -> u64 {
        u64::from(self.word(base).load(Ordering::Relaxed))
            | (u64::from(self.word(base + 1).load(Ordering::Relaxed)) << 32)
    }
    pub fn pending_pick(&self) -> Option<(i32, i32, usize, usize)> {
        (self.word(4).load(Ordering::Acquire) == REQUESTED).then(|| {
            (
                self.word(5).load(Ordering::Relaxed) as i32,
                self.word(6).load(Ordering::Relaxed) as i32,
                self.pair(7) as usize,
                self.pair(9) as usize,
            )
        })
    }

    pub fn answer_pick(&mut self, thread: u32, hits: &[Hit]) {
        self.word(7).store(thread, Ordering::Relaxed);
        self.word(8)
            .store(hits.len().min(MAX_HITS) as u32, Ordering::Relaxed);
        for (i, hit) in hits.iter().take(MAX_HITS).enumerate() {
            let base = HIT_START + HIT_WORDS * i;
            self.word(base).store(hit.id as u32, Ordering::Relaxed);
            self.word(base + 1)
                .store((hit.id >> 32) as u32, Ordering::Relaxed);
            for (j, edge) in hit.bounds.unwrap_or_default().into_iter().enumerate() {
                self.word(base + 2 + j)
                    .store(edge as u32, Ordering::Relaxed);
            }
        }
        self.word(4).store(ANSWERED, Ordering::Release);
    }

    pub fn take_pick(&mut self) -> Option<(u32, Vec<Hit>)> {
        if self.word(4).load(Ordering::Acquire) != ANSWERED {
            return None;
        }
        let thread = self.word(7).load(Ordering::Relaxed);
        let count = self.word(8).load(Ordering::Relaxed) as usize;
        let hits = (0..count.min(MAX_HITS))
            .map(|i| {
                let base = HIT_START + HIT_WORDS * i;
                let lo = self.word(base).load(Ordering::Relaxed);
                let hi = self.word(base + 1).load(Ordering::Relaxed);
                let edges =
                    std::array::from_fn(|j| self.word(base + 2 + j).load(Ordering::Relaxed) as i32);
                Hit {
                    id: (u64::from(hi) << 32) | u64::from(lo),
                    bounds: (edges[0] < edges[2] && edges[1] < edges[3]).then_some(edges),
                }
            })
            .collect();
        self.word(4).store(0, Ordering::Release);
        Some((thread, hits))
    }

    pub fn publish(&mut self, batch: &Batch) -> Result<()> {
        if !self.ready() || self.offset != 0 {
            return Err(E_FAIL.into());
        }
        // Reuse the previous frame's allocation without ever publishing a partial write.
        self.buffer.clear();
        serde_json::to_writer(&mut self.buffer, batch).map_err(|_| Error::from(E_FAIL))?;
        if self.buffer.len() > MAX_FRAME {
            return Err(E_OUTOFMEMORY.into());
        }
        self.flush()?;
        Ok(())
    }
    // One chunk per acknowledgement, without blocking the target UI thread.
    pub fn flush(&mut self) -> Result<bool> {
        if self.buffer.is_empty() {
            return Ok(false);
        }
        if !self.ready() {
            return Ok(true);
        }
        let len = (self.buffer.len() - self.offset).min(SIZE - HEADER);
        unsafe {
            let base = self.view.Value.cast::<u8>();
            std::ptr::copy_nonoverlapping(
                self.buffer.as_ptr().add(self.offset),
                base.add(HEADER),
                len,
            );
        }
        self.offset += len;
        let more = self.offset < self.buffer.len();
        self.word(0)
            .store(len as u32 | if more { MORE } else { 0 }, Ordering::Release);
        if !more {
            self.offset = 0;
            self.buffer.clear()
        }
        Ok(true)
    }

    pub fn read(&mut self) -> Result<Option<Batch>> {
        let header = self.word(0).load(Ordering::Acquire);
        if header == 0 {
            return Ok(None);
        }
        let len = (header & !MORE) as usize;
        let start = self.buffer.len();
        if len == 0 || len > SIZE - HEADER || start + len > MAX_FRAME {
            return Err(E_FAIL.into());
        }
        self.buffer.resize(start + len, 0);
        unsafe {
            let base = self.view.Value.cast::<u8>();
            std::ptr::copy_nonoverlapping(
                base.add(HEADER),
                self.buffer.as_mut_ptr().add(start),
                len,
            );
        }
        self.word(0).store(0, Ordering::Release);
        if header & MORE != 0 {
            return Ok(None);
        }
        let result = serde_json::from_slice(&self.buffer).map_err(|_| Error::from(E_FAIL));
        self.buffer.clear();
        result.map(Some)
    }
}
impl Drop for Exchange {
    fn drop(&mut self) {
        unsafe {
            let _ = UnmapViewOfFile(self.view);
            let _ = CloseHandle(self.handle);
        }
    }
}
#[test]
fn picks_preserve_order_and_cannot_consume_a_previous_reply_or_tree() {
    let token = format!("{:032x}", GUID::new().unwrap().to_u128());
    let mut host = Exchange::open(&token, true).unwrap();
    let mut observer = Exchange::open(&token, false).unwrap();
    observer.publish(&Batch::default()).unwrap();
    assert!(!host.request_pick(0, 0, 0, 1));
    assert!(host.request_pick(-471, 30, usize::MAX, usize::MAX - 1));
    assert!(!host.request_pick(1, 1, 13, 13));
    assert_eq!(
        observer.pending_pick(),
        Some((-471, 30, usize::MAX, usize::MAX - 1))
    );
    let sample = Hit {
        id: u64::MAX,
        bounds: Some([-600, -2, -401, 100]),
    };
    observer.answer_pick(2, &[sample]);
    assert!(host.request_pick(3, -10, 7, 4));
    assert!(host.take_pick().is_none());
    assert_eq!(observer.pending_pick(), Some((3, -10, 7, 4)));
    let hits = [
        Hit {
            id: 7,
            bounds: None,
        },
        sample,
    ];
    observer.answer_pick(5, &hits);
    assert_eq!(host.take_pick(), Some((5, hits.to_vec())));
    assert!(host.request_bounds(u64::MAX, usize::MAX));
    host.set_outline(Some(0));
    assert_eq!(observer.outline(), Some(0));
    host.set_outline(None);
    assert_eq!(observer.outline(), None);
    assert_eq!(observer.pending_bounds(), Some((u64::MAX, usize::MAX)));
    assert!(observer.pending_pick().is_none());
    assert!(!host.request_pick(1, 2, 3, 4));
    observer.answer_pick(4, &[sample]);
    assert_eq!(host.take_pick(), Some((4, vec![sample])));
    assert!(host.take_pick().is_none());
    assert!(host.read().unwrap().is_some());
    assert!(host.request_pick(0, 0, 10, 10));
    observer.answer_pick(3, &[sample; MAX_HITS + 1]);
    assert_eq!(host.take_pick().unwrap().1.len(), MAX_HITS);
    observer.stop();
    assert!(!host.request_pick(0, 0, 10, 10));
}

#[test]
fn frames_span_multiple_slots_without_partial_delivery() {
    let token = format!("{:032x}", GUID::new().unwrap().to_u128());
    let mut reader = Exchange::open(&token, true).unwrap();
    let mut writer = Exchange::open(&token, false).unwrap();
    let rows = (1..=12000)
        .map(|id| crate::Row {
            id,
            thread: 1,
            parent: 0,
            index: id as u32,
            kind: "Grid".into(),
            name: "a".repeat(128),
            children: 0,
            size: None,
        })
        .collect();
    writer
        .publish(&Batch {
            rows,
            received: 12000,
            ..Default::default()
        })
        .unwrap();
    assert!(reader.read().unwrap().is_none());
    assert!(writer.flush().unwrap());
    let result = reader.read().unwrap().unwrap();
    assert_eq!(result.rows.len(), 12000);
    assert_eq!(result.rows.last().unwrap().id, 12000);
    assert!(!writer.flush().unwrap());
}
