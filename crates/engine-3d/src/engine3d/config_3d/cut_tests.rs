use super::*;

fn integrate_rotation(direction: f32, total_seconds: f32, frames: u32) -> f32 {
    let dt = total_seconds / frames as f32;
    let mut angle = 0.0;
    for _ in 0..frames {
        angle = cut_rotation_after(angle, direction, dt);
    }
    angle
}

fn integrate_size(direction: f32, total_seconds: f32, frames: u32, fine: bool) -> f32 {
    let dt = total_seconds / frames as f32;
    let mut size = 1.0;
    for _ in 0..frames {
        size = cut_size_after(size, direction, dt, fine);
    }
    size
}

#[test]
fn held_rotation_is_frame_rate_independent_and_opposite() {
    let q_60 = integrate_rotation(1.0, 1.0, 60);
    let q_24 = integrate_rotation(1.0, 1.0, 24);
    assert!((q_60 - 90.0).abs() < 1e-3, "Q turns 90 degrees/s: {q_60}");
    assert!(
        (q_60 - q_24).abs() < 1e-3,
        "dt slices share the turn: {q_60} vs {q_24}"
    );
    let e_60 = integrate_rotation(-1.0, 1.0, 60);
    assert!(
        (e_60 + 90.0).abs() < 1e-3,
        "E turns the opposite way: {e_60}"
    );
    assert!((q_60 - e_60 - 180.0).abs() < 1e-2);
    assert_eq!(cut_rotation_after(45.0, 0.0, 1.0), 45.0);
    assert_eq!(cut_rotation_after(0.0, 1.0, f32::NAN), 0.0);
    assert_eq!(cut_rotation_after(180.0, 0.0, 0.0), -180.0);
}

#[test]
fn held_resize_scales_proportionally_and_clamps_to_panel_limits() {
    let wide = integrate_size(1.0, 1.0, 60, false);
    let wide_24 = integrate_size(1.0, 1.0, 24, false);
    let fine = integrate_size(1.0, 1.0, 60, true);
    assert!(wide > 1.0);
    assert!((wide - wide_24).abs() < 1e-4, "frame-rate independent");
    assert!(fine > 1.0 && fine < wide, "Shift gives finer steps");
    assert!((cut_size_after(2.0, 1.0, 1.0, false) / 2.0 - wide).abs() < 1e-4);
    assert_eq!(cut_size_after(2.0, 1.0, 60.0, false), CUT_TOOL_SIZE_MAX);
    assert_eq!(cut_size_after(2.0, -1.0, 60.0, false), CUT_TOOL_SIZE_MIN);
    assert_eq!(cut_size_after(1.0, 0.0, 1.0, false), 1.0);
    // Width and height both follow the same factor.
    let width = cut_size_after(2.0, 1.0, 0.25, false);
    let height = cut_size_after(0.5, 1.0, 0.25, false);
    assert!((width / 2.0 - height / 0.5).abs() < 1e-5);
}

#[test]
fn wheel_height_moves_up_and_down_with_fine_steps_and_clamps() {
    assert!((cut_wheel_height(0.0, 1.0, false) - CUT_WHEEL_STEP_M).abs() < 1e-6);
    assert!((cut_wheel_height(0.0, -1.0, false) + CUT_WHEEL_STEP_M).abs() < 1e-6);
    let fine = cut_wheel_height(0.0, 1.0, true);
    assert!(fine > 0.0 && fine < CUT_WHEEL_STEP_M);
    assert_eq!(
        cut_wheel_height(CUT_TOOL_HEIGHT_LIMIT, 100.0, false),
        CUT_TOOL_HEIGHT_LIMIT
    );
    assert_eq!(
        cut_wheel_height(-CUT_TOOL_HEIGHT_LIMIT, -100.0, false),
        -CUT_TOOL_HEIGHT_LIMIT
    );
    assert_eq!(cut_wheel_height(0.25, f32::NAN, false), 0.25);
    assert_eq!(cut_wheel_height(0.0, 0.0, false), 0.0);
}

#[test]
fn settings_validate_and_clamp_height_offset() {
    let settings = CutToolSettings {
        shape: CutShape::Square,
        width: 1.0,
        height: 1.0,
        depth: None,
        rotation_degrees: 15.0,
        height_offset: 500.0,
    }
    .validated()
    .expect("valid settings");
    assert_eq!(settings.height_offset, CUT_TOOL_HEIGHT_LIMIT);
    assert_eq!(settings.height, 1.0);
    let invalid = CutToolSettings {
        height_offset: f32::INFINITY,
        ..settings
    };
    assert!(invalid.validated().is_err());
    let settings = CutToolSettings {
        height_offset: 0.0,
        ..settings
    };
    assert_eq!(
        settings.validated().expect("zero offset").height_offset,
        0.0
    );
}

#[test]
fn settings_json_carries_shape_and_height_offset() {
    let settings = CutToolSettings {
        shape: CutShape::Triangle,
        width: 2.0,
        height: 1.5,
        depth: Some(0.75),
        rotation_degrees: 45.0,
        height_offset: 0.3,
    };
    let value = serde_json::to_value(settings).expect("serialize settings");
    assert_eq!(value["shape"], "triangle");
    assert_eq!(value["width"], 2.0);
    assert_eq!(value["height"], 1.5);
    assert_eq!(value["depth"], 0.75);
    assert_eq!(value["rotation_degrees"], 45.0);
    assert_eq!(value["height_offset"], f64::from(0.3_f32));
}
