use rai_engine_core::player_ui::game_menu::GameMenuHost;
use std::path::Path;

use rai_engine_core::i18n::{I18nConfig, LocaleId};
use rai_engine_core::scripting::{I18nChange, ScriptWorld};

use crate::engine2d::ecs::Transform;
use crate::engine2d::ipc::{EngineCommand, EngineCommandCommon, EngineEvent, send_event};
use crate::engine2d::scripting::{EntitySnapshot, PlayScriptInput, ScriptCmd, cached_clip_names};

use super::State;
use super::types::PendingSlide;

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

    pub fn set_play_mouse_px(&mut self, px: f32, py: f32) {
        self.play_mouse_px = Some((px, py));
    }

    pub fn build_play_script_input(&self) -> PlayScriptInput {
        PlayScriptInput {
            is_play: self.preview_playing,
            mouse_world_2d: self
                .play_mouse_px
                .and_then(|(px, py)| self.screen_to_world_2d(px, py)),
            play_aim_dir_3d: None,
            character: Default::default(),
            pressed_keys: self.script_pressed_keys.clone(),
        }
    }

    pub fn prepare_control_script_input(&mut self) {
        let input = self.build_play_script_input();
        self.script_engine.set_play_script_input(input);
    }

    pub fn update_entity_facing_from_horizontal(&mut self, entity_id: u32, horizontal: f32) {
        const EPS: f32 = 0.0001;
        if horizontal.abs() <= EPS {
            return;
        }
        self.entity_facing_right.insert(entity_id, horizontal > 0.0);
    }

    /// Intenta inferir intención horizontal pura desde el input bruto.
    /// Se usa para pre-filtrar scripts de movimiento cuando el actor ya está
    /// bloqueado por colisión en esa dirección, evitando ejecutar scripts de más.
    pub fn infer_horizontal_input_dir(&self, device: &str, control_key: &str) -> Option<f32> {
        match device {
            "keyboard_mouse" => match control_key {
                "A" => Some(-1.0),
                "D" => Some(1.0),
                _ => None,
            },
            "gamepad" => match control_key {
                "D-LEFT" => Some(-1.0),
                "D-RIGHT" => Some(1.0),
                _ => None,
            },
            _ => None,
        }
    }

    pub fn clear_on_keep_horizontal_block_for_input(&mut self, device: &str, control_key: &str) {
        let Some(dir_x) = self.infer_horizontal_input_dir(device, control_key) else {
            return;
        };
        const EPS: f32 = 1e-6;
        self.blocked_on_keep_horizontal
            .retain(|_, sign| *sign * dir_x <= EPS);
    }

    pub fn clear_all_on_keep_horizontal_blocks(&mut self) {
        self.blocked_on_keep_horizontal.clear();
    }

    pub fn should_block_on_keep_script(
        &mut self,
        entity_id: u32,
        device: &str,
        control_key: &str,
    ) -> bool {
        let Some(dir_x) = self.infer_horizontal_input_dir(device, control_key) else {
            return false;
        };
        const EPS: f32 = 1e-6;

        if let Some(sign) = self.blocked_on_keep_horizontal.get(&entity_id).copied() {
            if sign * dir_x < -EPS {
                self.blocked_on_keep_horizontal.remove(&entity_id);
            } else if sign * dir_x > EPS {
                self.handle_command(EngineCommand::Common(EngineCommandCommon::StopAnimation {
                    id: entity_id,
                }));
                return true;
            }
        }

        if self.physics_2d.has_physics(entity_id)
            && self.physics_2d.is_horizontal_blocked(entity_id, dir_x)
        {
            self.blocked_on_keep_horizontal
                .insert(entity_id, dir_x.signum());
            self.handle_command(EngineCommand::Common(EngineCommandCommon::StopAnimation {
                id: entity_id,
            }));
            return true;
        }

        false
    }

    /// Publishes entity positions for the script lookups.
    pub fn sync_script_world(&self) {
        let mut world = ScriptWorld::default();
        for &id in self.world.entities() {
            if let Some(t) = self.world.get::<Transform>(id) {
                world.add(id, t.position.to_array());
            }
        }
        world.set_player(self.find_player_entity());
        self.script_engine.set_world(world);
    }

    pub fn update_scripts(&mut self) {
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

        let active_ui = self.player_ui_active_player_screen_id.clone();
        let commands = self.script_engine.tick(
            self.delta_time,
            &self.script_snapshots,
            active_ui.as_deref(),
        );
        self.apply_script_commands(commands);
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
    }

    pub fn build_script_snapshot(&mut self, id: u32) -> Option<EntitySnapshot> {
        let (x, y, scale_x, scale_y) = if let Some(t) = self.world.get::<Transform>(id) {
            (t.position.x, t.position.y, t.scale.x, t.scale.y)
        } else {
            (0.0, 0.0, 1.0, 1.0)
        };
        let facing_right = self.entity_facing_right.get(&id).copied().unwrap_or(true);
        let facing_sign = if facing_right { 1.0 } else { -1.0 };
        let animations =
            cached_clip_names(&mut self.script_anim_names, id, self.animations.get(&id));

        Some(EntitySnapshot {
            id,
            x,
            y,
            z: 0.0,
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
                    let current_pos = self
                        .world
                        .get::<Transform>(id)
                        .map(|t| (t.position.x, t.position.y));
                    let horizontal = current_pos.map(|(cx, _)| x - cx).unwrap_or(0.0);
                    self.update_entity_facing_from_horizontal(id, horizontal);

                    // En modo juego con física activa, SetPosition debe respetar colisiones
                    // (estilo move_and_slide), no teletransportar atravesando obstáculos.
                    let uses_physics_move = self.preview_playing && self.physics_2d.has_physics(id);
                    if uses_physics_move {
                        if let Some((cx, cy)) = current_pos {
                            let dx = x - cx;
                            let dy = y - cy;
                            let dist = (dx * dx + dy * dy).sqrt();
                            if dist > 1e-6 {
                                let dt_safe = self.delta_time.max(1e-4);
                                let speed = dist / dt_safe;
                                let _ = self.physics_2d.move_physics_entity(
                                    id,
                                    speed,
                                    dx / dist,
                                    dy / dist,
                                    dt_safe,
                                );
                            }
                        }
                    } else {
                        // Editor o entidad sin física: mantener comportamiento anterior.
                        if let Some(t) = self.world.get_mut::<Transform>(id) {
                            t.position.x = x;
                            t.position.y = y;
                        }
                        // Sincronizar el origen de animación para que play_animation_frame
                        // no sobreescriba la posición con el valor pre-movimiento.
                        if let Some(saved) = self.anim_saved_transforms.get_mut(&id) {
                            saved.0.x = x;
                            saved.0.y = y;
                        }
                        // El script ya mutó el Transform fuera de la ruta de gameplay;
                        // aqui solo alineamos el body 2D para preservar el contrato actual.
                        self.sync_physics_2d_body_from_xy(id, x, y);
                    }
                }
                ScriptCmd::Translate { id, dx, dy } => {
                    self.update_entity_facing_from_horizontal(id, dx);
                    // En modo juego con física activa: aplicar translate vía movimiento físico
                    // para que respete colisiones y no atraviese colliders.
                    let uses_physics_move = self.preview_playing && self.physics_2d.has_physics(id);
                    if uses_physics_move {
                        let dist = (dx * dx + dy * dy).sqrt();
                        if dist > 1e-6 {
                            let dt_safe = self.delta_time.max(1e-4);
                            let speed = dist / dt_safe;
                            let _ = self.physics_2d.move_physics_entity(
                                id,
                                speed,
                                dx / dist,
                                dy / dist,
                                dt_safe,
                            );
                        }
                    } else {
                        if let Some(t) = self.world.get_mut::<Transform>(id) {
                            t.position.x += dx;
                            t.position.y += dy;
                        }
                        // Propagar el desplazamiento al origen guardado de animación,
                        // de lo contrario cada frame de animación resetea la posición a orig_pos.
                        if let Some(saved) = self.anim_saved_transforms.get_mut(&id) {
                            saved.0.x += dx;
                            saved.0.y += dy;
                        } else {
                            log::warn!(
                                "[script/translate] entidad {} SIN entrada en anim_saved_transforms — translate no acumulado",
                                id
                            );
                        }
                        // Mantener el contrato actual editor/script -> body fisico.
                        // Esta ruta existe para compatibilidad; el movimiento normal
                        // de gameplay debe seguir pasando por `move_physics_entity()`.
                        self.sync_physics_2d_body_from_transform(id);
                    }
                }
                ScriptCmd::SetScale { id, sx, sy } => {
                    if let Some(t) = self.world.get_mut::<Transform>(id) {
                        // Mantener compatibilidad actual: los scripts pueden escalar en
                        // editor/juego, pero eso no recompone automaticamente colliders.
                        t.scale.x = sx;
                        t.scale.y = sy;
                    }
                    // Mantener la escala base de animación en sync con scripts.
                    if let Some(saved) = self.anim_saved_transforms.get_mut(&id) {
                        saved.1.x = sx;
                        saved.1.y = sy;
                    }
                }
                ScriptCmd::PlayAnimation { id, animation_id } => {
                    // Si la animación solicitada ya está activa en esa entidad,
                    // ignorar para evitar el bucle on_start → play_animation → on_start.
                    let already_active = self
                        .active_animations
                        .get(&id)
                        .map(|a| a.animation_id == animation_id)
                        .unwrap_or(false);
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
                    blend_s: _,
                } => {
                    let already_active = self
                        .active_animations
                        .get(&id)
                        .map(|a| a.animation_id == animation_id)
                        .unwrap_or(false);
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
                ScriptCmd::PlayNextAnimation { id } => {
                    // API genérica: cicla las animaciones (de sprites) de la entidad.
                    let mut names: Vec<String> = self
                        .animations
                        .get(&id)
                        .map(|m| m.keys().cloned().collect())
                        .unwrap_or_default();
                    names.sort();
                    if !names.is_empty() {
                        let current = self
                            .active_animations
                            .get(&id)
                            .map(|a| a.animation_id.as_str());
                        let next = current
                            .and_then(|n| names.iter().position(|x| x == n))
                            .map(|i| (i + 1) % names.len())
                            .unwrap_or(0);
                        self.handle_command(EngineCommand::Common(
                            EngineCommandCommon::PlayAnimation {
                                id,
                                animation_id: names[next].clone(),
                                loop_: false,
                            },
                        ));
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
                    // Evitar recrear el cuerpo Rapier si ya tiene el estado correcto.
                    // Destruir y recrear cada frame resetea la velocidad a 0, lo que
                    // impide que la gravedad acumule y que las colisiones funcionen.
                    let already_same = if enabled {
                        self.physics_2d.has_physics(id)
                            && self.physics_2d.get_body_type(id) == body_type
                    } else {
                        !self.physics_2d.has_physics(id)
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
                    // Aplica velocidad lineal al Rapier body usando shape cast para
                    // detectar obstáculos antes de aplicar. Si no tiene física activa,
                    // se aplica fallback por traslación directa para facilitar pruebas.
                    if self.preview_playing {
                        let moved = self.physics_2d.move_physics_entity(
                            id,
                            speed,
                            dir_x,
                            dir_y,
                            self.delta_time,
                        );
                        if !moved {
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
                            log::warn!(
                                "[script/move_entity] entidad {} sin cuerpo físico activo — aplicado fallback translate",
                                id
                            );
                        }
                    } else {
                        // En modo editor no corremos el step de físicas; para pruebas
                        // manuales movemos por traslación directa respetando delta_time.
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

                    // Aplica velocidad lineal al Rapier body usando shape cast para
                    // detectar obstáculos antes de aplicar. Si no tiene física activa,
                    // se aplica fallback por traslación directa para facilitar pruebas.
                    if self.preview_playing {
                        let moved = self.physics_2d.move_physics_entity(
                            id,
                            speed,
                            dir_x,
                            dir_y,
                            self.delta_time,
                        );
                        if !moved {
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
                            log::warn!(
                                "[script/move_entity_facing] entidad {} sin cuerpo físico activo — aplicado fallback translate",
                                id
                            );
                        }
                    } else {
                        // En modo editor no corremos el step de físicas; para pruebas
                        // manuales movemos por traslación directa respetando delta_time.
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
                }
                ScriptCmd::ApplyKinematicGravity {
                    id,
                    speed_x,
                    jump_speed_y,
                    gravity,
                } => {
                    if self.preview_playing {
                        self.physics_2d.apply_kinematic_gravity(
                            id,
                            speed_x,
                            jump_speed_y,
                            gravity,
                            self.delta_time,
                            None,
                        );
                    }
                }
                ScriptCmd::ApplyKinematicImpulse {
                    id,
                    dir_x,
                    dir_y,
                    impulse,
                } => {
                    if self.preview_playing {
                        self.physics_2d
                            .apply_kinematic_impulse(id, dir_x, dir_y, impulse);
                    }
                }
                ScriptCmd::SlideEntity { id, dx, dy, speed } => {
                    if self.preview_playing {
                        let (cx, cy) = if let Some(t) = self.world.get::<Transform>(id) {
                            (t.position.x, t.position.y)
                        } else {
                            (0.0, 0.0)
                        };
                        self.pending_slides.insert(
                            id,
                            PendingSlide {
                                target_x: cx + dx,
                                target_y: cy + dy,
                                speed: speed.max(0.001),
                                keep_current_y: dy.abs() <= 1e-6,
                            },
                        );
                    }
                }
                ScriptCmd::Log { message } => {
                    log::info!("[script/log] {message}");
                }
                ScriptCmd::SetVsync { enabled } => {
                    self.set_vsync(enabled);
                }
                ScriptCmd::PlayControllerPressKey { .. }
                | ScriptCmd::PlayControllerJump
                | ScriptCmd::PlayControllerMove { .. }
                | ScriptCmd::PlayControllerSprint
                | ScriptCmd::PlayControllerCrouch
                | ScriptCmd::PlayControllerSetWalkSpeed(_)
                | ScriptCmd::PlayControllerSetSprintMultiplier(_)
                | ScriptCmd::PlayControllerSetJumpSpeed(_)
                | ScriptCmd::PlayControllerSetCrouchSpeed(_)
                | ScriptCmd::RequestAnimation { .. }
                | ScriptCmd::SetTaa { .. }
                | ScriptCmd::SetCameraFilter { .. }
                | ScriptCmd::SetCameraFilterParam { .. }
                | ScriptCmd::SetCameraBorderColor { .. } => {}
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
                ScriptCmd::SetGraphicsTextureTier { .. } => {}
                ScriptCmd::PlayPieceAnimation { .. } | ScriptCmd::StopPieceAnimation { .. } => {}
                ScriptCmd::SetReflectionTier { .. }
                | ScriptCmd::SetRtTier { .. }
                | ScriptCmd::SetReflectionMode { .. }
                | ScriptCmd::SetShadowTier { .. } => {}
                ScriptCmd::Teleport { .. }
                | ScriptCmd::RestartLevel
                | ScriptCmd::LoadScene { .. } => {}
                ScriptCmd::ShowInventory { view } => {
                    if self.preview_playing
                        && self.ui_with_active(|state| {
                            state
                                .script_hud
                                .show_inventory(&mut state.player_ui_buttons, &view)
                        })
                    {
                        self.rebuild_player_ui_overlay();
                    }
                }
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
                    ..
                } => {
                    self.play_script_sound_at(&sound, position, volume, 1.0);
                }
                ScriptCmd::SetFootstepSetting { .. } | ScriptCmd::SetFootstepEntity { .. } => {}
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
                // 3D only.
                // Model pictures need the 3D renderer; use an image file in 2D.
                ScriptCmd::SetItemIconFromEntity { .. }
                | ScriptCmd::SetAttachTilt { .. }
                | ScriptCmd::SetRotation { .. }
                | ScriptCmd::Attach { .. }
                | ScriptCmd::Detach { .. }
                | ScriptCmd::SetVisible { .. }
                | ScriptCmd::SetProjectile { .. } => {}
                ScriptCmd::SetInteractable { .. }
                | ScriptCmd::DespawnEntity { .. }
                | ScriptCmd::AddParticleEmitter { .. }
                | ScriptCmd::SetParticleEmitter { .. }
                | ScriptCmd::RemoveParticleEmitter { .. } => {}
                ScriptCmd::FireProjectile {
                    template_id,
                    from_id,
                    dir_x,
                    dir_y,
                    dir_z: _,
                    origin: _,
                } => {
                    let from = if from_id == 0 { None } else { Some(from_id) };
                    let _ = self.fire_projectile_from_template(
                        template_id,
                        from,
                        glam::Vec2::new(dir_x, dir_y),
                    );
                }
            }
        }
    }
}
