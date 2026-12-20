/// Helper macro: per-kind HUD property application (select, radio, life_bar, image, object).
#[doc(hidden)]
#[macro_export]
macro_rules! __rai_player_ui_hud_props_apply_kinds_b {
    ($state:ty $(,)?) => {
        impl $state {
            fn __hud_props_apply_select(
                &mut self,
                key: &str,
                id: u32,
                locked: Option<bool>,
                z_index: Option<i32>,
                name_key: Option<String>,
                visible: Option<bool>,
                style: &rai_engine_core::player_ui::HudElementStyleProps,
            ) -> Result<(), String> {
                let Some(list) = self.player_ui_selects.get_mut(key) else {
                    return Err(format!("desplegable no encontrado: {id}"));
                };
                let Some(s) = list.iter_mut().find(|s| s.id == id) else {
                    return Err(format!("desplegable no encontrado: {id}"));
                };
                if let Some(l) = locked {
                    s.locked = l;
                }
                if let Some(z) = z_index {
                    s.z_index = z;
                }
                if let Some(name_key) = name_key {
                    s.key = name_key;
                }
                if let Some(visible) = visible {
                    s.visible = visible;
                }
                if let Some(options) = style.options.as_ref()
                    && !options.is_empty()
                {
                    s.options = options.clone();
                }
                if let Some(selected) = style.selected_index {
                    s.selected = selected;
                }
                s.selected = if s.options.is_empty() {
                    0
                } else {
                    s.selected.min(s.options.len() - 1)
                };
                if let Some(font_path) = style.font_path.as_ref() {
                    s.font_path = font_path.clone();
                    s.font_name = if font_path.is_empty() {
                        String::new()
                    } else {
                        self.font_store.get(font_path).cloned().unwrap_or_default()
                    };
                }
                if let Some(font_size) = style.font_size
                    && font_size.is_finite()
                {
                    s.font_size = font_size.clamp(
                        rai_engine_core::player_ui::BUTTON_FONT_SIZE_RANGE.0,
                        rai_engine_core::player_ui::BUTTON_FONT_SIZE_RANGE.1,
                    );
                }
                if let Some(padding) = style.padding_x
                    && padding.is_finite()
                {
                    s.padding_x = padding.clamp(
                        rai_engine_core::player_ui::BUTTON_PADDING_RANGE.0,
                        rai_engine_core::player_ui::BUTTON_PADDING_RANGE.1,
                    );
                }
                if let Some(padding) = style.padding_y
                    && padding.is_finite()
                {
                    s.padding_y = padding.clamp(
                        rai_engine_core::player_ui::BUTTON_PADDING_RANGE.0,
                        rai_engine_core::player_ui::BUTTON_PADDING_RANGE.1,
                    );
                }
                style.apply_animations_to(
                    &mut s.animation,
                    &mut s.animation_duration,
                    &mut s.animation_delay,
                    &mut s.animation_loop,
                    &mut s.exit_animation,
                    &mut s.exit_animation_duration,
                    &mut s.exit_animation_delay,
                    &mut s.exit_animation_loop,
                );
                Ok(())
            }

            fn __hud_props_apply_radio(
                &mut self,
                key: &str,
                id: u32,
                locked: Option<bool>,
                z_index: Option<i32>,
                name_key: Option<String>,
                visible: Option<bool>,
                style: &rai_engine_core::player_ui::HudElementStyleProps,
            ) -> Result<(), String> {
                let Some(list) = self.player_ui_radios.get_mut(key) else {
                    return Err(format!("grupo de radio no encontrado: {id}"));
                };
                let Some(r) = list.iter_mut().find(|r| r.id == id) else {
                    return Err(format!("grupo de radio no encontrado: {id}"));
                };
                if let Some(l) = locked {
                    r.locked = l;
                }
                if let Some(z) = z_index {
                    r.z_index = z;
                }
                if let Some(name_key) = name_key {
                    r.key = name_key;
                }
                if let Some(visible) = visible {
                    r.visible = visible;
                }
                if let Some(options) = style.options.as_ref()
                    && !options.is_empty()
                {
                    r.options = options.clone();
                }
                if let Some(selected) = style.selected_index {
                    r.selected = selected;
                }
                r.selected = if r.options.is_empty() {
                    0
                } else {
                    r.selected.min(r.options.len() - 1)
                };
                if let Some(font_path) = style.font_path.as_ref() {
                    r.font_path = font_path.clone();
                    r.font_name = if font_path.is_empty() {
                        String::new()
                    } else {
                        self.font_store.get(font_path).cloned().unwrap_or_default()
                    };
                }
                if let Some(font_size) = style.font_size
                    && font_size.is_finite()
                {
                    r.font_size = font_size.clamp(
                        rai_engine_core::player_ui::BUTTON_FONT_SIZE_RANGE.0,
                        rai_engine_core::player_ui::BUTTON_FONT_SIZE_RANGE.1,
                    );
                }
                if let Some(padding) = style.padding_x
                    && padding.is_finite()
                {
                    r.padding_x = padding.clamp(
                        rai_engine_core::player_ui::BUTTON_PADDING_RANGE.0,
                        rai_engine_core::player_ui::BUTTON_PADDING_RANGE.1,
                    );
                }
                if let Some(padding) = style.padding_y
                    && padding.is_finite()
                {
                    r.padding_y = padding.clamp(
                        rai_engine_core::player_ui::BUTTON_PADDING_RANGE.0,
                        rai_engine_core::player_ui::BUTTON_PADDING_RANGE.1,
                    );
                }
                // El alto sigue al número de filas/fuente/padding.
                r.height = rai_engine_core::player_ui::radio_group_height_ndc(
                    r.options.len(),
                    r.font_size,
                    r.padding_y,
                );
                // Authored height/aspect at the reference viewport
                // (radio_group_height_ndc is already ref-based).
                r.source_aspect = rai_engine_core::player_ui::source_aspect_from_ndc_rect(
                    r.width,
                    r.height,
                    rai_engine_core::player_ui::HUD_REFERENCE_WIDTH_PX,
                    rai_engine_core::player_ui::HUD_REFERENCE_HEIGHT_PX,
                );
                style.apply_animations_to(
                    &mut r.animation,
                    &mut r.animation_duration,
                    &mut r.animation_delay,
                    &mut r.animation_loop,
                    &mut r.exit_animation,
                    &mut r.exit_animation_duration,
                    &mut r.exit_animation_delay,
                    &mut r.exit_animation_loop,
                );
                Ok(())
            }

            fn __hud_props_apply_life_bar(
                &mut self,
                key: &str,
                id: u32,
                locked: Option<bool>,
                z_index: Option<i32>,
                name_key: Option<String>,
                visible: Option<bool>,
                style: &rai_engine_core::player_ui::HudElementStyleProps,
            ) -> Result<(), String> {
                let Some(list) = self.player_ui_life_bars.get_mut(key) else {
                    return Err(format!("barra de vida no encontrada: {id}"));
                };
                let Some(b) = list.iter_mut().find(|b| b.id == id) else {
                    return Err(format!("barra de vida no encontrada: {id}"));
                };
                if let Some(l) = locked {
                    b.locked = l;
                }
                if let Some(z) = z_index {
                    b.z_index = z;
                }
                if let Some(name_key) = name_key {
                    b.key = name_key;
                }
                if let Some(visible) = visible {
                    b.visible = visible;
                }
                // Vida: primero el máximo saneado (> 0), después la
                // actual clampeada a `0..=max`; el saneado final
                // re-clampea si solo cambió el máximo.
                if let Some(max) = style.life_max_health
                    && max.is_finite()
                {
                    b.max_health = rai_engine_core::player_ui::sanitized_life_max_health(max);
                }
                if let Some(current) = style.life_current_health
                    && current.is_finite()
                {
                    b.current_health = rai_engine_core::player_ui::clamped_life_current_health(
                        current,
                        b.max_health,
                    );
                }
                b.sanitize_health();
                if let Some(show_text) = style.life_show_text {
                    b.show_text = show_text;
                }
                if let Some(round) = style.round {
                    b.round = round.clamp(0.0, 64.0);
                }
                if let Some(color) = style.background_color {
                    b.background_color = [
                        color[0].clamp(0.0, 1.0),
                        color[1].clamp(0.0, 1.0),
                        color[2].clamp(0.0, 1.0),
                        color[3].clamp(0.0, 1.0),
                    ];
                    b.transparency_background = 1.0;
                }
                if let Some(color) = style.fill_color {
                    b.fill_color = [
                        color[0].clamp(0.0, 1.0),
                        color[1].clamp(0.0, 1.0),
                        color[2].clamp(0.0, 1.0),
                        color[3].clamp(0.0, 1.0),
                    ];
                    b.transparency_fill = 1.0;
                }
                if let Some(color) = style.text_color {
                    b.text_color = [
                        color[0].clamp(0.0, 1.0),
                        color[1].clamp(0.0, 1.0),
                        color[2].clamp(0.0, 1.0),
                        color[3].clamp(0.0, 1.0),
                    ];
                    b.transparency_text = 1.0;
                }
                if let Some(color) = style.border_color {
                    b.border_color = [
                        color[0].clamp(0.0, 1.0),
                        color[1].clamp(0.0, 1.0),
                        color[2].clamp(0.0, 1.0),
                        color[3].clamp(0.0, 1.0),
                    ];
                }
                if let Some(border_weight) = style.border_weight {
                    b.border_weight = border_weight.max(0.0);
                }
                if let Some(font_path) = style.font_path.as_ref() {
                    b.font_path = font_path.clone();
                    b.font_name = if font_path.is_empty() {
                        String::new()
                    } else {
                        self.font_store.get(font_path).cloned().unwrap_or_default()
                    };
                }
                if let Some(font_size) = style.font_size
                    && font_size.is_finite()
                {
                    b.font_size = font_size.clamp(
                        rai_engine_core::player_ui::BUTTON_FONT_SIZE_RANGE.0,
                        rai_engine_core::player_ui::BUTTON_FONT_SIZE_RANGE.1,
                    );
                }
                style.apply_animations_to(
                    &mut b.animation,
                    &mut b.animation_duration,
                    &mut b.animation_delay,
                    &mut b.animation_loop,
                    &mut b.exit_animation,
                    &mut b.exit_animation_duration,
                    &mut b.exit_animation_delay,
                    &mut b.exit_animation_loop,
                );
                // Activa (radio atómico): marcar esta desmarca las
                // demás barras de la misma pantalla en esta misma
                // aplicación (el undo ya se apiló arriba). Desmarcar
                // solo la deja a ella inactiva (el ensure la
                // re-marca en la próxima pasada de carga).
                if let Some(active) = style.life_active {
                    if active {
                        rai_engine_core::player_ui::set_active_life_bar(list, id);
                    } else if let Some(bar) = list.iter_mut().find(|bar| bar.id == id) {
                        bar.active = false;
                    }
                }
                Ok(())
            }

            fn __hud_props_apply_image(
                &mut self,
                key: &str,
                id: u32,
                locked: Option<bool>,
                z_index: Option<i32>,
                style: &rai_engine_core::player_ui::HudElementStyleProps,
            ) -> Result<(), String> {
                let Some(list) = self.player_ui_images.get_mut(key) else {
                    return Err(format!("imagen no encontrada: {id}"));
                };
                let Some(img) = list.iter_mut().find(|i| i.id == id) else {
                    return Err(format!("imagen no encontrada: {id}"));
                };
                if let Some(l) = locked {
                    img.locked = l;
                }
                if let Some(z) = z_index {
                    img.z_index = z;
                }
                style.apply_animations_to(
                    &mut img.animation,
                    &mut img.animation_duration,
                    &mut img.animation_delay,
                    &mut img.animation_loop,
                    &mut img.exit_animation,
                    &mut img.exit_animation_duration,
                    &mut img.exit_animation_delay,
                    &mut img.exit_animation_loop,
                );
                Ok(())
            }

            fn __hud_props_apply_object(
                &mut self,
                key: &str,
                id: u32,
                locked: Option<bool>,
                z_index: Option<i32>,
                style: &rai_engine_core::player_ui::HudElementStyleProps,
            ) -> Result<(), String> {
                let Some(list) = self.player_ui_objects.get_mut(key) else {
                    return Err(format!("objeto no encontrado: {id}"));
                };
                let Some(obj) = list.iter_mut().find(|o| o.id == id) else {
                    return Err(format!("objeto no encontrado: {id}"));
                };
                if let Some(l) = locked {
                    obj.locked = l;
                }
                if let Some(z) = z_index {
                    obj.z_index = z;
                }
                style.apply_animations_to(
                    &mut obj.animation,
                    &mut obj.animation_duration,
                    &mut obj.animation_delay,
                    &mut obj.animation_loop,
                    &mut obj.exit_animation,
                    &mut obj.exit_animation_duration,
                    &mut obj.exit_animation_delay,
                    &mut obj.exit_animation_loop,
                );
                Ok(())
            }
        }
    };
}
