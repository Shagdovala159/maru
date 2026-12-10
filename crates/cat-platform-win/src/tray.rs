//! Native Win32 System Tray (`Shell_NotifyIconW`), procedural 32x32 Maru icon,
//! and right-click context menu hosted on a dedicated `menu_owner_hwnd`.

use crate::autostart;
use crate::config::{AppConfig, ObsCaptureMode};
use cat_audio::{PurrMode, SwitchProfile};
use cat_character::DeskTheme;
use cat_rig::{DeskHandedness, GamepadMode, TabletMode};
use std::ffi::c_void;
use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform,
};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
    DeleteObject, GetDC, ReleaseDC,
};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIIF_NOSOUND, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, DestroyIcon, DestroyMenu, HICON, HMENU,
    ICONINFO, MF_CHECKED, MF_DISABLED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, MF_UNCHECKED,
    SetForegroundWindow, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON,
    TrackPopupMenu, WM_APP,
};
use windows::core::PCWSTR;

pub const WM_TRAYICON: u32 = WM_APP + 1;
pub const TRAY_ICON_ID: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum MenuCommand {
    OpenSettings = 1000,
    ToggleVisible = 1001,
    ToggleClickThrough = 1002,
    ToggleTopmost = 1003,
    ToggleAutoHideFs = 1004,
    ToggleKeyLegends = 1005,
    ToggleLeftHanded = 1006,
    ToggleLevelKeyboard = 1007,
    ToggleKeyPills = 1008,
    ToggleMousePills = 1009,
    ToggleMarquee = 1010,
    ToggleWhiteOutline = 1011,
    ToggleTuckPaw = 1012,
    ToggleAlwaysHunt = 1013,
    ToggleFootEasterEgg = 1014,
    ToggleTailEasterEgg = 1015,
    TogglePetInteraction = 1016,
    ToggleEnableAnger = 1017,
    ToggleCozyAppreciation = 1018,
    ToggleDragAnimation = 1019,
    ThemeCozyCreamLime = 1020,
    ThemePastelMint = 1021,
    ThemeMidnightNavy = 1022,
    ThemeMidnightHacker = 1023,
    ThemeRetroCream = 1024,
    ThemeSakuraPlumGradient = 1025,
    Scale65 = 1030,
    Scale85 = 1031,
    Scale100 = 1032,
    Scale125 = 1033,
    Scale150 = 1034,
    ResetPosition = 1040,
    RelaunchAdmin = 1041,
    AudioSwitchOff = 1050,
    AudioSwitchLinear = 1051,
    AudioSwitchTactile = 1052,
    AudioSwitchClicky = 1053,
    AudioSwitchMahjong = 1054,
    AudioToggleMouseClick = 1055,
    AudioToggleScrollTick = 1056,
    AudioPurrOff = 1057,
    AudioPurrPetOrSleep = 1058,
    AudioPurrAmbient = 1059,
    TogglePasswordPrivacy = 1060,
    ToggleAutoHeadphones = 1061,
    TabletAuto = 1062,
    TabletOn = 1063,
    TabletOff = 1064,
    GamepadAuto = 1065,
    GamepadXbox = 1066,
    GamepadPlayStation = 1067,
    GamepadSwitchPro = 1068,
    GamepadOff = 1069,
    ObsOff = 1070,
    ObsTransparent = 1071,
    ObsGreenScreen = 1072,
    ToggleObsHideDesktop = 1073,
    ToggleStartWithWindows = 1074,
    AudioSwitchPiano = 1075,
    Quit = 1099,
}

