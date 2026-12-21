use glam::{Quat, Vec3};
use rai_engine_3d::engine3d::config_3d::model_asset::{AnimChannel, AnimKeyframe, AnimProperty};

pub fn rot_channel(joint: usize, keys: [(f32, Quat); 2]) -> AnimChannel {
    AnimChannel {
        joint_index: joint,
        property: AnimProperty::Rotation,
        keyframes: keys
            .into_iter()
            .map(|(time, q)| AnimKeyframe {
                time,
                translation: None,
                rotation: Some([q.x, q.y, q.z, q.w]),
                scale: None,
            })
            .collect(),
    }
}

pub fn translation_channel(joint: usize, keys: [(f32, Vec3); 2]) -> AnimChannel {
    AnimChannel {
        joint_index: joint,
        property: AnimProperty::Translation,
        keyframes: keys
            .into_iter()
            .map(|(time, t)| AnimKeyframe {
                time,
                translation: Some([t.x, t.y, t.z]),
                rotation: None,
                scale: None,
            })
            .collect(),
    }
}

pub fn scale_channel(joint: usize, keys: [(f32, Vec3); 2]) -> AnimChannel {
    AnimChannel {
        joint_index: joint,
        property: AnimProperty::Scale,
        keyframes: keys
            .into_iter()
            .map(|(time, s)| AnimKeyframe {
                time,
                translation: None,
                rotation: None,
                scale: Some([s.x, s.y, s.z]),
            })
            .collect(),
    }
}
