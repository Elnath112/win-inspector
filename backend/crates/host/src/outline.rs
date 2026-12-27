//! Draw in the collector's physical pixel coordinates. The renderer never
//! supplies a rectangle, window handle or monitor scale.
use std::{sync::mpsc, time::Duration};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
    core::w,
};

pub const CLASS: &str = "WinInspector.SelectionOutline";
#[derive(Clone, Copy, Debug, PartialEq)]
struct Frame {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    color: u32,
}

fn frame([x, y, r, b]: [i32; 4], rgb: u32) -> Option<Frame> {
    let width = r.checked_sub(x)?;
    let height = b.checked_sub(y)?;
    if !(1..=32768).contains(&width) || !(1..=32768).contains(&height) {
        return None;
    }
    let color = rgb.swap_bytes() >> 8;
    Some(Frame {
        x,
        y,
        width,
        height,
        color,
    })
}

#[derive(Default)]
pub struct Outline {
    tx: Option<mpsc::Sender<Option<Frame>>>,
    current: Option<Frame>,
}

impl Outline {
    pub fn clear(&mut self) {
        self.tx = None;
        self.current = None;
    }

    pub fn update(&mut self, bounds: Option<[i32; 4]>, rgb: u32) {
        let next = bounds.and_then(|b| frame(b, rgb));
        if self.current == next {
            return;
        }
        if self.tx.is_none() && next.is_some() {
            let (tx, rx) = mpsc::channel();
            if std::thread::Builder::new()
                .name("selection outline".into())
                .spawn(move || render(rx))
                .is_err()
            {
                return;
            }
            self.tx = Some(tx);
        }
        if self.tx.as_ref().is_some_and(|tx| tx.send(next).is_ok()) {
            self.current = next;
        } else {
            self.tx = None;
            self.current = None;
        }
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
            WM_PAINT => {
                let mut paint = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut paint);
                let color = COLORREF(GetWindowLongW(hwnd, GWL_USERDATA) as u32);
                let brush = CreateSolidBrush(color);
                if !brush.is_invalid() {
                    FillRect(dc, &paint.rcPaint, brush);
                    let _ = DeleteObject(brush.into());
                }
                let _ = EndPaint(hwnd, &paint);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, w, l),
        }
    }
}

// The OS owns the region only after SetWindowRgn succeeds. Build the hole
// before showing the window so a failure can never leave an opaque panel.
fn outline_region(f: Frame) -> Option<HRGN> {
    unsafe {
        let r = CreateRectRgn(0, 0, f.width, f.height);
        if r.is_invalid() {
            return None;
        }
        if f.width > 2 && f.height > 2 {
            let hole = CreateRectRgn(1, 1, f.width - 1, f.height - 1);
            let valid =
                !hole.is_invalid() && CombineRgn(Some(r), Some(r), Some(hole), RGN_DIFF).0 != 0;
            if !hole.is_invalid() {
                let _ = DeleteObject(hole.into());
            }
            if !valid {
                let _ = DeleteObject(r.into());
                return None;
            }
        }
        Some(r)
    }
}
fn place(hwnd: HWND, f: Frame) -> bool {
    let Some(r) = outline_region(f) else {
        return false;
    };
    unsafe {
        if SetWindowRgn(hwnd, Some(r), false) == 0 {
            let _ = DeleteObject(r.into());
            return false;
        }
        SetWindowLongW(hwnd, GWL_USERDATA, f.color as i32);
        if SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            f.x,
            f.y,
            f.width,
            f.height,
            SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER | SWP_NOCOPYBITS,
        )
        .is_err()
        {
            return false;
        }
        // A resized hollow region cannot reuse the old client pixels. Paint
        // all four edges before this thread waits for the next measurement.
        RedrawWindow(Some(hwnd), None, None, RDW_INVALIDATE | RDW_UPDATENOW).as_bool()
    }
}

// This thread owns and pumps the popup even during a slow provider query.
fn render(rx: mpsc::Receiver<Option<Frame>>) {
    unsafe {
        if SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)
            .0
            .is_null()
        {
            return;
        }
        let Ok(module) = GetModuleHandleW(None) else {
            return;
        };
        let name = w!("WinInspector.SelectionOutline");
        let class = WNDCLASSW {
            hInstance: module.into(),
            lpszClassName: name,
            lpfnWndProc: Some(procedure),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            return;
        }
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_TOPMOST,
            name,
            None,
            WS_POPUP | WS_DISABLED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(module.into()),
            None,
        ) else {
            return;
        };
        if SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA).is_ok() {
            let mut visible = false;
            let mut last_above = None;
            let mut last_check = std::time::Instant::now();
            while IsWindow(Some(hwnd)).as_bool() {
                match rx.recv_timeout(Duration::from_millis(32)) {
                    Ok(mut state) => {
                        while let Ok(newer) = rx.try_recv() {
                            state = newer
                        }
                        visible = state.is_some_and(|f| place(hwnd, f));
                        last_above = None;
                        if !visible {
                            let _ = ShowWindow(hwnd, SW_HIDE);
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                }
                // A popup may rise above an unchanged selection, so checking
                // geometry changes alone cannot keep the outline in front.
                if visible && last_check.elapsed() >= Duration::from_millis(150) {
                    last_check = std::time::Instant::now();
                    // Do not continually fight a higher system window band.
                    let above = GetWindow(hwnd, GW_HWNDPREV).ok();
                    if above.is_some() && above != last_above {
                        let _ = SetWindowPos(
                            hwnd,
                            Some(HWND_TOPMOST),
                            0,
                            0,
                            0,
                            0,
                            SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOMOVE | SWP_NOSIZE,
                        );
                    }
                    last_above = above;
                }
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&msg);
                }
            }
        }
        if IsWindow(Some(hwnd)).as_bool() {
            let _ = DestroyWindow(hwnd);
        }
    }
}
#[test]
fn native_region_contains_exactly_the_one_pixel_outline() {
    for (width, height) in [(1, 4), (11, 1), (2, 8), (33, 17), (47, 64)] {
        let r = outline_region(frame([0, 0, width, height], 0).unwrap()).unwrap();
        for x in -1..=width {
            for y in -1..=height {
                let expected = (0..width).contains(&x)
                    && (0..height).contains(&y)
                    && (x == 0 || y == 0 || x == width - 1 || y == height - 1);
                assert_eq!(unsafe { PtInRegion(r, x, y) }.as_bool(), expected);
            }
        }
        unsafe {
            let _ = DeleteObject(r.into());
        }
    }
}
#[test]
fn physical_edges_never_round_to_dips() {
    let f = frame([-2137, 27, -2094, 54], 0x123456).unwrap();
    assert_eq!(
        (f.x, f.y, f.width, f.height, f.color),
        (-2137, 27, 43, 27, 0x563412)
    );
    assert_eq!(frame([7, 9, 8, 22], 0).unwrap().width, 1);
    assert!(frame([0, 0, 0, 1], 0).is_none());
    assert!(frame([i32::MIN, 0, i32::MAX, 1], 0).is_none());
}
