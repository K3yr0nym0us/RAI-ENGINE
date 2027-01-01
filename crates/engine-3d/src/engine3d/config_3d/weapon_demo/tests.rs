use std::collections::HashMap;

use rai_engine_core::scripting::{
    EntitySnapshot, PlayCharacterMotion, PlayScriptInput, ProjectileImpact, ScriptCmd,
    ScriptEngine, ScriptEngineProfile, ScriptWorld, check_script_syntax,
};

use super::*;
use crate::engine3d::config_3d::mesh_3d::{ModelPreloadOptions, preload_model_cpu_bundle};

const PLAYER: u32 = 1;
const WEAPON: u32 = 2;
const BULLET: u32 = 3;

fn snapshot(id: u32, position: [f32; 3]) -> EntitySnapshot {
    EntitySnapshot {
        id,
        x: position[0],
        y: position[1],
        z: position[2],
        scale_x: 1.0,
        scale_y: 1.0,
        facing_right: true,
        facing_sign: 1.0,
        animations: Vec::new().into(),
    }
}

/// Engine with a player looking to -X, the rifle and the bullet template.
fn engine() -> ScriptEngine {
    let mut engine = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
    let mut world = ScriptWorld::default();
    for (id, name) in rai_engine_core::editor_defaults::items::DEMO_ITEMS {
        engine.register_item(id, name);
    }
    world.add(PLAYER, [-9.0, 0.0, 9.0]);
    world.add(WEAPON, [-11.2, 1.0, 8.85]);
    world.add(BULLET, [-11.2, 0.9, 10.35]);
    world.set_player(Some(PLAYER));
    engine.set_world(world);
    frame(&mut engine, &[]);
    engine
        .attach_script(WEAPON, "demo_rifle", &weapon_script(&WEAPONS[1], BULLET))
        .unwrap();
    engine
}

/// Publishes the input of a frame in which `keys` went down.
fn frame(engine: &mut ScriptEngine, keys: &[&str]) {
    engine.set_play_script_input(PlayScriptInput {
        is_play: true,
        play_aim_dir_3d: Some((-1.0, 0.0, 0.0)),
        character: PlayCharacterMotion {
            look_yaw: std::f32::consts::FRAC_PI_2,
            ..Default::default()
        },
        pressed_keys: keys.iter().map(|key| key.to_string()).collect(),
        ..Default::default()
    });
}

fn tick(engine: &mut ScriptEngine) -> Vec<ScriptCmd> {
    let snapshots = HashMap::from([(WEAPON, snapshot(WEAPON, [-9.3, 1.2, 8.7]))]);
    engine.tick(0.016, &snapshots, None)
}

fn press(engine: &mut ScriptEngine, key: &str, source: &str) {
    engine
        .run_control_script_just_pressed(PLAYER, key, key, source, None)
        .unwrap();
}

fn shots(commands: &[ScriptCmd]) -> usize {
    commands
        .iter()
        .filter(|cmd| matches!(cmd, ScriptCmd::FireProjectile { .. }))
        .count()
}

fn shown(commands: &[ScriptCmd]) -> Option<bool> {
    commands.iter().find_map(|cmd| match cmd {
        ScriptCmd::SetVisible {
            id: WEAPON,
            visible,
        } => Some(*visible),
        _ => None,
    })
}

fn sounds(commands: &[ScriptCmd]) -> Vec<(&str, [f32; 3], f32, f32)> {
    commands
        .iter()
        .filter_map(|cmd| match cmd {
            ScriptCmd::PlaySoundAt {
                name,
                position,
                volume,
                pitch,
            } => Some((name.as_str(), *position, *volume, *pitch)),
            _ => None,
        })
        .collect()
}

#[test]
fn every_weapon_shot_sound_is_a_built_in_sound() {
    let mut shot_ids = std::collections::HashSet::new();
    for weapon in &WEAPONS {
        let sound = rai_engine_core::built_in_sounds::BuiltInSound::from_id(weapon.shot_sound);
        assert!(sound.is_some(), "{}", weapon.shot_sound);
        assert!(shot_ids.insert(weapon.shot_sound));
        let script = weapon_script(weapon, BULLET);
        assert!(script.contains(weapon.shot_sound));
        for id in [
            "weapon_equip",
            "weapon_holster",
            "weapon_pickup",
            "weapon_reload",
            "weapon_empty",
        ] {
            assert!(rai_engine_core::built_in_sounds::BuiltInSound::from_id(id).is_some());
            assert!(script.contains(id), "{id}");
        }
    }
}

