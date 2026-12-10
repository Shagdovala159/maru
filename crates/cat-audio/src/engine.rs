//! Lazy `cpal` playback supervisor with lock-free `rtrb` command delivery,
//! 1.8 s idle audio device auto-release, and transient failure retry backoff (Red-Line #10).

use crate::dsp::{
    AudioCommand, AudioConfig, AudioMixer, PurrMode, SCROLL_RATE_LIMIT_SECS, SoundBank,
    SwitchProfile, purr_target_level, volume_gain,
};
#[cfg(feature = "playback")]
use crate::lifecycle::{LifecycleAction, StreamLifecycle};
use rtrb::{Producer, RingBuffer};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
#[cfg(feature = "playback")]
use std::time::Duration;
use std::time::Instant;

#[cfg(feature = "playback")]
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
#[cfg(feature = "playback")]
use cpal::{FromSample, SampleFormat, SizedSample, Stream, StreamConfig};

const RING_CAPACITY: usize = 128;

struct SharedControl {
    epoch: Instant,
    wake_mutex: Mutex<WakeState>,
    wake_cv: Condvar,
    /// Monotonic milliseconds since `epoch` of the most recent active audio frame or trigger.
    last_active_ms: AtomicU64,
    /// Updated directly by the real-time audio callback (true while any voice or purr renders).
    callback_active: AtomicBool,
    /// Set by `cpal` error callback when the OS endpoint disconnects or invalidates.
    stream_errored: AtomicBool,
    /// Set when purring wants continuous playback (so supervisor keeps stream open).
    purr_active: AtomicBool,
    /// Holds `AudioMixer` (with live `rtrb::Consumer`) whenever the `cpal::Stream` is dormant.
    mixer_slot: Mutex<Option<AudioMixer>>,
}

struct WakeState {
    stop: bool,
    pending_wake: bool,
}

impl SharedControl {
    #[cfg(feature = "playback")]
    fn now_secs(&self) -> f64 {
        self.epoch.elapsed().as_secs_f64()
    }

    fn now_ms(&self) -> u64 {
        self.epoch.elapsed().as_millis().min(u64::MAX as u128) as u64
    }

    fn mark_active(&self) {
        self.last_active_ms.store(self.now_ms(), Ordering::Release);
    }
}

/// Real-time procedural audio engine for Maru Desktop.
///
/// Lazy by design: creates zero background threads and opens zero OS audio handles until the
/// first sound or purr actually becomes active, and releases the OS audio device automatically
/// after 1.8 seconds of silence.
pub struct AudioEngine {
    cfg: AudioConfig,
    bank: SoundBank,
    producer: Producer<AudioCommand>,
    shared: Arc<SharedControl>,
    worker: Option<JoinHandle<()>>,
    last_purr_target: f32,
    last_scroll_sound_time: f64,
}

impl AudioEngine {
    pub fn new(cfg: AudioConfig) -> Self {
        let (producer, consumer) = RingBuffer::new(RING_CAPACITY);
        let mut bank = SoundBank::new();
        bank.set_profile(cfg.switch_profile);

        let shared = Arc::new(SharedControl {
            epoch: Instant::now(),
            wake_mutex: Mutex::new(WakeState {
                stop: false,
                pending_wake: false,
            }),
            wake_cv: Condvar::new(),
            last_active_ms: AtomicU64::new(0),
            callback_active: AtomicBool::new(false),
            stream_errored: AtomicBool::new(false),
            purr_active: AtomicBool::new(false),
            mixer_slot: Mutex::new(Some(AudioMixer::new(consumer))),
        });

        Self {
            cfg,
            bank,
            producer,
            shared,
            worker: None,
            last_purr_target: 0.0,
            last_scroll_sound_time: -10.0,
        }
    }

    pub fn config(&self) -> AudioConfig {
        self.cfg
    }

    /// Updates switch, mouse, scroll, and purr preferences (cheap when unchanged).
    pub fn configure(&mut self, cfg: AudioConfig) {
        let prev = self.cfg;
        self.cfg = cfg;
        if cfg.switch_profile != prev.switch_profile {
            self.bank.set_profile(cfg.switch_profile);
        }

        if cfg.purr_mode != prev.purr_mode || cfg.purr_volume != prev.purr_volume {
            if cfg.purr_mode == PurrMode::Off {
                self.last_purr_target = 0.0;
            }
            let target = if cfg.purr_mode == PurrMode::Off {
                0.0
            } else {
                self.last_purr_target
            };
            let gain = volume_gain(cfg.purr_volume);
            let want = target > 1e-4 && gain > 1e-5;
            self.shared.purr_active.store(want, Ordering::Release);
            let _ = self.producer.push(AudioCommand::SetPurr { target, gain });
            if want {
                self.wake_audio();
            }
        }
    }

