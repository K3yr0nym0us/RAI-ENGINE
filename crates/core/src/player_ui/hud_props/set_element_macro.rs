/// Genera en el motor el `impl State` de propiedades del HUD.
#[macro_export]
macro_rules! player_ui_hud_props_impl {
    ($state:ty $(,)?) => {
        impl $state {
            // Aridad de IPC (locked/z/text/key/visible + estilo agrupado); no hay struct común previo.
            #[allow(clippy::too_many_arguments)]
            pub(crate) fn set_player_ui_hud_element_props(
                &mut self,
                element_kind: &str,
                id: u32,
                locked: Option<bool>,
                z_index: Option<i32>,
                text: Option<rai_engine_core::i18n::TextValue>,
                name_label: Option<String>,
                visible: Option<bool>,
                style: &rai_engine_core::player_ui::HudElementStyleProps,
                center: Option<[f32; 2]>,
                size: Option<[f32; 2]>,
            ) -> Result<(), String> {
                rai_engine_core::player_ui::validate_hud_geometry(center, size)?;
                if !self.player_ui_edit_active {
                    return Err("modo edición UI inactivo".into());
                }
                if locked.is_none()
                    && z_index.is_none()
                    && text.is_none()
                    && name_label.is_none()
                    && visible.is_none()
                    && center.is_none()
                    && size.is_none()
                    && style.is_empty()
                {
                    return Err("sin cambios".into());
                }
                if text.is_some()
                    && !matches!(element_kind, "text" | "button" | "text_input")
                {
                    return Err("texto no soportado para este tipo de elemento HUD".into());
                }
                if style.has_button_only_fields() && element_kind != "button" {
                    return Err(
                        "estilo de botón no soportado para este tipo de elemento HUD".into(),
                    );
                }
                // Fondo/borde/radio: botón y barra de vida (mismo modelo visual).
                if style.has_button_or_life_visual_fields()
                    && !matches!(element_kind, "button" | "life_bar")
                {
                    return Err(
                        "estilo visual no soportado para este tipo de elemento HUD".into(),
                    );
                }
                // Animación: todos los tipos de elemento HUD la soportan
                // (entrada + salida).
                if style.has_life_bar_only_fields() && element_kind != "life_bar" {
                    return Err(
                        "propiedades de barra de vida no soportadas para este tipo de elemento HUD"
                            .into(),
                    );
                }
                // (barra de vida abajo)
                // El color de texto lo comparten el botón, la caja de texto
                // y la barra de vida (únicos tipos con ese campo en el
                // modelo); el resto de tipos con texto (text
                // input/select/radio) no lo tienen.
                if style.text_color.is_some()
                    && !matches!(element_kind, "button" | "text" | "life_bar")
                {
                    return Err(
                        "color de texto no soportado para este tipo de elemento HUD".into(),
                    );
                }
                // Tamaño de fuente: botón, comunes con texto, caja de texto
                // (solo el glifo, sin padding ni crecimiento) y barra de
                // vida. Padding: botón y comunes, nunca la caja ni la barra.
                if style.font_size.is_some()
                    && !matches!(
                        element_kind,
                        "button" | "text_input" | "select" | "radio" | "text" | "life_bar"
                    )
                {
                    return Err(
                        "tamaño de fuente no soportado para este tipo de elemento HUD".into(),
                    );
                }
                if style.has_padding_fields()
                    && !matches!(
                        element_kind,
                        "button" | "text_input" | "select" | "radio"
                    )
                {
                    return Err(
                        "padding no soportado para este tipo de elemento HUD".into(),
                    );
                }
                if (style.placeholder.is_some()
                    || style.max_length.is_some()
                    || style.read_only.is_some())
                    && element_kind != "text_input"
                {
                    return Err(
                        "propiedades de campo de texto no soportadas para este tipo de elemento HUD"
                            .into(),
                    );
                }
                if (style.range_value.is_some()
                    || style.range_min.is_some()
                    || style.range_max.is_some()
                    || style.range_step.is_some())
                    && element_kind != "range"
                {
                    return Err(
                        "propiedades de rango no soportadas para este tipo de elemento HUD"
                            .into(),
                    );
                }
                if (style.options.is_some() || style.selected_index.is_some())
                    && !matches!(element_kind, "select" | "radio")
                {
                    return Err(
                        "opciones no soportadas para este tipo de elemento HUD".into(),
                    );
                }
                if style.font_path.is_some()
                    && !matches!(
                        element_kind,
                        "text" | "button" | "text_input" | "select" | "radio" | "life_bar"
                    )
                {
                    return Err("fuente no soportada para este tipo de elemento HUD".into());
                }
                if let Some(shape_type) = style.shape_type.as_deref()
                    && !rai_engine_core::player_ui::is_supported_button_shape_type(shape_type)
                {
                    return Err(format!("forma de botón no soportada: {shape_type}"));
                }
                if let Some(font_path) = style.font_path.as_deref()
                    && !font_path.is_empty()
                    && $crate::resource_id::name_of_path(&self.font_store, font_path).is_none()
                {
                    return Err(format!("fuente no registrada: {font_path}"));
                }
                let key = self
                    .player_ui_screen_key()
                    .ok_or_else(|| "contexto de pantalla UI no definido".to_string())?;

                self.push_undo_player_ui_hud();

                // `text` se mueve dentro de las ramas; se lee antes del match.
                let text_changed = text.is_some();

                match element_kind {
                    "text" => self.__hud_props_apply_text(&key, id, locked, z_index, text, style)?,
                    "button" => self.__hud_props_apply_button(
                        &key,
                        id,
                        locked,
                        z_index,
                        text,
                        name_label,
                        visible,
                        style,
                    )?,
                    "text_input" => self.__hud_props_apply_text_input(
                        &key,
                        id,
                        locked,
                        z_index,
                        text,
                        name_label,
                        visible,
                        style,
                    )?,
                    "range" => self.__hud_props_apply_range(
                        &key, id, locked, z_index, name_label, visible, style,
                    )?,
                    "select" => self.__hud_props_apply_select(
                        &key, id, locked, z_index, name_label, visible, style,
                    )?,
                    "radio" => self.__hud_props_apply_radio(
                        &key, id, locked, z_index, name_label, visible, style,
                    )?,
                    "life_bar" => self.__hud_props_apply_life_bar(
                        &key, id, locked, z_index, name_label, visible, style,
                    )?,
                    "image" => self.__hud_props_apply_image(&key, id, locked, z_index, style)?,
                    "object" => self.__hud_props_apply_object(&key, id, locked, z_index, style)?,
                    _ => return Err(format!("tipo de elemento HUD desconocido: {element_kind}")),
                };
                // Cambiar la animación la reinicia en la preview/play.
                if style.has_animation_fields() {
                    self.player_ui_animation_epoch = std::time::Instant::now();
                }

                // Ajuste al contenido del botón: si cambian texto, fuente,
                // tamaño de fuente o padding (x/y), el rect se reajusta en
                // ambas direcciones (centro fijo) al texto actual medido con
                // el `TextSystem` compartido a su `font_size` persistido más
                // el padding por eje. Mide fuera del borrow de la lista y
                // reaplica sobre el mismo botón; el `push_undo` de arriba ya
                // cubre el cambio completo.
                if matches!(element_kind, "button" | "text_input")
                    && (text_changed
                        || style.font_path.is_some()
                        || style.font_size.is_some()
                        || style.padding_x.is_some()
                        || style.padding_y.is_some()
                        || style.placeholder.is_some())
                {
                    // Para el text input se mide el valor actual o, si está
                    // vacío, el placeholder (lo que se ve en play).
                    let snapshot = if element_kind == "button" {
                        self.player_ui_buttons
                            .get(&key)
                            .and_then(|list| list.iter().find(|b| b.id == id))
                            .map(|b| {
                                (
                                    b.text.clone(),
                                    b.font_path.clone(),
                                    b.font_name.clone(),
                                    b.font_size,
                                )
                            })
                    } else {
                        self.player_ui_text_inputs
                            .get(&key)
                            .and_then(|list| list.iter().find(|b| b.id == id))
                            .map(|b| {
                                (
                                    if b.text.source_text().trim().is_empty() {
                                        rai_engine_core::i18n::TextValue::literal(
                                            b.placeholder.clone(),
                                        )
                                    } else {
                                        b.text.clone()
                                    },
                                    b.font_path.clone(),
                                    b.font_name.clone(),
                                    b.font_size,
                                )
                            })
                    };
                    if let Some((value, font_path, font_name, font_size)) = snapshot
                        && let Ok(resolved) = self.i18n.resolve(&value)
                        && !resolved.display.trim().is_empty()
                        && let Ok(family) = self.i18n.ensure_font(&font_path, &font_name)
                    {
                        let language = self.i18n.text_shaping_language(&value);
                        let mut measure_style =
                            rai_engine_core::text::TextStyle::new(family, font_size);
                        measure_style.language = Some(language);
                        let raster = self
                            .i18n
                            .text_system_mut()
                            .rasterize(&resolved.display, &measure_style);
                        let vw = self.size.width.max(1) as f32;
                        let vh = self.size.height.max(1) as f32;
                        if element_kind == "button" {
                            if let Some(list) = self.player_ui_buttons.get_mut(&key)
                                && let Some(b) = list.iter_mut().find(|b| b.id == id)
                            {
                                b.fit_to_content(
                                    raster.width as f32,
                                    raster.height as f32,
                                    vw,
                                    vh,
                                );
                            }
                        } else if let Some(list) = self.player_ui_text_inputs.get_mut(&key)
                            && let Some(b) = list.iter_mut().find(|b| b.id == id)
                        {
                            b.fit_to_content(
                                raster.width as f32,
                                raster.height as f32,
                                vw,
                                vh,
                            );
                        }
                    }
                }

                // Last, so an explicit size wins over the fit to content.
                if center.is_some() || size.is_some() {
                    self.__hud_props_apply_geometry(&key, element_kind, id, center, size)?;
                }

                if locked == Some(true) {
                    if self.player_ui_selected_text_id == Some(id) && element_kind == "text" {
                        self.player_ui_selected_text_id = None;
                    }
                    if self.player_ui_selected_button_id == Some(id) && element_kind == "button" {
                        self.player_ui_selected_button_id = None;
                    }
                    if self.player_ui_selected_image_id == Some(id) && element_kind == "image" {
                        self.player_ui_selected_image_id = None;
                    }
                    if self.player_ui_selected_object_id == Some(id) && element_kind == "object" {
                        self.player_ui_selected_object_id = None;
                    }
                    if self.player_ui_selected_text_input_id == Some(id)
                        && element_kind == "text_input"
                    {
                        self.player_ui_selected_text_input_id = None;
                    }
                    if self.player_ui_selected_range_id == Some(id) && element_kind == "range" {
                        self.player_ui_selected_range_id = None;
                    }
                    if self.player_ui_selected_select_id == Some(id) && element_kind == "select" {
                        self.player_ui_selected_select_id = None;
                    }
                    if self.player_ui_selected_radio_id == Some(id) && element_kind == "radio" {
                        self.player_ui_selected_radio_id = None;
                    }
                    if self.player_ui_selected_life_bar_id == Some(id)
                        && element_kind == "life_bar"
                    {
                        self.player_ui_selected_life_bar_id = None;
                    }
                    if self.player_ui_text_editing_id == Some(id) && element_kind == "text" {
                        self.player_ui_text_editing_id = None;
                    }
                    self.player_ui_text_drag = None;
                }

                self.rebuild_player_ui_overlay();
                self.sync_player_life_readback();
                self.emit_player_ui_text_boxes_list();
                Ok(())
            }
        }
        $crate::__rai_player_ui_hud_props_apply_kinds_a!($state);
        $crate::__rai_player_ui_hud_props_apply_kinds_b!($state);
        $crate::__rai_player_ui_hud_props_extras!($state);
        $crate::__rai_player_ui_hud_geometry!($state);
    };
}