#[test]
fn every_demo_script_passes_the_syntax_check() {
    let mut sources: Vec<String> = WEAPONS.iter().map(|w| weapon_script(w, BULLET)).collect();
    sources.push(ammo_script());
    sources.push(BULLET_SCRIPT.to_string());
    sources.push(rai_engine_core::editor_defaults::player_ui::DEFAULT_INVENTORY_MENU_SCRIPT.into());
    sources.extend(player_controls().into_iter().map(|(_, _, source)| source));
    for source in sources {
        let error = check_script_syntax(ScriptEngineProfile::Engine3d, &source, false);
        assert_eq!(error, None, "{source}");
    }
}

#[test]
fn take_hold_and_shoot_run_on_the_script_engine() {
    let mut engine = engine();
    let controls = player_controls();
    let source = |key: &str| {
        controls
            .iter()
            .find(|(control, _, _)| *control == key)
            .map(|(_, _, source)| source.clone())
            .unwrap()
    };

    // Nothing happens before the weapon is taken, not even with its key.
    press(&mut engine, "1", &source("1"));
    press(&mut engine, "1", &source("1"));
    frame(&mut engine, &["MOUSE_LEFT"]);
    assert!(tick(&mut engine).is_empty());

    let taken = engine.run_interact_hook(WEAPON, PLAYER, None, None);
    assert!(taken.iter().any(
        |cmd| matches!(cmd, ScriptCmd::SetInteractable { id, enabled: false } if *id == WEAPON)
    ));
    let pickup = sounds(&taken);
    assert_eq!(pickup.len(), 1);
    assert_eq!(pickup[0].0, "weapon_pickup");
    assert!((pickup[0].2 - 0.65).abs() < 1e-6 && (pickup[0].3 - 0.9).abs() < 1e-6);
    frame(&mut engine, &[]);
    assert_eq!(shown(&tick(&mut engine)), Some(false), "taken, not held");

    // The first free slot got the rifle, the next one its bullets.
    press(&mut engine, "1", &source("1"));
    let held = tick(&mut engine);
    assert_eq!(shown(&held), Some(true));
    let equip = sounds(&held);
    assert_eq!(equip.len(), 1);
    assert_eq!(equip[0].0, "weapon_equip");
    assert!((equip[0].2 - 0.55).abs() < 1e-6 && (equip[0].3 - 0.9).abs() < 1e-6);
    assert!(held.iter().any(|cmd| matches!(
        cmd,
        ScriptCmd::Attach { id: WEAPON, parent: PLAYER, socket } if socket == WEAPONS[1].socket_id
    )));
    // The socket turns the weapon; the script only tilts it with the view.
    assert!(held.iter().any(|cmd| matches!(
        cmd,
        ScriptCmd::SetAttachTilt { id: WEAPON, pitch } if *pitch == 0.0
    )));
    assert!(
        !held
            .iter()
            .any(|cmd| matches!(cmd, ScriptCmd::SetRotation { .. }))
    );
    assert!(
        held.iter()
            .any(|cmd| matches!(cmd, ScriptCmd::RequestAnimation { id, .. } if *id == PLAYER))
    );
    assert_eq!(shots(&held), 0);

    frame(&mut engine, &["R"]);
    let reload_cmds = tick(&mut engine);
    let reloaded = sounds(&reload_cmds);
    assert_eq!(reloaded.len(), 1);
    assert_eq!(reloaded[0].0, "weapon_reload");
    assert!((reloaded[0].2 - 0.65).abs() < 1e-6 && (reloaded[0].3 - 0.88).abs() < 1e-6);

    frame(&mut engine, &["MOUSE_LEFT"]);
    let fired = tick(&mut engine);
    assert_eq!(shots(&fired), 1);
    assert!(fired.iter().any(|cmd| matches!(
        cmd,
        ScriptCmd::SetProjectile { id: BULLET, speed: Some(speed), .. } if *speed == 60.0
    )));
    // From the end of the barrel, which looks to -X; the template stays put.
    let origin = fired.iter().find_map(|cmd| match cmd {
        ScriptCmd::FireProjectile { origin, .. } => *origin,
        _ => None,
    });
    let origin = Vec3::from_array(origin.unwrap());
    let barrel = Vec3::new(-9.3 - 0.65, 1.2 + 0.099, 8.7);
    assert!(origin.distance(barrel) < 1e-4, "{origin}");
    let shot = sounds(&fired);
    assert_eq!(shot.len(), 1);
    assert_eq!(shot[0].0, "weapon_rifle_shot");
    assert!((shot[0].2 - 1.0).abs() < 1e-6 && (shot[0].3 - 0.95).abs() < 1e-6);
    assert!(Vec3::from_array(shot[0].1).distance(barrel) < 1e-4);
    assert!(
        !fired
            .iter()
            .any(|cmd| matches!(cmd, ScriptCmd::Teleport { .. }))
    );
    frame(&mut engine, &[]);
    assert_eq!(shots(&tick(&mut engine)), 0, "one shot per click");

    // The same key puts it away, and then clicking does nothing.
    press(&mut engine, "1", &source("1"));
    frame(&mut engine, &["MOUSE_LEFT"]);
    let away = tick(&mut engine);
    assert_eq!(shots(&away), 0);
    assert_eq!(shown(&away), Some(false));
    let holster = sounds(&away);
    assert_eq!(holster.len(), 1);
    assert_eq!(holster[0].0, "weapon_holster");
    assert!((holster[0].2 - 0.5).abs() < 1e-6 && (holster[0].3 - 0.9).abs() < 1e-6);
    assert!(
        away.iter()
            .any(|cmd| matches!(cmd, ScriptCmd::Detach { id: WEAPON }))
    );
}

