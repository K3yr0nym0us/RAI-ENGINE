/// Genera en el motor el alta de plantillas HUD (`add_player_ui_template`).
///
/// Inserción atómica en el contexto de edición activo: un solo paso de undo,
/// ids del asignador global del motor (`player_ui_text_next_id`) y el resumen
/// de lista habitual para que el editor vea los elementos al momento. Los
/// comandos de alta sueltos no sirven aquí: no aceptan geometría (posición/
/// tamaño) y asignan el id en el motor, así que el editor no podría colocar
/// ni referenciar los elementos compuestos.
#[macro_export]
macro_rules! player_ui_templates_impl {
    ($state:ty $(,)?) => {
        impl $state {
            pub(crate) fn add_player_ui_template(&mut self, kind: &str) -> Result<(), String> {
                if !self.player_ui_edit_active {
                    return Err("modo edición UI inactivo".into());
                }
                let key = self
                    .player_ui_screen_key()
                    .ok_or_else(|| "contexto de pantalla UI no definido".to_string())?;
                let start_id = self.player_ui_text_next_id;
                let (buttons, texts) =
                    rai_engine_core::player_ui::template_elements(kind, start_id)
                        .ok_or_else(|| format!("plantilla de HUD desconocida: {kind}"))?;
                let count = buttons.len() + texts.len();
                if count == 0 {
                    return Err(format!("plantilla de HUD vacía: {kind}"));
                }

                self.push_undo_player_ui_hud();
                self.player_ui_text_next_id = start_id.saturating_add(count as u32);
                self.player_ui_buttons
                    .entry(key.clone())
                    .or_default()
                    .extend(buttons);
                self.player_ui_text_boxes
                    .entry(key)
                    .or_default()
                    .extend(texts);
                self.rebuild_player_ui_overlay();
                self.emit_player_ui_text_boxes_list();
                log::info!("[player-ui] plantilla «{kind}» añadida: {count} elementos");
                Ok(())
            }
        }
    };
}
