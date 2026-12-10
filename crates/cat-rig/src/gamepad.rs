//! Pure-Rust peripheral geometry & pose logic for Gamepad Mode (controller + 3-coil helical tail)
//! and Pen Tablet Mode (drawing tablet quad + stylus geometry).
//!
//! Zero OS dependencies — shared across Windows and future macOS (`cat-ffi`).

use crate::{DeskHandedness, Vec2};
use serde::{Deserialize, Serialize};
use std::f32::consts::PI;

pub const GAMEPAD_HIT_HALF_WIDTH: f32 = 62.0;
pub const GAMEPAD_HIT_TOP: f32 = -28.0;
pub const GAMEPAD_HIT_BOTTOM: f32 = 30.0;
pub const GAMEPAD_CENTER_Y: f32 = 174.0;
pub const GAMEPAD_TAIL_WIDTH: f32 = 8.6;
pub const GAMEPAD_TAIL_RADIUS_X: f32 = 1.5;
pub const GAMEPAD_TAIL_RADIUS_Y: f32 = 18.0;
pub const GAMEPAD_TAIL_HALF_SPAN: f32 = 19.0;
pub const GAMEPAD_TAIL_ROOT_X: f32 = 30.0;
pub const GAMEPAD_TAIL_ROOT_Y: f32 = -5.0;
pub const GAMEPAD_TAIL_BEND_X: f32 = 66.0;
pub const GAMEPAD_TAIL_BEND_Y: f32 = -23.0;
pub const GAMEPAD_PAW_X: f32 = 51.0;
pub const GAMEPAD_PAW_Y: f32 = -21.0;
pub const GAMEPAD_BADGE_X: f32 = 67.0;
pub const GAMEPAD_BADGE_Y: f32 = -49.0;
pub const GAMEPAD_TAIL_FIRST_X: f32 = 75.0;
pub const GAMEPAD_TAIL_FIRST_Y: f32 = 7.0;
pub const GAMEPAD_TAIL_SECOND_X: f32 = 91.0;
pub const GAMEPAD_TAIL_SECOND_Y: f32 = 16.0;
pub const GAMEPAD_TAIL_RETURN_X: f32 = -13.0;
pub const GAMEPAD_TAIL_RETURN_Y: f32 = -17.0;
pub const GAMEPAD_TAIL_BRIDGE_X: f32 = 30.0;
pub const GAMEPAD_TAIL_BRIDGE_Y: f32 = -20.0;
pub const GAMEPAD_TAIL_TIP_C1_X: f32 = -23.0;
pub const GAMEPAD_TAIL_TIP_C1_Y: f32 = -21.0;
pub const GAMEPAD_TAIL_TIP_C2_X: f32 = -27.0;
pub const GAMEPAD_TAIL_TIP_C2_Y: f32 = -12.0;
pub const GAMEPAD_TAIL_TIP_X: f32 = -22.0;
pub const GAMEPAD_TAIL_TIP_Y: f32 = -11.0;
pub const GAMEPAD_PAW_STEP_X: f32 = 3.4;
pub const GAMEPAD_PAW_STEP_Y: f32 = 2.2;
pub const GAMEPAD_PAW_REST_X: f32 = 16.0;
pub const GAMEPAD_PAW_REST_Y: f32 = 12.0;

pub const STYLUS_BARREL_GRIP_DISTANCE: f32 = 18.15;
pub const STYLUS_BASE_ANGLE_RIGHT_HANDED: f32 = -2.45;
pub const STYLUS_BASE_ANGLE_LEFT_HANDED: f32 = -0.69;

/// Persisted Pen Tablet peripheral preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum TabletMode {
    /// Switch to graphics tablet automatically when pen hardware / digitizer input is detected.
    #[default]
    Auto,
    /// Always display the graphics tablet & stylus instead of the mouse (even with regular mouse).
    AlwaysOn,
    /// Never switch to the graphics tablet.
    Off,
}

impl TabletMode {
    pub const ALL: [Self; 3] = [Self::Auto, Self::AlwaysOn, Self::Off];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto (Pen Hardware)",
            Self::AlwaysOn => "Always Pen Tablet",
            Self::Off => "Off (Mouse Only)",
        }
    }
}

/// Visual controller style rendered in Gamepad Mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[repr(u8)]
pub enum GamepadLayout {
    #[default]
    Xbox = 1,
    PlayStation = 2,
    SwitchPro = 3,
}

