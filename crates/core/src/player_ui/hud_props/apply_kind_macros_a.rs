/// Helper macro: per-kind HUD property application (text, button, text_input, range).
#[doc(hidden)]
#[macro_export]
macro_rules! __rai_player_ui_hud_props_apply_kinds_a {
    ($state:ty $(,)?) => {
        impl $state {
            fn __hud_props_apply_text(
                &mut self,
                key: &str,
                id: u32,
                locked: Option<bool>,
                z_index: Option<i32>,
                text: Option<rai_engine_core::i18n::TextValue>,
                style: &rai_engine_core::player_ui::HudElementStyleProps,
            ) -> Result<(), String> {
                let Some(list) = self.player_ui_text_boxes.get_mut(key) else {
                    return Err(format!("cuadro de texto no encontrado: {id}"));
                };
                let Some(b) = list.iter_mut().find(|b| b.id == id) else {
                    return Err(format!("cuadro de texto no encontrado: {id}"));
                };
                if let Some(l) = locked {
                    b.locked = l;
                }
                if let Some(z) = z_index {
                    b.z_index = z;
                }
                if let Some(text) = text {
                    b.text = text;
                }
                if let Some(font_path) = style.font_path.as_ref() {
                    b.font_path = font_path.clone();
                    b.font_name = if font_path.is_empty() {
                        String::new()
                    } else {
                        $crate::resource_id::name_of_path(&self.font_store, font_path)
                            .map(str::to_string)
                            .unwrap_or_default()
                    };
                }
                if let Some(color) = style.text_color {
                    b.text_color = [
                        color[0].clamp(0.0, 1.0),
                        color[1].clamp(0.0, 1.0),
                        color[2].clamp(0.0, 1.0),
                        color[3].clamp(0.0, 1.0),
                    ];
                }
                if let Some(font_size) = style.font_size
                    && font_size.is_finite()
                {
                    b.font_size = font_size.clamp(
                        rai_engine_core::player_ui::TEXT_FONT_SIZE_RANGE.0,
                        rai_engine_core::player_ui::TEXT_FONT_SIZE_RANGE.1,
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
                Ok(())
            }

            fn __hud_props_apply_button(
                &mut self,
                key: &str,
                id: u32,
                locked: Option<bool>,
                z_index: Option<i32>,
                text: Option<rai_engine_core::i18n::TextValue>,
                name_label: Option<String>,
                visible: Option<bool>,
                style: &rai_engine_core::player_ui::HudElementStyleProps,
            ) -> Result<(), String> {
                let Some(list) = self.player_ui_buttons.get_mut(key) else {
                    return Err(format!("botón no encontrado: {id}"));
                };
                let Some(b) = list.iter_mut().find(|b| b.id == id) else {
                    return Err(format!("botón no encontrado: {id}"));
                };
                if let Some(l) = locked {
                    b.locked = l;
                }
                if let Some(z) = z_index {
                    b.z_index = z;
                }
                if let Some(text) = text {
                    b.text = text;
                }
                if let Some(name_label) = name_label {
                    b.label = name_label;
                }
                if let Some(visible) = visible {
                    b.visible = visible;
                }
                if let Some(shape_type) = style.shape_type.as_ref() {
                    b.shape_type = shape_type.clone();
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
                if let Some(color) = style.text_color {
                    b.text_color = [
                        color[0].clamp(0.0, 1.0),
                        color[1].clamp(0.0, 1.0),
                        color[2].clamp(0.0, 1.0),
                        color[3].clamp(0.0, 1.0),
                    ];
                    b.transparency_text = 1.0;
                }
                // Estados: RGBA completo tal cual, sin tocar las
                // transparencias base (ver doc de `HudElementStyleProps`).
                // `Some(None)` limpia el estado. El render 2D no los
                // aplica (sin menú/foco en play); 3D sí (hover/pressed).
                if let Some(state) = style.hover_background_color {
                    b.hover_background_color = state.map(|color| {
                        [
                            color[0].clamp(0.0, 1.0),
                            color[1].clamp(0.0, 1.0),
                            color[2].clamp(0.0, 1.0),
                            color[3].clamp(0.0, 1.0),
                        ]
                    });
                }
                if let Some(state) = style.pressed_background_color {
                    b.pressed_background_color = state.map(|color| {
                        [
                            color[0].clamp(0.0, 1.0),
                            color[1].clamp(0.0, 1.0),
                            color[2].clamp(0.0, 1.0),
                            color[3].clamp(0.0, 1.0),
                        ]
                    });
                }
                if let Some(state) = style.hover_text_color {
                    b.hover_text_color = state.map(|color| {
                        [
                            color[0].clamp(0.0, 1.0),
                            color[1].clamp(0.0, 1.0),
                            color[2].clamp(0.0, 1.0),
                            color[3].clamp(0.0, 1.0),
                        ]
                    });
                }
                if let Some(state) = style.pressed_text_color {
                    b.pressed_text_color = state.map(|color| {
                        [
                            color[0].clamp(0.0, 1.0),
                            color[1].clamp(0.0, 1.0),
                            color[2].clamp(0.0, 1.0),
                            color[3].clamp(0.0, 1.0),
                        ]
                    });
                }
                if let Some(sound) = style.hover_sound.as_ref() {
                    b.hover_sound = sound.clone();
                }
                if let Some(sound) = style.select_sound.as_ref() {
                    b.select_sound = sound.clone();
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
                if let Some(texture_path) = style.texture_path.as_ref() {
                    b.texture_path = if texture_path.trim().is_empty() {
                        None
                    } else {
                        Some(texture_path.clone())
                    };
                }
                if let Some(font_path) = style.font_path.as_ref() {
                    b.font_path = font_path.clone();
                    b.font_name = if font_path.is_empty() {
                        String::new()
                    } else {
                        $crate::resource_id::name_of_path(&self.font_store, font_path)
                            .map(str::to_string)
                            .unwrap_or_default()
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
                if let Some(padding) = style.padding_x
                    && padding.is_finite()
                {
                    b.padding_x = padding.clamp(
                        rai_engine_core::player_ui::BUTTON_PADDING_RANGE.0,
                        rai_engine_core::player_ui::BUTTON_PADDING_RANGE.1,
                    );
                }
                if let Some(padding) = style.padding_y
                    && padding.is_finite()
                {
                    b.padding_y = padding.clamp(
                        rai_engine_core::player_ui::BUTTON_PADDING_RANGE.0,
                        rai_engine_core::player_ui::BUTTON_PADDING_RANGE.1,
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
                Ok(())
            }

            fn __hud_props_apply_text_input(
                &mut self,
                key: &str,
                id: u32,
                locked: Option<bool>,
                z_index: Option<i32>,
                text: Option<rai_engine_core::i18n::TextValue>,
                name_label: Option<String>,
                visible: Option<bool>,
                style: &rai_engine_core::player_ui::HudElementStyleProps,
            ) -> Result<(), String> {
                let Some(list) = self.player_ui_text_inputs.get_mut(key) else {
                    return Err(format!("campo de texto no encontrado: {id}"));
                };
                let Some(b) = list.iter_mut().find(|b| b.id == id) else {
                    return Err(format!("campo de texto no encontrado: {id}"));
                };
                if let Some(l) = locked {
                    b.locked = l;
                }
                if let Some(z) = z_index {
                    b.z_index = z;
                }
                if let Some(text) = text {
                    b.text = text;
                }
                if let Some(name_label) = name_label {
                    b.label = name_label;
                }
                if let Some(visible) = visible {
                    b.visible = visible;
                }
                if let Some(placeholder) = style.placeholder.as_ref() {
                    b.placeholder = placeholder.clone();
                }
                if let Some(max_length) = style.max_length {
                    b.max_length = max_length;
                }
                if let Some(read_only) = style.read_only {
                    b.read_only = read_only;
                }
                if let Some(font_path) = style.font_path.as_ref() {
                    b.font_path = font_path.clone();
                    b.font_name = if font_path.is_empty() {
                        String::new()
                    } else {
                        $crate::resource_id::name_of_path(&self.font_store, font_path)
                            .map(str::to_string)
                            .unwrap_or_default()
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
                if let Some(padding) = style.padding_x
                    && padding.is_finite()
                {
                    b.padding_x = padding.clamp(
                        rai_engine_core::player_ui::BUTTON_PADDING_RANGE.0,
                        rai_engine_core::player_ui::BUTTON_PADDING_RANGE.1,
                    );
                }
                if let Some(padding) = style.padding_y
                    && padding.is_finite()
                {
                    b.padding_y = padding.clamp(
                        rai_engine_core::player_ui::BUTTON_PADDING_RANGE.0,
                        rai_engine_core::player_ui::BUTTON_PADDING_RANGE.1,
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
                Ok(())
            }

            fn __hud_props_apply_range(
                &mut self,
                key: &str,
                id: u32,
                locked: Option<bool>,
                z_index: Option<i32>,
                name_label: Option<String>,
                visible: Option<bool>,
                style: &rai_engine_core::player_ui::HudElementStyleProps,
            ) -> Result<(), String> {
                let Some(list) = self.player_ui_ranges.get_mut(key) else {
                    return Err(format!("rango no encontrado: {id}"));
                };
                let Some(r) = list.iter_mut().find(|r| r.id == id) else {
                    return Err(format!("rango no encontrado: {id}"));
                };
                if let Some(l) = locked {
                    r.locked = l;
                }
                if let Some(z) = z_index {
                    r.z_index = z;
                }
                if let Some(name_label) = name_label {
                    r.label = name_label;
                }
                if let Some(visible) = visible {
                    r.visible = visible;
                }
                if let Some(min) = style.range_min
                    && min.is_finite()
                {
                    r.min = min;
                }
                if let Some(max) = style.range_max
                    && max.is_finite()
                {
                    r.max = max;
                }
                if let Some(step) = style.range_step
                    && step.is_finite()
                {
                    r.step = step.max(0.0);
                }
                if r.min > r.max {
                    std::mem::swap(&mut r.min, &mut r.max);
                }
                let wanted = style
                    .range_value
                    .filter(|v| v.is_finite())
                    .unwrap_or(r.value);
                r.value =
                    rai_engine_core::player_ui::quantize_range_value(wanted, r.min, r.max, r.step);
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
        }
    };
}
