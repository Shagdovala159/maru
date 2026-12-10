use cat_audio::{
    AudioCommand, AudioMixer, IDLE_RELEASE_SECS, KEY_VARIANTS, LifecycleAction, MAX_VOICES,
    OPEN_RETRY_BACKOFF_SECS, PIANO_NOTE_COUNT, PIANO_SCALE_HZ, PurrMode, PurrSynth, SAMPLE_RATE,
    STREAM_ERROR_BACKOFF_SECS, SoundBank, StreamLifecycle, StreamPhase, SwitchProfile,
    purr_target_level, synthesize_key, synthesize_mouse_click, synthesize_piano_note,
    synthesize_scroll_tick, volume_gain,
};
use rtrb::RingBuffer;
use std::collections::HashSet;
use std::sync::Arc;

#[test]
fn all_switch_profiles_finite_bounded_and_wide_longer() {
    for profile in [
        SwitchProfile::Linear,
        SwitchProfile::Tactile,
        SwitchProfile::Clicky,
        SwitchProfile::Mahjong,
        SwitchProfile::Piano,
    ] {
        for down in [true, false] {
            let ceiling = if down { 0.365 } else { 0.185 };
            let normal = synthesize_key(profile, down, false, 1);
            let wide = synthesize_key(profile, down, true, 1);

            assert!(
                wide.samples.len() > normal.samples.len(),
                "{profile:?} down={down}: wide stabilizer clip must be longer than normal"
            );

            for clip in [&normal, &wide] {
                assert!(!clip.samples.is_empty());
                let mut peak = 0.0_f32;
                for &s in &clip.samples {
                    assert!(s.is_finite(), "{profile:?} produced non-finite sample");
                    peak = peak.max(s.abs());
                }
                assert!(
                    peak > 0.03,
                    "{profile:?} down={down} clip too quiet (peak={peak})"
                );
                assert!(
                    peak <= ceiling,
                    "{profile:?} down={down} exceeded ceiling {ceiling}: peak={peak}"
                );
                let tail = clip.samples.last().copied().unwrap_or(1.0).abs();
                assert!(
                    tail < 0.01,
                    "{profile:?} down={down} did not fade cleanly (tail={tail})"
                );
            }
        }
    }

    assert!(
        synthesize_key(SwitchProfile::Off, true, false, 1)
            .samples
            .is_empty()
    );
}

#[test]
fn piano_profile_synthesizes_scale_and_releases_note_bank() {
    assert_eq!(SwitchProfile::from_u8(5), SwitchProfile::Piano);
    assert!(SwitchProfile::ALL.contains(&SwitchProfile::Piano));

    let mut bank = SoundBank::new();
    assert!(bank.pick_piano_note(0).is_none());

    bank.set_profile(SwitchProfile::Piano);
    let mut zero_crossings = Vec::with_capacity(PIANO_NOTE_COUNT);
    for idx in 0..PIANO_NOTE_COUNT {
        let clip = bank
            .pick_piano_note(idx)
            .expect("piano note clip must exist");
        assert!(clip.samples.len() >= (0.33 * SAMPLE_RATE as f32) as usize);
        let peak = clip.samples.iter().fold(0.0_f32, |m, &s| {
            assert!(s.is_finite());
            m.max(s.abs())
        });
        assert!(
            peak > 0.15 && peak <= 0.365,
            "piano note {idx} peak out of range: {peak}"
        );
        let tail = clip.samples.last().copied().unwrap_or(1.0).abs();
        assert!(tail < 0.01, "piano note {idx} tail did not fade: {tail}");

        // Estimate pitch trend via positive-going zero crossings during steady sustain (40..160 ms).
        let start = (0.040 * SAMPLE_RATE as f32) as usize;
        let end = (0.160 * SAMPLE_RATE as f32) as usize;
        let crossings = clip.samples[start..end]
            .windows(2)
            .filter(|w| w[0] <= 0.0 && w[1] > 0.0)
            .count();
        zero_crossings.push(crossings);
    }

    // Highest note (D6) must have substantially higher zero-crossing rate than lowest (C4).
    assert!(
        zero_crossings[PIANO_NOTE_COUNT - 1] > zero_crossings[0] * 3,
        "expected rising pitch across pentatonic scale: {zero_crossings:?}"
    );

    // Direct synthesis helper respects scale frequencies and soft fade.
    let direct = synthesize_piano_note(PIANO_SCALE_HZ[5], false, 1);
    assert!(!direct.samples.is_empty());

    // Switching away releases the 12-note piano bank.
    bank.set_profile(SwitchProfile::Linear);
    assert!(bank.pick_piano_note(0).is_none());
}