#[test]
fn an_empty_click_sounds_at_the_muzzle_without_firing() {
    let mut engine = engine();
    let controls = player_controls();
    let source = &controls[0].2;
    engine.run_interact_hook(WEAPON, PLAYER, None, None);
    press(&mut engine, "1", source);
    frame(&mut engine, &[]);
    assert_eq!(shown(&tick(&mut engine)), Some(true));
    engine
        .eval_console_snippet(&format!(
            "engine.take_item(\"{}\", 30)",
            rai_engine_core::editor_defaults::items::DEMO_BULLETS_ID
        ))
        .unwrap();
    frame(&mut engine, &["MOUSE_LEFT"]);
    let clicked = tick(&mut engine);
    assert_eq!(shots(&clicked), 0);
    let click = sounds(&clicked);
    assert_eq!(click.len(), 1);
    assert_eq!(click[0].0, "weapon_empty");
    assert!((click[0].2 - 0.55).abs() < 1e-6 && (click[0].3 - 0.9).abs() < 1e-6);
    let muzzle = Vec3::new(-9.3 - 0.65, 1.2 + 0.099, 8.7);
    assert!(Vec3::from_array(click[0].1).distance(muzzle) < 1e-4);
}

#[test]
fn a_shot_that_hits_is_reported_by_the_bullet() {
    let mut engine = engine();
    engine
        .attach_script(BULLET, "demo_bullet", BULLET_SCRIPT)
        .unwrap();
    let commands = engine.run_projectile_hit_hook(
        &ProjectileImpact {
            projectile_id: 9,
            template_id: BULLET,
            shooter_id: Some(PLAYER),
            target_id: Some(WEAPON),
            position: [0.0; 3],
            bounced: false,
        },
        None,
    );
    assert!(
        commands
            .iter()
            .any(|cmd| matches!(cmd, ScriptCmd::Log { message } if message == "Shot hit entity 2"))
    );
}

