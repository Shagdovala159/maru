//! Now-Playing Music Detection for Maru's auto-worn 2.5D headphones & 112 BPM rhythm:
//! - Primary: WinRT SMTC (`GlobalSystemMediaTransportControlsSessionManager`) + WASAPI
//!   active audio session peak verification (`IAudioMeterInformation::GetPeakValue > 0.0001`),
//!   excluding Maru's own PID and Windows system sounds.
//! - Fallback: curated `assets/music-players.json` Windows process list verified against WASAPI peak.
//! - Hysteresis: `0.8 s` sustain before putting headphones on, `1.8 s` grace period on pauses.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::Foundation::{AsyncStatus, IAsyncOperation};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Win32::Foundation::{CloseHandle, REGDB_E_CLASSNOTREG, S_OK};
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
use windows::Win32::Media::Audio::{
    AudioSessionStateActive, DEVICE_STATE_ACTIVE, IAudioSessionControl2, IAudioSessionManager2,
    IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows::core::{Interface, PWSTR};

/// Embedded single-source fallback music player list (`assets/music-players.json`).
pub const MUSIC_PLAYERS_JSON: &str = include_str!("../../../assets/music-players.json");

pub const MUSIC_SUSTAIN_SECS: f64 = 0.8;
pub const MUSIC_GRACE_SECS: f64 = 1.8;

/// Parses `"windows": ["Foo.exe", ...]` entries from `assets/music-players.json` into lowercase basenames.
pub fn parse_windows_music_players(json: &str) -> HashSet<String> {
    let mut set = HashSet::new();
    let bytes = json.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if let Some(pos) = json[i..].find("\"windows\"") {
            let mut j = i + pos + "\"windows\"".len();
            if let Some(lb) = json[j..].find('[') {
                j += lb + 1;
                if let Some(rb) = json[j..].find(']') {
                    let array_slice = &json[j..j + rb];
                    let mut in_str = false;
                    let mut start = 0;
                    for (idx, ch) in array_slice.char_indices() {
                        if ch == '"' {
                            if !in_str {
                                in_str = true;
                                start = idx + 1;
                            } else {
                                in_str = false;
                                let val = array_slice[start..idx].trim();
                                if !val.is_empty() {
                                    set.insert(val.to_ascii_lowercase());
                                }
                            }
                        }
                    }
                    i = j + rb + 1;
                    continue;
                }
            }
            i = j;
        } else {
            break;
        }
    }
    set
}

pub fn is_fallback_music_exe(exe_basename: &str) -> bool {
    static PLAYERS: OnceLock<HashSet<String>> = OnceLock::new();
    let set = PLAYERS.get_or_init(|| parse_windows_music_players(MUSIC_PLAYERS_JSON));
    set.contains(&exe_basename.to_ascii_lowercase())
}

/// Pure testable sustain (`0.8 s`) + pause-grace (`1.8 s`) hysteresis filter preventing flicker.
#[derive(Debug, Clone, Copy, Default)]
pub struct MusicHysteresis {
    sustained_playing: bool,
    playing_since: Option<f64>,
    last_seen_playing: f64,
}

impl MusicHysteresis {
    pub fn update(&mut self, raw_playing: bool, now: f64) -> bool {
        if raw_playing {
            self.last_seen_playing = now;
            let since = *self.playing_since.get_or_insert(now);
            if now - since >= MUSIC_SUSTAIN_SECS {
                self.sustained_playing = true;
            }
        } else {
            self.playing_since = None;
            if self.sustained_playing && (now - self.last_seen_playing) >= MUSIC_GRACE_SECS {
                self.sustained_playing = false;
            }
        }
        self.sustained_playing
    }

    pub fn reset(&mut self) {
        self.sustained_playing = false;
        self.playing_since = None;
        self.last_seen_playing = 0.0;
    }
}

struct SharedMusicState {
    enabled: AtomicBool,
    sustained_playing: AtomicBool,
    stop_mutex: Mutex<bool>,
    stop_cv: Condvar,
}

/// Non-blocking Windows SMTC + WASAPI music playback watcher.
pub struct MusicWatcher {
    shared: Arc<SharedMusicState>,
    worker: Option<JoinHandle<()>>,
}

