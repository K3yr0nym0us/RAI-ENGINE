use rai_engine_core::player_ui::game_menu::GameMenuHost;
use std::path::Path;

use rai_engine_core::i18n::{I18nConfig, LocaleId};
use rai_engine_core::scripting::{I18nChange, ScriptWorld};

use crate::engine3d::config_3d::play_controller::binding_key_fallback;
use crate::engine3d::config_3d::script_entities::look_yaw;
use crate::engine3d::ecs::Transform;
use crate::engine3d::ipc::{EngineCommand, EngineCommandCommon, EngineEvent, send_event};
use crate::engine3d::scripting::{EntitySnapshot, PlayScriptInput, ScriptCmd, cached_clip_names};

use super::State;

impl State {
    pub fn sync_script_i18n(&self) {
        let snapshot = self.i18n.snapshot();
        self.script_engine.set_i18n(
            snapshot.catalogs,
            snapshot.active_language,
            snapshot.formatting_locale,
        );
    }

    pub fn load_i18n_config(
        &mut self,
        extract_dir: &Path,
        config: Option<&I18nConfig>,
    ) -> Result<(), String> {
        let changed = self.i18n.load(extract_dir, config)?;
        self.sync_script_i18n();
        self.invalidate_i18n_hud();
        if changed {
            self.emit_locale_changed();
        }
        Ok(())
    }

    pub fn set_active_language(&mut self, language: LocaleId) -> bool {
        if !self.i18n.set_language(language) {
            return false;
        }
        self.sync_script_i18n();
        self.invalidate_i18n_hud();
        self.emit_locale_changed();
        true
    }

    pub fn set_formatting_locale(&mut self, locale: LocaleId) -> bool {
        if !self.i18n.set_locale(locale) {
            return false;
        }
        self.sync_script_i18n();
        self.invalidate_i18n_hud();
        self.emit_locale_changed();
        true
    }

    fn invalidate_i18n_hud(&mut self) {
        self.interaction_prompt_cache.clear();
        self.interaction_prompt_glyph_instances.clear();
        self.rebuild_player_ui_overlay();
    }

    fn emit_locale_changed(&self) {
        send_event(&EngineEvent::LocaleChanged {
            language: self.i18n.active_language().to_string(),
            locale: self.i18n.formatting_locale().to_string(),
            epoch: self.i18n.epoch(),
        });
    }

    pub fn drain_i18n_changes(&mut self) {
        let mut changed = false;
        for change in self.script_engine.drain_i18n_changes() {
            match change {
                I18nChange::LanguageChanged { language, .. } => {
                    changed |= self.i18n.set_language(language);
                }
                I18nChange::LocaleChanged { locale, .. } => {
                    changed |= self.i18n.set_locale(locale);
                }
            }
        }
        if changed {
            self.sync_script_i18n();
            self.invalidate_i18n_hud();
            self.emit_locale_changed();
        }
    }

    pub fn build_play_script_input(&self) -> PlayScriptInput {
        let play_aim_dir_3d = if self.preview_playing && self.is_play_controller_active() {
            let dir = self.camera.view_forward();
            if dir.length_squared() > f32::EPSILON {
                Some((dir.x, dir.y, dir.z))
            } else {
                None
            }
        } else {
            None
        };
        PlayScriptInput {
            is_play: self.preview_playing,
            mouse_world_2d: None,
            play_aim_dir_3d,
            pressed_keys: self.script_pressed_keys.clone(),
            character: rai_engine_core::scripting::PlayCharacterMotion {
                look_yaw: look_yaw(self.camera.view_forward()),
                look_pitch: self.camera.view_forward().y.clamp(-1.0, 1.0).asin(),
                ..self.play_character_motion
            },
        }
    }

    pub fn prepare_control_script_input(&mut self) {
        let input = self.build_play_script_input();
        self.script_engine.set_play_script_input(input);
    }