#[test]
fn the_ammo_box_is_taken_once() {
    let mut engine = engine();
    engine
        .attach_script(4, "demo_ammo", &ammo_script())
        .unwrap();
    let taken = engine.run_interact_hook(4, PLAYER, None, None);
    assert!(
        taken
            .iter()
            .any(|cmd| matches!(cmd, ScriptCmd::DespawnEntity { id: 4 }))
    );
}

#[test]
fn demo_controls_do_not_replace_the_default_ones() {
    let defaults = default_play_character_control_bindings();
    for (key, _, _) in player_controls() {
        assert!(!defaults.keyboard_mouse.contains_key(key), "{key}");
    }
}

/// Every item has a real-world size and stands on the table top.
#[test]
fn items_are_life_sized_and_fit_the_table() {
    let models = WEAPONS
        .iter()
        .map(|weapon| (weapon.model, weapon.scale, weapon.z, 0.2..1.3))
        .chain([
            (&AMMO, 1.0, AMMO_Z, 0.1..0.3),
            (&AMMO, BULLET_SCALE[2], BULLET_Z, 0.04..0.1),
        ]);
    for (model, scale, z, length) in models {
        let (parts, _, _) = preload_model_cpu_bundle(
            std::path::Path::new(&weapon_demo_model_path(model)),
            ModelPreloadOptions::library(Some(model.category)),
        )
        .unwrap();
        let mut min = Vec3::MAX;
        let mut max = Vec3::MIN;
        for part in &parts {
            min = min.min(Vec3::from_array(part.local_bounds.0));
            max = max.max(Vec3::from_array(part.local_bounds.1));
        }
        let size = (max - min) * scale;
        let longest = size.x.max(size.z);
        assert!(length.contains(&longest), "{} {size:?}", model.name);
        assert!(size.x < TOP_SIZE[0] - 0.1, "{} {size:?}", model.name);
        assert!((z - TABLE_Z).abs() + size.z * 0.5 < TOP_SIZE[2] * 0.5);
    }
}

#[test]
fn number_keys_select_slots_whatever_they_hold() {
    let mut engine = engine();
    let controls = player_controls();
    assert_eq!(controls.len(), BELT_SLOT_COUNT);
    let (_, _, source) = &controls[0];
    assert!(controls.iter().all(|(_, _, other)| other == source));
    for weapon in &WEAPONS {
        assert!(!source.contains(weapon.model.name), "{}", weapon.model.name);
    }
    let selected = |engine: &mut ScriptEngine| {
        engine
            .eval_console_snippet("engine.log(`${engine.selected_slot()}`)")
            .unwrap()
            .1
            .into_iter()
            .find_map(|cmd| match cmd {
                ScriptCmd::Log { message } => Some(message),
                _ => None,
            })
            .unwrap()
    };
    press(&mut engine, "7", source);
    assert_eq!(selected(&mut engine), "7", "an empty slot is selectable");
    press(&mut engine, "7", source);
    assert_eq!(selected(&mut engine), "0", "the same key empties the hands");
}