impl GamepadLayout {
    pub const fn from_vendor_id(vendor_id: u32) -> Self {
        match vendor_id {
            0x054c => Self::PlayStation,
            0x057e => Self::SwitchPro,
            _ => Self::Xbox,
        }
    }

    pub const fn index(self) -> usize {
        match self {
            Self::Xbox => 0,
            Self::PlayStation => 1,
            Self::SwitchPro => 2,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Xbox => "Xbox",
            Self::PlayStation => "PlayStation",
            Self::SwitchPro => "Switch Pro",
        }
    }
}

/// Persisted Gamepad Mode preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum GamepadMode {
    /// Activate automatically whenever a connected XInput/HID controller reports activity.
    #[default]
    Auto,
    Xbox,
    PlayStation,
    SwitchPro,
    Off,
}

impl GamepadMode {
    pub const ALL: [Self; 5] = [
        Self::Auto,
        Self::Xbox,
        Self::PlayStation,
        Self::SwitchPro,
        Self::Off,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto (On Activity)",
            Self::Xbox => "Xbox",
            Self::PlayStation => "PlayStation",
            Self::SwitchPro => "Switch Pro",
            Self::Off => "Off",
        }
    }

    pub const fn resolved_layout(self, detected: GamepadLayout) -> Option<GamepadLayout> {
        match self {
            Self::Off => None,
            Self::Auto => Some(detected),
            Self::Xbox => Some(GamepadLayout::Xbox),
            Self::PlayStation => Some(GamepadLayout::PlayStation),
            Self::SwitchPro => Some(GamepadLayout::SwitchPro),
        }
    }
}

/// Canonical 16-button gamepad mapping matching KuroCat `shared/Gamepad.hpp`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum GamepadKey {
    South = 0,
    East = 1,
    West = 2,
    North = 3,
    Lb = 4,
    Rb = 5,
    Lt = 6,
    Rt = 7,
    Ls = 8,
    Rs = 9,
    View = 10,
    Menu = 11,
    Up = 12,
    Down = 13,
    Left = 14,
    Right = 15,
}

impl GamepadKey {
    pub const COUNT: usize = 16;

    pub const ALL: [Self; 16] = [
        Self::South,
        Self::East,
        Self::West,
        Self::North,
        Self::Lb,
        Self::Rb,
        Self::Lt,
        Self::Rt,
        Self::Ls,
        Self::Rs,
        Self::View,
        Self::Menu,
        Self::Up,
        Self::Down,
        Self::Left,
        Self::Right,
    ];

    #[inline]
    pub const fn bit(self) -> u32 {
        1u32 << (self as usize)
    }

    #[inline]
    pub const fn is_left(self) -> bool {
        matches!(
            self,
            Self::Lb
                | Self::Lt
                | Self::Ls
                | Self::View
                | Self::Up
                | Self::Down
                | Self::Left
                | Self::Right
        )
    }

    pub const fn badge_label(self, layout: GamepadLayout) -> &'static str {
        const LABELS: [[&str; 16]; 3] = [
            [
                "A", "B", "X", "Y", "LB", "RB", "LT", "RT", "LS", "RS", "View", "Menu", "^", "v",
                "<", ">",
            ],
            [
                "X", "O", "SQ", "TR", "L1", "R1", "L2", "R2", "L3", "R3", "Share", "Opt", "^", "v",
                "<", ">",
            ],
            [
                "B", "A", "Y", "X", "L", "R", "ZL", "ZR", "LS", "RS", "-", "+", "^", "v", "<", ">",
            ],
        ];
        LABELS[layout.index()][self as usize]
    }

    /// Face-button accent RGB hex (`0xRRGGBB`) per controller brand.
    pub const fn badge_rgb(self, layout: GamepadLayout) -> u32 {
        const COLORS: [[u32; 4]; 3] = [
            [0x28724E, 0xAA3F4B, 0x3F68A2, 0x9A6B17],
            [0x4E70AE, 0xAD5269, 0x8B5D91, 0x428679],
            [0x4C4965, 0x4C4965, 0x4C4965, 0x4C4965],
        ];
        let idx = self as usize;
        if idx < 4 {
            COLORS[layout.index()][idx]
        } else {
            0x292A35
        }
    }
}

