use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use rai_engine_3d::engine3d::config_3d::model_asset::{ModelAsset, load_model_asset};

const PLAYER_GLB: &str = "assets/Models/player_demo_model.glb";
const SU_GLB: &str = "dev/3D Models/GLB/Characters/su_vgdc.glb";
const FSB_GLB: &str = "dev/3D Models/GLB/Characters/fsb_operator.glb";

pub const PAIR_NAMES: [(&str, &str); 6] = [
    ("su_vgdc", "player_demo"),
    ("fsb_operator", "player_demo"),
    ("su_vgdc", "fsb_operator"),
    ("fsb_operator", "su_vgdc"),
    ("player_demo", "su_vgdc"),
    ("player_demo", "fsb_operator"),
];

pub struct Models {
    player: Arc<ModelAsset>,
    su: Option<Arc<ModelAsset>>,
    fsb: Option<Arc<ModelAsset>>,
}

impl Models {
    pub fn get(&self, name: &str) -> Option<&Arc<ModelAsset>> {
        match name {
            "player_demo" => Some(&self.player),
            "su_vgdc" => self.su.as_ref(),
            "fsb_operator" => self.fsb.as_ref(),
            other => panic!("unknown test model {other}"),
        }
    }

    pub fn available_pair_count(&self) -> usize {
        PAIR_NAMES
            .iter()
            .filter(|&&(s, t)| self.get(s).is_some() && self.get(t).is_some())
            .count()
    }
}

pub fn models() -> &'static Models {
    static MODELS: OnceLock<Models> = OnceLock::new();
    MODELS.get_or_init(|| Models {
        player: load_required(PLAYER_GLB),
        su: load_optional(SU_GLB),
        fsb: load_optional(FSB_GLB),
    })
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

pub fn load_required(rel: &str) -> Arc<ModelAsset> {
    let path = repo_root().join(rel);
    load_model_asset(&path, None)
        .unwrap_or_else(|| panic!("model failed to load: {}", path.display()))
}

pub fn load_optional(rel: &str) -> Option<Arc<ModelAsset>> {
    let path = repo_root().join(rel);
    if !path.exists() {
        eprintln!("[skip] GLB not present: {}", path.display());
        return None;
    }
    Some(
        load_model_asset(&path, None)
            .unwrap_or_else(|| panic!("model failed to load: {}", path.display())),
    )
}