    /// Plays a keyboard press sound if enabled.
    pub fn key_down(&mut self, wide: bool) {
        self.play_key(true, wide, None);
    }

    /// Plays a keyboard press sound, using a keyboard-mapped pentatonic note when `SwitchProfile::Piano` is active.
    pub fn key_down_pitched(&mut self, wide: bool, note_index: Option<usize>) {
        self.play_key(true, wide, note_index);
    }

    /// Plays a keyboard release sound unless `silent == true` (Red-Line #8 stuck-key safety).
    pub fn key_up(&mut self, wide: bool, silent: bool) {
        if silent {
            return;
        }
        self.play_key(false, wide, None);
    }

    fn play_key(&mut self, down: bool, wide: bool, note_index: Option<usize>) {
        if self.cfg.switch_profile == SwitchProfile::Off {
            return;
        }
        let gain = volume_gain(self.cfg.key_volume);
        if gain <= 0.0 {
            return;
        }
        let clip = if down
            && self.cfg.switch_profile == SwitchProfile::Piano
            && let Some(idx) = note_index
        {
            self.bank.pick_piano_note(idx)
        } else {
            self.bank.pick_key(down, wide)
        };
        let Some(clip) = clip else {
            return;
        };
        if self
            .producer
            .push(AudioCommand::TriggerClip {
                clip,
                gain,
                delay_ms: 0,
            })
            .is_ok()
        {
            self.wake_audio();
        }
    }

    /// Plays an optional Omron/Kailh mouse micro-switch click unless `silent == true`.
    pub fn mouse_click(&mut self, down: bool, silent: bool) {
        if silent || !self.cfg.mouse_click_sound {
            return;
        }
        let gain = volume_gain(self.cfg.mouse_volume);
        if gain <= 0.0 {
            return;
        }
        let clip = self.bank.pick_mouse_click(down);
        if self
            .producer
            .push(AudioCommand::TriggerClip {
                clip,
                gain,
                delay_ms: 0,
            })
            .is_ok()
        {
            self.wake_audio();
        }
    }

    /// Plays an optional subtle scroll-wheel detent tick, rate-limited to `>= 22 ms`.
    pub fn scroll_tick(&mut self, delta_notches: f32, now: f64) {
        if !self.cfg.scroll_tick_sound || delta_notches.abs() < 1e-4 {
            return;
        }
        if now - self.last_scroll_sound_time < SCROLL_RATE_LIMIT_SECS {
            return;
        }
        let gain = volume_gain(self.cfg.mouse_volume);
        if gain <= 0.0 {
            return;
        }
        self.last_scroll_sound_time = now;
        let clip = self.bank.pick_scroll_tick(delta_notches > 0.0);
        if self
            .producer
            .push(AudioCommand::TriggerClip {
                clip,
                gain,
                delay_ms: 0,
            })
            .is_ok()
        {
            self.wake_audio();
        }
    }

    /// Drives the continuous purr envelope from Maru's live emotional state (Red-Line #10 veto).
    #[allow(clippy::too_many_arguments)]
    pub fn update_purr_mood(
        &mut self,
        pet_intensity: f32,
        sleepiness: f32,
        lie_intensity: f32,
        anger_intensity: f32,
        dizzy_intensity: f32,
        scruff_dizzy_intensity: f32,
        visible: bool,
    ) {
        let target = purr_target_level(
            self.cfg.purr_mode,
            pet_intensity,
            sleepiness,
            lie_intensity,
            anger_intensity,
            dizzy_intensity,
            scruff_dizzy_intensity,
            visible,
        );
        if (target - self.last_purr_target).abs() < 1e-3 {
            return;
        }
        self.last_purr_target = target;
        let gain = volume_gain(self.cfg.purr_volume);
        let want = target > 1e-4 && gain > 1e-5;
        self.shared.purr_active.store(want, Ordering::Release);
        let _ = self.producer.push(AudioCommand::SetPurr { target, gain });
        if want {
            self.wake_audio();
        }
    }

    /// Immediately fades purring to zero (e.g. when Maru is hidden or quitting).
    pub fn silence_purr(&mut self) {
        if self.last_purr_target == 0.0 && !self.shared.purr_active.load(Ordering::Acquire) {
            return;
        }
        self.last_purr_target = 0.0;
        self.shared.purr_active.store(false, Ordering::Release);
        let gain = volume_gain(self.cfg.purr_volume);
        let _ = self
            .producer
            .push(AudioCommand::SetPurr { target: 0.0, gain });
    }

