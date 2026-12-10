use cat_rig::{
    DeskHandedness, KeyboardLayout, PhysicalKey, Vec2, body_point, head_point, jaw_side_polygon,
};

const GOLDEN_TSV: &str = include_str!("fixtures/golden.tsv");

#[test]
fn matches_kurocat_golden_rig_points() {
    let mut head_count = 0usize;
    let mut body_count = 0usize;

    for (line_idx, line) in GOLDEN_TSV.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        match cols[0] {
            "head" => {
                assert_eq!(
                    cols.len(),
                    13,
                    "unexpected head column count at line {}",
                    line_idx + 1
                );
                let x: f32 = cols[1].parse().unwrap();
                let y: f32 = cols[2].parse().unwrap();
                let skull = cols[3].parse::<f32>().unwrap() != 0.0;
                let dome = cols[4].parse::<f32>().unwrap() != 0.0;
                let head_scale: f32 = cols[5].parse().unwrap();
                let head_yaw: f32 = cols[6].parse().unwrap();
                let head_pitch: f32 = cols[7].parse().unwrap();
                let head_tilt: f32 = cols[8].parse().unwrap();
                let head_x: f32 = cols[9].parse().unwrap();
                let head_y: f32 = cols[10].parse().unwrap();
                let exp_x: f32 = cols[11].parse().unwrap();
                let exp_y: f32 = cols[12].parse().unwrap();

                let got = head_point(
                    x, y, skull, dome, head_scale, head_yaw, head_pitch, head_tilt, head_x, head_y,
                    false,
                );
                assert!(
                    (got.x - exp_x).abs() < 1e-4 && (got.y - exp_y).abs() < 1e-4,
                    "head mismatch at line {}: got ({}, {}), expected ({}, {})",
                    line_idx + 1,
                    got.x,
                    got.y,
                    exp_x,
                    exp_y
                );
                head_count += 1;
            }
            "body" => {
                assert_eq!(
                    cols.len(),
                    11,
                    "unexpected body column count at line {}",
                    line_idx + 1
                );
                let x: f32 = cols[1].parse().unwrap();
                let y: f32 = cols[2].parse().unwrap();
                let body_width: f32 = cols[3].parse().unwrap();
                let body_squash: f32 = cols[4].parse().unwrap();
                let lie_intensity: f32 = cols[5].parse().unwrap();
                let body_tilt: f32 = cols[6].parse().unwrap();
                let seat_x: f32 = cols[7].parse().unwrap();
                let seat_y: f32 = cols[8].parse().unwrap();
                let exp_x: f32 = cols[9].parse().unwrap();
                let exp_y: f32 = cols[10].parse().unwrap();

                let got = body_point(
                    x,
                    y,
                    body_width,
                    body_squash,
                    lie_intensity,
                    body_tilt,
                    seat_x,
                    seat_y,
                );
                assert!(
                    (got.x - exp_x).abs() < 1e-4 && (got.y - exp_y).abs() < 1e-4,
                    "body mismatch at line {}: got ({}, {}), expected ({}, {})",
                    line_idx + 1,
                    got.x,
                    got.y,
                    exp_x,
                    exp_y
                );
                body_count += 1;
            }
            other => panic!(
                "unknown fixture row kind `{other}` at line {}",
                line_idx + 1
            ),
        }
    }

    assert!(
        head_count > 300,
        "expected >300 head golden points, got {head_count}"
    );
    assert!(
        body_count > 100,
        "expected >100 body golden points, got {body_count}"
    );
}

#[test]
fn left_handed_moves_mouse_without_mirroring_qwerty_order() {
    let rh_mouse = DeskHandedness::RightHanded.mouse_base_center();
    let lh_mouse = DeskHandedness::LeftHanded.mouse_base_center();
    assert!(rh_mouse.x < 100.0);
    assert!(lh_mouse.x > 260.0);

    // On a cat-facing keyboard (rotated 180 deg), Q is to the right of P for the viewer.
    // Switching to LeftHanded shifts the keyboard left, preserving Q's relative position to P!
    let rh_q =
        KeyboardLayout::canvas_point_for_key(PhysicalKey::Q, DeskHandedness::RightHanded, true);
    let rh_p =
        KeyboardLayout::canvas_point_for_key(PhysicalKey::P, DeskHandedness::RightHanded, true);
    let lh_q =
        KeyboardLayout::canvas_point_for_key(PhysicalKey::Q, DeskHandedness::LeftHanded, true);
    let lh_p =
        KeyboardLayout::canvas_point_for_key(PhysicalKey::P, DeskHandedness::LeftHanded, true);

    assert!(rh_q.x > rh_p.x);
    assert!(lh_q.x > lh_p.x);
    assert!(((rh_q.x - lh_q.x) - 30.0).abs() < 1e-4);
}

#[test]
fn jaw_polygon_and_mousepad_bounds_are_valid() {
    let head_jaw = jaw_side_polygon(true, 1.10);
    let body_jaw = jaw_side_polygon(false, 1.10);
    assert_eq!(head_jaw.len(), 37);
    assert_eq!(body_jaw.len(), 37);
    assert_eq!(head_jaw[0].y, -400.0);
    assert_eq!(body_jaw[0].y, 400.0);

    let slide =
        DeskHandedness::RightHanded.mouse_slide_target(0.0, 1.0, Vec2::new(5000.0, -5000.0));
    assert!(slide.x.abs() <= 16.0);
    assert!(slide.y.abs() <= 10.0);

    for &key in PhysicalKey::ALL {
        assert!(key.piano_note_index() < 12);
    }
    let home_row = [
        PhysicalKey::A,
        PhysicalKey::S,
        PhysicalKey::D,
        PhysicalKey::F,
        PhysicalKey::G,
        PhysicalKey::H,
        PhysicalKey::J,
        PhysicalKey::K,
        PhysicalKey::L,
    ];
    for pair in home_row.windows(2) {
        assert!(pair[0].piano_note_index() < pair[1].piano_note_index());
    }
}
