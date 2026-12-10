//! Bespoke character specification for Maru (chonky grey-brown mackerel tabby)
//! and Live "Recolor Everything" desk peripheral themes.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Rgba8 {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba8 {
    #[inline]
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    #[inline]
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    #[inline]
    pub const fn with_alpha(self, a: u8) -> Self {
        Self { a, ..self }
    }

    #[inline]
    pub fn blend(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let lerp_u8 = |a: u8, b: u8| -> u8 {
            ((a as f32) + ((b as f32) - (a as f32)) * t)
                .round()
                .clamp(0.0, 255.0) as u8
        };
        Self {
            r: lerp_u8(self.r, other.r),
            g: lerp_u8(self.g, other.g),
            b: lerp_u8(self.b, other.b),
            a: lerp_u8(self.a, other.a),
        }
    }

    #[inline]
    pub fn luminance(self) -> f32 {
        (0.2126 * (self.r as f32) + 0.7152 * (self.g as f32) + 0.0722 * (self.b as f32)) / 255.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CatProportions {
    pub body_width: f32,
    pub head_scale: f32,
    pub cheek_fullness: f32,
    pub neck_width: f32,
    pub ear_size: f32,
    pub ear_base_width: f32,
    pub ear_pointiness: f32,
    pub ear_spacing: f32,
    pub tail_length: f32,
    pub tail_thickness: f32,
    pub paw_stagger: f32,
    pub arm_spacing: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EyeAppearance {
    /// Upper shadow tint of the iris gradient.
    pub iris_top: Rgba8,
    /// Primary chartreuse / olive-gold mid iris color.
    pub iris_mid: Rgba8,
    /// Warm bright lower iris highlight.
    pub iris_bottom: Rgba8,
    /// Crisp dark eyeliner rim framing Maru's eyes.
    pub eyeliner_rim: Rgba8,
    /// Pupil fill color.
    pub pupil: Rgba8,
    /// Happy closed-eye / sleep-arc stroke color.
    pub closed_lid: Rgba8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatPalette {
    /// 5-stop horizontal fur gradient across Maru's chonky grey-brown coat.
    pub coat_gradient: [Rgba8; 5],
    /// Primary bold charcoal mackerel stripe color.
    pub stripe_dark: Rgba8,
    /// Secondary smoky grey-brown tabby stripe color.
    pub stripe_soft: Rgba8,
    /// Warm lighter ticking highlight on nose bridge & eyebrows.
    pub fur_highlight: Rgba8,
    /// Warm sandy-cream lower belly outer feather color.
    pub belly_outer: Rgba8,
    /// Warm sandy-cream lower belly core color.
    pub belly_core: Rgba8,
    /// Off-white / cream whisker pads & chin.
    pub muzzle_cream: Rgba8,
    /// Subtle whisker follicle dots.
    pub whisker_dots: Rgba8,
    /// Outer ear grey-brown fur.
    pub ear_outer: Rgba8,
    /// Dusty rose-pink inner ear.
    pub ear_inner: Rgba8,
    /// Dark charcoal lynx-tip ear tuft.
    pub ear_lynx_tip: Rgba8,
    /// Front & hind leg base fur.
    pub leg_base: Rgba8,
    /// Smoky dark charcoal paws (authentic to Maru — no white socks).
    pub paw_dark: Rgba8,
    /// Subtle toe crease & leg outline ink.
    pub crease: Rgba8,
    /// Plush tail base color.
    pub tail_base: Rgba8,
    /// Solid jet-black tail tip (last ~22%).
    pub tail_tip: Rgba8,
    /// Warm terracotta-pink triangle nose.
    pub nose_fill: Rgba8,
    /// Subtle charcoal nose outline.
    pub nose_rim: Rgba8,
    /// Optional gentle mouth stroke.
    pub mouth: Rgba8,
    /// Bright off-white whiskers.
    pub whiskers: Rgba8,
    /// Cozy warm charcoal silhouette outline.
    pub outline: Rgba8,
    /// Floating heart particle fill color (Littleone video style).
    pub heart_color: Rgba8,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CatCharacterSpec {
    pub name: &'static str,
    pub proportions: CatProportions,
    pub palette: CatPalette,
    pub eyes: EyeAppearance,
    /// Minimalist face (false) hides the neutral ω mouth while keeping Maru's cute pink nose;
    /// true adds a tiny soft ω mouth below the nose.
    pub show_neutral_mouth: bool,
    /// When typing with one paw and mouse idle, curl the resting paw softly against the chest.
    pub cozy_tuck_paw: bool,
}

impl CatCharacterSpec {
    /// Canonical 2.5D character specification for **Maru** (Chonky Grey-Brown Mackerel Tabby),
    /// extracted directly from the four reference photographs.
    pub const fn maru() -> Self {
        Self {
            name: "Maru",
            proportions: CatProportions {
                body_width: 1.05,
                head_scale: 1.04,
                cheek_fullness: 0.94,
                neck_width: 1.08,
                ear_size: 1.00,
                ear_base_width: 0.86,
                ear_pointiness: 1.22,
                ear_spacing: 0.85,
                tail_length: 1.05,
                tail_thickness: 1.18,
                paw_stagger: 0.20,
                arm_spacing: 1.02,
            },
            palette: CatPalette {
                // Cool-warm taupe grey-brown tabby coat (darker shoulders/flanks, lighter center)
                coat_gradient: [
                    Rgba8::rgb(0x5E, 0x58, 0x4F),
                    Rgba8::rgb(0x78, 0x71, 0x66),
                    Rgba8::rgb(0x95, 0x8D, 0x80),
                    Rgba8::rgb(0x80, 0x79, 0x6D),
                    Rgba8::rgb(0x62, 0x5C, 0x52),
                ],
                stripe_dark: Rgba8::rgb(0x3C, 0x34, 0x2E),
                stripe_soft: Rgba8::rgb(0x63, 0x57, 0x4C),
                fur_highlight: Rgba8::rgb(0xB3, 0xAA, 0x9B),
                belly_outer: Rgba8::rgb(0xCC, 0xB7, 0x96),
                belly_core: Rgba8::rgb(0xDF, 0xCE, 0xB0),
                muzzle_cream: Rgba8::rgb(0xED, 0xE8, 0xDF),
                whisker_dots: Rgba8::rgba(0x5A, 0x53, 0x4A, 0x82),
                ear_outer: Rgba8::rgb(0x6D, 0x67, 0x5D),
                ear_inner: Rgba8::rgb(0xD9, 0xB2, 0xB3),
                ear_lynx_tip: Rgba8::rgb(0x23, 0x21, 0x1F),
                leg_base: Rgba8::rgb(0x80, 0x78, 0x6C),
                paw_dark: Rgba8::rgb(0x45, 0x41, 0x3C),
                crease: Rgba8::rgba(0x2A, 0x27, 0x24, 0xB8),
                tail_base: Rgba8::rgb(0x87, 0x7F, 0x73),
                tail_tip: Rgba8::rgb(0x1D, 0x1C, 0x1B),
                nose_fill: Rgba8::rgb(0xD4, 0x8B, 0x7D),
                nose_rim: Rgba8::rgb(0x4A, 0x3B, 0x36),
                mouth: Rgba8::rgba(0x4E, 0x45, 0x3F, 0xBA),
                whiskers: Rgba8::rgba(0xF3, 0xF1, 0xEB, 0xDA),
                outline: Rgba8::rgba(0x39, 0x2F, 0x29, 0xE6),
                heart_color: Rgba8::rgb(0xFA, 0xD2, 0x4D),
            },
            eyes: EyeAppearance {
                iris_top: Rgba8::rgb(0x9D, 0xA3, 0x5B),
                iris_mid: Rgba8::rgb(0xC6, 0xCB, 0x7C),
                iris_bottom: Rgba8::rgb(0xE1, 0xE5, 0x9E),
                eyeliner_rim: Rgba8::rgb(0x22, 0x20, 0x1E),
                pupil: Rgba8::rgb(0x16, 0x15, 0x14),
                closed_lid: Rgba8::rgb(0x2A, 0x26, 0x22),
            },
            show_neutral_mouth: true,
            cozy_tuck_paw: true,
        }
    }
}

/// Live "Recolor Everything" theme for keyboard chassis, keycaps, key glow, and mouse.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DeskTheme {
    pub name: String,
    pub kb_base: Rgba8,
    pub kb_deck: Rgba8,
    pub key_fill: Rgba8,
    pub key_border: Rgba8,
    pub key_accent: Rgba8,
    pub mouse_body: Rgba8,
    pub mouse_border: Rgba8,
    pub scroll_wheel: Rgba8,
    /// Emissive per-key press highlight color (Littleone video style).
    pub key_press_glow: Rgba8,
    /// Independent L/R mouse button press highlight color.
    pub mouse_click_glow: Rgba8,
    /// Scroll wheel active highlight color.
    pub scroll_glow: Rgba8,
    /// 1-switch setting to toggle printed QWERTY legends on keycaps.
    pub show_keycap_legends: bool,
    /// Override dark/light legend ink; `None` chooses automatically from each key's fill luminance.
    pub dark_legend_text: Option<bool>,
    /// Optional 5-row vertical gradient keycap fills (Row 0 Esc/Numbers -> Row 4 Spacebar).
    #[serde(default)]
    pub key_row_fills: Option<[Rgba8; 5]>,
    /// Optional Ajazz-style mini OLED display & side rotary knob on the top-right physical corner.
    #[serde(default)]
    pub has_mini_screen: bool,
}

impl Default for DeskTheme {
    fn default() -> Self {
        Self::sakura_plum_gradient()
    }
}

impl DeskTheme {
    /// Default theme modeled after the 5-row slate-plum to pastel sakura-pink gradient 65% board,
    /// matte black chassis, glowing rose-pink backlit deck, and mini OLED screen + rotary knob.
    pub fn sakura_plum_gradient() -> Self {
        Self {
            name: "Sakura Plum Gradient".into(),
            kb_base: Rgba8::rgb(0x1C, 0x1E, 0x26),
            kb_deck: Rgba8::rgb(0xF2, 0x94, 0xBF),
            key_fill: Rgba8::rgb(0xC2, 0x8D, 0xA9),
            key_border: Rgba8::rgba(0x2E, 0x20, 0x35, 0xBA),
            key_accent: Rgba8::rgb(0xF5, 0x82, 0xB8),
            mouse_body: Rgba8::rgb(0x26, 0x28, 0x33),
            mouse_border: Rgba8::rgb(0x14, 0x15, 0x1D),
            scroll_wheel: Rgba8::rgb(0xF2, 0xA7, 0xCA),
            key_press_glow: Rgba8::rgb(0xFF, 0x6B, 0xB5),
            mouse_click_glow: Rgba8::rgb(0xFF, 0x78, 0xBC),
            scroll_glow: Rgba8::rgb(0xFF, 0x78, 0xBC),
            show_keycap_legends: false,
            dark_legend_text: None,
            key_row_fills: Some([
                Rgba8::rgb(0x57, 0x5E, 0x78), // Row 0: Esc & Numbers (dark smoky slate-plum)
                Rgba8::rgb(0x8E, 0x7A, 0x9E), // Row 1: QWERTY (dusty twilight lavender)
                Rgba8::rgb(0xC2, 0x8D, 0xA9), // Row 2: ASDF (muted mauve-rose)
                Rgba8::rgb(0xE4, 0xB5, 0xCE), // Row 3: ZXCV (soft pastel blush pink)
                Rgba8::rgb(0xF8, 0xDB, 0xF0), // Row 4: Spacebar & Bottom (pale sakura pink)
            ]),
            has_mini_screen: true,
        }
    }

    /// Video aesthetic: charcoal case, creamy keycaps, warm orange accents, bright lime press glow.
    pub fn cozy_cream_lime() -> Self {
        Self {
            name: "Cozy Cream & Lime".into(),
            kb_base: Rgba8::rgb(0x1B, 0x1C, 0x21),
            kb_deck: Rgba8::rgb(0x26, 0x27, 0x2E),
            key_fill: Rgba8::rgb(0xFA, 0xF8, 0xF2),
            key_border: Rgba8::rgba(0xC6, 0xC2, 0xB8, 0xCC),
            key_accent: Rgba8::rgb(0xF5, 0xA8, 0x3D),
            mouse_body: Rgba8::rgb(0xFA, 0xF8, 0xF2),
            mouse_border: Rgba8::rgb(0x28, 0x29, 0x30),
            scroll_wheel: Rgba8::rgb(0xD8, 0xC6, 0xA8),
            key_press_glow: Rgba8::rgb(0x4D, 0xD8, 0x65),
            mouse_click_glow: Rgba8::rgb(0xF5, 0xA6, 0x23),
            scroll_glow: Rgba8::rgb(0xF5, 0x9D, 0x2A),
            show_keycap_legends: false,
            dark_legend_text: None,
            key_row_fills: None,
            has_mini_screen: false,
        }
    }

    /// Video `00:10` showcase: pastel mint keyboard chassis with coral accents and fresh green glow.
    pub fn pastel_mint() -> Self {
        Self {
            name: "Pastel Mint".into(),
            kb_base: Rgba8::rgb(0x88, 0xD6, 0xA0),
            kb_deck: Rgba8::rgb(0xA6, 0xE6, 0xB9),
            key_fill: Rgba8::rgb(0xFB, 0xFA, 0xF6),
            key_border: Rgba8::rgba(0x7B, 0xB8, 0x8F, 0xB8),
            key_accent: Rgba8::rgb(0xF5, 0x9B, 0x52),
            mouse_body: Rgba8::rgb(0xF7, 0xFC, 0xF8),
            mouse_border: Rgba8::rgb(0x2D, 0x3E, 0x33),
            scroll_wheel: Rgba8::rgb(0xF5, 0x9B, 0x52),
            key_press_glow: Rgba8::rgb(0x34, 0xC7, 0x7B),
            mouse_click_glow: Rgba8::rgb(0xF5, 0x9B, 0x52),
            scroll_glow: Rgba8::rgb(0x34, 0xC7, 0x7B),
            show_keycap_legends: true,
            dark_legend_text: None,
            key_row_fills: None,
            has_mini_screen: false,
        }
    }

    /// Video `00:11` showcase: deep indigo-navy keyboard chassis with crisp ivory keys.
    pub fn midnight_navy() -> Self {
        Self {
            name: "Midnight Navy".into(),
            kb_base: Rgba8::rgb(0x24, 0x2B, 0x4A),
            kb_deck: Rgba8::rgb(0x30, 0x39, 0x61),
            key_fill: Rgba8::rgb(0xF7, 0xF6, 0xF0),
            key_border: Rgba8::rgba(0xA6, 0xAE, 0xC4, 0xBA),
            key_accent: Rgba8::rgb(0xF5, 0xAD, 0x42),
            mouse_body: Rgba8::rgb(0xF7, 0xF6, 0xF0),
            mouse_border: Rgba8::rgb(0x24, 0x2B, 0x4A),
            scroll_wheel: Rgba8::rgb(0xF5, 0xAD, 0x42),
            key_press_glow: Rgba8::rgb(0x4F, 0xC3, 0xF7),
            mouse_click_glow: Rgba8::rgb(0xF5, 0xAD, 0x42),
            scroll_glow: Rgba8::rgb(0x4F, 0xC3, 0xF7),
            show_keycap_legends: true,
            dark_legend_text: None,
            key_row_fills: None,
            has_mini_screen: false,
        }
    }

    /// KuroCat dark hacker preset with acid-lime accents.
    pub fn midnight_hacker() -> Self {
        Self {
            name: "Midnight Hacker".into(),
            kb_base: Rgba8::rgb(0x0F, 0x10, 0x14),
            kb_deck: Rgba8::rgb(0x1A, 0x1B, 0x21),
            key_fill: Rgba8::rgb(0x36, 0x38, 0x40),
            key_border: Rgba8::rgba(0x1C, 0x1D, 0x21, 0xF2),
            key_accent: Rgba8::rgb(0xC4, 0xF0, 0x40),
            mouse_body: Rgba8::rgb(0x33, 0x35, 0x3D),
            mouse_border: Rgba8::rgb(0x14, 0x15, 0x1A),
            scroll_wheel: Rgba8::rgb(0xC4, 0xF0, 0x40),
            key_press_glow: Rgba8::rgb(0xC4, 0xF0, 0x40),
            mouse_click_glow: Rgba8::rgb(0xC4, 0xF0, 0x40),
            scroll_glow: Rgba8::rgb(0xC4, 0xF0, 0x40),
            show_keycap_legends: true,
            dark_legend_text: Some(false),
            key_row_fills: None,
            has_mini_screen: false,
        }
    }

    /// Retro beige & terracotta keyboard preset.
    pub fn retro_cream() -> Self {
        Self {
            name: "Retro Cream".into(),
            kb_base: Rgba8::rgb(0x40, 0x3D, 0x38),
            kb_deck: Rgba8::rgb(0x61, 0x5C, 0x54),
            key_fill: Rgba8::rgb(0xE6, 0xE0, 0xD1),
            key_border: Rgba8::rgba(0xAD, 0xA6, 0x99, 0xD8),
            key_accent: Rgba8::rgb(0xE0, 0x6B, 0x3D),
            mouse_body: Rgba8::rgb(0xE6, 0xE0, 0xD1),
            mouse_border: Rgba8::rgb(0x47, 0x42, 0x3D),
            scroll_wheel: Rgba8::rgb(0xE0, 0x6B, 0x3D),
            key_press_glow: Rgba8::rgb(0xE0, 0x6B, 0x3D),
            mouse_click_glow: Rgba8::rgb(0xE0, 0x6B, 0x3D),
            scroll_glow: Rgba8::rgb(0xE0, 0x6B, 0x3D),
            show_keycap_legends: true,
            dark_legend_text: Some(true),
            key_row_fills: None,
            has_mini_screen: false,
        }
    }

    #[inline]
    pub fn use_dark_legend(&self) -> bool {
        self.dark_legend_text
            .unwrap_or_else(|| self.key_fill.luminance() >= 0.45)
    }
}
