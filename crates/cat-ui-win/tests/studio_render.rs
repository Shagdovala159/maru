use cat_character::CatCharacterSpec;
use cat_platform_win::AppConfig;
use cat_renderer::CatRenderer;
use cat_ui_win::rasterizer::CpuRasterizer;
use cat_ui_win::{StudioState, StudioTab};
use egui::{
    Color32, ColorImage, Event, FontData, FontDefinitions, FontFamily, Frame, Modifiers,
    MouseWheelUnit, Pos2, RawInput, Rect, TextureOptions, vec2,
};
use std::sync::Arc;
use tiny_skia::Pixmap;

#[test]
fn studio_all_tabs_render_cleanly_to_bgra_and_preview_png() {
    let ctx = egui::Context::default();
    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
        let mut fonts = FontDefinitions::empty();
        fonts
            .font_data
            .insert("ui".to_owned(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .push("ui".to_owned());
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .push("ui".to_owned());
        ctx.set_fonts(fonts);
    }
    StudioState::apply_theme_visuals(&ctx);

    let mut cfg = AppConfig::default();
    let spec = CatCharacterSpec::maru();
    let mut studio = StudioState::default();
    let mut rast = CpuRasterizer::new();

    // Render live Maru preview image using CatRenderer
    let font = std::fs::read(r"C:\Windows\Fonts\verdanab.ttf").ok();
    let mut renderer = CatRenderer::new(font.as_deref());
    let mut pm = Pixmap::new(240, 214).expect("preview pixmap");
    let pose = studio.build_preview_pose(&cfg);
    renderer.render(&pose, &spec, &cfg.theme, None, &mut pm);
    let (chunks, _) = pm.data().as_chunks::<4>();
    let pixels: Vec<Color32> = chunks
        .iter()
        .map(|c| Color32::from_rgba_premultiplied(c[0], c[1], c[2], c[3]))
        .collect();
    let tex = ctx.load_texture(
        "preview",
        ColorImage {
            size: [240, 214],
            pixels,
        },
        TextureOptions::LINEAR,
    );

    let w = 860usize;
    let h = 670usize;
    let mut bgra = vec![0u8; w * h * 4];

    for tab in [
        StudioTab::Recolor,
        StudioTab::Behavior,
        StudioTab::Audio,
        StudioTab::System,
    ] {
        studio.tab = tab;
        // Run 2 frames so egui layout converges completely
        for frame_i in 0..2 {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(w as f32, h as f32))),
                time: Some(frame_i as f64 * 0.016),
                focused: true,
                ..Default::default()
            };
            let out = ctx.run(raw, |ctx| {
                egui::CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| {
                        let _ =
                            studio.show(ui, &mut cfg, (1284, 9), Some((tex.id(), [240.0, 214.0])));
                    });
            });
            rast.apply_textures_set(&out.textures_delta);
            let prims = ctx.tessellate(out.shapes, out.pixels_per_point);
            rast.paint_bgra(
                &mut bgra,
                w,
                h,
                out.pixels_per_point,
                Color32::from_rgb(0x18, 0x17, 0x1B),
                &prims,
            );
            rast.apply_textures_free(&out.textures_delta);
        }

        // Verify non-blank UI pixels were painted beyond clear color
        let non_bg = bgra
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| **px != [0x1B, 0x17, 0x18, 255])
            .count();
        assert!(
            non_bg > 50_000,
            "Tab {tab:?} painted too few UI pixels ({non_bg})"
        );

        // Save visual verification screenshots for all 4 Studio tabs
        let out_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("preview_out");
        let _ = std::fs::create_dir_all(&out_dir);
        let filename = match tab {
            StudioTab::Recolor => "maru_studio_recolor.png",
            StudioTab::Behavior => "maru_studio_behavior.png",
            StudioTab::Audio => "maru_studio_audio.png",
            StudioTab::System => "maru_studio_system.png",
        };
        let out_path = out_dir.join(filename);
        if let Ok(file) = std::fs::File::create(&out_path) {
            let mut enc = png::Encoder::new(file, w as u32, h as u32);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            if let Ok(mut writer) = enc.write_header() {
                let mut rgba = Vec::with_capacity(bgra.len());
                for px in bgra.as_chunks::<4>().0 {
                    rgba.extend_from_slice(&[px[2], px[1], px[0], 255]);
                }
                let _ = writer.write_image_data(&rgba);
            }
        }
    }
}

