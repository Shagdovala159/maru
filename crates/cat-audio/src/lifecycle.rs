//! Pure testable audio stream lifecycle state machine enforcing Red-Line #10:
//! - Release the OS audio device after 1.5–2.0 s of silence (1.8 s default)
//! - Retry transient device open / mid-stream errors with 500–1500 ms backoff
//! - Never permanently mute for the session

/// Duration of continuous silence before releasing the OS audio endpoint (1.8 s ∈ [1.5, 2.0] s).
pub const IDLE_RELEASE_SECS: f64 = 1.8;
/// Backoff after an audio device fails to open (e.g. headphones unplugged / endpoint switch).
pub const OPEN_RETRY_BACKOFF_SECS: f64 = 1.5;
/// Backoff after a running stream errors out mid-playback.
pub const STREAM_ERROR_BACKOFF_SECS: f64 = 0.6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamPhase {
    /// Device closed; worker parked with 0% CPU.
    Dormant,
    /// Device open and streaming audio.
    Open,
    /// Device closed after transient failure; waiting out backoff before retrying.
    Backoff,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifecycleAction {
    None,
    OpenStream,
    CloseStream,
}

/// Deterministic state machine governing lazy stream opening, idle release, and transient retry.
#[derive(Debug, Clone, Copy)]
pub struct StreamLifecycle {
    phase: StreamPhase,
    silent_since: Option<f64>,
    retry_after: f64,
    consecutive_failures: u32,
}

impl Default for StreamLifecycle {
    fn default() -> Self {
        Self::new()
    }
}

impl StreamLifecycle {
    pub const fn new() -> Self {
        Self {
            phase: StreamPhase::Dormant,
            silent_since: None,
            retry_after: 0.0,
            consecutive_failures: 0,
        }
    }

    #[inline]
    pub const fn phase(&self) -> StreamPhase {
        self.phase
    }

    #[inline]
    pub const fn retry_after(&self) -> f64 {
        self.retry_after
    }

    #[inline]
    pub const fn consecutive_failures(&self) -> u32 {
        self.consecutive_failures
    }

    /// Evaluates what the supervisor should do given whether audio is currently needed (`has_activity`).
    pub fn evaluate(&mut self, now: f64, has_activity: bool) -> LifecycleAction {
        match self.phase {
            StreamPhase::Dormant => {
                if has_activity {
                    LifecycleAction::OpenStream
                } else {
                    LifecycleAction::None
                }
            }
            StreamPhase::Backoff => {
                if !has_activity {
                    // Stay parked if nothing wants to play once backoff elapses.
                    if now >= self.retry_after {
                        self.phase = StreamPhase::Dormant;
                    }
                    LifecycleAction::None
                } else if now >= self.retry_after {
                    LifecycleAction::OpenStream
                } else {
                    LifecycleAction::None
                }
            }
            StreamPhase::Open => {
                if has_activity {
                    self.silent_since = None;
                    LifecycleAction::None
                } else {
                    let since = *self.silent_since.get_or_insert(now);
                    if now - since >= IDLE_RELEASE_SECS {
                        self.phase = StreamPhase::Dormant;
                        self.silent_since = None;
                        LifecycleAction::CloseStream
                    } else {
                        LifecycleAction::None
                    }
                }
            }
        }
    }

    /// Call after opening the OS audio stream succeeded.
    pub fn on_open_succeeded(&mut self, _now: f64) {
        self.phase = StreamPhase::Open;
        self.silent_since = None;
        self.retry_after = 0.0;
        self.consecutive_failures = 0;
    }

    /// Call after opening the OS audio stream failed. Never latches permanently muted!
    pub fn on_open_failed(&mut self, now: f64) -> f64 {
        self.phase = StreamPhase::Backoff;
        self.silent_since = None;
        self.consecutive_failures = self.consecutive_failures.saturating_add(1);
        self.retry_after = now + OPEN_RETRY_BACKOFF_SECS;
        OPEN_RETRY_BACKOFF_SECS
    }

    /// Call when a running stream errors (e.g. default audio device changed / Bluetooth sleep).
    pub fn on_stream_error(&mut self, now: f64) -> f64 {
        self.phase = StreamPhase::Backoff;
        self.silent_since = None;
        self.consecutive_failures = self.consecutive_failures.saturating_add(1);
        self.retry_after = now + STREAM_ERROR_BACKOFF_SECS;
        STREAM_ERROR_BACKOFF_SECS
    }

    /// Call when explicitly shutting down the stream.
    pub fn on_closed(&mut self) {
        self.phase = StreamPhase::Dormant;
        self.silent_since = None;
    }
}
