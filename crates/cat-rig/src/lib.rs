//! Single source of truth for Maru Desktop's 360x320 2.5D rig, jaw clipping,
//! 65% mechanical keyboard layout, true left-handed desk mirroring, 2D mousepad mapping,
//! and peripheral geometry (Pen Tablet + Gamepad 3-coil helical tail).

pub mod gamepad;

pub use gamepad::{
    GAMEPAD_BADGE_X, GAMEPAD_BADGE_Y, GAMEPAD_CENTER_Y, GAMEPAD_HIT_BOTTOM, GAMEPAD_HIT_HALF_WIDTH,
    GAMEPAD_HIT_TOP, GAMEPAD_TAIL_WIDTH, GamepadBoard, GamepadInput, GamepadKey, GamepadLayout,
    GamepadMode, GamepadPose, GamepadTailPath, STYLUS_BARREL_GRIP_DISTANCE,
    STYLUS_BASE_ANGLE_LEFT_HANDED, STYLUS_BASE_ANGLE_RIGHT_HANDED, TabletMode, gamepad_coil_point,
    tablet_quad_point,
};

use serde::{Deserialize, Serialize};
use std::ops::{Add, Mul, Sub};
use std::sync::OnceLock;

pub const CANVAS_WIDTH: f32 = 360.0;
pub const CANVAS_HEIGHT: f32 = 320.0;

pub const SEAT_X: f32 = 184.0;
pub const SEAT_Y: f32 = 226.0;
pub const HEAD_REST_Y: f32 = 126.0;

pub const YAW_PER_UNIT: f32 = 0.5;
pub const PITCH_PER_UNIT: f32 = 0.36;
pub const MAX_HEAD_YAW: f32 = 1.0;
pub const HEAD_SHIFT_PER_YAW: f32 = 7.5;

pub const DOME_RADIUS_X: f32 = 46.0;
pub const DOME_RADIUS_Y: f32 = 40.0;
pub const DOME_DEPTH: f32 = 29.6;
pub const PLANE_DEPTH: f32 = 27.5;

pub const LIE_SQUASH: f32 = 0.42;
pub const SQUASH_WIDEN: f32 = 0.55;
pub const LIE_WIDEN: f32 = 0.03;

/// Embedded `rig.json` kept in sync with the constants above.
pub const RIG_JSON: &str = include_str!("../../../assets/rig.json");

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    #[inline]
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    #[inline]
    pub fn lerp(self, other: Self, t: f32) -> Self {
        Self::new(
            self.x + (other.x - self.x) * t,
            self.y + (other.y - self.y) * t,
        )
    }

    #[inline]
    pub fn length(self) -> f32 {
        self.x.hypot(self.y)
    }

    #[inline]
    pub fn distance(self, other: Self) -> f32 {
        (self - other).length()
    }

    #[inline]
    pub fn normalized(self) -> Self {
        let len = self.length();
        if len > 1e-6 {
            Self::new(self.x / len, self.y / len)
        } else {
            Self::ZERO
        }
    }

    #[inline]
    pub fn rotate(self, radians: f32) -> Self {
        let (s, c) = radians.sin_cos();
        Self::new(self.x * c - self.y * s, self.x * s + self.y * c)
    }
}

impl Add for Vec2 {
    type Output = Self;
    #[inline]
    fn add(self, rhs: Self) -> Self {
        Self::new(self.x + rhs.x, self.y + rhs.y)
    }
}

impl Sub for Vec2 {
    type Output = Self;
    #[inline]
    fn sub(self, rhs: Self) -> Self {
        Self::new(self.x - rhs.x, self.y - rhs.y)
    }
}

impl Mul<f32> for Vec2 {
    type Output = Self;
    #[inline]
    fn mul(self, rhs: f32) -> Self {
        Self::new(self.x * rhs, self.y * rhs)
    }
}

#[inline]
pub fn smooth01(t: f32) -> f32 {
    let u = t.clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

#[inline]
pub fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    if (edge1 - edge0).abs() < 1e-6 {
        return if x < edge0 { 0.0 } else { 1.0 };
    }
    smooth01((x - edge0) / (edge1 - edge0))
}

