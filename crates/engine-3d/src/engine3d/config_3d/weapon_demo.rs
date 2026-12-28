//! Weapon table demo of the 3D template: three weapons, an ammo box and a
//! projectile template on a table. Taking, holding and shooting are plain Rhai
//! scripts (`weapon_demo/*.rhai`) attached to the items and to the player,
//! exactly as a user would set them up.

use glam::{Quat, Vec3};
use rai_engine_core::editor_defaults::controls::default_play_character_control_bindings;
use rai_engine_core::editor_defaults::items as demo_items;
use rai_engine_core::player_ui::BELT_SLOT_COUNT;

use super::entity_sockets::EntitySocket;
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
const BELT_SCRIPT: &str = include_str!("weapon_demo/belt_slot.rhai");
const BULLET_SCRIPT: &str = include_str!("weapon_demo/bullet.rhai");
/// Bone of the default player in its right hand (its left/right names are
/// swapped).
const HAND_BONE: &str = "LeftHand";
/// Turn of a weapon socket on that bone: with the pistol aiming pose the
/// barrel (model +X) points where the player faces, upright.
const GRIP_ROTATION: [f32; 4] = [-0.1874, 0.6655, 0.7220, 0.0253];

struct Weapon {
    key: &'static str,
    item_id: &'static str,
    model: &'static WeaponDemoModel,
    scale: f32,
    z: f32,
    bullets: u32,
    /// Stable id of the player socket that holds it and where that socket
    /// sits on the hand bone (metres) so the grip ends up in the palm.
    socket_id: &'static str,
    /// Display label of that socket.
    socket: &'static str,
    grip: [f32; 3],
    /// End of the barrel from the model origin: metres forward and up.
    muzzle: [f32; 2],
    /// Speed (m/s) and lifetime (s) of its shots.
    speed: f32,
    lifetime: f32,
    /// Built-in sound id of its shot and its own volume and pitch.
    shot_sound: &'static str,
    shot_volume: f32,
    shot_pitch: f32,
    /// Pitch of its handling sounds and of its reload sound.
    handling_pitch: f32,
    reload_pitch: f32,
}

const WEAPONS: [Weapon; 3] = [
    Weapon {
        key: "pistol",
        item_id: demo_items::DEMO_PISTOL_ID,
        model: &PISTOL,
        scale: 0.14,
        z: 8.3,
        bullets: 12,
        socket_id: "sock_demo_grip_pistol",
        socket: "grip_pistol",
        grip: [-0.0494, -0.0512, -0.0009],
        muzzle: [0.21, 0.077],
        speed: 35.0,
        lifetime: 1.5,
        shot_sound: "weapon_pistol_shot",
        shot_volume: 0.9,
        shot_pitch: 1.0,
        handling_pitch: 1.0,
        reload_pitch: 1.0,
    },
    Weapon {
        key: "rifle",
        item_id: demo_items::DEMO_RIFLE_ID,
        model: &RIFLE,
        scale: 0.17,
        z: 8.85,
        bullets: 30,
        socket_id: "sock_demo_grip_rifle",
        socket: "grip_rifle",
        grip: [-0.0644, -0.0550, 0.0030],
        muzzle: [0.65, 0.099],
        speed: 60.0,
        lifetime: 2.0,
        shot_sound: "weapon_rifle_shot",
        shot_volume: 1.0,
        shot_pitch: 0.95,
        handling_pitch: 0.9,
        reload_pitch: 0.88,
    },
    Weapon {
        key: "sniper",
        item_id: demo_items::DEMO_SNIPER_ID,
        model: &SNIPER,
        scale: 0.165,
        z: 9.45,
        bullets: 5,
        socket_id: "sock_demo_grip_sniper",
        socket: "grip_sniper",
        grip: [-0.0827, -0.0605, 0.0261],
        muzzle: [0.87, 0.038],
        speed: 120.0,
        lifetime: 3.0,
        shot_sound: "weapon_sniper_shot",
        shot_volume: 1.0,
        shot_pitch: 0.9,
        handling_pitch: 0.8,
        reload_pitch: 0.78,
    },
];

const BELT_KEYS: [&str; BELT_SLOT_COUNT] = ["1", "2", "3", "4", "5", "6", "7", "8", "9"];
const BULLET_NAME: &str = "Demo Bullet";
/// The ammo box model, thin and long along its nose.
const BULLET_SCALE: [f32; 3] = [0.12, 0.12, 0.4];

const AMMO_Z: f32 = 10.0;
const BULLET_Z: f32 = 10.35;
const AMMO_BOX_BULLETS: u32 = 30;
const SIGN_TEXT: &str = "E  ·  1 2 3  ·  CLICK  ·  R";
const SIGN_ACCENT: [f32; 3] = [1.0, 0.8, 0.25];
/// Sign, table top, four legs, three weapons, ammo box and bullet template.
const ENTITY_COUNT: usize = 11;

