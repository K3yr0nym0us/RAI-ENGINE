use super::{GpuSkinnedMeshEntry, MAX_JOINTS, select_skinned_gpu_slot};

fn released_entry() -> GpuSkinnedMeshEntry {
    GpuSkinnedMeshEntry {
        mesh: None,
        first_person_palette: Vec::new(),
        joint_palette: Vec::new(),
        joint_count: 0,
    }
}

#[test]
fn releasing_a_skinned_entry_frees_its_palette_and_stays_reusable() {
    let mut entry = GpuSkinnedMeshEntry {
        mesh: None,
        first_person_palette: Vec::new(),
        joint_palette: vec![glam::Mat4::IDENTITY.to_cols_array_2d(); MAX_JOINTS],
        joint_count: 4,
    };
    assert_eq!(entry.palette_slice().len(), 4);
    entry.release();
    assert!(!entry.is_live());
    assert!(entry.joint_palette.is_empty());
    assert_eq!(entry.joint_palette.capacity(), 0);
    assert_eq!(entry.joint_count, 0);
    assert!(entry.palette_slice().is_empty());
}

#[test]
fn freed_skinned_slots_are_reused_before_growing_the_vec() {
    assert_eq!(select_skinned_gpu_slot(&[]), 0);
    let entries = vec![released_entry(), released_entry()];
    assert_eq!(select_skinned_gpu_slot(&entries), 0);
}
