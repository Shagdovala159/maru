//! Second-order damped harmonic springs with equilibrium snapping and substepping safety.

use cat_rig::Vec2;

/// Second-order 1D spring integrated via semi-implicit Euler with equilibrium snapping.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spring1D {
    pub value: f32,
    pub target: f32,
    pub velocity: f32,
}

impl Default for Spring1D {
    fn default() -> Self {
        Self::new(0.0)
    }
}

impl Spring1D {
    #[inline]
    pub const fn new(initial: f32) -> Self {
        Self {
            value: initial,
            target: initial,
            velocity: 0.0,
        }
    }

    /// Advances the spring by `dt` seconds. Returns `true` if the spring was active/moving.
    #[inline]
    pub fn step(&mut self, dt: f32, stiffness: f32, damping: f32) -> bool {
        if self.value == self.target && self.velocity == 0.0 {
            return false;
        }
        let accel = (self.target - self.value) * stiffness - self.velocity * damping;
        self.velocity += accel * dt;
        self.value += self.velocity * dt;
        if (self.target - self.value).abs() < 1e-5 && self.velocity.abs() < 1e-4 {
            self.value = self.target;
            self.velocity = 0.0;
        }
        true
    }

    #[inline]
    pub fn is_finite(&self) -> bool {
        self.value.is_finite() && self.target.is_finite() && self.velocity.is_finite()
    }
}

/// Second-order 2D spring composed of independent X/Y `Spring1D` channels.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Spring2D {
    pub x: Spring1D,
    pub y: Spring1D,
}

impl Spring2D {
    #[inline]
    pub const fn new(p: Vec2) -> Self {
        Self {
            x: Spring1D::new(p.x),
            y: Spring1D::new(p.y),
        }
    }

    #[inline]
    pub const fn point(&self) -> Vec2 {
        Vec2::new(self.x.value, self.y.value)
    }

    #[inline]
    pub fn set_target(&mut self, p: Vec2) {
        self.x.target = p.x;
        self.y.target = p.y;
    }

    #[inline]
    pub fn snap(&mut self, p: Vec2) {
        self.x = Spring1D::new(p.x);
        self.y = Spring1D::new(p.y);
    }

    #[inline]
    pub fn step(&mut self, dt: f32, stiffness: f32, damping: f32) -> bool {
        let mx = self.x.step(dt, stiffness, damping);
        let my = self.y.step(dt, stiffness, damping);
        mx || my
    }

    #[inline]
    pub fn is_finite(&self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
}

/// Computes stable substep count (`1..=4`) so stiff springs (`k = 360..400`) stay rock-solid
/// even at low 10-20 Hz idle/sleep frame rates.
#[inline]
pub fn substep_params(raw_dt: f32) -> (u32, f32) {
    let clamped = raw_dt.clamp(0.0005, 0.12);
    let steps = if clamped > 1.0 / 28.0 {
        (clamped * 28.0).ceil().clamp(1.0, 4.0) as u32
    } else {
        1
    };
    (steps, clamped / (steps as f32))
}