    /// Ejecuta un tick del motor de scripting y aplica los comandos generados.
    /// Publishes entity positions for the script lookups: all of them once,
    /// then only those of the entities that changed.
    pub fn sync_script_world(&mut self) {
        #[cfg(feature = "profiling")]
        puffin::profile_scope!("scripts/sync_world");
        let player = self.play_character_entity;
        let Some(changes) = self.world.take_script_changes() else {
            let mut world = ScriptWorld::default();
            for &id in self.world.entities() {
                if let Some(t) = self.world.get::<Transform>(id) {
                    world.add(id, t.position.to_array());
                }
            }
            world.set_player(player);
            self.script_engine.set_world(world);
            return;
        };
        self.script_engine.update_world(|world| {
            for id in changes {
                match self.world.get::<Transform>(id) {
                    Some(t) => world.add(id, t.position.to_array()),
                    None => world.remove(id),
                }
            }
            world.set_player(player);
        });
    }

    pub fn update_scripts(&mut self) {
        #[cfg(feature = "profiling")]
        puffin::profile_scope!("engine3d/update_scripts");
        self.drain_i18n_changes();
        if !self.preview_playing {
            return;
        }
        self.sync_script_world();

        let entity_ids = self.script_engine.entity_ids();
        self.script_snapshots
            .retain(|id, _| entity_ids.contains(id));
        self.script_anim_names
            .retain(|id, _| entity_ids.contains(id));
        for id in entity_ids {
            if let Some(snap) = self.build_script_snapshot(id) {
                self.script_snapshots.insert(id, snap);
            }
        }

        // Estado de emisores para `engine.has_particle_emitter(id)`: corre antes
        // del tick, así los hooks de interacción (que van después) leen la lista
        // de este frame.
        self.script_engine
            .set_particle_emitter_ids(self.particles.ids());

        self.prepare_control_script_input();
        let active_ui = self.player_ui_active_player_screen_id.clone();
        let commands = self.script_engine.tick(
            self.delta_time,
            &self.script_snapshots,
            active_ui.as_deref(),
        );
        self.apply_script_commands(commands);
        self.apply_animation_requests();
        self.drain_i18n_changes();
    }

    pub fn execute_control_script(&mut self, id: u32, control_key: &str, path: &str, source: &str) {
        if !self.preview_playing {
            return;
        }

        self.prepare_control_script_input();

        let snapshot = self.build_script_snapshot(id);
        match self.script_engine.run_control_script(
            id,
            control_key,
            path,
            source,
            snapshot.as_ref(),
        ) {
            Ok(commands) => self.apply_script_commands(commands),
            Err(e) => log::error!(
                "[control] Error ejecutando script '{}' ({}): {}",
                path,
                control_key,
                e
            ),
        }

        self.apply_binding_key_fallback(id, control_key, source);
    }

    fn apply_binding_key_fallback(&mut self, id: u32, control_key: &str, source: &str) {
        if self.play_character_entity == Some(id)
            && let Some(key) = binding_key_fallback(control_key, source)
        {
            self.play_controller_script_input.insert(key.to_string());
        }
    }

    /// Una sola vez por pulsación (borde ascendente). Ejecuta `on_press` en Rhai.
    pub fn dispatch_on_press(&mut self, device: &str, control_key: &str) {
        if !self.preview_playing {
            return;
        }

        self.script_pressed_keys
            .push(rai_engine_core::scripting::pressed_key_name(
                device,
                control_key,
            ));
        self.prepare_control_script_input();
        log::debug!(target: "play_keys", "[on_press] tecla {} detectada", control_key);

        let bindings: Vec<(u32, String, String)> = self
            .control_bindings_by_entity
            .iter()
            .filter_map(|(&id, b)| {
                let script = match device {
                    "keyboard_mouse" => b.keyboard_mouse.get(control_key),
                    "gamepad" => b.gamepad.get(control_key),
                    _ => None,
                }?;
                Some((id, script.name.clone(), script.source.clone()))
            })
            .collect();

        for (id, path, source) in bindings {
            let snapshot = self.build_script_snapshot(id);
            match self.script_engine.run_control_script_just_pressed(
                id,
                control_key,
                &path,
                &source,
                snapshot.as_ref(),
            ) {
                Ok(commands) => self.apply_script_commands(commands),
                Err(e) => log::error!("[on_press] Error en '{}' ({}): {}", path, control_key, e),
            }
            self.apply_binding_key_fallback(id, control_key, &source);
        }
    }