    /// Plays a sample-accurate key preview in Settings (key-down + 90 ms key-up, or a gentle
    /// C5–E5–G5 arpeggio when `SwitchProfile::Piano` is active).
    pub fn preview_switch(&mut self) {
        if self.cfg.switch_profile == SwitchProfile::Off {
            return;
        }
        let gain = volume_gain(self.cfg.key_volume.max(35));
        if self.cfg.switch_profile == SwitchProfile::Piano {
            for (note_idx, delay_ms) in [(5usize, 0u32), (7, 85), (8, 170)] {
                if let Some(clip) = self.bank.pick_piano_note(note_idx) {
                    let _ = self.producer.push(AudioCommand::TriggerClip {
                        clip,
                        gain,
                        delay_ms,
                    });
                }
            }
            self.wake_audio();
            return;
        }
        let Some(down_clip) = self.bank.pick_key(true, false) else {
            return;
        };
        let up_clip = self.bank.pick_key(false, false);
        let _ = self.producer.push(AudioCommand::TriggerClip {
            clip: down_clip,
            gain,
            delay_ms: 0,
        });
        if let Some(clip) = up_clip {
            let _ = self.producer.push(AudioCommand::TriggerClip {
                clip,
                gain,
                delay_ms: 90,
            });
        }
        self.wake_audio();
    }

    /// Plays a sample-accurate mouse-down + 75 ms mouse-up click preview in Settings.
    pub fn preview_mouse_click(&mut self) {
        let gain = volume_gain(self.cfg.mouse_volume.max(40));
        let down_clip = self.bank.pick_mouse_click(true);
        let up_clip = self.bank.pick_mouse_click(false);
        let _ = self.producer.push(AudioCommand::TriggerClip {
            clip: down_clip,
            gain,
            delay_ms: 0,
        });
        let _ = self.producer.push(AudioCommand::TriggerClip {
            clip: up_clip,
            gain,
            delay_ms: 75,
        });
        self.wake_audio();
    }

    /// Plays a one-shot scroll detent tick preview in Settings.
    pub fn preview_scroll_tick(&mut self) {
        let gain = volume_gain(self.cfg.mouse_volume.max(40));
        let clip = self.bank.pick_scroll_tick(true);
        if self
            .producer
            .push(AudioCommand::TriggerClip {
                clip,
                gain,
                delay_ms: 0,
            })
            .is_ok()
        {
            self.wake_audio();
        }
    }

    /// Plays a 1.8 s cat purr preview in Settings.
    pub fn preview_purr(&mut self) {
        let gain = volume_gain(self.cfg.purr_volume.max(45));
        if self
            .producer
            .push(AudioCommand::TriggerPurrPreview { gain })
            .is_ok()
        {
            self.wake_audio();
        }
    }

    /// Cleanly stops the background audio supervisor thread and releases the OS stream.
    pub fn shutdown(&mut self) {
        if let Ok(mut state) = self.shared.wake_mutex.lock() {
            state.stop = true;
        }
        self.shared.wake_cv.notify_all();
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }

    fn wake_audio(&mut self) {
        self.shared.mark_active();
        #[cfg(feature = "playback")]
        {
            if self.worker.is_none() {
                let shared = Arc::clone(&self.shared);
                if let Ok(handle) = std::thread::Builder::new()
                    .name("maru-audio".into())
                    .spawn(move || supervisor_loop(shared))
                {
                    self.worker = Some(handle);
                }
            }
        }
        if let Ok(mut state) = self.shared.wake_mutex.lock() {
            if state.stop {
                return;
            }
            state.pending_wake = true;
        }
        self.shared.wake_cv.notify_all();
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(feature = "playback")]
struct MixerLoan {
    mixer: Option<AudioMixer>,
    shared: Arc<SharedControl>,
}

#[cfg(feature = "playback")]
impl Drop for MixerLoan {
    fn drop(&mut self) {
        self.shared.callback_active.store(false, Ordering::Release);
        if let Some(mixer) = self.mixer.take()
            && let Ok(mut slot) = self.shared.mixer_slot.lock()
        {
            *slot = Some(mixer);
        }
    }
}

#[cfg(feature = "playback")]
fn open_default_output_stream(shared: &Arc<SharedControl>) -> Option<Stream> {
    let mixer = shared.mixer_slot.lock().ok()?.take()?;
    let host = cpal::default_host();
    let Some(device) = host.default_output_device() else {
        if let Ok(mut slot) = shared.mixer_slot.lock() {
            *slot = Some(mixer);
        }
        return None;
    };
    let Ok(supported) = device.default_output_config() else {
        if let Ok(mut slot) = shared.mixer_slot.lock() {
            *slot = Some(mixer);
        }
        return None;
    };

    let sample_format = supported.sample_format();
    let config: StreamConfig = supported.into();
    let loan = MixerLoan {
        mixer: Some(mixer),
        shared: Arc::clone(shared),
    };

    let stream = match sample_format {
        SampleFormat::F32 => build_stream::<f32>(&device, &config, loan, Arc::clone(shared)),
        SampleFormat::I16 => build_stream::<i16>(&device, &config, loan, Arc::clone(shared)),
        SampleFormat::U16 => build_stream::<u16>(&device, &config, loan, Arc::clone(shared)),
        SampleFormat::I32 => build_stream::<i32>(&device, &config, loan, Arc::clone(shared)),
        SampleFormat::F64 => build_stream::<f64>(&device, &config, loan, Arc::clone(shared)),
        _ => None,
    }?;

    if stream.play().is_err() {
        drop(stream);
        return None;
    }
    Some(stream)
}

#[cfg(feature = "playback")]
fn build_stream<T>(
    device: &cpal::Device,
    config: &StreamConfig,
    mut loan: MixerLoan,
    err_shared: Arc<SharedControl>,
) -> Option<Stream>
where
    T: SizedSample + FromSample<f32>,
{
    let channels = config.channels as usize;
    let sample_rate = config.sample_rate.0;
    let err_flag = Arc::clone(&err_shared);

    device
        .build_output_stream(
            config,
            move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
                let Some(mixer) = loan.mixer.as_mut() else {
                    for s in data.iter_mut() {
                        *s = T::from_sample(0.0_f32);
                    }
                    return;
                };
                let active = mixer.render_interleaved(data, channels, sample_rate, T::from_sample);
                loan.shared.callback_active.store(active, Ordering::Release);
                if active {
                    loan.shared.mark_active();
                }
            },
            move |_err| {
                err_flag.stream_errored.store(true, Ordering::Release);
            },
            Some(Duration::from_millis(500)),
        )
        .ok()
}