impl MenuCommand {
    pub fn from_u32(v: u32) -> Option<Self> {
        match v {
            1000 => Some(Self::OpenSettings),
            1001 => Some(Self::ToggleVisible),
            1002 => Some(Self::ToggleClickThrough),
            1003 => Some(Self::ToggleTopmost),
            1004 => Some(Self::ToggleAutoHideFs),
            1005 => Some(Self::ToggleKeyLegends),
            1006 => Some(Self::ToggleLeftHanded),
            1007 => Some(Self::ToggleLevelKeyboard),
            1008 => Some(Self::ToggleKeyPills),
            1009 => Some(Self::ToggleMousePills),
            1010 => Some(Self::ToggleMarquee),
            1011 => Some(Self::ToggleWhiteOutline),
            1012 => Some(Self::ToggleTuckPaw),
            1013 => Some(Self::ToggleAlwaysHunt),
            1014 => Some(Self::ToggleFootEasterEgg),
            1015 => Some(Self::ToggleTailEasterEgg),
            1016 => Some(Self::TogglePetInteraction),
            1017 => Some(Self::ToggleEnableAnger),
            1018 => Some(Self::ToggleCozyAppreciation),
            1019 => Some(Self::ToggleDragAnimation),
            1020 => Some(Self::ThemeCozyCreamLime),
            1021 => Some(Self::ThemePastelMint),
            1022 => Some(Self::ThemeMidnightNavy),
            1023 => Some(Self::ThemeMidnightHacker),
            1024 => Some(Self::ThemeRetroCream),
            1025 => Some(Self::ThemeSakuraPlumGradient),
            1030 => Some(Self::Scale65),
            1031 => Some(Self::Scale85),
            1032 => Some(Self::Scale100),
            1033 => Some(Self::Scale125),
            1034 => Some(Self::Scale150),
            1040 => Some(Self::ResetPosition),
            1041 => Some(Self::RelaunchAdmin),
            1050 => Some(Self::AudioSwitchOff),
            1051 => Some(Self::AudioSwitchLinear),
            1052 => Some(Self::AudioSwitchTactile),
            1053 => Some(Self::AudioSwitchClicky),
            1054 => Some(Self::AudioSwitchMahjong),
            1055 => Some(Self::AudioToggleMouseClick),
            1056 => Some(Self::AudioToggleScrollTick),
            1057 => Some(Self::AudioPurrOff),
            1058 => Some(Self::AudioPurrPetOrSleep),
            1059 => Some(Self::AudioPurrAmbient),
            1060 => Some(Self::TogglePasswordPrivacy),
            1061 => Some(Self::ToggleAutoHeadphones),
            1062 => Some(Self::TabletAuto),
            1063 => Some(Self::TabletOn),
            1064 => Some(Self::TabletOff),
            1065 => Some(Self::GamepadAuto),
            1066 => Some(Self::GamepadXbox),
            1067 => Some(Self::GamepadPlayStation),
            1068 => Some(Self::GamepadSwitchPro),
            1069 => Some(Self::GamepadOff),
            1070 => Some(Self::ObsOff),
            1071 => Some(Self::ObsTransparent),
            1072 => Some(Self::ObsGreenScreen),
            1073 => Some(Self::ToggleObsHideDesktop),
            1074 => Some(Self::ToggleStartWithWindows),
            1075 => Some(Self::AudioSwitchPiano),
            1099 => Some(Self::Quit),
            _ => None,
        }
    }
}

fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn copy_wide_trunc(dst: &mut [u16], text: &str) {
    dst.fill(0);
    let max_len = dst.len().saturating_sub(1);
    for (slot, ch) in dst.iter_mut().take(max_len).zip(text.encode_utf16()) {
        *slot = ch;
    }
}