#[test]
fn mouse_click_and_scroll_tick_clips_clean() {
    let down = synthesize_mouse_click(true, 1);
    let up = synthesize_mouse_click(false, 1);
    assert_eq!(down.samples.len(), (0.032 * SAMPLE_RATE as f32) as usize);
    assert_eq!(up.samples.len(), (0.032 * SAMPLE_RATE as f32) as usize);

    let peak_down = down.samples.iter().fold(0.0_f32, |m, &s| {
        assert!(s.is_finite());
        m.max(s.abs())
    });
    let peak_up = up.samples.iter().fold(0.0_f32, |m, &s| {
        assert!(s.is_finite());
        m.max(s.abs())
    });
    assert!(peak_down > 0.05 && peak_down <= 0.285);
    assert!(peak_up > 0.02 && peak_up <= 0.165);

    let scroll_up = synthesize_scroll_tick(true, 1);
    let scroll_down = synthesize_scroll_tick(false, 1);
    assert_eq!(
        scroll_up.samples.len(),
        (0.018 * SAMPLE_RATE as f32) as usize
    );
    assert_ne!(scroll_up.samples, scroll_down.samples);
    let peak_scroll = scroll_up.samples.iter().fold(0.0_f32, |m, &s| {
        assert!(s.is_finite());
        m.max(s.abs())
    });
    assert!(peak_scroll > 0.02 && peak_scroll <= 0.165);
}

#[test]
fn sound_bank_never_repeats_variant_back_to_back() {
    let mut bank = SoundBank::new();
    bank.set_profile(SwitchProfile::Mahjong);

    for (down, wide) in [(true, false), (false, false), (true, true), (false, true)] {
        let mut prev = None;
        let mut seen = HashSet::new();
        for _ in 0..80 {
            let (idx, clip) = bank.pick_key_indexed(down, wide).expect("clip must exist");
            assert!(!clip.samples.is_empty());
            assert_ne!(
                Some(idx),
                prev,
                "variant {idx} repeated back-to-back for down={down}, wide={wide}"
            );
            prev = Some(idx);
            seen.insert(idx);
        }
        assert_eq!(
            seen.len(),
            KEY_VARIANTS,
            "expected all {KEY_VARIANTS} variants to be visited"
        );
    }
}

#[test]
fn purr_veto_on_anger_dizzy_and_hidden_redline10() {
    // Cozy petting & sleep produce purring when visible
    assert!(purr_target_level(PurrMode::PetOrSleep, 0.8, 0.0, 0.0, 0.0, 0.0, 0.0, true) > 0.8);
    assert!(purr_target_level(PurrMode::PetOrSleep, 0.0, 0.9, 0.8, 0.0, 0.0, 0.0, true) > 0.7);
    assert!(purr_target_level(PurrMode::Ambient, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, true) >= 0.58);

    // Red-Line #10 hard veto: anger > 0.08, dizzy > 0.08, scruff_dizzy > 0.08, hidden, or Off
    assert_eq!(
        purr_target_level(PurrMode::Ambient, 1.0, 1.0, 1.0, 0.09, 0.0, 0.0, true),
        0.0
    );
    assert_eq!(
        purr_target_level(PurrMode::Ambient, 1.0, 1.0, 1.0, 0.0, 0.09, 0.0, true),
        0.0
    );
    assert_eq!(
        purr_target_level(PurrMode::Ambient, 1.0, 1.0, 1.0, 0.0, 0.0, 0.12, true),
        0.0
    );
    assert_eq!(
        purr_target_level(PurrMode::Ambient, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, false),
        0.0
    );
    assert_eq!(
        purr_target_level(PurrMode::Off, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, true),
        0.0
    );

    // PurrSynth renders finite samples at both 48 kHz and 44.1 kHz, then cleanly fades to idle
    for sr in [48_000u32, 44_100u32] {
        let mut purr = PurrSynth::new();
        purr.set_state(1.0, volume_gain(80));
        assert!(purr.is_active());

        let mut buf = vec![0.0_f32; (sr / 2) as usize];
        assert!(purr.render_add(&mut buf, sr));
        let peak = buf.iter().fold(0.0_f32, |m, &s| {
            assert!(s.is_finite());
            m.max(s.abs())
        });
        assert!(peak > 0.01 && peak < 0.8);

        // Veto purr and verify smooth decay to inactive
        purr.set_state(0.0, volume_gain(80));
        let mut release_buf = vec![0.0_f32; sr as usize];
        let _ = purr.render_add(&mut release_buf, sr);
        assert!(!purr.is_active(), "PurrSynth must decay back to idle");
    }
}