fn weapon_script(weapon: &Weapon, bullet_id: EntityId) -> String {
    format!(
        "const ITEM = \"{}\";\n\
         const BULLETS = \"{}\";\n\
         const BULLETS_ON_TAKE = {};\n\
         const SOCKET = \"{}\"; // player socket id that holds it (edit it in Sockets)\n\
         const BULLET = {bullet_id}; // projectile template id it fires\n\
         const AIM_ANIMATION = \"{}\"; // animation id of the aiming pose\n\
         const MUZZLE_FORWARD = {:?}; // end of the barrel: metres forward\n\
         const MUZZLE_UP = {:?}; // and up, from the weapon's origin\n\
         const SPEED = {:?}; // metres per second\n\
         const LIFETIME = {:?}; // seconds a shot lasts\n\
         // Built-in sound ids with their linear volume and pitch (1 = normal).\n\
         const SOUNDS = #{{\n\
             shot: #{{ id: \"{}\", volume: {:?}, pitch: {:?} }},\n\
             equip: #{{ id: \"weapon_equip\", volume: 0.55, pitch: {:?} }},\n\
             holster: #{{ id: \"weapon_holster\", volume: 0.5, pitch: {:?} }},\n\
             pickup: #{{ id: \"weapon_pickup\", volume: 0.65, pitch: {:?} }},\n\
             reload: #{{ id: \"weapon_reload\", volume: 0.65, pitch: {:?} }},\n\
             empty: #{{ id: \"weapon_empty\", volume: 0.55, pitch: {:?} }},\n\
         }};\n\n{WEAPON_SCRIPT}",
        weapon.item_id,
        demo_items::DEMO_BULLETS_ID,
        weapon.bullets,
        weapon.socket_id,
        rai_engine_core::resource_id::stable_animation_id("Pistol_Aim_Neutral"),
        weapon.muzzle[0],
        weapon.muzzle[1],
        weapon.speed,
        weapon.lifetime,
        weapon.shot_sound,
        weapon.shot_volume,
        weapon.shot_pitch,
        weapon.handling_pitch,
        weapon.handling_pitch,
        weapon.handling_pitch,
        weapon.reload_pitch,
        weapon.handling_pitch
    )
}

fn ammo_script() -> String {
    format!(
        "const BULLETS_ITEM = \"{}\";\nconst BULLETS = {AMMO_BOX_BULLETS};\n\n{AMMO_SCRIPT}",
        demo_items::DEMO_BULLETS_ID
    )
}

/// Controls the demo adds to the player: (key, script name, source). One
/// script for every belt slot; it takes the slot from the key.
fn player_controls() -> Vec<(&'static str, String, String)> {
    BELT_KEYS
        .iter()
        .map(|&key| (key, "belt_slot".to_string(), BELT_SCRIPT.to_string()))
        .collect()
}

/// Grip sockets of the weapons on the player. They are ordinary sockets:
/// listed in the editor, editable there and saved with the player. One the
/// player already has is left as it is.
fn seed_weapon_sockets(state: &mut State) {
    let Some(id) = state.play_character_entity else {
        return;
    };
    let sockets = state.entity_sockets.entry(id).or_default();
    for weapon in &WEAPONS {
        if sockets.iter().any(|s| s.id == weapon.socket_id) {
            continue;
        }
        sockets.push(EntitySocket {
            id: weapon.socket_id.to_string(),
            name: weapon.socket.to_string(),
            bone_name: HAND_BONE.to_string(),
            local_position: Vec3::from_array(weapon.grip),
            local_rotation: Quat::from_array(GRIP_ROTATION).normalize(),
        });
    }
    state.emit_entity_sockets_if_any(id);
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
    let tex_idx = state.texture_for_label_text("weapon-demo-sign:v2", SIGN_TEXT, SIGN_ACCENT);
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
        script_id: name.to_string(),
        name: name.to_string(),
        source,
    }));
}

fn spawn_items(state: &mut State) {
    let Some(bullet_id) = spawn_model(state, &AMMO, BULLET_NAME) else {
        return;
    };
    rest_on_table(state, bullet_id, &AMMO, BULLET_SCALE[2], BULLET_Z);
    if let Some(t) = state.world.get_mut::<Transform>(bullet_id) {
        t.scale = Vec3::from_array(BULLET_SCALE);
    }
    set_marker(state, bullet_id, "bullet", Some(weapon_demo_model_path(&AMMO)));
    attach_script(
        state,
        bullet_id,
        "demo_bullet",
        BULLET_SCRIPT.to_string(),
    );
    state.set_projectile_config(
        bullet_id,
        ProjectileConfig {
            speed: 40.0,
            lifetime_s: 2.0,
            ..Default::default()
        },
    );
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
            weapon_script(weapon, bullet_id),
        );
    }
    if let Some(id) = spawn_model(state, &AMMO, "Demo Ammo Box") {
        rest_on_table(state, id, &AMMO, 1.0, AMMO_Z);
        set_marker(state, id, "ammo", Some(weapon_demo_model_path(&AMMO)));
        state.world.insert(id, interactable([255, 191, 26]));
        attach_script(state, id, "demo_ammo", ammo_script());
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
    for (id, name) in demo_items::DEMO_ITEMS {
        state.script_engine.register_item(id, name);
    }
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
    seed_weapon_sockets(state);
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
