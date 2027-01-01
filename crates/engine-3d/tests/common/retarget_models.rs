use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use rai_engine_3d::engine3d::config_3d::model_asset::{ModelAsset, load_model_asset};

const PLAYER_GLB: &str = "assets/models-library/character/player_demo_model.glb";

/// Ordered source/target retarget pairs exercised by real-asset tests.
/// Uses only engine-shipped assets so tests run in CI without dev fixtures.
pub const PAIR_NAMES: [(&str, &str); 1] = [("player_demo", "player_demo")];

pub struct Models {
    player: Arc<ModelAsset>,
}

impl Models {
    pub fn get(&self, name: &str) -> Option<&Arc<ModelAsset>> {
        match name {
            "player_demo" => Some(&self.player),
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