/// Raw normalized gamepad input state published by XInput/HID or macOS GameController.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GamepadInput {
    pub keys: u32,
    pub x: f32,
    pub y: f32,
    pub lt: f32,
    pub rt: f32,
}

impl GamepadInput {
    #[inline]
    pub fn apply_deadzone(value: f32) -> f32 {
        const DEADZONE: f32 = 0.16;
        let mag = ((value.abs() - DEADZONE) / (1.0 - DEADZONE)).clamp(0.0, 1.0);
        mag.copysign(value)
    }

    #[inline]
    pub fn has_meaningful_input(&self) -> bool {
        self.keys != 0
            || Self::apply_deadzone(self.x).abs() > 0.05
            || Self::apply_deadzone(self.y).abs() > 0.05
            || self.lt >= 0.20
            || self.rt >= 0.20
    }
}

/// Smoothed kinematic state for the floating controller held in Maru's 3-coil helical tail.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GamepadPose {
    pub active: bool,
    pub layout: GamepadLayout,
    pub keys: u32,
    pub x: f32,
    pub y: f32,
    pub left_lift: f32,
    pub right_lift: f32,
    pub recoil: f32,
    pub recoil_x: f32,
    pub badges: [f32; GamepadKey::COUNT],
    pub order: [u64; GamepadKey::COUNT],
    pub next_order: u64,
}

impl Default for GamepadPose {
    fn default() -> Self {
        Self {
            active: false,
            layout: GamepadLayout::Xbox,
            keys: 0,
            x: 0.0,
            y: 0.0,
            left_lift: 0.0,
            right_lift: 0.0,
            recoil: 0.0,
            recoil_x: 0.0,
            badges: [0.0; GamepadKey::COUNT],
            order: [0; GamepadKey::COUNT],
            next_order: 0,
        }
    }
}

impl GamepadPose {
    pub fn update(&mut self, input: GamepadInput, layout: Option<GamepadLayout>, dt: f32) {
        let Some(selected) = layout else {
            *self = Self::default();
            return;
        };
        self.active = true;
        self.layout = selected;

        let mut pressed = input.keys;
        let lt_thresh = if (self.keys & GamepadKey::Lt.bit()) != 0 {
            0.40
        } else {
            0.55
        };
        let rt_thresh = if (self.keys & GamepadKey::Rt.bit()) != 0 {
            0.40
        } else {
            0.55
        };
        if input.lt >= lt_thresh {
            pressed |= GamepadKey::Lt.bit();
        }
        if input.rt >= rt_thresh {
            pressed |= GamepadKey::Rt.bit();
        }

        let edges = pressed & !self.keys;
        let ease = |from: f32, to: f32, rate: f32| from + (to - from) * (1.0 - (-rate * dt).exp());

        self.x = ease(self.x, GamepadInput::apply_deadzone(input.x), 13.0);
        self.y = ease(self.y, GamepadInput::apply_deadzone(input.y), 13.0);

        let mut count = 0u32;
        let mut left_count = 0u32;
        for key in GamepadKey::ALL {
            let idx = key as usize;
            let down = (pressed & key.bit()) != 0;
            if idx < GamepadKey::Up as usize && down {
                count += 1;
                if key.is_left() {
                    left_count += 1;
                }
            }
            if (edges & key.bit()) != 0 {
                self.next_order = self.next_order.wrapping_add(1);
                self.order[idx] = self.next_order;
                self.recoil = 1.0;
                self.recoil_x = if key.is_left() { -1.0 } else { 1.0 };
            }
            self.badges[idx] = ease(
                self.badges[idx],
                if down { 1.0 } else { 0.0 },
                if down { 32.0 } else { 12.0 },
            );
        }
        let dpad_mask = GamepadKey::Up.bit()
            | GamepadKey::Down.bit()
            | GamepadKey::Left.bit()
            | GamepadKey::Right.bit();
        if (pressed & dpad_mask) != 0 {
            count += 1;
            left_count += 1;
        }
        self.keys = pressed;
        if edges == 0 {
            self.recoil = ease(self.recoil, 0.0, 13.0);
        }
        self.left_lift = ease(
            self.left_lift,
            if count >= 2 || left_count > 0 {
                1.0
            } else {
                0.0
            },
            22.0,
        );
        self.right_lift = ease(
            self.right_lift,
            if count >= 2 || count > left_count {
                1.0
            } else {
                0.0
            },
            22.0,
        );
    }