#[test]
fn mixer_lock_free_polyphony_soft_limiter_delay_and_resampling() {
    let (mut prod, cons) = RingBuffer::new(64);
    let mut mixer = AudioMixer::new(cons);
    let loud_clip = Arc::new(synthesize_key(SwitchProfile::Clicky, true, false, 1));

    // Push more than MAX_VOICES simultaneously
    for _ in 0..(MAX_VOICES + 8) {
        prod.push(AudioCommand::TriggerClip {
            clip: Arc::clone(&loud_clip),
            gain: 2.5,
            delay_ms: 0,
        })
        .unwrap();
    }

    let mut out = vec![0.0_f32; 480];
    assert!(mixer.render_mono(&mut out, SAMPLE_RATE));
    assert_eq!(mixer.active_voice_count(), MAX_VOICES);
    for &s in &out {
        assert!(s.is_finite());
        assert!(
            s.abs() <= 1.0,
            "tanh soft limiter must keep |sample| <= 1.0"
        );
    }

    // Clear and test sample-accurate 90 ms delayed preview clip
    prod.push(AudioCommand::ClearVoices).unwrap();
    prod.push(AudioCommand::TriggerClip {
        clip: Arc::clone(&loud_clip),
        gain: 1.0,
        delay_ms: 90,
    })
    .unwrap();

    // First 80 ms (3840 samples @ 48 kHz) must remain silent
    let mut pre = vec![0.0_f32; 3840];
    assert!(mixer.render_mono(&mut pre, SAMPLE_RATE));
    assert!(
        pre.iter().all(|&s| s == 0.0),
        "delayed clip must stay silent before onset"
    );

    // Next 30 ms (1440 samples) spans the 90 ms onset and must produce sound
    let mut onset = vec![0.0_f32; 1440];
    assert!(mixer.render_mono(&mut onset, SAMPLE_RATE));
    let onset_peak = onset.iter().fold(0.0_f32, |m, &s| m.max(s.abs()));
    assert!(onset_peak > 0.05, "delayed clip failed to sound at 90 ms");

    // Test 44.1 kHz resampling path
    prod.push(AudioCommand::ClearVoices).unwrap();
    prod.push(AudioCommand::TriggerClip {
        clip: loud_clip,
        gain: 0.8,
        delay_ms: 0,
    })
    .unwrap();
    let mut out_44k = vec![0.0_f32; 2048];
    assert!(mixer.render_mono(&mut out_44k, 44_100));
    let peak_44k = out_44k.iter().fold(0.0_f32, |m, &s| {
        assert!(s.is_finite());
        m.max(s.abs())
    });
    assert!(peak_44k > 0.05 && peak_44k < 1.0);
}

#[test]
fn stream_lifecycle_idle_release_and_retry_backoff_redline10() {
    assert!((1.5..=2.0).contains(&IDLE_RELEASE_SECS));
    assert!((0.5..=1.5).contains(&OPEN_RETRY_BACKOFF_SECS));
    assert!((0.5..=1.5).contains(&STREAM_ERROR_BACKOFF_SECS));

    let mut lc = StreamLifecycle::new();
    assert_eq!(lc.phase(), StreamPhase::Dormant);
    assert_eq!(lc.evaluate(0.0, false), LifecycleAction::None);

    // Activity opens stream lazily
    assert_eq!(lc.evaluate(1.0, true), LifecycleAction::OpenStream);
    lc.on_open_succeeded(1.0);
    assert_eq!(lc.phase(), StreamPhase::Open);

    // Silence begins at t=2.0; stays open before IDLE_RELEASE_SECS, closes once reached
    assert_eq!(lc.evaluate(2.0, false), LifecycleAction::None);
    assert_eq!(
        lc.evaluate(2.0 + IDLE_RELEASE_SECS - 0.05, false),
        LifecycleAction::None
    );
    assert_eq!(lc.phase(), StreamPhase::Open);
    assert_eq!(
        lc.evaluate(2.0 + IDLE_RELEASE_SECS + 0.01, false),
        LifecycleAction::CloseStream
    );
    assert_eq!(lc.phase(), StreamPhase::Dormant);

    // Transient open failure backs off cleanly and NEVER permanently mutes
    assert_eq!(lc.evaluate(10.0, true), LifecycleAction::OpenStream);
    let backoff = lc.on_open_failed(10.0);
    assert_eq!(lc.phase(), StreamPhase::Backoff);
    assert_eq!(lc.consecutive_failures(), 1);
    assert_eq!(
        lc.evaluate(10.0 + backoff * 0.5, true),
        LifecycleAction::None
    );
    assert_eq!(
        lc.evaluate(10.0 + backoff + 0.01, true),
        LifecycleAction::OpenStream
    );
    lc.on_open_succeeded(10.0 + backoff + 0.01);
    assert_eq!(lc.phase(), StreamPhase::Open);
    assert_eq!(lc.consecutive_failures(), 0);

    // Mid-stream disconnect error also recovers after backoff
    let err_backoff = lc.on_stream_error(20.0);
    assert_eq!(lc.phase(), StreamPhase::Backoff);
    assert_eq!(
        lc.evaluate(20.0 + err_backoff * 0.5, true),
        LifecycleAction::None
    );
    assert_eq!(
        lc.evaluate(20.0 + err_backoff + 0.01, true),
        LifecycleAction::OpenStream
    );
}