/// Procedurally draws a 32x32 Maru tabby head icon into an `HICON` (zero external icon assets).
pub fn create_maru_tray_icon() -> HICON {
    const SIZE: u32 = 32;
    let Some(mut pm) = Pixmap::new(SIZE, SIZE) else {
        return HICON::default();
    };
    let ts = Transform::identity();
    let paint_rgba = |r: u8, g: u8, b: u8, a: u8| {
        let mut p = Paint::default();
        p.set_color(Color::from_rgba8(r, g, b, a));
        p.anti_alias = true;
        p
    };

    // Ears (taupe-grey outer + dusty pink inner)
    let mut ear_l = PathBuilder::new();
    ear_l.move_to(5.0, 15.0);
    ear_l.line_to(4.0, 4.0);
    ear_l.line_to(13.5, 9.5);
    ear_l.close();
    if let Some(p) = ear_l.finish() {
        pm.fill_path(
            &p,
            &paint_rgba(0x6E, 0x69, 0x60, 255),
            FillRule::Winding,
            ts,
            None,
        );
    }
    let mut ear_r = PathBuilder::new();
    ear_r.move_to(27.0, 15.0);
    ear_r.line_to(28.0, 4.0);
    ear_r.line_to(18.5, 9.5);
    ear_r.close();
    if let Some(p) = ear_r.finish() {
        pm.fill_path(
            &p,
            &paint_rgba(0x6E, 0x69, 0x60, 255),
            FillRule::Winding,
            ts,
            None,
        );
    }

    let mut in_l = PathBuilder::new();
    in_l.move_to(6.8, 12.5);
    in_l.line_to(6.2, 6.8);
    in_l.line_to(11.2, 10.2);
    in_l.close();
    if let Some(p) = in_l.finish() {
        pm.fill_path(
            &p,
            &paint_rgba(0xD9, 0xB2, 0xB3, 255),
            FillRule::Winding,
            ts,
            None,
        );
    }
    let mut in_r = PathBuilder::new();
    in_r.move_to(25.2, 12.5);
    in_r.line_to(25.8, 6.8);
    in_r.line_to(20.8, 10.2);
    in_r.close();
    if let Some(p) = in_r.finish() {
        pm.fill_path(
            &p,
            &paint_rgba(0xD9, 0xB2, 0xB3, 255),
            FillRule::Winding,
            ts,
            None,
        );
    }

    // Chonky round head
    if let Some(head) = PathBuilder::from_circle(16.0, 18.0, 12.2) {
        pm.fill_path(
            &head,
            &paint_rgba(0x8C, 0x84, 0x77, 255),
            FillRule::Winding,
            ts,
            None,
        );
        let stroke = Stroke {
            width: 1.5,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Default::default()
        };
        pm.stroke_path(&head, &paint_rgba(0x2B, 0x28, 0x25, 255), &stroke, ts, None);
    }

    // Off-white muzzle oval
    if let Some(muzzle) = PathBuilder::from_circle(16.0, 23.0, 5.5) {
        pm.fill_path(
            &muzzle,
            &paint_rgba(0xED, 0xE8, 0xDF, 235),
            FillRule::Winding,
            ts,
            None,
        );
    }

    // Forehead tabby M stripes
    let mut m_pb = PathBuilder::new();
    m_pb.move_to(12.0, 11.5);
    m_pb.line_to(13.5, 8.2);
    m_pb.line_to(16.0, 11.0);
    m_pb.line_to(18.5, 8.2);
    m_pb.line_to(20.0, 11.5);
    if let Some(m_path) = m_pb.finish() {
        let stroke = Stroke {
            width: 1.5,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Default::default()
        };
        pm.stroke_path(
            &m_path,
            &paint_rgba(0x25, 0x23, 0x21, 255),
            &stroke,
            ts,
            None,
        );
    }

    // Olive-chartreuse eyes with dark rim & dark pupil
    for ex in [11.2_f32, 20.8_f32] {
        if let Some(rim) = PathBuilder::from_circle(ex, 17.5, 3.2) {
            pm.fill_path(
                &rim,
                &paint_rgba(0x22, 0x20, 0x1E, 255),
                FillRule::Winding,
                ts,
                None,
            );
        }
        if let Some(iris) = PathBuilder::from_circle(ex, 17.5, 2.5) {
            pm.fill_path(
                &iris,
                &paint_rgba(0xC5, 0xCA, 0x7B, 255),
                FillRule::Winding,
                ts,
                None,
            );
        }
        if let Some(pupil) = PathBuilder::from_circle(ex, 17.5, 1.35) {
            pm.fill_path(
                &pupil,
                &paint_rgba(0x1C, 0x1A, 0x18, 255),
                FillRule::Winding,
                ts,
                None,
            );
        }
        if let Some(spec) = PathBuilder::from_circle(ex - 0.8, 16.7, 0.7) {
            pm.fill_path(
                &spec,
                &paint_rgba(255, 255, 255, 255),
                FillRule::Winding,
                ts,
                None,
            );
        }
    }

    // Terracotta-pink nose
    if let Some(nose) = PathBuilder::from_circle(16.0, 21.5, 1.8) {
        pm.fill_path(
            &nose,
            &paint_rgba(0xD4, 0x8B, 0x7D, 255),
            FillRule::Winding,
            ts,
            None,
        );
    }

    unsafe {
        let screen_dc = GetDC(HWND::default());
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: SIZE as i32,
                biHeight: -(SIZE as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let Ok(color_bmp) = CreateDIBSection(screen_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
        else {
            let _ = ReleaseDC(HWND::default(), screen_dc);
            return HICON::default();
        };
        let _ = ReleaseDC(HWND::default(), screen_dc);
        if bits.is_null() {
            let _ = DeleteObject(color_bmp);
            return HICON::default();
        }

        let dst = std::slice::from_raw_parts_mut(bits.cast::<u8>(), (SIZE * SIZE * 4) as usize);
        cat_renderer::CatRenderer::write_bgra_premultiplied(&pm, dst);

        let mask_bmp = CreateBitmap(SIZE as i32, SIZE as i32, 1, 1, None);
        let ii = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask_bmp,
            hbmColor: color_bmp,
        };
        let icon = CreateIconIndirect(&ii).unwrap_or_default();
        let _ = DeleteObject(color_bmp);
        let _ = DeleteObject(mask_bmp);
        icon
    }
}

pub struct TrayHost {
    nid: NOTIFYICONDATAW,
    icon: HICON,
    registered: bool,
}

impl Default for TrayHost {
    fn default() -> Self {
        Self::new()
    }
}

impl TrayHost {
    pub fn new() -> Self {
        Self {
            nid: NOTIFYICONDATAW::default(),
            icon: HICON::default(),
            registered: false,
        }
    }

    pub fn register(&mut self, owner_hwnd: HWND) {
        if self.icon.0.is_null() {
            self.icon = create_maru_tray_icon();
        }
        self.nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: owner_hwnd,
            uID: TRAY_ICON_ID,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: WM_TRAYICON,
            hIcon: self.icon,
            ..Default::default()
        };
        copy_wide_trunc(&mut self.nid.szTip, "Maru");
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.nid);
            self.registered = Shell_NotifyIconW(NIM_ADD, &self.nid).as_bool();
        }
    }

    pub fn show_balloon(&self, title: &str, body: &str) {
        if !self.registered {
            return;
        }
        let mut b = self.nid;
        b.uFlags = NIF_INFO;
        b.dwInfoFlags = NIIF_INFO | NIIF_NOSOUND;
        copy_wide_trunc(&mut b.szInfoTitle, title);
        copy_wide_trunc(&mut b.szInfo, body);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &b);
        }
    }

    pub fn remove(&mut self) {
        unsafe {
            if self.registered && !self.nid.hWnd.0.is_null() {
                let _ = Shell_NotifyIconW(NIM_DELETE, &self.nid);
            }
            if !self.icon.0.is_null() {
                let _ = DestroyIcon(self.icon);
                self.icon = HICON::default();
            }
        }
        self.registered = false;
        self.nid.hWnd = HWND::default();
    }
}

