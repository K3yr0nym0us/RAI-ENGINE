//! Ensamblaje del contrato IPC 3D: comandos comunes + extensión exclusiva.

use serde::{Deserialize, Deserializer, de::Error as _};
use serde_json::Value;

pub use rai_engine_core::ipc::EngineCommandCommon;

mod animation;
mod build;
mod defaults;
mod entities;
mod models;
mod particles;
mod rendering;
mod scene;
mod sockets;
mod terrain;
mod world_gen;

pub use animation::AnimationCommand;
pub use build::BuildCommand;
pub use entities::EntitiesCommand;
pub use models::ModelsCommand;
pub use particles::ParticlesCommand;
pub use rendering::RenderingCommand;
pub use scene::SceneCommand;
pub use sockets::SocketsCommand;
pub use terrain::TerrainCommand;
pub use world_gen::WorldGenCommand;

#[derive(Debug, Deserialize)]
#[serde(untagged)]
// `Common` espeja el JSON IPC 1:1 y creció con las props de estilo HUD;
// boxearlo obligaría a reescribir todos los patrones de comandos (fuera de rebanada).
#[allow(clippy::large_enum_variant)]
pub enum EngineCommand {
    Common(EngineCommandCommon),
    Only3d(EngineCommand3dOnly),
}

/// Edge selection for `set_edge_radius`.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum EdgeRadiusTargets {
    Preset(String),
    Names(Vec<String>),
}

/// Comandos solo en `rai_engine_3d` (rechazados en main si projectType es 2D).
#[derive(Debug)]
pub enum EngineCommand3dOnly {
    Models(ModelsCommand),
    Build(BuildCommand),
    WorldGen(WorldGenCommand),
    Scene(SceneCommand),
    Entities(EntitiesCommand),
    Animation(AnimationCommand),
    Sockets(SocketsCommand),
    Rendering(RenderingCommand),
    Particles(ParticlesCommand),
    Terrain(TerrainCommand),
}

impl<'de> Deserialize<'de> for EngineCommand3dOnly {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        let Some(cmd) = value.get("cmd").and_then(Value::as_str) else {
            // Let serde produce the same missing/invalid tag error as the tagged enums.
            return serde_json::from_value::<ModelsCommand>(value)
                .map(Self::Models)
                .map_err(|err| D::Error::custom(err));
        };
        macro_rules! dispatch {
            ($commands:expr, $ty:ty, $variant:ident) => {
                if $commands.contains(&cmd) {
                    return serde_json::from_value::<$ty>(value)
                        .map(Self::$variant)
                        .map_err(|err| D::Error::custom(err));
                }
            };
        }
        dispatch!(models::COMMANDS, ModelsCommand, Models);
        dispatch!(build::COMMANDS, BuildCommand, Build);
        dispatch!(world_gen::COMMANDS, WorldGenCommand, WorldGen);
        dispatch!(scene::COMMANDS, SceneCommand, Scene);
        dispatch!(entities::COMMANDS, EntitiesCommand, Entities);
        dispatch!(animation::COMMANDS, AnimationCommand, Animation);
        dispatch!(sockets::COMMANDS, SocketsCommand, Sockets);
        dispatch!(rendering::COMMANDS, RenderingCommand, Rendering);
        dispatch!(particles::COMMANDS, ParticlesCommand, Particles);
        dispatch!(terrain::COMMANDS, TerrainCommand, Terrain);
        let expected = models::COMMANDS
            .iter()
            .chain(build::COMMANDS)
            .chain(world_gen::COMMANDS)
            .chain(scene::COMMANDS)
            .chain(entities::COMMANDS)
            .chain(animation::COMMANDS)
            .chain(sockets::COMMANDS)
            .chain(rendering::COMMANDS)
            .chain(particles::COMMANDS)
            .chain(terrain::COMMANDS)
            .map(|name| format!("`{name}`"))
            .collect::<Vec<_>>()
            .join(", ");
        Err(D::Error::custom(format!(
            "unknown variant `{cmd}`, expected one of {expected}"
        )))
    }
}

#[cfg(test)]
#[path = "engine_command_tests.rs"]
mod tests;