#[inline]
pub fn lerpf(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Depth of a head-space point on the 2.5D head surface.
#[inline]
pub fn head_depth(x: f32, y: f32, dome: bool, white_surface: bool) -> f32 {
    if !dome {
        return PLANE_DEPTH;
    }
    let radius = (1.0
        - (x * x) / (DOME_RADIUS_X * DOME_RADIUS_X)
        - (y * y) / (DOME_RADIUS_Y * DOME_RADIUS_Y))
        .max(0.0);
    let surface = if white_surface {
        radius * radius * (3.0 - 2.0 * radius)
    } else {
        radius.sqrt()
    };
    DOME_DEPTH * surface
}

/// Smooth facial depth profile tailored for continuous tabby forehead/muzzle/cheek strokes.
#[inline]
pub fn tabby_face_depth(x: f32, y: f32) -> f32 {
    (29.0 - 0.012 * x * x - 0.22 * (y + 2.0).abs()).clamp(3.0, 28.0)
}

/// Rotate `(x, y, z)` by yaw around Y then pitch around X; orthographic projection.
#[inline]
pub fn project_head_3d(x: f32, y: f32, z: f32, yaw_rad: f32, pitch_rad: f32) -> Vec2 {
    let (sy, cy) = yaw_rad.sin_cos();
    let x1 = x * cy + z * sy;
    let z1 = -x * sy + z * cy;
    let (sp, cp) = pitch_rad.sin_cos();
    let y2 = y * cp + z1 * sp;
    Vec2::new(x1, y2)
}

/// Maps `head` / `skull` part-space coordinates onto the 360x320 canvas.
#[allow(clippy::too_many_arguments)]
#[inline]
pub fn head_point(
    x: f32,
    y: f32,
    skull: bool,
    dome: bool,
    head_scale: f32,
    head_yaw: f32,
    head_pitch: f32,
    head_tilt: f32,
    head_x: f32,
    head_y: f32,
    white_surface: bool,
) -> Vec2 {
    let mut q = if skull {
        Vec2::new(x, y)
    } else {
        project_head_3d(
            x,
            y,
            head_depth(x, y, dome, white_surface),
            head_yaw * YAW_PER_UNIT,
            head_pitch * PITCH_PER_UNIT,
        )
    };
    q.x *= head_scale;
    q.y *= head_scale;
    let (s, c) = head_tilt.sin_cos();
    Vec2::new(head_x + q.x * c - q.y * s, head_y + q.x * s + q.y * c)
}

/// Maps `body` part-space coordinates onto the 360x320 canvas.
#[allow(clippy::too_many_arguments)]
#[inline]
pub fn body_point(
    x: f32,
    y: f32,
    body_width: f32,
    body_squash: f32,
    lie_intensity: f32,
    body_tilt: f32,
    seat_x: f32,
    seat_y: f32,
) -> Vec2 {
    let lie = lie_intensity.clamp(0.0, 1.0);
    let lie_s = lie * lie * (3.0 - 2.0 * lie);
    let sy = body_squash * (1.0 - lie_s * LIE_SQUASH);
    let sx = (1.0 + (1.0 - body_squash) * SQUASH_WIDEN) * (1.0 + lie_s * LIE_WIDEN);
    let (s, c) = body_tilt.sin_cos();
    Vec2::new(
        seat_x + x * body_width * sx * c - y * sy * s,
        seat_y + x * body_width * sx * s + y * sy * c,
    )
}

/// Evaluates a cubic Bezier curve at parameter `t`.
#[inline]
pub fn eval_cubic(p0: Vec2, p1: Vec2, p2: Vec2, p3: Vec2, t: f32) -> Vec2 {
    let u = 1.0 - t;
    let u2 = u * u;
    let t2 = t * t;
    p0 * (u2 * u) + p1 * (3.0 * u2 * t) + p2 * (3.0 * u * t2) + p3 * (t2 * t)
}

/// Evaluates the first derivative of a cubic Bezier curve at parameter `t`.
#[inline]
pub fn eval_cubic_tangent(p0: Vec2, p1: Vec2, p2: Vec2, p3: Vec2, t: f32) -> Vec2 {
    let u = 1.0 - t;
    (p1 - p0) * (3.0 * u * u) + (p2 - p1) * (6.0 * u * t) + (p3 - p2) * (3.0 * t * t)
}

/// Builds the head-space clipping polygon above (`head_side = true`) or below (`false`) the 3D jaw line.
pub fn jaw_side_polygon(head_side: bool, cheek_fullness: f32) -> Vec<Vec2> {
    let c = cheek_fullness;
    let edge_y = if head_side { -400.0 } else { 400.0 };
    let mut pts = Vec::with_capacity(38);
    pts.push(Vec2::new(-400.0, edge_y));
    pts.push(Vec2::new(400.0, edge_y));
    pts.push(Vec2::new(400.0, 8.0));

    // Right cheek -> chin
    let r0 = Vec2::new(44.0 * c, 8.0);
    let r1 = Vec2::new(44.0 * c, 22.0);
    let r2 = Vec2::new(24.0 * c, 34.0);
    let chin = Vec2::new(0.0, 34.0);
    pts.push(r0);
    for i in 1..=16 {
        pts.push(eval_cubic(r0, r1, r2, chin, i as f32 / 16.0));
    }

    // Chin -> left cheek
    let l1 = Vec2::new(-24.0 * c, 34.0);
    let l2 = Vec2::new(-44.0 * c, 22.0);
    let l3 = Vec2::new(-44.0 * c, 8.0);
    for i in 1..=16 {
        pts.push(eval_cubic(chin, l1, l2, l3, i as f32 / 16.0));
    }

    pts.push(Vec2::new(-400.0, 8.0));
    pts
}

/// True desk handedness: switches mouse side without mirroring keyboard legends.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DeskHandedness {
    /// Viewer-left mouse (cat's right hand), viewer-right keyboard.
    #[default]
    RightHanded,
    /// Viewer-right mouse (cat's left hand), viewer-left keyboard; QWERTY legends stay unmirrored.
    LeftHanded,
}