    #[inline]
    pub fn angle(&self, time: f32) -> f32 {
        (time * 2.6).sin() * 0.016
            + (self.right_lift - self.left_lift) * 0.075
            + self.x * 0.034
            + self.recoil_x * self.recoil * 0.043
    }

    #[inline]
    pub fn board_y(&self, time: f32) -> f32 {
        GAMEPAD_CENTER_Y + (time * 3.2).sin() * 1.8 + self.y * 1.2 + self.recoil * 2.1
    }

    #[inline]
    pub fn scale(&self) -> f32 {
        1.0 + self.recoil * 0.023
    }

    /// Returns up to 2 most-recent active button indices on the requested side (`on_left`).
    pub fn newest(&self, on_left: bool) -> [Option<GamepadKey>; 2] {
        let mut res: [Option<GamepadKey>; 2] = [None, None];
        let prior = |k: GamepadKey, other: Option<GamepadKey>| -> bool {
            let Some(o) = other else {
                return true;
            };
            let held = (self.keys & k.bit()) != 0;
            let o_held = (self.keys & o.bit()) != 0;
            if held != o_held {
                return held;
            }
            self.order[k as usize] > self.order[o as usize]
        };

        for k in GamepadKey::ALL {
            if k.is_left() != on_left || self.badges[k as usize] < 0.035 {
                continue;
            }
            if prior(k, res[0]) {
                res[1] = res[0];
                res[0] = Some(k);
            } else if prior(k, res[1]) {
                res[1] = Some(k);
            }
        }
        res
    }
}

/// Rigid transform for the floating gamepad body in canvas space.
#[derive(Debug, Clone, Copy)]
pub struct GamepadBoard {
    pub center: Vec2,
    pub scale: f32,
    pub cos: f32,
    pub sin: f32,
}

impl GamepadBoard {
    pub fn new(pose: &GamepadPose, time: f32, seat_x: f32) -> Self {
        let (sin, cos) = pose.angle(time).sin_cos();
        Self {
            center: Vec2::new(seat_x, pose.board_y(time)),
            scale: pose.scale(),
            cos,
            sin,
        }
    }

    #[inline]
    pub fn map(&self, x: f32, y: f32) -> Vec2 {
        Vec2::new(
            self.center.x + (x * self.cos - y * self.sin) * self.scale,
            self.center.y + (x * self.sin + y * self.cos) * self.scale,
        )
    }

    /// Computes front-paw position gripping or hovering over the controller side.
    pub fn paw_pos(
        &self,
        pose: &GamepadPose,
        on_left: bool,
        lift: f32,
        seat_x: f32,
        seat_y: f32,
    ) -> Vec2 {
        let sign = if on_left { -1.0 } else { 1.0 };
        let mut x = sign * GAMEPAD_PAW_X;
        let mut y = GAMEPAD_PAW_Y;
        if let Some(k) = pose.newest(on_left)[0]
            && (pose.keys & k.bit()) != 0
        {
            if matches!(k, GamepadKey::East | GamepadKey::Left) {
                x += sign * GAMEPAD_PAW_STEP_X;
            }
            if matches!(
                k,
                GamepadKey::West | GamepadKey::Right | GamepadKey::View | GamepadKey::Menu
            ) {
                x -= sign * GAMEPAD_PAW_STEP_X;
            }
            if matches!(
                k,
                GamepadKey::South | GamepadKey::Down | GamepadKey::Ls | GamepadKey::Rs
            ) {
                y += GAMEPAD_PAW_STEP_Y;
            }
            if matches!(
                k,
                GamepadKey::North | GamepadKey::Up | GamepadKey::Lt | GamepadKey::Rt
            ) {
                y -= GAMEPAD_PAW_STEP_Y;
            }
        }
        let target = self.map(x, y);
        let rest = Vec2::new(
            seat_x + sign * GAMEPAD_PAW_REST_X,
            seat_y + GAMEPAD_PAW_REST_Y,
        );
        rest.lerp(target, lift)
    }
}

/// Parametric point on the 3-coil helical tail wrap around the gamepad waist (`a in [0, 6*PI]`).
#[inline]
pub fn gamepad_coil_point(a: f32) -> Vec2 {
    Vec2::new(
        GAMEPAD_TAIL_HALF_SPAN * (1.0 - a / (3.0 * PI)) + a.sin() * GAMEPAD_TAIL_RADIUS_X,
        -a.cos() * GAMEPAD_TAIL_RADIUS_Y,
    )
}

