//! Weapon table demo of the 3D template: three weapons, an ammo box and a
//! projectile template on a table. Taking, holding and shooting are plain Rhai
//! scripts (`weapon_demo/*.rhai`) attached to the items and to the player,
//! exactly as a user would set them up.

use glam::{Quat, Vec3};
use rai_engine_core::editor_defaults::controls::default_play_character_control_bindings;

use super::projectiles::ProjectileConfig;
use super::transform_position_for_visual_center;
use crate::engine3d::assets::weapon_demo_models::{
    AMMO, PISTOL, RIFLE, SNIPER, WeaponDemoModel, ensure_weapon_demo_models, weapon_demo_model_path,
};
use crate::engine3d::ecs::{
    EntityId, Interactable, MeshComponent, NonSelectable, SurfacePbr, Transform,
};
use crate::engine3d::engine::State;
use crate::engine3d::entity_save_meta::{EntitySaveMeta, entity_path_marker};
use crate::engine3d::ipc::{ControlScriptData, EngineCommand, EngineCommandCommon};

pub const WEAPON_DEMO_PATH: &str = "[WeaponDemo]";

/// Table centre on the floor.
const TABLE_X: f32 = -11.2;
const TABLE_Z: f32 = 9.28;
const TABLE_TOP: f32 = 0.9;
/// Depth (x), thickness and width (z) of the table top.
const TOP_SIZE: [f32; 3] = [1.6, 0.08, 2.6];
const LEG: f32 = 0.1;

const WEAPON_SCRIPT: &str = include_str!("weapon_demo/weapon.rhai");
const AMMO_SCRIPT: &str = include_str!("weapon_demo/ammo.rhai");
const EQUIP_SCRIPT: &str = include_str!("weapon_demo/equip.rhai");
const BULLET_SCRIPT: &str = include_str!("weapon_demo/bullet.rhai");
/// Bone of the default player in its right hand (its left/right names are
/// swapped).
const HAND: &str = "LeftHand";

struct Weapon {
    key: &'static str,
    control_key: &'static str,
    model: &'static WeaponDemoModel,
    scale: f32,
    z: f32,
    bullets: u32,
    /// Distance from the hand to where shots start.
    muzzle: f32,
    /// Speed (m/s) and lifetime (s) of its shots.
    speed: f32,
    lifetime: f32,
}

const WEAPONS: [Weapon; 3] = [
    Weapon {
        key: "pistol",
        control_key: "1",
        model: &PISTOL,
        scale: 0.14,
        z: 8.3,
        bullets: 12,
        muzzle: 0.3,
        speed: 35.0,
        lifetime: 1.5,
    },
    Weapon {
        key: "rifle",
        control_key: "2",
        model: &RIFLE,
        scale: 0.17,
        z: 8.85,
        bullets: 30,
        muzzle: 0.7,
        speed: 60.0,
        lifetime: 2.0,
    },
    Weapon {
        key: "sniper",
        control_key: "3",
        model: &SNIPER,
        scale: 0.165,
        z: 9.45,
        bullets: 5,
        muzzle: 0.9,
        speed: 120.0,
        lifetime: 3.0,
    },
];

const AMMO_Z: f32 = 10.0;
const BULLET_Z: f32 = 10.35;
const AMMO_BOX_BULLETS: u32 = 30;
const SIGN_TEXT: &str = "E  ·  1 2 3  ·  CLICK";
const SIGN_ACCENT: [f32; 3] = [1.0, 0.8, 0.25];
/// Sign, table top, four legs, three weapons, ammo box and bullet template.
const ENTITY_COUNT: usize = 11;

fn weapon_script(weapon: &Weapon) -> String {
    format!(
        "const ITEM = \"{}\";\n\
         const BULLETS_ON_TAKE = {};\n\
         const HAND = \"{HAND}\"; // player socket or bone that carries it\n\
         const MUZZLE = {:?}; // metres from the hand to where shots start\n\
         const SPEED = {:?}; // metres per second\n\
         const LIFETIME = {:?}; // seconds a shot lasts\n\n{WEAPON_SCRIPT}",
        weapon.model.name, weapon.bullets, weapon.muzzle, weapon.speed, weapon.lifetime
    )
}

fn ammo_script() -> String {
    format!("const BULLETS = {AMMO_BOX_BULLETS};\n\n{AMMO_SCRIPT}")
}

fn equip_script(weapon: &Weapon) -> String {
    format!(
        "const WEAPON = \"{}\";\n\n{EQUIP_SCRIPT}",
        weapon.model.name
    )
}