impl MusicWatcher {
    pub fn new(enabled: bool) -> Self {
        let shared = Arc::new(SharedMusicState {
            enabled: AtomicBool::new(enabled),
            sustained_playing: AtomicBool::new(false),
            stop_mutex: Mutex::new(false),
            stop_cv: Condvar::new(),
        });
        let worker_shared = Arc::clone(&shared);
        let worker = std::thread::Builder::new()
            .name("maru-music-poll".into())
            .spawn(move || poll_music_loop(worker_shared))
            .ok();
        Self { shared, worker }
    }

    pub fn set_enabled(&self, enabled: bool) {
        let prev = self.shared.enabled.swap(enabled, Ordering::AcqRel);
        if !enabled {
            self.shared
                .sustained_playing
                .store(false, Ordering::Release);
        }
        if enabled != prev {
            self.shared.stop_cv.notify_all();
        }
    }

    pub fn is_music_playing(&self) -> bool {
        self.shared.enabled.load(Ordering::Acquire)
            && self.shared.sustained_playing.load(Ordering::Acquire)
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

impl Drop for MusicWatcher {
    fn drop(&mut self) {
        self.shutdown();
    }
}

struct SmtcPoller {
    unsupported: bool,
    pending: Option<IAsyncOperation<GlobalSystemMediaTransportControlsSessionManager>>,
    manager: Option<GlobalSystemMediaTransportControlsSessionManager>,
}

impl SmtcPoller {
    fn new() -> Self {
        Self {
            unsupported: false,
            pending: None,
            manager: None,
        }
    }

    fn is_playing(&mut self) -> bool {
        if self.unsupported {
            return false;
        }
        if self.manager.is_none() {
            if self.pending.is_none() {
                match GlobalSystemMediaTransportControlsSessionManager::RequestAsync() {
                    Ok(op) => self.pending = Some(op),
                    Err(e) => {
                        if e.code() == REGDB_E_CLASSNOTREG {
                            self.unsupported = true;
                        }
                        return false;
                    }
                }
            }
            if let Some(op) = self.pending.as_ref() {
                match op.Status() {
                    Ok(AsyncStatus::Started) => return false,
                    Ok(AsyncStatus::Completed) => {
                        self.manager = op.GetResults().ok();
                        self.pending = None;
                    }
                    _ => {
                        self.pending = None;
                        return false;
                    }
                }
            }
        }

        let Some(mgr) = self.manager.as_ref() else {
            return false;
        };
        let Ok(sessions) = mgr.GetSessions() else {
            return false;
        };
        let Ok(count) = sessions.Size() else {
            return false;
        };
        for i in 0..count {
            let Ok(session) = sessions.GetAt(i) else {
                continue;
            };
            let Ok(info) = session.GetPlaybackInfo() else {
                continue;
            };
            if let Ok(status) = info.PlaybackStatus()
                && status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing
            {
                return true;
            }
        }
        false
    }
}

fn query_process_exe_basename(pid: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if !ok || len == 0 {
            return None;
        }
        let full = String::from_utf16_lossy(&buf[..len as usize]);
        let base = full
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or(full.as_str())
            .to_string();
        Some(base)
    }
}

fn check_wasapi_music_peak(
    enumerator: &IMMDeviceEnumerator,
    own_pid: u32,
    smtc_playing: bool,
) -> bool {
    unsafe {
        let Ok(collection) = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else {
            return false;
        };
        let Ok(dev_count) = collection.GetCount() else {
            return false;
        };
        for d in 0..dev_count {
            let Ok(device) = collection.Item(d) else {
                continue;
            };
            // Skip muted or zero-volume audio endpoints
            if let Ok(ep_vol) = device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                let muted = ep_vol.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                let level = ep_vol.GetMasterVolumeLevelScalar().unwrap_or(1.0);
                if muted || level <= 0.001 {
                    continue;
                }
            }
            let Ok(mgr) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
                continue;
            };
            let Ok(sessions) = mgr.GetSessionEnumerator() else {
                continue;
            };
            let Ok(count) = sessions.GetCount() else {
                continue;
            };
            let mut own_session_active = false;
            let mut other_session_active = false;
            for i in 0..count {
                let Ok(ctrl) = sessions.GetSession(i) else {
                    continue;
                };
                let Ok(state) = ctrl.GetState() else {
                    continue;
                };
                if state != AudioSessionStateActive {
                    continue;
                }
                let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
                    continue;
                };
                // `IsSystemSoundsSession` returns `S_OK` for system sounds and `S_FALSE` (also `is_ok()`!)
                // for every normal application session — MUST compare strictly against `S_OK`!
                if ctrl2.IsSystemSoundsSession() == S_OK {
                    continue;
                }
                let pid = match ctrl2.GetProcessId() {
                    Ok(p) if p == own_pid => {
                        own_session_active = true;
                        continue;
                    }
                    Ok(p) if p != 0 => p,
                    _ => continue,
                };
                other_session_active = true;
                let is_music_session = smtc_playing
                    || query_process_exe_basename(pid)
                        .as_deref()
                        .is_some_and(is_fallback_music_exe);
                if !is_music_session {
                    continue;
                }
                if let Ok(s_vol) = ctrl.cast::<ISimpleAudioVolume>() {
                    let muted = s_vol.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                    let vol = s_vol.GetMasterVolume().unwrap_or(1.0);
                    if muted || vol <= 0.001 {
                        continue;
                    }
                }
                if let Ok(meter) = ctrl.cast::<IAudioMeterInformation>()
                    && let Ok(peak) = meter.GetPeakValue()
                    && peak > 0.0001
                {
                    return true;
                }
            }