#[cfg(feature = "playback")]
fn supervisor_loop(shared: Arc<SharedControl>) {
    let mut lifecycle = StreamLifecycle::new();
    let mut active_stream: Option<Stream> = None;

    loop {
        if shared.wake_mutex.lock().map(|s| s.stop).unwrap_or(true) {
            break;
        }

        let now = shared.now_secs();

        // Handle mid-stream endpoint error (headphones unplugged / audio device switch).
        if active_stream.is_some() && shared.stream_errored.swap(false, Ordering::AcqRel) {
            drop(active_stream.take());
            if let Ok(mut slot) = shared.mixer_slot.lock()
                && let Some(mixer) = slot.as_mut()
            {
                mixer.drain_commands();
                mixer.clear_voices();
            }
            let backoff = lifecycle.on_stream_error(now);
            wait_or_stop(&shared, Duration::from_secs_f64(backoff));
            continue;
        }

        let now_ms = shared.now_ms();
        let last_ms = shared.last_active_ms.load(Ordering::Acquire);
        let freshly_woken = now_ms.saturating_sub(last_ms) < 120;
        let has_pending_wake = shared
            .wake_mutex
            .lock()
            .map(|s| s.pending_wake)
            .unwrap_or(false);
        let has_activity = shared.callback_active.load(Ordering::Acquire)
            || freshly_woken
            || has_pending_wake
            || shared.purr_active.load(Ordering::Acquire);

        match lifecycle.evaluate(now, has_activity) {
            LifecycleAction::OpenStream => {
                if let Ok(mut state) = shared.wake_mutex.lock() {
                    state.pending_wake = false;
                }
                shared.stream_errored.store(false, Ordering::Release);
                if let Some(stream) = open_default_output_stream(&shared) {
                    active_stream = Some(stream);
                    lifecycle.on_open_succeeded(now);
                    shared.mark_active();
                } else {
                    // Drop stale queued keystrokes on transient open failure & retry after backoff.
                    if let Ok(mut slot) = shared.mixer_slot.lock()
                        && let Some(mixer) = slot.as_mut()
                    {
                        mixer.drain_commands();
                        mixer.clear_voices();
                    }
                    let backoff = lifecycle.on_open_failed(now);
                    wait_or_stop(&shared, Duration::from_secs_f64(backoff));
                }
            }
            LifecycleAction::CloseStream => {
                drop(active_stream.take());
            }
            LifecycleAction::None => {
                if active_stream.is_some() {
                    if let Ok(mut state) = shared.wake_mutex.lock() {
                        state.pending_wake = false;
                    }
                    wait_or_stop(&shared, Duration::from_millis(80));
                } else {
                    // Park completely with 0% CPU until the next wake event or stop signal!
                    let Ok(state) = shared.wake_mutex.lock() else {
                        break;
                    };
                    if state.stop {
                        break;
                    }
                    if !state.pending_wake {
                        drop(shared.wake_cv.wait(state));
                    }
                }
            }
        }
    }

    drop(active_stream.take());
    lifecycle.on_closed();
}

#[cfg(feature = "playback")]
fn wait_or_stop(shared: &SharedControl, duration: Duration) {
    if let Ok(state) = shared.wake_mutex.lock()
        && !state.stop
    {
        drop(shared.wake_cv.wait_timeout(state, duration));
    }
}