impl Drop for TrayHost {
    fn drop(&mut self) {
        self.remove();
    }
}

fn append_item(menu: HMENU, cmd: MenuCommand, label: &str, checked: bool) {
    let w = wide_null(label);
    let flags = MF_STRING | if checked { MF_CHECKED } else { MF_UNCHECKED };
    unsafe {
        let _ = AppendMenuW(menu, flags, cmd as usize, PCWSTR(w.as_ptr()));
    }
}

fn append_sep(menu: HMENU) {
    unsafe {
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    }
}

fn append_disabled_header(menu: HMENU, label: &str) {
    let w = wide_null(label);
    unsafe {
        let _ = AppendMenuW(
            menu,
            MF_STRING | MF_DISABLED | MF_GRAYED,
            0,
            PCWSTR(w.as_ptr()),
        );
    }
}

/// Shows the native Win32 popup menu owned by `menu_owner_hwnd` and returns the selected command.
pub fn show_context_menu(
    menu_owner_hwnd: HWND,
    pt: POINT,
    cfg: &AppConfig,
    is_visible: bool,
    is_elevated: bool,
    today_keys: u64,
    total_pets: u64,
) -> Option<MenuCommand> {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return None;
        };

        append_disabled_header(
            menu,
            &format!("Maru  |  Today: {today_keys} keys  |  Pets: {total_pets}"),
        );
        append_sep(menu);

        append_item(
            menu,
            MenuCommand::OpenSettings,
            "Settings & Recolor Studio...",
            false,
        );
        append_sep(menu);

        append_item(
            menu,
            MenuCommand::ToggleVisible,
            if is_visible { "Hide Maru" } else { "Show Maru" },
            false,
        );
        append_item(
            menu,
            MenuCommand::ToggleClickThrough,
            "Full Click-Through (Ctrl+Alt+Shift+P)",
            cfg.full_click_through,
        );
        append_item(
            menu,
            MenuCommand::ToggleTopmost,
            "Always on Top",
            cfg.always_on_top,
        );
        append_item(
            menu,
            MenuCommand::ToggleAutoHideFs,
            "Auto-Hide in Fullscreen",
            cfg.auto_hide_fullscreen,
        );
        append_sep(menu);

        append_item(
            menu,
            MenuCommand::ToggleKeyLegends,
            "Show Keycap Legends (QWERTY)",
            cfg.theme.show_keycap_legends,
        );
        append_item(
            menu,
            MenuCommand::ToggleLeftHanded,
            "Left-Handed Desk",
            cfg.handedness == DeskHandedness::LeftHanded,
        );
        append_item(
            menu,
            MenuCommand::ToggleLevelKeyboard,
            "Level Keyboard",
            cfg.level_keyboard,
        );
        append_item(
            menu,
            MenuCommand::ToggleKeyPills,
            "Floating Key Pills",
            cfg.show_key_pills,
        );
        append_item(
            menu,
            MenuCommand::ToggleMousePills,
            "Floating Mouse Pills (L/R)",
            cfg.show_mouse_pills,
        );
        append_item(
            menu,
            MenuCommand::ToggleMarquee,
            "RGB Marquee",
            cfg.marquee_enabled,
        );
        append_item(
            menu,
            MenuCommand::ToggleTuckPaw,
            "Cozy Tuck-Paw Pose",
            cfg.cozy_tuck_paw,
        );
        append_item(
            menu,
            MenuCommand::ToggleWhiteOutline,
            "White Sticker Outline",
            cfg.white_sticker_outline,
        );
        append_sep(menu);

        // Behavior submenu (Phase 3 physics & emotions!)
        if let Ok(beh_menu) = CreatePopupMenu() {
            append_item(
                beh_menu,
                MenuCommand::ToggleAlwaysHunt,
                "Always Hunt (Boba Eyes)",
                cfg.always_hunt,
            );
            append_item(
                beh_menu,
                MenuCommand::ToggleFootEasterEgg,
                "3rd-Key Hind Paw (NKRO)",
                cfg.foot_easter_egg,
            );
            append_item(
                beh_menu,
                MenuCommand::ToggleTailEasterEgg,
                "4th-Key Tail Typing (NKRO)",
                cfg.tail_easter_egg,
            );
            append_item(
                beh_menu,
                MenuCommand::TogglePetInteraction,
                "Petting & Yellow Hearts",
                cfg.pet_interaction,
            );
            append_item(
                beh_menu,
                MenuCommand::ToggleEnableAnger,
                "Episodic Anger (>= 260 KPM)",
                cfg.enable_anger,
            );
            append_item(
                beh_menu,
                MenuCommand::ToggleCozyAppreciation,
                "Cozy Smile (Every 500 Keys)",
                cfg.cozy_appreciation,
            );
            append_item(
                beh_menu,
                MenuCommand::ToggleDragAnimation,
                "Scruff Drag Animation",
                cfg.enable_drag_animation,
            );
            let label = wide_null("Behavior");
            let _ = AppendMenuW(menu, MF_POPUP, beh_menu.0 as usize, PCWSTR(label.as_ptr()));
        }

        // Audio submenu (Phase 4 procedural DSP)
        if let Ok(audio_menu) = CreatePopupMenu() {
            append_item(
                audio_menu,
                MenuCommand::AudioSwitchOff,
                "Switch Sound: Off",
                cfg.audio.switch_profile == SwitchProfile::Off,
            );
            append_item(
                audio_menu,
                MenuCommand::AudioSwitchLinear,
                "Switch Sound: Linear (Red)",
                cfg.audio.switch_profile == SwitchProfile::Linear,
            );
            append_item(
                audio_menu,
                MenuCommand::AudioSwitchTactile,
                "Switch Sound: Tactile (Brown)",
                cfg.audio.switch_profile == SwitchProfile::Tactile,
            );
            append_item(
                audio_menu,
                MenuCommand::AudioSwitchClicky,
                "Switch Sound: Clicky (Blue)",
                cfg.audio.switch_profile == SwitchProfile::Clicky,
            );
            append_item(
                audio_menu,
                MenuCommand::AudioSwitchMahjong,
                "Switch Sound: Mahjong",
                cfg.audio.switch_profile == SwitchProfile::Mahjong,
            );
            append_item(
                audio_menu,
                MenuCommand::AudioSwitchPiano,
                "Switch Sound: Piano",
                cfg.audio.switch_profile == SwitchProfile::Piano,
            );
            append_sep(audio_menu);
            append_item(
                audio_menu,
                MenuCommand::AudioToggleMouseClick,
                "Mouse Click Micro-Switch",
                cfg.audio.mouse_click_sound,
            );
            append_item(
                audio_menu,
                MenuCommand::AudioToggleScrollTick,
                "Scroll Wheel Detent Tick",
                cfg.audio.scroll_tick_sound,
            );
            append_sep(audio_menu);
            append_item(
                audio_menu,
                MenuCommand::AudioPurrOff,
                "Purr: Off",
                cfg.audio.purr_mode == PurrMode::Off,
            );
            append_item(
                audio_menu,
                MenuCommand::AudioPurrPetOrSleep,
                "Purr: Pet or Sleep",
                cfg.audio.purr_mode == PurrMode::PetOrSleep,
            );
            append_item(
                audio_menu,
                MenuCommand::AudioPurrAmbient,
                "Purr: Ambient",
                cfg.audio.purr_mode == PurrMode::Ambient,
            );
            let label = wide_null("Audio");
            let _ = AppendMenuW(
                menu,
                MF_POPUP,
                audio_menu.0 as usize,
                PCWSTR(label.as_ptr()),
            );
        }

        // Peripherals & Privacy submenu (Phase 5)
        if let Ok(periph_menu) = CreatePopupMenu() {
            append_item(
                periph_menu,
                MenuCommand::TogglePasswordPrivacy,
                "Password Privacy Guard (Shield Eyes)",
                cfg.password_privacy,
            );
            append_item(
                periph_menu,
                MenuCommand::ToggleAutoHeadphones,
                "Auto Headphones on Music",
                cfg.auto_headphones_on_music,
            );
            append_sep(periph_menu);
            append_item(
                periph_menu,
                MenuCommand::TabletAuto,
                "Pen Tablet: Auto",
                cfg.tablet_mode == TabletMode::Auto,
            );
            append_item(
                periph_menu,
                MenuCommand::TabletOn,
                "Pen Tablet: Always On",
                cfg.tablet_mode == TabletMode::AlwaysOn,
            );
            append_item(
                periph_menu,
                MenuCommand::TabletOff,
                "Pen Tablet: Off",
                cfg.tablet_mode == TabletMode::Off,
            );
            append_sep(periph_menu);
            append_item(
                periph_menu,
                MenuCommand::GamepadAuto,
                "Gamepad: Auto",
                cfg.gamepad_mode == GamepadMode::Auto,
            );
            append_item(
                periph_menu,
                MenuCommand::GamepadXbox,
                "Gamepad: Xbox",
                cfg.gamepad_mode == GamepadMode::Xbox,
            );
            append_item(
                periph_menu,
                MenuCommand::GamepadPlayStation,
                "Gamepad: PlayStation",
                cfg.gamepad_mode == GamepadMode::PlayStation,
            );
            append_item(
                periph_menu,
                MenuCommand::GamepadSwitchPro,
                "Gamepad: Switch Pro",
                cfg.gamepad_mode == GamepadMode::SwitchPro,
            );
            append_item(
                periph_menu,
                MenuCommand::GamepadOff,
                "Gamepad: Off",
                cfg.gamepad_mode == GamepadMode::Off,
            );
            let label = wide_null("Privacy & Peripherals");
            let _ = AppendMenuW(
                menu,
                MF_POPUP,
                periph_menu.0 as usize,
                PCWSTR(label.as_ptr()),
            );
        }

        // Streaming (OBS) submenu (Phase 5)
        if let Ok(obs_menu) = CreatePopupMenu() {
            append_item(
                obs_menu,
                MenuCommand::ObsOff,
                "Normal Desktop Overlay",
                cfg.obs_capture_mode == ObsCaptureMode::Off,
            );
            append_item(
                obs_menu,
                MenuCommand::ObsTransparent,
                "OBS Transparent (WGC)",
                cfg.obs_capture_mode == ObsCaptureMode::Transparent,
            );
            append_item(
                obs_menu,
                MenuCommand::ObsGreenScreen,
                "OBS Green Screen (#00FF00)",
                cfg.obs_capture_mode == ObsCaptureMode::GreenScreen,
            );
            append_sep(obs_menu);
            append_item(
                obs_menu,
                MenuCommand::ToggleObsHideDesktop,
                "Hide on Desktop (OBS Transparent)",
                cfg.obs_hide_desktop,
            );
            let label = wide_null("Streaming (OBS)");
            let _ = AppendMenuW(menu, MF_POPUP, obs_menu.0 as usize, PCWSTR(label.as_ptr()));
        }

        // Desk Theme submenu
        if let Ok(theme_menu) = CreatePopupMenu() {
            let cur = cfg.theme.name.as_str();
            append_item(
                theme_menu,
                MenuCommand::ThemeSakuraPlumGradient,
                &DeskTheme::sakura_plum_gradient().name,
                cur == DeskTheme::sakura_plum_gradient().name,
            );
            append_item(
                theme_menu,
                MenuCommand::ThemeCozyCreamLime,
                &DeskTheme::cozy_cream_lime().name,
                cur == DeskTheme::cozy_cream_lime().name,
            );
            append_item(
                theme_menu,
                MenuCommand::ThemePastelMint,
                &DeskTheme::pastel_mint().name,
                cur == DeskTheme::pastel_mint().name,
            );
            append_item(
                theme_menu,
                MenuCommand::ThemeMidnightNavy,
                &DeskTheme::midnight_navy().name,
                cur == DeskTheme::midnight_navy().name,
            );
            append_item(
                theme_menu,
                MenuCommand::ThemeMidnightHacker,
                &DeskTheme::midnight_hacker().name,
                cur == DeskTheme::midnight_hacker().name,
            );
            append_item(
                theme_menu,
                MenuCommand::ThemeRetroCream,
                &DeskTheme::retro_cream().name,
                cur == DeskTheme::retro_cream().name,
            );
            let label = wide_null("Desk Theme");
            let _ = AppendMenuW(
                menu,
                MF_POPUP,
                theme_menu.0 as usize,
                PCWSTR(label.as_ptr()),
            );
        }

        // Scale submenu
        if let Ok(scale_menu) = CreatePopupMenu() {
            let s = cfg.scale;
            append_item(
                scale_menu,
                MenuCommand::Scale65,
                "65%",
                (s - 0.65).abs() < 0.03,
            );
            append_item(
                scale_menu,
                MenuCommand::Scale85,
                "85%",
                (s - 0.85).abs() < 0.03,
            );
            append_item(
                scale_menu,
                MenuCommand::Scale100,
                "100%",
                (s - 1.00).abs() < 0.03,
            );
            append_item(
                scale_menu,
                MenuCommand::Scale125,
                "125%",
                (s - 1.25).abs() < 0.03,
            );
            append_item(
                scale_menu,
                MenuCommand::Scale150,
                "150%",
                (s - 1.50).abs() < 0.03,
            );
            let label = wide_null("Size");
            let _ = AppendMenuW(
                menu,
                MF_POPUP,
                scale_menu.0 as usize,
                PCWSTR(label.as_ptr()),
            );
        }

        append_item(
            menu,
            MenuCommand::ToggleStartWithWindows,
            "Start with Windows",
            autostart::is_autostart_enabled(),
        );
        append_item(menu, MenuCommand::ResetPosition, "Reset Position", false);
        if !is_elevated {
            append_sep(menu);
            append_item(
                menu,
                MenuCommand::RelaunchAdmin,
                "Restart as Administrator (for Admin Games)",
                false,
            );
        }
        append_sep(menu);
        append_item(menu, MenuCommand::Quit, "Quit Maru", false);

        let _ = SetForegroundWindow(menu_owner_hwnd);
        let picked = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_LEFTALIGN | TPM_BOTTOMALIGN,
            pt.x,
            pt.y,
            0,
            menu_owner_hwnd,
            None,
        );
        let _ = DestroyMenu(menu);
        if picked.as_bool() {
            MenuCommand::from_u32(picked.0 as u32)
        } else {
            None
        }
    }
}
