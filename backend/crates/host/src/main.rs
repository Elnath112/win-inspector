mod collectors;
mod outline;
mod rpc;
mod session;
mod targets;

use std::process::ExitCode;

fn main() -> ExitCode {
    // UIA providers are initialized on this worker thread. Keep the same
    // physical coordinate space for initialization, polling and point queries.
    unsafe {
        use windows::Win32::UI::HiDpi::{
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext,
        };
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    match rpc::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Backend error: {error}");
            ExitCode::FAILURE
        }
    }
}