/// Numbers behind the grip sockets: with the aiming pose of the default
/// player each weapon points forward, upright, with its grip in the right
/// hand, and the tilt takes the barrel to where the camera looks.
#[test]
fn every_grip_socket_puts_the_weapon_in_the_hand() {
    use crate::engine3d::config_3d::entity_sockets::{socket_world_transform, transform_from_mat4};
    use crate::engine3d::config_3d::model_animation::asset_joint_globals_with_clip;
    use crate::engine3d::config_3d::script_entities::view_tilt;

    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/models-library/character/player_demo_model.glb");
    let asset =
        crate::engine3d::config_3d::model_asset::load_model_asset(&path, Some(1.7)).unwrap();
    let clip = asset
        .clips
        .iter()
        .find(|c| c.name == "Pistol_Aim_Neutral")
        .unwrap();
    let globals = asset_joint_globals_with_clip(&asset, Some(clip), 0.0);
    let joint = |name: &str| {
        let index = asset.joint_names.iter().position(|n| n == name).unwrap();
        transform_from_mat4(asset.mesh_normalize * globals[index])
    };
    // Middle of the curled fingers: where a grip goes.
    let palm = (joint("LeftHandMiddle1").position + joint("LeftHandMiddle3").position) * 0.5;
    // Grip of each model, in model units.
    let grips = [[0.0, 0.0, 0.0], [-0.08, -0.05, 0.0], [-0.15, -0.22, 0.0]];
    for (weapon, grip) in WEAPONS.iter().zip(grips) {
        let socket = EntitySocket {
            id: weapon.socket_id.into(),
            name: weapon.socket.into(),
            bone_name: HAND_BONE.into(),
            local_position: Vec3::from_array(weapon.grip),
            local_rotation: Quat::from_array(GRIP_ROTATION).normalize(),
        };
        let world = socket_world_transform(&joint(HAND_BONE), &socket);
        // The player model faces +Z.
        let barrel = world.rotation * Vec3::X;
        assert!(barrel.dot(Vec3::Z) > 0.999, "{} {barrel}", weapon.socket);
        assert!((world.rotation * Vec3::Y).dot(Vec3::Y) > 0.999);
        let held = world.position + world.rotation * (Vec3::from_array(grip) * weapon.scale);
        assert!(
            held.distance(palm) < 0.035,
            "{} {held} {palm}",
            weapon.socket
        );

        // The last case has the body turned away from the view.
        for (yaw, pitch, off) in [(0.0, 0.8, 0.0), (2.0, -0.6, 0.0), (-1.3, 0.3, 0.9)] {
            let body = Quat::from_rotation_y(yaw + std::f32::consts::PI + off);
            let look = Quat::from_rotation_y(yaw) * Quat::from_rotation_x(pitch) * Vec3::NEG_Z;
            let tilt = view_tilt(look, Some(body * Vec3::Z), pitch);
            let barrel = tilt * body * world.rotation * Vec3::X;
            assert!(
                barrel.dot(look) > 0.999,
                "yaw {yaw} pitch {pitch}: {barrel} {look}"
            );
        }
    }
}