    pub fn dispatch_on_keep_key_down(&self, control_key: &str) {
        if !self.preview_playing {
            return;
        }
        log::debug!(target: "play_keys", "[on_keep] tecla {} bajó", control_key);
    }

    pub fn dispatch_on_keep_key_up(&mut self, device: &str, control_key: &str) {
        if !self.preview_playing {
            return;
        }
        let _ = device;
        log::debug!(target: "play_keys", "[on_keep] tecla {} subió", control_key);
    }

    /// Cada frame mientras la tecla/botón está sostenido. Ejecuta `on_keep` en Rhai.
    pub fn dispatch_on_keep_frame(&mut self, device: &str, control_key: &str) {
        if !self.preview_playing {
            return;
        }
        self.prepare_control_script_input();

        let bindings: Vec<(u32, String, String)> = self
            .control_bindings_by_entity
            .iter()
            .filter_map(|(&id, b)| {
                let script = match device {
                    "keyboard_mouse" => b.keyboard_mouse.get(control_key),
                    "gamepad" => b.gamepad.get(control_key),
                    _ => None,
                }?;
                Some((id, script.name.clone(), script.source.clone()))
            })
            .collect();

        for (id, path, source) in bindings {
            let snapshot = self.build_script_snapshot(id);
            match self.script_engine.run_control_script(
                id,
                control_key,
                &path,
                &source,
                snapshot.as_ref(),
            ) {
                Ok(mut commands) => {
                    commands.retain(|c| !matches!(c, ScriptCmd::Log { .. }));
                    self.apply_script_commands(commands);
                }
                Err(e) => log::error!("[on_keep] Error en '{}' ({}): {}", path, control_key, e),
            }
            self.apply_binding_key_fallback(id, control_key, &source);
        }
    }

    pub fn build_script_snapshot(&mut self, id: u32) -> Option<EntitySnapshot> {
        let (x, y, z, scale_x, scale_y) = if let Some(t) = self.world.get::<Transform>(id) {
            (
                t.position.x,
                t.position.y,
                t.position.z,
                t.scale.x,
                t.scale.y,
            )
        } else {
            (0.0, 0.0, 0.0, 1.0, 1.0)
        };
        let facing_right = self.entity_facing_right.get(&id).copied().unwrap_or(true);
        let facing_sign = if facing_right { 1.0 } else { -1.0 };
        let animations =
            cached_clip_names(&mut self.script_anim_names, id, self.animations.get(&id));

        Some(EntitySnapshot {
            id,
            x,
            y,
            z,
            scale_x,
            scale_y,
            facing_right,
            facing_sign,
            animations,
        })
    }

