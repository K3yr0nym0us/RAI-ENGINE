//! Serde defaults shared by the 3D command groups.

pub(super) fn default_unit_quat() -> [f32; 4] {
    [0.0, 0.0, 0.0, 1.0]
}

pub(super) fn default_unit_scale() -> [f32; 3] {
    [1.0, 1.0, 1.0]
}