impl DeskHandedness {
    #[inline]
    pub fn seat_anchor(self) -> Vec2 {
        match self {
            Self::RightHanded => Vec2::new(SEAT_X, SEAT_Y),
            Self::LeftHanded => Vec2::new(360.0 - SEAT_X, SEAT_Y),
        }
    }

    #[inline]
    pub fn mouse_base_center(self) -> Vec2 {
        match self {
            Self::RightHanded => Vec2::new(72.0, 260.0),
            Self::LeftHanded => Vec2::new(288.0, 260.0),
        }
    }

    #[inline]
    pub fn mouse_rotation_rad(self) -> f32 {
        match self {
            Self::RightHanded => 0.22,
            Self::LeftHanded => -0.22,
        }
    }

    /// Horizontal offset applied to the keyboard quad so the desk stays centered around the cat.
    #[inline]
    pub fn keyboard_offset_x(self) -> f32 {
        match self {
            Self::RightHanded => 0.0,
            Self::LeftHanded => -30.0,
        }
    }

    #[inline]
    pub fn left_paw_rest(self) -> Vec2 {
        let seat = self.seat_anchor();
        Vec2::new(seat.x - 20.0, 235.0)
    }

    #[inline]
    pub fn right_paw_rest(self) -> Vec2 {
        let seat = self.seat_anchor();
        Vec2::new(seat.x + 20.0, 235.0)
    }

    #[inline]
    pub fn hind_foot_rest(self) -> Vec2 {
        let seat = self.seat_anchor();
        match self {
            Self::RightHanded => Vec2::new(seat.x + 30.0, 234.0),
            Self::LeftHanded => Vec2::new(seat.x - 30.0, 234.0),
        }
    }