/// Controls the demo adds to the player: (key, script name, source).
fn player_controls() -> Vec<(&'static str, String, String)> {
    WEAPONS
        .iter()
        .map(|weapon| {
            (
                weapon.control_key,
                format!("demo_hold_{}", weapon.key),
                equip_script(weapon),
            )
        })
        .collect()
}

fn demo_ids(state: &State) -> Vec<EntityId> {
    state
        .save_registry
        .meta
        .iter()
        .filter(|(_, m)| entity_path_marker(&m.path) == Some(WEAPON_DEMO_PATH))
        .map(|(&id, _)| id)
        .collect()
}

fn set_marker(state: &mut State, id: EntityId, variant: &str, visual: Option<String>) {
    let category = if variant == "bullet" {
        "projectile"
    } else {
        "object"
    };
    state.save_registry.register_meta(
        id,
        EntitySaveMeta {
            kind: "model".to_string(),
            path: format!("{variant}/{WEAPON_DEMO_PATH}"),
            visual_model_path: visual,
            entity_category: Some(category.to_string()),
            box_shape: None,
            merged_mesh: None,
        },
    );
}

fn spawn_table_part(state: &mut State, name: &str, center: [f32; 3], size: [f32; 3]) {
    let id = state.spawn_editor_box(name, center, size);
    set_marker(state, id, "box", None);
    state.world.insert(
        id,
        SurfacePbr {
            roughness: 0.6,
            metallic: 0.05,
            ior: 0.0,
            opacity: 1.0,
        },
    );
}

fn spawn_table(state: &mut State) {
    spawn_table_part(
        state,
        "WeaponDemo Table Top",
        [TABLE_X, TABLE_TOP - TOP_SIZE[1] * 0.5, TABLE_Z],
        TOP_SIZE,
    );
    let height = TABLE_TOP - TOP_SIZE[1];
    let dx = TOP_SIZE[0] * 0.5 - LEG;
    let dz = TOP_SIZE[2] * 0.5 - LEG;
    for (index, (sx, sz)) in [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)]
        .into_iter()
        .enumerate()
    {
        spawn_table_part(
            state,
            &format!("WeaponDemo Table Leg {}", index + 1),
            [TABLE_X + sx * dx, height * 0.5, TABLE_Z + sz * dz],
            [LEG, height, LEG],
        );
    }
}

/// Sign on the front of the table with the keys of the demo.
fn spawn_sign(state: &mut State) -> EntityId {
    let id = state.world.spawn(Some("WeaponDemo Sign"));
    let mesh_idx = state.mat_val_label_mesh_idx();
    let tex_idx = state.texture_for_label_text("weapon-demo-sign:v1", SIGN_TEXT, SIGN_ACCENT);
    state.world.insert(id, MeshComponent { mesh_idx, tex_idx });
    state.world.insert(id, NonSelectable);
    if let Some(t) = state.world.get_mut::<Transform>(id) {
        t.position = Vec3::new(TABLE_X + TOP_SIZE[0] * 0.5 + 0.02, 0.55, TABLE_Z);
        // The quad faces +Z; turn it towards +X, where the player comes from.
        t.rotation = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        t.scale = Vec3::new(1.8, 0.4, 1.0);
    }
    set_marker(state, id, "sign", None);
    id
}

/// Spawns one of the demo models without physics, so it never blocks the
/// player, the interaction ray or a shot.
fn spawn_model(state: &mut State, model: &WeaponDemoModel, name: &str) -> Option<EntityId> {
    let path = weapon_demo_model_path(model);
    let spawned = state.spawn_cached_model_from_save(
        &path,
        [TABLE_X, TABLE_TOP, TABLE_Z],
        [0.0, 0.0, 0.0, 1.0],
        [1.0; 3],
        Some(name),
        Some(model.category.to_string()),
        None,
        false,
        "static",
        None,
        false,
    );
    match spawned {
        Ok(id) => {
            state.entity_colision.insert(id, false);
            Some(id)
        }
        Err(error) => {
            log::warn!("[weapon-demo] no se pudo cargar {path}: {error}");
            None
        }
    }
}