    /// Aplica los comandos generados por los scripts al estado del motor.
    pub fn apply_script_commands(&mut self, commands: Vec<ScriptCmd>) {
        for cmd in commands {
            match cmd {
                ScriptCmd::SetPosition { id, x, y } => {
                    let horizontal = self
                        .world
                        .get::<Transform>(id)
                        .map(|t| x - t.position.x)
                        .unwrap_or(0.0);
                    self.update_entity_facing_from_horizontal(id, horizontal);
                    if let Some(t) = self.world.get_mut::<Transform>(id) {
                        t.position.x = x;
                        t.position.y = y;
                    }
                    if let Some(saved) = self.anim_saved_transforms.get_mut(&id) {
                        saved.0.x = x;
                        saved.0.y = y;
                    }
                    self.sync_entity_physics_pose(id);
                }
                ScriptCmd::Translate { id, dx, dy } => {
                    self.update_entity_facing_from_horizontal(id, dx);
                    if let Some(t) = self.world.get_mut::<Transform>(id) {
                        t.position.x += dx;
                        t.position.y += dy;
                    }
                    if let Some(saved) = self.anim_saved_transforms.get_mut(&id) {
                        saved.0.x += dx;
                        saved.0.y += dy;
                    } else {
                        log::warn!(
                            "[script/translate] entidad {} SIN entrada en anim_saved_transforms — translate no acumulado",
                            id
                        );
                    }
                    self.sync_entity_physics_pose(id);
                }
                ScriptCmd::SetScale { id, sx, sy } => {
                    let mut scale_changed = false;
                    if let Some(t) = self.world.get_mut::<Transform>(id) {
                        scale_changed = t.scale.x != sx || t.scale.y != sy;
                        t.scale.x = sx;
                        t.scale.y = sy;
                    }
                    if let Some(saved) = self.anim_saved_transforms.get_mut(&id) {
                        saved.1.x = sx;
                        saved.1.y = sy;
                    }
                    if scale_changed {
                        self.sync_entity_physics_collider(id);
                    }
                }
                ScriptCmd::PlayNextAnimation { id } => {
                    self.play_next_model_clip(id);
                }
                ScriptCmd::PlayAnimation { id, animation_id } => {
                    let already_active = self
                        .active_animations
                        .get(&id)
                        .is_some_and(|a| a.animation_id == animation_id)
                        || crate::engine3d::config_3d::model_animation::model_clip_play_is_noop(
                            self.active_model_clips.get(&id),
                            &animation_id,
                        );
                    if !already_active {
                        self.handle_command(EngineCommand::Common(
                            EngineCommandCommon::PlayAnimation {
                                id,
                                animation_id,
                                loop_: true,
                            },
                        ));
                    }
                }
                ScriptCmd::PlayAnimationWithOptions {
                    id,
                    animation_id,
                    loop_,
                    restart,
                    blend_s,
                } => {
                    if self.model_animation_bindings.contains_key(&id) {
                        self.play_model_clip_with_options(
                            id,
                            &animation_id,
                            loop_,
                            restart,
                            blend_s,
                        );
                    } else {
                        let already_active = self
                            .active_animations
                            .get(&id)
                            .is_some_and(|a| a.animation_id == animation_id);
                        if restart || !already_active {
                            self.handle_command(EngineCommand::Common(
                                EngineCommandCommon::PlayAnimation {
                                    id,
                                    animation_id,
                                    loop_,
                                },
                            ));
                        }
                    }
                }
                ScriptCmd::SetDefaultAnimation { id, animation_id } => {
                    self.handle_command(EngineCommand::Common(
                        EngineCommandCommon::SetDefaultAnimation { id, animation_id },
                    ));
                }
                ScriptCmd::StopAnimation { id } => {
                    self.handle_command(EngineCommand::Common(
                        EngineCommandCommon::StopAnimation { id },
                    ));
                }
                ScriptCmd::SetPhysics {
                    id,
                    enabled,
                    body_type,
                } => {
                    let already_same = if enabled {
                        self.physics.has_physics(id) && self.physics.get_body_type(id) == body_type
                    } else {
                        !self.physics.has_physics(id)
                    };
                    if !already_same {
                        self.handle_command(EngineCommand::Common(
                            EngineCommandCommon::SetPhysics {
                                id,
                                enabled,
                                body_type,
                            },
                        ));
                    }
                }
                ScriptCmd::MoveEntity {
                    id,
                    speed,
                    dir_x,
                    dir_y,
                } => {
                    self.update_entity_facing_from_horizontal(id, speed * dir_x);
                    let dx = speed * dir_x * self.delta_time;
                    let dy = speed * dir_y * self.delta_time;
                    if let Some(t) = self.world.get_mut::<Transform>(id) {
                        t.position.x += dx;
                        t.position.y += dy;
                    }
                    if let Some(saved) = self.anim_saved_transforms.get_mut(&id) {
                        saved.0.x += dx;
                        saved.0.y += dy;
                    }
                    self.sync_entity_physics_pose(id);
                }
                ScriptCmd::MoveEntityFacing {
                    id,
                    speed,
                    amount_x,
                    dir_y,
                } => {
                    let facing_right = self.entity_facing_right.get(&id).copied().unwrap_or(true);
                    let facing_sign = if facing_right { 1.0 } else { -1.0 };
                    let dir_x = amount_x.abs() * facing_sign;

                    {
                        let dx = speed * dir_x * self.delta_time;
                        let dy = speed * dir_y * self.delta_time;
                        if let Some(t) = self.world.get_mut::<Transform>(id) {
                            t.position.x += dx;
                            t.position.y += dy;
                        }
                        if let Some(saved) = self.anim_saved_transforms.get_mut(&id) {
                            saved.0.x += dx;
                            saved.0.y += dy;
                        }
                    }
                    self.sync_entity_physics_pose(id);
                }
                ScriptCmd::Log { message } => {
                    log::info!("[script/log] {message}");
                }
                ScriptCmd::PlayControllerPressKey { key } => {
                    self.play_controller_script_input.insert(key);
                }
                ScriptCmd::PlayControllerJump => {
                    self.queue_play_controller_jump();
                }
                command @ (ScriptCmd::PlayControllerMove { .. }
                | ScriptCmd::PlayControllerSprint
                | ScriptCmd::PlayControllerCrouch) => {
                    self.play_controller_script_intent.absorb(&command);
                }
                ScriptCmd::PlayControllerSetWalkSpeed(speed) => {
                    self.play_controller_script_walk_speed = Some(speed.max(0.0));
                }
                ScriptCmd::PlayControllerSetSprintMultiplier(mult) => {
                    self.play_controller_script_sprint_multiplier = Some(mult.max(0.0));
                }
                ScriptCmd::PlayControllerSetJumpSpeed(speed) => {
                    self.play_controller_script_jump_speed = Some(speed.max(0.0));
                }
                ScriptCmd::PlayControllerSetCrouchSpeed(speed) => {
                    self.play_controller_script_crouch_speed = Some(speed.max(0.0));
                }
                ScriptCmd::RequestAnimation {
                    id,
                    animation_id,
                    priority,
                    speed,
                    loop_,
                    once,
                } => {
                    self.animation_arbiter.request(
                        id,
                        crate::engine3d::config_3d::player_animation::AnimRequest {
                            name: animation_id,
                            priority,
                            speed,
                            loop_,
                            once,
                        },
                    );
                }
                ScriptCmd::SetVsync { enabled } => {
                    self.set_vsync(enabled);
                }
                ScriptCmd::SetTaa { enabled } => {
                    self.set_taa(enabled, None, None);
                }
                ScriptCmd::SetCameraFilter { name, enabled } => {
                    let mut filters = self.camera_filters;
                    if filters.set_filter(&name, enabled) {
                        self.set_camera_filters_runtime(filters);
                    } else {
                        log::warn!("[script] set_camera_filter: filtro desconocido '{name}'");
                    }
                }
                ScriptCmd::SetCameraFilterParam { name, value } => {
                    let mut filters = self.camera_filters;
                    if filters.set_param(&name, value) {
                        self.set_camera_filters_runtime(filters);
                    } else {
                        log::warn!(
                            "[script] set_camera_filter_param: parámetro desconocido '{name}'"
                        );
                    }
                }
                ScriptCmd::SetCameraBorderColor { color } => {
                    let mut filters = self.camera_filters;
                    filters.set_border_color(color);
                    self.set_camera_filters_runtime(filters);
                }
                ScriptCmd::SetActivePlayerUiScreen { screen_id } => {
                    self.ui_scopes.current.hud = Some(screen_id);
                    self.ui_apply_selection();
                }
                ScriptCmd::ClearActivePlayerUiScreen => {
                    self.ui_scopes.current.hud = None;
                    self.ui_apply_selection();
                }
                ScriptCmd::ActivateUi { kind, id } => {
                    if let Err(e) = self.activate_ui_by_id(&kind, &id) {
                        log::warn!("[script] activate_ui: {e}");
                    }
                }
                ScriptCmd::SetGraphicsTextureTier { tier } => {
                    if let Some(t) =
                        crate::engine3d::config_3d::texture_graphics::TextureGraphicsTier::from_wire(
                            &tier,
                        )
                    {
                        self.set_graphics_texture_tier(t);
                    }
                }
                ScriptCmd::SetReflectionTier { tier } => {
                    if let Some(t) =
                        crate::engine3d::config_3d::reflection_graphics::ReflectionTier::from_wire(
                            &tier,
                        )
                    {
                        self.set_reflection_tier(t);
                    }
                }
                ScriptCmd::SetRtTier { tier } => {
                    if let Some(t) =
                        crate::engine3d::config_3d::reflection_graphics::ReflectionTier::from_wire(
                            &tier,
                        )
                    {
                        self.set_rt_tier(t);
                    }
                }
                ScriptCmd::SetReflectionMode { mode } => {
                    if let Some(m) =
                        crate::engine3d::config_3d::reflection_graphics::ReflectionMode::from_wire(
                            &mode,
                        )
                    {
                        self.set_reflection_mode(m);
                    }
                }
                ScriptCmd::SetShadowTier { tier } => {
                    if let Some(t) =
                        crate::engine3d::config_3d::shadow_graphics::ShadowTier::from_wire(&tier)
                    {
                        self.set_shadow_tier(t);
                    }
                }
                ScriptCmd::ShowInventory { view } => self.show_script_inventory(&view),
                ScriptCmd::SetItemIconFromEntity { item_id, entity } => {
                    self.script_set_item_icon(item_id, entity);
                }
                ScriptCmd::SetAttachTilt { id, pitch } => self.script_set_attach_tilt(id, pitch),
                ScriptCmd::HudSetText { id, text } => {
                    if self.preview_playing
                        && self.ui_with_active(|state| {
                            state.script_hud.set_text(
                                &mut state.player_ui_buttons,
                                &mut state.player_ui_text_boxes,
                                id,
                                &text,
                            )
                        })
                    {
                        self.rebuild_player_ui_overlay();
                    }
                }
                ScriptCmd::HudSetVisible { id, visible } => {
                    if self.preview_playing
                        && self.ui_with_active(|state| {
                            state.script_hud.set_visible(
                                &mut state.player_ui_buttons,
                                &mut state.player_ui_text_boxes,
                                &mut state.player_ui_images,
                                id,
                                visible,
                            )
                        })
                    {
                        self.rebuild_player_ui_overlay();
                    }
                }
                ScriptCmd::Teleport { id, position } => {
                    self.teleport_entity(id, glam::Vec3::from_array(position));
                }
                // Applied once the frame ends: scripts are still running.
                ScriptCmd::RestartLevel => {
                    self.play_scenes.restart_requested = self.preview_playing;
                }
                ScriptCmd::LoadScene { scene_id } => {
                    if self.preview_playing {
                        self.play_scenes.requested = Some(scene_id);
                    }
                }
                ScriptCmd::UiShowMenu { screen_id } => {
                    self.open_ui_menu(&screen_id);
                }
                ScriptCmd::UiHideMenu => {
                    self.close_ui_menu();
                }
                ScriptCmd::UiToggleMenu { screen_id } => {
                    self.toggle_ui_menu(&screen_id);
                }
                ScriptCmd::UiSetSound {
                    target,
                    slot,
                    value,
                } => {
                    self.set_menu_sound(&target, &slot, &value);
                }
                ScriptCmd::PlaySound { name } => {
                    self.play_script_sound(&name);
                }
                ScriptCmd::PlaySoundAt {
                    name,
                    position,
                    volume,
                    pitch,
                } => {
                    self.play_script_sound_at(&name, position, volume, pitch);
                }
                ScriptCmd::PlayFootstep {
                    sound,
                    position,
                    volume,
                } => {
                    self.play_footstep_sound(&sound, position, volume);
                }
                ScriptCmd::SetFootstepSetting { key, value } => {
                    if !self.set_footstep_setting(&key, value) {
                        log::warn!("[footstep] ajuste desconocido: {key}");
                    }
                }
                ScriptCmd::SetFootstepEntity {
                    id,
                    enabled,
                    intensity,
                } => {
                    self.set_footstep_entity(id, enabled, intensity);
                }
                ScriptCmd::UiSetText { id, text } => {
                    self.ui_menu_set_text(id, &text);
                }
                ScriptCmd::UiSetVisible { id, visible } => {
                    self.ui_menu_set_visible(id, visible);
                }
                ScriptCmd::UiSetColor { id, r, g, b, a } => {
                    self.ui_menu_set_color(id, [r, g, b, a]);
                }
                ScriptCmd::UiAddButton {
                    id,
                    text,
                    center_x,
                    center_y,
                    width,
                    height,
                } => {
                    self.ui_menu_add_button(id, &text, center_x, center_y, width, height);
                }
                ScriptCmd::UiRemoveElement { id } => {
                    self.ui_menu_remove_element(id);
                }
                ScriptCmd::DamageLife { amount } => {
                    self.damage_life(amount);
                }
                ScriptCmd::HealLife { amount } => {
                    self.heal_life(amount);
                }
                ScriptCmd::SetLife { value } => {
                    self.set_life(value);
                }
                ScriptCmd::SetMaxLife { value } => {
                    self.set_max_life(value);
                }
                ScriptCmd::SetBeltActive { active } => {
                    self.set_belt_active(active);
                }
                ScriptCmd::SetInventoryActive { active } => {
                    self.set_inventory_active(active);
                }
                ScriptCmd::FireProjectile {
                    template_id,
                    from_id,
                    dir_x,
                    dir_y,
                    dir_z,
                    origin,
                } => {
                    let from = if from_id == 0 { None } else { Some(from_id) };
                    let _ = self.fire_projectile_from_template(
                        template_id,
                        from,
                        glam::Vec3::new(dir_x, dir_y, dir_z),
                        origin.map(glam::Vec3::from_array),
                    );
                }
                ScriptCmd::SetInteractable { id, enabled } => {
                    use crate::engine3d::ecs::Interactable;
                    let mut cfg = self
                        .world
                        .get::<Interactable>(id)
                        .cloned()
                        .unwrap_or_default();
                    cfg.enabled = enabled;
                    self.world.insert(id, cfg);
                }
                ScriptCmd::DespawnEntity { id } => {
                    self.despawn_for_play(id);
                }
                ScriptCmd::AddParticleEmitter {
                    id,
                    material,
                    position,
                } => match crate::engine3d::particles::MaterialKind::from_wire(&material) {
                    Some(material) => {
                        self.add_particle_emitter(
                            material,
                            position,
                            None,
                            None,
                            None,
                            None,
                            None,
                            None,
                            None,
                            None,
                            None,
                            None,
                            None,
                            None,
                            None,
                            None,
                            None,
                            None,
                            None,
                            None,
                            None,
                            None,
                            Some(id),
                        );
                        log::info!(
                            "[partículas] emisor {material:?} creado desde script (id {id})"
                        );
                    }
                    None => {
                        log::warn!("[script] material de partículas no reconocido: {material}");
                    }
                },
                ScriptCmd::RemoveParticleEmitter { id } => {
                    if self.particles.remove(id) {
                        if self.hovered_emitter == Some(id) {
                            self.hovered_emitter = None;
                        }
                        log::info!("[partículas] emisor {id} eliminado desde script");
                    }
                }
                ScriptCmd::SetRotation {
                    id,
                    yaw,
                    pitch,
                    roll,
                } => self.script_set_rotation(id, yaw, pitch, roll),
                ScriptCmd::Attach { id, parent, socket } => {
                    self.script_attach(id, parent, &socket);
                }
                ScriptCmd::Detach { id } => self.script_detach(id),
                ScriptCmd::SetVisible { id, visible } => self.script_set_visible(id, visible),
                ScriptCmd::SetProjectile {
                    id,
                    speed,
                    lifetime_s,
                } => self.script_set_projectile(id, speed, lifetime_s),
                ScriptCmd::ApplyKinematicGravity { .. }
                | ScriptCmd::ApplyKinematicImpulse { .. }
                | ScriptCmd::SlideEntity { .. } => {}
            }
        }
    }
}
