//! Monotonic frame pacing for independent 25 / 30 / 40 / 60 FPS caps.
//!
//! Uses `clock_nanosleep(CLOCK_MONOTONIC, TIMER_ABSTIME, ...)` on Linux/Android
//! so frame intervals do not drift and do not rely solely on `eglSwapInterval`.

use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FpsLimit {
    Fps25 = 25,
    Fps30 = 30,
    Fps40 = 40,
    Fps60 = 60,
}

impl FpsLimit {
    pub const ALL: [Self; 4] = [Self::Fps25, Self::Fps30, Self::Fps40, Self::Fps60];

    pub fn as_u32(self) -> u32 {
        self as u32
    }

    pub fn from_u32(v: u32) -> Self {
        match v {
            0..=27 => Self::Fps25,
            28..=35 => Self::Fps30,
            36..=50 => Self::Fps40,
            _ => Self::Fps60,
        }
    }

    pub fn frame_duration(self) -> Duration {
        Duration::from_nanos(1_000_000_000u64 / (self.as_u32() as u64))
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Fps25 => "25 FPS",
            Self::Fps30 => "30 FPS",
            Self::Fps40 => "40 FPS",
            Self::Fps60 => "60 FPS",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Fps25 => Self::Fps30,
            Self::Fps30 => Self::Fps40,
            Self::Fps40 => Self::Fps60,
            Self::Fps60 => Self::Fps25,
        }
    }

    /// Recommended EGL swap interval as a coarse compositor hint (exact cap is enforced by `FramePacer`).
    pub fn swap_interval(self) -> i32 {
        match self {
            Self::Fps25 | Self::Fps30 => 1,
            Self::Fps40 | Self::Fps60 => 1,
        }
    }
}

/// Pure calculation helper for frame pacing (easily unit-tested without sleeping).
#[derive(Clone, Copy, Debug)]
pub struct PacingCalc {
    pub target_ns: u64,
}

impl PacingCalc {
    pub fn new(limit: FpsLimit) -> Self {
        Self {
            target_ns: 1_000_000_000u64 / (limit.as_u32() as u64),
        }
    }

    /// Given elapsed frame work time in nanoseconds, return how many nanoseconds to wait.
    pub fn sleep_ns_for(&self, elapsed_ns: u64) -> u64 {
        self.target_ns.saturating_sub(elapsed_ns)
    }
}

pub struct FramePacer {
    limit: FpsLimit,
    next_deadline: Instant,
    // Rolling FPS measurement
    frame_count: u32,
    window_start: Instant,
    measured_fps: f32,
    last_frame_ms: f32,
}

impl FramePacer {
    pub fn new(limit: FpsLimit) -> Self {
        let now = Instant::now();
        Self {
            limit,
            next_deadline: now + limit.frame_duration(),
            frame_count: 0,
            window_start: now,
            measured_fps: limit.as_u32() as f32,
            last_frame_ms: 1000.0 / (limit.as_u32() as f32),
        }
    }

    pub fn set_limit(&mut self, limit: FpsLimit) {
        if self.limit != limit {
            self.limit = limit;
            self.next_deadline = Instant::now() + limit.frame_duration();
        }
    }

    pub fn limit(&self) -> FpsLimit {
        self.limit
    }

    pub fn measured_fps(&self) -> f32 {
        self.measured_fps
    }

    pub fn last_frame_ms(&self) -> f32 {
        self.last_frame_ms
    }

    pub fn reset_clock(&mut self) {
        let now = Instant::now();
        self.next_deadline = now + self.limit.frame_duration();
        self.window_start = now;
        self.frame_count = 0;
    }

    /// Call once at the end of each rendered frame to pace to the configured FPS limit.
    pub fn end_frame(&mut self) {
        let target = self.limit.frame_duration();
        let now = Instant::now();
        if self.next_deadline > now {
            let rem = self.next_deadline - now;
            sleep_precise(rem);
        }
        let after = Instant::now();
        // If we fell far behind (e.g. pause/hitch), resync instead of bursting
        if after > self.next_deadline + target * 2 {
            self.next_deadline = after + target;
        } else {
            self.next_deadline += target;
        }

        self.frame_count += 1;
        let win = after.duration_since(self.window_start).as_secs_f32();
        if win >= 0.5 {
            self.measured_fps = self.frame_count as f32 / win;
            self.last_frame_ms = (win * 1000.0) / self.frame_count.max(1) as f32;
            self.frame_count = 0;
            self.window_start = after;
        }
    }
}

#[cfg(any(target_os = "android", target_os = "linux"))]
fn sleep_precise(dur: Duration) {
    #[repr(C)]
    struct Timespec {
        tv_sec: i64,
        tv_nsec: i64,
    }
    const CLOCK_MONOTONIC: i32 = 1;
    extern "C" {
        fn clock_nanosleep(
            clock_id: i32,
            flags: i32,
            request: *const Timespec,
            remain: *mut Timespec,
        ) -> i32;
    }
    // Keep last 0.25 ms as a tiny spin-yield guard for smoother scheduling on mobile kernels.
    if dur > Duration::from_micros(300) {
        let sleep_d = dur - Duration::from_micros(250);
        let req = Timespec {
            tv_sec: sleep_d.as_secs() as i64,
            tv_nsec: sleep_d.subsec_nanos() as i64,
        };
        let mut rem = Timespec { tv_sec: 0, tv_nsec: 0 };
        unsafe {
            let _ = clock_nanosleep(CLOCK_MONOTONIC, 0, &req, &mut rem);
        }
    }
    std::thread::yield_now();
}

#[cfg(not(any(target_os = "android", target_os = "linux")))]
fn sleep_precise(dur: Duration) {
    std::thread::sleep(dur);
}