            // Fallback for Windows 11 hardware-offloaded / APO audio drivers where per-session peak
            // meters can stay 0.0 while SMTC reports `Playing` and the unmuted endpoint has real audio.
            if smtc_playing
                && (!own_session_active || other_session_active)
                && let Ok(ep_meter) = device.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None)
                && let Ok(ep_peak) = ep_meter.GetPeakValue()
                && ep_peak > 0.0001
            {
                return true;
            }
        }
        false
    }
}

fn poll_music_loop(shared: Arc<SharedMusicState>) {
    unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            return;
        }

        let own_pid = GetCurrentProcessId();
        let enumerator: Option<IMMDeviceEnumerator> =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok();
        let mut smtc = SmtcPoller::new();
        let mut hysteresis = MusicHysteresis::default();
        let start = Instant::now();

        loop {
            if shared.stop_mutex.lock().map(|s| *s).unwrap_or(true) {
                break;
            }
            if !shared.enabled.load(Ordering::Acquire) {
                hysteresis.reset();
                shared.sustained_playing.store(false, Ordering::Release);
                if let Ok(guard) = shared.stop_mutex.lock() {
                    if *guard {
                        break;
                    }
                    drop(
                        shared
                            .stop_cv
                            .wait_timeout(guard, Duration::from_millis(600)),
                    );
                }
                continue;
            }

            let smtc_playing = smtc.is_playing();
            let raw_playing = if let Some(ref en) = enumerator {
                check_wasapi_music_peak(en, own_pid, smtc_playing)
            } else {
                smtc_playing
            };

            let now = start.elapsed().as_secs_f64();
            let sustained = hysteresis.update(raw_playing, now);
            shared.sustained_playing.store(sustained, Ordering::Release);

            if let Ok(guard) = shared.stop_mutex.lock() {
                if *guard {
                    break;
                }
                drop(
                    shared
                        .stop_cv
                        .wait_timeout(guard, Duration::from_millis(450)),
                );
            }
        }

        drop(smtc);
        drop(enumerator);
        CoUninitialize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn music_players_json_parses_known_windows_players() {
        let parsed = parse_windows_music_players(MUSIC_PLAYERS_JSON);
        assert!(parsed.contains("spotify.exe"));
        assert!(parsed.contains("foobar2000.exe"));
        assert!(parsed.contains("vlc.exe"));
        assert!(parsed.contains("mpv.exe"));
        assert!(is_fallback_music_exe("Spotify.EXE"));
        assert!(!is_fallback_music_exe("notepad.exe"));
    }

    #[test]
    fn music_hysteresis_enforces_sustain_and_grace() {
        let mut h = MusicHysteresis::default();
        assert!(!h.update(true, 1.0));
        assert!(!h.update(true, 1.7));
        assert!(h.update(true, 1.85)); // >= 0.8s sustained!

        // Brief 1.0s silence pause stays playing within 1.8s grace
        assert!(h.update(false, 2.8));
        // Silence exceeding 1.8s turns headphones off cleanly
        assert!(!h.update(false, 3.7));
    }
}