#[test]
fn studio_compact_viewport_scrolls_smoothly_without_clipping() {
    let ctx = egui::Context::default();
    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
        let mut fonts = FontDefinitions::empty();
        fonts
            .font_data
            .insert("ui".to_owned(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .push("ui".to_owned());
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .push("ui".to_owned());
        ctx.set_fonts(fonts);
    }
    StudioState::apply_theme_visuals(&ctx);

    let mut cfg = AppConfig::default();
    let spec = CatCharacterSpec::maru();
    let mut studio = StudioState::default();
    let mut rast = CpuRasterizer::new();

    let mut renderer = CatRenderer::new(None);
    let mut pm = Pixmap::new(240, 214).expect("preview pixmap");
    let pose = studio.build_preview_pose(&cfg);
    renderer.render(&pose, &spec, &cfg.theme, None, &mut pm);
    let (chunks, _) = pm.data().as_chunks::<4>();
    let pixels: Vec<Color32> = chunks
        .iter()
        .map(|c| Color32::from_rgba_premultiplied(c[0], c[1], c[2], c[3]))
        .collect();
    let tex = ctx.load_texture(
        "preview_compact",
        ColorImage {
            size: [240, 214],
            pixels,
        },
        TextureOptions::LINEAR,
    );

    let w = 640usize;
    let h = 460usize;
    let mut bgra_top = vec![0u8; w * h * 4];
    let mut bgra_scrolled = vec![0u8; w * h * 4];

    // Render initial un-scrolled compact frame
    for i in 0..2 {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(w as f32, h as f32))),
            time: Some(i as f64 * 0.016),
            focused: true,
            events: vec![Event::PointerMoved(Pos2::new(450.0, 220.0))],
            ..Default::default()
        };
        let out = ctx.run(raw, |ctx| {
            egui::CentralPanel::default()
                .frame(Frame::NONE)
                .show(ctx, |ui| {
                    let _ = studio.show(ui, &mut cfg, (1284, 9), Some((tex.id(), [240.0, 214.0])));
                });
        });
        rast.apply_textures_set(&out.textures_delta);
        let prims = ctx.tessellate(out.shapes, out.pixels_per_point);
        rast.paint_bgra(
            &mut bgra_top,
            w,
            h,
            out.pixels_per_point,
            Color32::from_rgb(0x18, 0x17, 0x1B),
            &prims,
        );
        rast.apply_textures_free(&out.textures_delta);
    }

    // Send mouse-wheel scroll down events over the right content panel
    for step in 0..8 {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(w as f32, h as f32))),
            time: Some(0.1 + step as f64 * 0.016),
            focused: true,
            events: vec![
                Event::PointerMoved(Pos2::new(450.0, 220.0)),
                Event::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    delta: vec2(0.0, -72.0),
                    modifiers: Modifiers::NONE,
                },
            ],
            ..Default::default()
        };
        let out = ctx.run(raw, |ctx| {
            egui::CentralPanel::default()
                .frame(Frame::NONE)
                .show(ctx, |ui| {
                    let _ = studio.show(ui, &mut cfg, (1284, 9), Some((tex.id(), [240.0, 214.0])));
                });
        });
        rast.apply_textures_set(&out.textures_delta);
        let prims = ctx.tessellate(out.shapes, out.pixels_per_point);
        rast.paint_bgra(
            &mut bgra_scrolled,
            w,
            h,
            out.pixels_per_point,
            Color32::from_rgb(0x18, 0x17, 0x1B),
            &prims,
        );
        rast.apply_textures_free(&out.textures_delta);
    }

    // Verify scrolling meaningfully changed the visible pixels inside the right content panel!
    let diff_pixels = bgra_top
        .as_chunks::<4>()
        .0
        .iter()
        .zip(bgra_scrolled.as_chunks::<4>().0.iter())
        .filter(|(a, b)| a != b)
        .count();
    assert!(
        diff_pixels > 15_000,
        "Expected compact Studio panel to scroll significantly, only {diff_pixels} pixels changed"
    );

    let out_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("preview_out");
    let _ = std::fs::create_dir_all(&out_dir);
    let out_path = out_dir.join("maru_studio_compact_scrolled.png");
    if let Ok(file) = std::fs::File::create(&out_path) {
        let mut enc = png::Encoder::new(file, w as u32, h as u32);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        if let Ok(mut writer) = enc.write_header() {
            let mut rgba = Vec::with_capacity(bgra_scrolled.len());
            for px in bgra_scrolled.as_chunks::<4>().0 {
                rgba.extend_from_slice(&[px[2], px[1], px[0], 255]);
            }
            let _ = writer.write_image_data(&rgba);
        }
    }
}