/// Puts `id` standing on the table top, centred on `z`. Barrels point to -X,
/// away from whoever walks up to the table.
fn rest_on_table(state: &mut State, id: EntityId, model: &WeaponDemoModel, scale: f32, z: f32) {
    let path = weapon_demo_model_path(model);
    let bounds = state.cached_model_bounds(&path);
    let height = bounds.map_or(0.0, |(min, max)| (max[1] - min[1]) * scale);
    let rotation = Quat::from_rotation_y(std::f32::consts::PI);
    let scale = Vec3::splat(scale);
    let position = transform_position_for_visual_center(
        Vec3::new(TABLE_X, TABLE_TOP + height * 0.5, z),
        rotation,
        scale,
        &path,
        bounds,
    );
    if let Some(t) = state.world.get_mut::<Transform>(id) {
        t.position = position;
        t.rotation = rotation;
        t.scale = scale;
    }
}

fn interactable(color: [u8; 3]) -> Interactable {
    Interactable {
        max_distance: 3.0,
        tooltip_distance: 4.0,
        highlight: true,
        highlight_color: color,
        ..Default::default()
    }
}

fn attach_script(state: &mut State, id: EntityId, name: &str, source: String) {
    state.cmd_scripts(EngineCommand::Common(EngineCommandCommon::LoadScript {
        id,
        path: name.to_string(),
        source,
    }));
}

fn spawn_items(state: &mut State) {
    for weapon in &WEAPONS {
        let Some(id) = spawn_model(state, weapon.model, weapon.model.name) else {
            continue;
        };
        rest_on_table(state, id, weapon.model, weapon.scale, weapon.z);
        set_marker(
            state,
            id,
            weapon.key,
            Some(weapon_demo_model_path(weapon.model)),
        );
        state.world.insert(id, interactable([31, 153, 224]));
        attach_script(
            state,
            id,
            &format!("demo_{}", weapon.key),
            weapon_script(weapon),
        );
    }
    if let Some(id) = spawn_model(state, &AMMO, "Demo Ammo Box") {
        rest_on_table(state, id, &AMMO, 1.0, AMMO_Z);
        set_marker(state, id, "ammo", Some(weapon_demo_model_path(&AMMO)));
        state.world.insert(id, interactable([255, 191, 26]));
        attach_script(state, id, "demo_ammo", ammo_script());
    }
    if let Some(id) = spawn_model(state, &AMMO, "Demo Bullet") {
        rest_on_table(state, id, &AMMO, 0.4, BULLET_Z);
        set_marker(state, id, "bullet", Some(weapon_demo_model_path(&AMMO)));
        attach_script(state, id, "demo_bullet", BULLET_SCRIPT.to_string());
        state.set_projectile_config(
            id,
            ProjectileConfig {
                speed: 40.0,
                lifetime_s: 2.0,
                ..Default::default()
            },
        );
    }
}

/// Adds the demo keys to the player, leaving any key already in use alone.
fn seed_player_controls(state: &mut State) {
    let Some(id) = state.play_character_entity else {
        return;
    };
    let mut bindings = state
        .control_bindings_by_entity
        .get(&id)
        .cloned()
        .unwrap_or_else(default_play_character_control_bindings);
    for (key, name, source) in player_controls() {
        bindings
            .keyboard_mouse
            .entry(key.to_string())
            .or_insert(ControlScriptData { name, source });
    }
    state.cmd_scripts(EngineCommand::Common(
        EngineCommandCommon::SetControlBindings { id, bindings },
    ));
}

/// Seeds the weapon table and the player keys that go with it.
pub fn ensure_weapon_demo(state: &mut State) {
    ensure_weapon_demo_models(state);
    let existing = demo_ids(state);
    if existing.len() != ENTITY_COUNT {
        for id in existing {
            state.handle_command(EngineCommand::Common(EngineCommandCommon::RemoveEntity {
                id,
            }));
        }
        spawn_table(state);
        spawn_sign(state);
        spawn_items(state);
    }
    seed_player_controls(state);
}

/// Rebuilds a saved piece of the demo when a scene is loaded again. Transform,
/// scripts, interaction and projectile settings are applied afterwards.
pub(super) fn restore_weapon_demo_prop(
    state: &mut State,
    name: &str,
    variant: &str,
) -> Option<EntityId> {
    ensure_weapon_demo_models(state);
    let model = match variant {
        "box" => {
            let id = state.spawn_editor_box(name, [0.0; 3], [1.0; 3]);
            set_marker(state, id, variant, None);
            return Some(id);
        }
        "sign" => return Some(spawn_sign(state)),
        "ammo" | "bullet" => &AMMO,
        key => WEAPONS.iter().find(|weapon| weapon.key == key)?.model,
    };
    let id = spawn_model(state, model, name)?;
    set_marker(state, id, variant, Some(weapon_demo_model_path(model)));
    Some(id)
}

#[cfg(test)]
#[path = "weapon_demo/tests.rs"]
mod tests;