    /// Maps normalized monitor cursor `(nx, ny)` in `[0, 1]^2` plus screen velocity into a 2D
    /// mousepad slide offset around `mouse_base_center`.
    pub fn mouse_slide_target(self, nx: f32, ny: f32, vel: Vec2) -> Vec2 {
        let nx = nx.clamp(0.0, 1.0);
        let ny = ny.clamp(0.0, 1.0);
        // Cat faces the viewer: screen right -> viewer left (cat's right), screen top -> closer to viewer.
        let mapped_x = (0.5 - nx) * 28.0;
        let mapped_y = (0.5 - ny) * 18.0;
        let vel_kick_x = (vel.x * 0.0022).clamp(-4.0, 4.0);
        let vel_kick_y = (vel.y * 0.0022).clamp(-3.0, 3.0);
        Vec2::new(
            (mapped_x + vel_kick_x).clamp(-16.0, 16.0),
            (mapped_y + vel_kick_y).clamp(-10.0, 10.0),
        )
    }
}

/// Canonical 65% physical key identifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PhysicalKey {
    Escape,
    K1,
    K2,
    K3,
    K4,
    K5,
    K6,
    K7,
    K8,
    K9,
    K0,
    Minus,
    Equal,
    Backspace,
    Tab,
    Q,
    W,
    E,
    R,
    T,
    Y,
    U,
    I,
    O,
    P,
    LeftBracket,
    RightBracket,
    Backslash,
    CapsLock,
    A,
    S,
    D,
    F,
    G,
    H,
    J,
    K,
    L,
    Semicolon,
    Quote,
    Enter,
    LeftShift,
    Z,
    X,
    C,
    V,
    B,
    N,
    M,
    Comma,
    Period,
    Slash,
    RightShift,
    ArrowUp,
    LeftControl,
    LeftOption,
    LeftCommand,
    Space,
    RightCommand,
    RightOption,
    ArrowLeft,
    ArrowDown,
    ArrowRight,
    // Extended physical keys mapped onto the 65% visual deck via `visual_key()`.
    Grave,
    RightControl,
    ForwardDelete,
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
}