/// Sampled centerline of Maru's tail wrapping 3 helical coils around the floating gamepad.
pub struct GamepadTailPath {
    pub points: Vec<Vec2>,
}

impl GamepadTailPath {
    pub const STEPS: usize = 18;
    pub const FIRST_COIL: usize = 2 * Self::STEPS;
    pub const LAST_COIL: usize = 8 * Self::STEPS;
    pub const TIP: usize = 9 * Self::STEPS;

    pub fn build(board: &GamepadBoard, time: f32, seat_x: f32, seat_y: f32) -> Self {
        let mut points = vec![Vec2::ZERO; Self::TIP + 1];
        let eval_seg = |pts: &mut [Vec2], from: usize, b: Vec2, c: Vec2, d: Vec2| {
            let a = pts[from];
            for i in 1..=Self::STEPS {
                let t = (i as f32) / (Self::STEPS as f32);
                let u = 1.0 - t;
                pts[from + i] = Vec2::new(
                    u * u * u * a.x
                        + 3.0 * u * u * t * b.x
                        + 3.0 * u * t * t * c.x
                        + t * t * t * d.x,
                    u * u * u * a.y
                        + 3.0 * u * u * t * b.y
                        + 3.0 * u * t * t * c.y
                        + t * t * t * d.y,
                );
            }
        };

        points[0] = Vec2::new(seat_x + GAMEPAD_TAIL_ROOT_X, seat_y + GAMEPAD_TAIL_ROOT_Y);
        let bend = Vec2::new(
            seat_x + GAMEPAD_TAIL_BEND_X,
            board.center.y + GAMEPAD_TAIL_BEND_Y + (time * 3.0).sin() * 1.2,
        );
        eval_seg(
            &mut points,
            0,
            Vec2::new(seat_x + GAMEPAD_TAIL_FIRST_X, seat_y + GAMEPAD_TAIL_FIRST_Y),
            Vec2::new(
                seat_x + GAMEPAD_TAIL_SECOND_X,
                board.center.y + GAMEPAD_TAIL_SECOND_Y,
            ),
            bend,
        );
        let coil0 = board.map(gamepad_coil_point(0.0).x, gamepad_coil_point(0.0).y);
        eval_seg(
            &mut points,
            Self::STEPS,
            Vec2::new(
                bend.x + GAMEPAD_TAIL_RETURN_X,
                bend.y + GAMEPAD_TAIL_RETURN_Y,
            ),
            board.map(GAMEPAD_TAIL_BRIDGE_X, GAMEPAD_TAIL_BRIDGE_Y),
            coil0,
        );
        for (offset, slot) in points[(Self::FIRST_COIL + 1)..=Self::LAST_COIL]
            .iter_mut()
            .enumerate()
        {
            let turn = ((offset + 1) as f32) / (Self::STEPS as f32) * PI;
            let p = gamepad_coil_point(turn);
            *slot = board.map(p.x, p.y);
        }
        eval_seg(
            &mut points,
            Self::LAST_COIL,
            board.map(GAMEPAD_TAIL_TIP_C1_X, GAMEPAD_TAIL_TIP_C1_Y),
            board.map(GAMEPAD_TAIL_TIP_C2_X, GAMEPAD_TAIL_TIP_C2_Y),
            board.map(GAMEPAD_TAIL_TIP_X, GAMEPAD_TAIL_TIP_Y),
        );
        Self { points }
    }
}

/// Bilinear coordinate mapping on the 2.5D Pen Tablet quad (adapts cleanly to Left-Handed desk!).
#[inline]
pub fn tablet_quad_point(u: f32, v: f32, handedness: DeskHandedness) -> Vec2 {
    let (tl, tr, bl, br) = match handedness {
        DeskHandedness::RightHanded => (
            Vec2::new(18.0, 235.0),
            Vec2::new(94.0, 240.0),
            Vec2::new(13.0, 284.0),
            Vec2::new(91.0, 289.0),
        ),
        DeskHandedness::LeftHanded => (
            Vec2::new(266.0, 240.0),
            Vec2::new(342.0, 235.0),
            Vec2::new(269.0, 289.0),
            Vec2::new(347.0, 284.0),
        ),
    };
    let top = tl.lerp(tr, u);
    let bot = bl.lerp(br, u);
    top.lerp(bot, v)
}