/// Switching between the three demo weapons and looking around: every shot
/// leaves from the barrel with its weapon's speed and flies where the player
/// looks, its nose (local -Z) along the velocity and never rolled or turned by
/// where the shared bullet template sits on the table.
#[test]
fn switching_weapons_keeps_shot_velocity_and_mesh_orientation() {
    use crate::engine3d::config_3d::projectiles::{ProjectileConfig, projectile_shot_rotation};

    const PISTOL: u32 = 20;
    const RIFLE: u32 = 21;
    const SNIPER: u32 = 22;
    let ids = [PISTOL, RIFLE, SNIPER];
    // Order taken: pistol, rifle, sniper. Bullets share the second slot.
    let slots = ["1", "3", "4"];
    let hand_positions = [[-9.3, 1.2, 8.7], [-9.25, 1.25, 8.8], [-9.2, 1.3, 8.9]];
    let mut engine = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
    let mut world = ScriptWorld::default();
    for (id, name) in rai_engine_core::editor_defaults::items::DEMO_ITEMS {
        engine.register_item(id, name);
    }
    world.add(PLAYER, [-9.0, 0.0, 9.0]);
    world.add(BULLET, [-11.2, 0.9, 10.35]);
    for (id, weapon) in ids.iter().zip(WEAPONS.iter()) {
        world.add(*id, [-11.2, 1.0, weapon.z]);
    }
    world.set_player(Some(PLAYER));
    engine.set_world(world);
    frame(&mut engine, &[]);
    for (id, weapon) in ids.iter().zip(WEAPONS.iter()) {
        engine
            .attach_script(
                *id,
                &format!("demo_{}", weapon.key),
                &weapon_script(weapon, BULLET),
            )
            .unwrap();
        let _ = engine.run_interact_hook(*id, PLAYER, None, None);
    }
    let controls = player_controls();
    let belt_source = controls[0].2.clone();
    let snapshots = || {
        HashMap::from([
            (PISTOL, snapshot(PISTOL, hand_positions[0])),
            (RIFLE, snapshot(RIFLE, hand_positions[1])),
            (SNIPER, snapshot(SNIPER, hand_positions[2])),
        ])
    };
    let aim = |yaw: f32, pitch: f32| {
        Vec3::new(
            -yaw.sin() * pitch.cos(),
            pitch.sin(),
            -yaw.cos() * pitch.cos(),
        )
        .normalize()
    };
    let looks = [
        (0.0, 0.0),
        (std::f32::consts::FRAC_PI_2, 0.0),
        (1.1, 0.35),
        (-2.2, -0.55),
        (std::f32::consts::PI, 0.2),
    ];

    for (index, ((id, weapon), key)) in ids.iter().zip(WEAPONS.iter()).zip(slots).enumerate() {
        engine.set_play_script_input(PlayScriptInput {
            is_play: true,
            ..Default::default()
        });
        press(&mut engine, key, &belt_source);
        let settle = tick_all(&mut engine, &snapshots());
        assert!(
            settle.iter().any(|cmd| matches!(
                cmd,
                ScriptCmd::Attach { id: attached, parent, .. }
                    if *attached == *id && *parent == PLAYER
            )),
            "{} not held",
            weapon.key
        );
        for (yaw, pitch) in looks {
            let dir = aim(yaw, pitch);
            engine.set_play_script_input(PlayScriptInput {
                is_play: true,
                play_aim_dir_3d: Some((dir.x, dir.y, dir.z)),
                character: PlayCharacterMotion {
                    look_yaw: yaw,
                    look_pitch: pitch,
                    ..Default::default()
                },
                pressed_keys: vec!["MOUSE_LEFT".to_string()],
                ..Default::default()
            });
            let commands = tick_all(&mut engine, &snapshots());
            let speed = commands
                .iter()
                .find_map(|cmd| match cmd {
                    ScriptCmd::SetProjectile {
                        id: target,
                        speed: Some(speed),
                        lifetime_s: Some(lifetime_s),
                    } if *target == BULLET => Some((*speed, *lifetime_s)),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("{}: no projectile setup", weapon.key));
            assert_eq!(speed.0, weapon.speed, "{}", weapon.key);
            assert_eq!(speed.1, weapon.lifetime, "{}", weapon.key);
            let (shot_dir, origin) = commands
                .iter()
                .find_map(|cmd| match cmd {
                    ScriptCmd::FireProjectile {
                        template_id,
                        dir_x,
                        dir_y,
                        dir_z,
                        origin: Some(origin),
                        ..
                    } if *template_id == BULLET => {
                        Some((Vec3::new(*dir_x, *dir_y, *dir_z), Vec3::from_array(*origin)))
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("{}: no shot", weapon.key));
            assert!(
                shot_dir.normalize().distance(dir) < 1e-4,
                "{} yaw {yaw} pitch {pitch}: {shot_dir} {dir}",
                weapon.key
            );
            let up = Vec3::new(
                yaw.sin() * pitch.sin(),
                pitch.cos(),
                yaw.cos() * pitch.sin(),
            );
            let expected_origin = Vec3::from_array(hand_positions[index])
                + dir * weapon.muzzle[0]
                + up * weapon.muzzle[1];
            assert!(
                origin.distance(expected_origin) < 1e-4,
                "{} yaw {yaw} pitch {pitch}: {origin} {expected_origin}",
                weapon.key
            );

            let config = ProjectileConfig {
                speed: speed.0,
                lifetime_s: speed.1,
                ..Default::default()
            };
            let velocity = shot_dir.normalize() * config.speed;
            assert!(
                velocity.distance(dir * weapon.speed) < 1e-4,
                "{} yaw {yaw} pitch {pitch}: {velocity}",
                weapon.key
            );
            let rotation = projectile_shot_rotation(&config, velocity);
            let nose = rotation * Vec3::NEG_Z;
            assert!(
                nose.distance(dir) < 1e-4,
                "{} yaw {yaw} pitch {pitch}: mesh nose {nose} velocity {dir}",
                weapon.key
            );
            assert!(
                (rotation * Vec3::Y).y >= 0.0,
                "{} upside down at yaw {yaw} pitch {pitch}",
                weapon.key
            );
        }
    }
}

fn tick_all(engine: &mut ScriptEngine, snapshots: &HashMap<u32, EntitySnapshot>) -> Vec<ScriptCmd> {
    engine.tick(0.016, snapshots, None)
}
