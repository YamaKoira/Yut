//! Ctrl+C: stop ffmpeg and remove the half-written file, instead of leaving it behind looking like a finished clip.

use std::sync::OnceLock;
use yut::Cancel;

static CANCEL: OnceLock<Cancel> = OnceLock::new();

/// From now on Ctrl+C cancels the run. Pressed again, it ends Yut on the spot.
pub fn watch() -> Cancel {
    let cancel = CANCEL.get_or_init(Cancel::new).clone();
    install();
    cancel
}

/// Runs in the middle of anything, so it only looks at a flag and sets it. False: this was the second time.
fn pressed() -> bool {
    match CANCEL.get() {
        Some(cancel) if !cancel.is_cancelled() => {
            cancel.cancel();
            true
        }
        _ => false,
    }
}

#[cfg(unix)]
fn install() {
    use std::ffi::c_int;
    extern "C" {
        fn signal(signum: c_int, handler: usize) -> usize;
        fn _exit(status: c_int) -> !;
    }
    const SIGINT: c_int = 2;
    extern "C" fn on_signal(_: c_int) {
        if !pressed() {
            // (130: what shells call "ended by Ctrl+C".)
            unsafe { _exit(130) }
        }
    }
    unsafe {
        signal(SIGINT, on_signal as extern "C" fn(c_int) as usize);
    }
}

#[cfg(windows)]
fn install() {
    #[link(name = "kernel32")]
    extern "system" {
        fn SetConsoleCtrlHandler(handler: unsafe extern "system" fn(u32) -> i32, add: i32) -> i32;
    }
    const CTRL_C_EVENT: u32 = 0;
    /// 1 = handled here, 0 = let Windows end the program.
    unsafe extern "system" fn on_event(kind: u32) -> i32 {
        (kind == CTRL_C_EVENT && pressed()) as i32
    }
    unsafe {
        SetConsoleCtrlHandler(on_event, 1);
    }
}

#[cfg(not(any(unix, windows)))]
fn install() {}