impl PhysicalKey {
    /// Complete list of supported physical keys for polling and diagnostics.
    pub const ALL: &'static [PhysicalKey] = &[
        Self::Escape,
        Self::K1,
        Self::K2,
        Self::K3,
        Self::K4,
        Self::K5,
        Self::K6,
        Self::K7,
        Self::K8,
        Self::K9,
        Self::K0,
        Self::Minus,
        Self::Equal,
        Self::Backspace,
        Self::Tab,
        Self::Q,
        Self::W,
        Self::E,
        Self::R,
        Self::T,
        Self::Y,
        Self::U,
        Self::I,
        Self::O,
        Self::P,
        Self::LeftBracket,
        Self::RightBracket,
        Self::Backslash,
        Self::CapsLock,
        Self::A,
        Self::S,
        Self::D,
        Self::F,
        Self::G,
        Self::H,
        Self::J,
        Self::K,
        Self::L,
        Self::Semicolon,
        Self::Quote,
        Self::Enter,
        Self::LeftShift,
        Self::Z,
        Self::X,
        Self::C,
        Self::V,
        Self::B,
        Self::N,
        Self::M,
        Self::Comma,
        Self::Period,
        Self::Slash,
        Self::RightShift,
        Self::ArrowUp,
        Self::LeftControl,
        Self::LeftOption,
        Self::LeftCommand,
        Self::Space,
        Self::RightCommand,
        Self::RightOption,
        Self::ArrowLeft,
        Self::ArrowDown,
        Self::ArrowRight,
        Self::Grave,
        Self::RightControl,
        Self::ForwardDelete,
        Self::F1,
        Self::F2,
        Self::F3,
        Self::F4,
        Self::F5,
        Self::F6,
        Self::F7,
        Self::F8,
        Self::F9,
        Self::F10,
        Self::F11,
        Self::F12,
    ];

    /// Maps extended keys (F1-F12, Grave, ForwardDelete, RightControl) onto their 65% visual keycap.
    #[inline]
    pub const fn visual_key(self) -> Self {
        match self {
            Self::Grave => Self::Escape,
            Self::ForwardDelete => Self::Backspace,
            Self::RightControl => Self::RightOption,
            Self::F1 => Self::K1,
            Self::F2 => Self::K2,
            Self::F3 => Self::K3,
            Self::F4 => Self::K4,
            Self::F5 => Self::K5,
            Self::F6 => Self::K6,
            Self::F7 => Self::K7,
            Self::F8 => Self::K8,
            Self::F9 => Self::K9,
            Self::F10 => Self::K0,
            Self::F11 => Self::Minus,
            Self::F12 => Self::Equal,
            other => other,
        }
    }

    /// Printed legend displayed on the 65% mechanical keycap when legends are enabled.
    pub const fn legend(self) -> &'static str {
        match self.visual_key() {
            Self::Escape => "ESC",
            Self::K1 => "1",
            Self::K2 => "2",
            Self::K3 => "3",
            Self::K4 => "4",
            Self::K5 => "5",
            Self::K6 => "6",
            Self::K7 => "7",
            Self::K8 => "8",
            Self::K9 => "9",
            Self::K0 => "0",
            Self::Minus => "-",
            Self::Equal => "=",
            Self::Backspace => "⌫",
            Self::Tab => "TAB",
            Self::Q => "Q",
            Self::W => "W",
            Self::E => "E",
            Self::R => "R",
            Self::T => "T",
            Self::Y => "Y",
            Self::U => "U",
            Self::I => "I",
            Self::O => "O",
            Self::P => "P",
            Self::LeftBracket => "[",
            Self::RightBracket => "]",
            Self::Backslash => "\\",
            Self::CapsLock => "CAP",
            Self::A => "A",
            Self::S => "S",
            Self::D => "D",
            Self::F => "F",
            Self::G => "G",
            Self::H => "H",
            Self::J => "J",
            Self::K => "K",
            Self::L => "L",
            Self::Semicolon => ";",
            Self::Quote => "'",
            Self::Enter => "ENT",
            Self::LeftShift | Self::RightShift => "SHF",
            Self::Z => "Z",
            Self::X => "X",
            Self::C => "C",
            Self::V => "V",
            Self::B => "B",
            Self::N => "N",
            Self::M => "M",
            Self::Comma => ",",
            Self::Period => ".",
            Self::Slash => "/",
            Self::ArrowUp => "^",
            Self::ArrowDown => "v",
            Self::ArrowLeft => "<",
            Self::ArrowRight => ">",
            Self::LeftControl => "CTL",
            Self::LeftOption | Self::RightOption => "ALT",
            Self::LeftCommand | Self::RightCommand => "WIN",
            Self::Space => "space",
            _ => "",
        }
    }

    /// Crisp ASCII/readable label for floating keycap pills (avoids missing font glyphs).
    pub const fn badge_label(self) -> &'static str {
        match self {
            Self::Grave => "~",
            Self::Backspace => "BK",
            Self::ForwardDelete => "DEL",
            Self::RightControl => "CTL",
            Self::F1 => "F1",
            Self::F2 => "F2",
            Self::F3 => "F3",
            Self::F4 => "F4",
            Self::F5 => "F5",
            Self::F6 => "F6",
            Self::F7 => "F7",
            Self::F8 => "F8",
            Self::F9 => "F9",
            Self::F10 => "F10",
            Self::F11 => "F11",
            Self::F12 => "F12",
            other => other.legend(),
        }
    }

    /// True for letter and deletion keys used to detect whether Raw Input / Hook are delivering typing.
    #[inline]
    pub const fn is_typing_key(self) -> bool {
        matches!(
            self,
            Self::A
                | Self::B
                | Self::C
                | Self::D
                | Self::E
                | Self::F
                | Self::G
                | Self::H
                | Self::I
                | Self::J
                | Self::K
                | Self::L
                | Self::M
                | Self::N
                | Self::O
                | Self::P
                | Self::Q
                | Self::R
                | Self::S
                | Self::T
                | Self::U
                | Self::V
                | Self::W
                | Self::X
                | Self::Y
                | Self::Z
                | Self::Backspace
                | Self::ForwardDelete
        )
    }

    /// True if this key sits on the viewer-left half of the cat-facing keyboard (cat's right hand).
    pub const fn prefers_viewer_left_paw(self) -> bool {
        matches!(
            self.visual_key(),
            Self::K7
                | Self::K8
                | Self::K9
                | Self::K0
                | Self::Minus
                | Self::Equal
                | Self::Backspace
                | Self::Y
                | Self::U
                | Self::I
                | Self::O
                | Self::P
                | Self::LeftBracket
                | Self::RightBracket
                | Self::Backslash
                | Self::H
                | Self::J
                | Self::K
                | Self::L
                | Self::Semicolon
                | Self::Quote
                | Self::Enter
                | Self::N
                | Self::M
                | Self::Comma
                | Self::Period
                | Self::Slash
                | Self::RightShift
                | Self::RightCommand
                | Self::RightOption
                | Self::ArrowUp
                | Self::ArrowDown
                | Self::ArrowLeft
                | Self::ArrowRight
        )
    }

    /// True for wide stabilizer keys (deeper mechanical switch sound).
    pub const fn is_wide_stabilizer(self) -> bool {
        matches!(
            self,
            Self::Space
                | Self::Enter
                | Self::LeftShift
                | Self::RightShift
                | Self::Backspace
                | Self::CapsLock
        )
    }

    /// Maps each physical key left-to-right onto a 12-note C-major pentatonic index (`0..=11`)
    /// for harmonious musical typing in `SwitchProfile::Piano` mode.
    pub const fn piano_note_index(self) -> usize {
        match self.visual_key() {
            // Warm bass anchors for Space and left modifiers
            Self::Space | Self::Escape | Self::LeftControl | Self::LeftShift | Self::Z => 0,
            Self::K1 | Self::Tab | Self::CapsLock | Self::A | Self::X | Self::Backspace => 1,
            Self::K2 | Self::Q | Self::S | Self::C | Self::LeftOption | Self::LeftCommand => 2,
            Self::K3 | Self::W | Self::D | Self::V | Self::Enter => 3,
            Self::K4
            | Self::E
            | Self::F
            | Self::B
            | Self::RightShift
            | Self::RightOption
            | Self::RightCommand => 4,
            Self::K5 | Self::R | Self::G | Self::N | Self::ArrowLeft => 5,
            Self::K6 | Self::T | Self::H | Self::M | Self::ArrowDown => 6,
            Self::K7 | Self::Y | Self::J | Self::Comma | Self::ArrowRight => 7,
            Self::K8 | Self::U | Self::K | Self::Period | Self::ArrowUp => 8,
            Self::K9 | Self::I | Self::L | Self::Slash | Self::Backslash => 9,
            Self::K0 | Self::O | Self::Semicolon | Self::LeftBracket | Self::Equal => 10,
            Self::Minus | Self::P | Self::Quote | Self::RightBracket => 11,
            _ => 5,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct VisualKeycap {
    pub key: PhysicalKey,
    pub row: u8,
    pub x_norm: f32,
    pub w_norm: f32,
    pub is_accent: bool,
}

impl VisualKeycap {
    #[inline]
    pub fn normalized_center(self) -> Vec2 {
        Vec2::new(
            self.x_norm + self.w_norm * 0.5,
            (self.row as f32 + 0.5) / 5.0,
        )
    }
}

pub struct KeyboardLayout;

impl KeyboardLayout {
    pub fn keycaps() -> &'static [VisualKeycap] {
        static CAPS: OnceLock<Vec<VisualKeycap>> = OnceLock::new();
        CAPS.get_or_init(Self::build_keycaps).as_slice()
    }

    fn build_keycaps() -> Vec<VisualKeycap> {
        use PhysicalKey::*;
        let rows: &[&[(PhysicalKey, f32, bool)]] = &[
            // Row 0 (Esc accent -> bottom-right when facing cat)
            &[
                (Escape, 1.0, true),
                (K1, 1.0, false),
                (K2, 1.0, false),
                (K3, 1.0, false),
                (K4, 1.0, false),
                (K5, 1.0, false),
                (K6, 1.0, false),
                (K7, 1.0, false),
                (K8, 1.0, false),
                (K9, 1.0, false),
                (K0, 1.0, false),
                (Minus, 1.0, false),
                (Equal, 1.0, false),
                (Backspace, 2.0, false),
            ],
            // Row 1
            &[
                (Tab, 1.5, false),
                (Q, 1.0, false),
                (W, 1.0, false),
                (E, 1.0, false),
                (R, 1.0, false),
                (T, 1.0, false),
                (Y, 1.0, false),
                (U, 1.0, false),
                (I, 1.0, false),
                (O, 1.0, false),
                (P, 1.0, false),
                (LeftBracket, 1.0, false),
                (RightBracket, 1.0, false),
                (Backslash, 1.5, false),
            ],
            // Row 2 (Enter accent -> middle-left when facing cat)
            &[
                (CapsLock, 1.75, false),
                (A, 1.0, false),
                (S, 1.0, false),
                (D, 1.0, false),
                (F, 1.0, false),
                (G, 1.0, false),
                (H, 1.0, false),
                (J, 1.0, false),
                (K, 1.0, false),
                (L, 1.0, false),
                (Semicolon, 1.0, false),
                (Quote, 1.0, false),
                (Enter, 2.25, true),
            ],
            // Row 3
            &[
                (LeftShift, 2.25, false),
                (Z, 1.0, false),
                (X, 1.0, false),
                (C, 1.0, false),
                (V, 1.0, false),
                (B, 1.0, false),
                (N, 1.0, false),
                (M, 1.0, false),
                (Comma, 1.0, false),
                (Period, 1.0, false),
                (Slash, 1.0, false),
                (RightShift, 1.75, false),
                (ArrowUp, 1.0, false),
            ],
            // Row 4 (Spacebar -> top row closest to cat)
            &[
                (LeftControl, 1.25, false),
                (LeftOption, 1.25, false),
                (LeftCommand, 1.25, false),
                (Space, 6.25, false),
                (RightCommand, 1.0, false),
                (RightOption, 1.0, false),
                (ArrowLeft, 1.0, false),
                (ArrowDown, 1.0, false),
                (ArrowRight, 1.0, false),
            ],
        ];

        const TOTAL_UNITS: f32 = 15.0;
        let mut out = Vec::with_capacity(64);
        for (r, row) in rows.iter().enumerate() {
            let mut cursor = 0.0_f32;
            for &(key, w, is_accent) in *row {
                out.push(VisualKeycap {
                    key,
                    row: r as u8,
                    x_norm: cursor / TOTAL_UNITS,
                    w_norm: w / TOTAL_UNITS,
                    is_accent,
                });
                cursor += w;
            }
        }
        out
    }

    /// Bilinear interpolation on the perspective keyboard deck quad in canvas space.
    pub fn screen_quad_point(su: f32, sv: f32, handedness: DeskHandedness, level: bool) -> Vec2 {
        let dx = handedness.keyboard_offset_x();
        let tl = if level {
            Vec2::new(109.0 + dx, 242.0)
        } else {
            Vec2::new(109.0 + dx, 238.0)
        };
        let tr = if level {
            Vec2::new(281.0 + dx, 242.0)
        } else {
            Vec2::new(281.0 + dx, 247.0)
        };
        let bl = if level {
            Vec2::new(103.0 + dx, 287.0)
        } else {
            Vec2::new(103.0 + dx, 282.0)
        };
        let br = if level {
            Vec2::new(287.0 + dx, 287.0)
        } else {
            Vec2::new(286.0 + dx, 292.0)
        };

        let top = tl.lerp(tr, su);
        let bot = bl.lerp(br, su);
        top.lerp(bot, sv)
    }

    /// 180-degree rotated coordinates facing the cat (Spacebar closest to cat, Esc bottom-right).
    #[inline]
    pub fn canvas_point(u: f32, v: f32, handedness: DeskHandedness, level: bool) -> Vec2 {
        Self::screen_quad_point(1.0 - u, 1.0 - v, handedness, level)
    }

    pub fn canvas_point_for_key(key: PhysicalKey, handedness: DeskHandedness, level: bool) -> Vec2 {
        let visual = key.visual_key();
        for &cap in Self::keycaps() {
            if cap.key == visual {
                let c = cap.normalized_center();
                return Self::canvas_point(c.x, c.y, handedness, level);
            }
        }
        Self::canvas_point(0.5, 0.5, handedness, level)
    }
}
