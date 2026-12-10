//! Password Privacy Guard (Red-Line #9):
//! - Synchronous fast-path: `GetGUIThreadInfo` + Win32 `Edit` control `ES_PASSWORD` style
//! - Asynchronous MTA COM worker: `IUIAutomation::GetFocusedElement()->CurrentIsPassword()`
//!   with 200 ms timeouts and strict foreground-window verification (`foreground == GetForegroundWindow()`).

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, CUIAutomation8, IUIAutomation, IUIAutomation2,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GUITHREADINFO, GWL_STYLE, GetClassNameW, GetForegroundWindow, GetGUIThreadInfo,
    GetWindowLongPtrW,
};
use windows::core::Interface;

const ES_PASSWORD: isize = 0x0020;

struct SharedState {
    /// Stores the `HWND` (as `isize`) that currently owns a UIA password-focused element.
    password_hwnd: AtomicIsize,
    enabled: AtomicBool,
    stop_mutex: Mutex<bool>,
    stop_cv: Condvar,
}

/// Non-blocking Windows password-field focus detector upholding Red-Line #9.
pub struct PasswordFocusWatcher {
    shared: Arc<SharedState>,
    worker: Option<JoinHandle<()>>,
}

impl Default for PasswordFocusWatcher {
    fn default() -> Self {
        Self::new(true)
    }
}

impl PasswordFocusWatcher {
    pub fn new(enabled: bool) -> Self {
        let shared = Arc::new(SharedState {
            password_hwnd: AtomicIsize::new(0),
            enabled: AtomicBool::new(enabled),
            stop_mutex: Mutex::new(false),
            stop_cv: Condvar::new(),
        });
        let worker_shared = Arc::clone(&shared);
        let worker = std::thread::Builder::new()
            .name("maru-password-uia".into())
            .spawn(move || poll_uia_loop(worker_shared))
            .ok();
        Self { shared, worker }
    }

    pub fn set_enabled(&self, enabled: bool) {
        let prev = self.shared.enabled.swap(enabled, Ordering::AcqRel);
        if !enabled {
            self.shared.password_hwnd.store(0, Ordering::Release);
        }
        if enabled != prev {
            self.shared.stop_cv.notify_all();
        }
    }

    /// Fast, non-blocking check suitable for every input event and animation frame.
    pub fn is_password_focused(&self) -> bool {
        if !self.shared.enabled.load(Ordering::Acquire) {
            return false;
        }
        unsafe {
            // Fast synchronous path for classic Win32 `Edit` password boxes.
            let mut info = GUITHREADINFO {
                cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            if GetGUIThreadInfo(0, &mut info).is_ok() && !info.hwndFocus.0.is_null() {
                let mut cls = [0u16; 32];
                let len = GetClassNameW(info.hwndFocus, &mut cls) as usize;
                if len == 4
                    && cls[..4]
                        .iter()
                        .zip("edit".encode_utf16())
                        .all(|(&a, b)| a.to_ascii_lowercase() == b)
                {
                    let style = GetWindowLongPtrW(info.hwndFocus, GWL_STYLE);
                    return (style & ES_PASSWORD) != 0;
                }
            }

            // Asynchronous UIA result verified against the CURRENT foreground window (Red-Line #9).
            let cached = self.shared.password_hwnd.load(Ordering::Acquire);
            if cached == 0 {
                return false;
            }
            let fg = GetForegroundWindow();
            !fg.0.is_null() && (fg.0 as isize) == cached
        }
    }

    pub fn shutdown(&mut self) {
        if let Ok(mut stop) = self.shared.stop_mutex.lock() {
            *stop = true;
        }
        self.shared.stop_cv.notify_all();
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for PasswordFocusWatcher {
    fn drop(&mut self) {
        self.shutdown();
    }
}

trait AsciiLowerU16 {
    fn to_ascii_lowercase(self) -> u16;
}

impl AsciiLowerU16 for u16 {
    #[inline]
    fn to_ascii_lowercase(self) -> u16 {
        if (b'A' as u16..=b'Z' as u16).contains(&self) {
            self + 32
        } else {
            self
        }
    }
}

fn poll_uia_loop(shared: Arc<SharedState>) {
    unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            return;
        }

        let automation: Option<IUIAutomation> =
            CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)
                .or_else(|_| CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER))
                .ok();

        if let Some(auto) = automation {
            // Cap UIA provider latency to 200 ms so hung apps never stall the watcher.
            if let Ok(timed) = auto.cast::<IUIAutomation2>() {
                let _ = timed.SetConnectionTimeout(200);
                let _ = timed.SetTransactionTimeout(200);
            }

            loop {
                if shared.stop_mutex.lock().map(|s| *s).unwrap_or(true) {
                    break;
                }

                if !shared.enabled.load(Ordering::Acquire) {
                    shared.password_hwnd.store(0, Ordering::Release);
                    if let Ok(guard) = shared.stop_mutex.lock() {
                        if *guard {
                            break;
                        }
                        drop(
                            shared
                                .stop_cv
                                .wait_timeout(guard, Duration::from_millis(500)),
                        );
                    }
                    continue;
                }

                let fg = GetForegroundWindow();
                let mut is_pw = false;
                if !fg.0.is_null()
                    && let Ok(focused) = auto.GetFocusedElement()
                    && let Ok(flag) = focused.CurrentIsPassword()
                {
                    is_pw = flag.as_bool();
                }

                // Re-verify foreground window after the COM round-trip (Red-Line #9).
                let verified = if is_pw && !fg.0.is_null() && fg == GetForegroundWindow() {
                    fg.0 as isize
                } else {
                    0
                };
                shared.password_hwnd.store(verified, Ordering::Release);

                if let Ok(guard) = shared.stop_mutex.lock() {
                    if *guard {
                        break;
                    }
                    drop(
                        shared
                            .stop_cv
                            .wait_timeout(guard, Duration::from_millis(140)),
                    );
                }
            }
            drop(auto);
        }

        CoUninitialize();
    }
}
