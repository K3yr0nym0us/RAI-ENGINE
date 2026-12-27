//! Estado compartido, selección y helpers de hit-test.
//!
//! Expande los métodos de este grupo dentro del `impl State` del motor.

#[doc(hidden)]
#[macro_export]
macro_rules! __rai_player_ui_text_core {
    () => {
        pub(crate) fn clear_player_ui_text_interaction(&mut self) {
            self.clear_player_ui_hud_selection();
            self.player_ui_text_editing_id = None;
            self.player_ui_text_caret = 0;
            self.player_ui_text_drag = None;
            self.player_ui_last_text_click = None;
        }

        pub(crate) fn clear_player_ui_hud_selection(&mut self) {
            self.player_ui_selected_text_id = None;
            self.player_ui_selected_button_id = None;
            self.player_ui_selected_image_id = None;
            self.player_ui_selected_object_id = None;
            self.player_ui_selected_text_input_id = None;
            self.player_ui_selected_range_id = None;
            self.player_ui_selected_select_id = None;
            self.player_ui_selected_radio_id = None;
            self.player_ui_selected_life_bar_id = None;
            self.player_ui_marked_elements.clear();
        }

        pub(crate) fn player_ui_caret_blink_visible(&self) -> bool {
            self.player_ui_caret_blink_epoch.elapsed().as_millis() as u64 % CARET_BLINK_PERIOD_MS
                < CARET_BLINK_ON_MS
        }

        fn player_ui_restart_caret_blink(&mut self) {
            self.player_ui_caret_blink_epoch = Instant::now();
        }

        fn player_ui_clamp_caret_for_box(&mut self, text: &str) {
            self.player_ui_text_caret = self.player_ui_text_caret.min(text.chars().count());
        }

        fn player_ui_begin_text_edit(&mut self, id: u32) -> bool {
            let Some(entry) = self.player_ui_boxes_for_id(id) else {
                return false;
            };
            let Some(text) = rai_engine_core::player_ui::text_input::editable_text(&entry.text)
            else {
                self.player_ui_text_editing_id = None;
                self.player_ui_text_caret = 0;
                log::warn!(
                    "[player-ui] el texto localizado id={id} no se puede editar directamente en el HUD; edítalo en los catálogos i18n"
                );
                return false;
            };
            let char_count = text.chars().count();
            self.player_ui_text_editing_id = Some(id);
            self.player_ui_text_caret = char_count;
            self.player_ui_restart_caret_blink();
            true
        }

        pub(crate) fn player_ui_boxes_for_id(&self, id: u32) -> Option<&PlayerUiTextBox> {
            let key = self.player_ui_text_key()?;
            self.player_ui_text_boxes
                .get(&key)
                .and_then(|list| list.iter().find(|b| b.id == id))
        }

        pub(crate) fn player_ui_text_key(&self) -> Option<String> {
            self.player_ui_screen_key()
        }

        pub(crate) fn set_player_ui_edit_context(
            &mut self,
            scope: Option<String>,
            screen_id: Option<String>,
        ) {
            self.player_ui_edit_scope = scope;
            self.player_ui_edit_screen_id = screen_id;
            // La preview de animaciones arranca al entrar en edición HUD.
            self.player_ui_animation_epoch = std::time::Instant::now();
            self.clear_player_ui_text_interaction();
            self.rebuild_player_ui_overlay();
        }

        /// Pixel → authored HUD space: the exact inverse of the render-time
        /// uniform layout transform
        /// ([`rendered_to_authored_ndc`](rai_engine_core::player_ui::rendered_to_authored_ndc)).
        /// Every element rect/vertex in the model lives in authored space,
        /// so hit-test, drag and play picking all compare in this space and
        /// the cursor stays on the rendered element at any aspect.
        pub(crate) fn pixel_to_ndc(&self, px: f32, py: f32) -> [f32; 2] {
            let vw = self.size.width.max(1) as f32;
            let vh = self.size.height.max(1) as f32;
            let rendered = rai_engine_core::player_ui::viewport::pixel_to_ndc(vw, vh, px, py);
            rai_engine_core::player_ui::rendered_to_authored_ndc(rendered, vw, vh)
        }

        fn player_ui_boxes_mut(&mut self) -> Option<&mut Vec<PlayerUiTextBox>> {
            let key = self.player_ui_text_key()?;
            self.player_ui_text_boxes.get_mut(&key)
        }

        fn player_ui_buttons_mut(&mut self) -> Option<&mut Vec<PlayerUiButton>> {
            let key = self.player_ui_text_key()?;
            self.player_ui_buttons.get_mut(&key)
        }

        fn player_ui_images_mut(&mut self) -> Option<&mut Vec<PlayerUiImage>> {
            let key = self.player_ui_text_key()?;
            self.player_ui_images.get_mut(&key)
        }

        fn player_ui_objects_mut(
            &mut self,
        ) -> Option<&mut Vec<rai_engine_core::player_ui::config::PlayerUiObject>> {
            let key = self.player_ui_text_key()?;
            self.player_ui_objects.get_mut(&key)
        }

        fn player_ui_life_bars_mut(
            &mut self,
        ) -> Option<&mut Vec<rai_engine_core::player_ui::config::PlayerUiLifeBar>> {
            let key = self.player_ui_text_key()?;
            self.player_ui_life_bars.get_mut(&key)
        }

        pub(crate) fn player_ui_object_locked(&self, id: u32) -> bool {
            self.player_ui_text_key()
                .and_then(|key| self.player_ui_objects.get(&key))
                .and_then(|list| list.iter().find(|o| o.id == id))
                .is_some_and(|o| o.locked)
        }

        pub(crate) fn player_ui_life_bar_locked(&self, id: u32) -> bool {
            self.player_ui_text_key()
                .and_then(|key| self.player_ui_life_bars.get(&key))
                .and_then(|list| list.iter().find(|b| b.id == id))
                .is_some_and(|b| b.locked)
        }

        /// Objetivos que representan los campos `selected_*_id` actuales
        /// (vista de «último seleccionado» por tipo que consumen listas y
        /// borrado). Las rutas heredadas (altas `add_*` de cada motor) los
        /// fijan directamente sin tocar las marcas múltiples.
        fn player_ui_selected_targets(&self) -> Vec<PlayerUiHitTarget> {
            let mut targets = Vec::new();
            if let Some(id) = self.player_ui_selected_text_id {
                targets.push(PlayerUiHitTarget::Text(id));
            }
            if let Some(id) = self.player_ui_selected_button_id {
                targets.push(PlayerUiHitTarget::Button(id));
            }
            if let Some(id) = self.player_ui_selected_image_id {
                targets.push(PlayerUiHitTarget::Image(id));
            }
            if let Some(id) = self.player_ui_selected_object_id {
                targets.push(PlayerUiHitTarget::Object(id));
            }
            if let Some(id) = self.player_ui_selected_text_input_id {
                targets.push(PlayerUiHitTarget::TextInput(id));
            }
            if let Some(id) = self.player_ui_selected_range_id {
                targets.push(PlayerUiHitTarget::Range(id));
            }
            if let Some(id) = self.player_ui_selected_select_id {
                targets.push(PlayerUiHitTarget::Select(id));
            }
            if let Some(id) = self.player_ui_selected_radio_id {
                targets.push(PlayerUiHitTarget::Radio(id));
            }
            if let Some(id) = self.player_ui_selected_life_bar_id {
                targets.push(PlayerUiHitTarget::LifeBar(id));
            }
            targets
        }

        /// ¿Sigue existiendo el elemento en la pantalla en edición? Las
        /// marcas de elementos borrados se podan al derivar la selección
        /// efectiva (sin tocar el vector guardado).
        fn player_ui_target_exists(&self, target: PlayerUiHitTarget) -> bool {
            let Some(key) = self.player_ui_text_key() else {
                return false;
            };
            match target {
                PlayerUiHitTarget::Text(id) => self
                    .player_ui_text_boxes
                    .get(&key)
                    .is_some_and(|list| list.iter().any(|e| e.id == id)),
                PlayerUiHitTarget::Button(id) => self
                    .player_ui_buttons
                    .get(&key)
                    .is_some_and(|list| list.iter().any(|e| e.id == id)),
                PlayerUiHitTarget::Image(id) => self
                    .player_ui_images
                    .get(&key)
                    .is_some_and(|list| list.iter().any(|e| e.id == id)),
                PlayerUiHitTarget::Object(id) => self
                    .player_ui_objects
                    .get(&key)
                    .is_some_and(|list| list.iter().any(|e| e.id == id)),
                PlayerUiHitTarget::TextInput(id) => self
                    .player_ui_text_inputs
                    .get(&key)
                    .is_some_and(|list| list.iter().any(|e| e.id == id)),
                PlayerUiHitTarget::Range(id) => self
                    .player_ui_ranges
                    .get(&key)
                    .is_some_and(|list| list.iter().any(|e| e.id == id)),
                PlayerUiHitTarget::Select(id) => self
                    .player_ui_selects
                    .get(&key)
                    .is_some_and(|list| list.iter().any(|e| e.id == id)),
                PlayerUiHitTarget::Radio(id) => self
                    .player_ui_radios
                    .get(&key)
                    .is_some_and(|list| list.iter().any(|e| e.id == id)),
                PlayerUiHitTarget::LifeBar(id) => self
                    .player_ui_life_bars
                    .get(&key)
                    .is_some_and(|list| list.iter().any(|e| e.id == id)),
            }
        }

        /// Selección efectiva para gizmo y drag: las marcas múltiples
        /// (Ctrl+click) si las hay; si no, la selección única heredada de
        /// los campos `selected_*_id`. Solo elementos que aún existen.
        pub(crate) fn player_ui_effective_marked(&self) -> Vec<PlayerUiHitTarget> {
            let marked: Vec<PlayerUiHitTarget> = self
                .player_ui_marked_elements
                .iter()
                .copied()
                .filter(|target| self.player_ui_target_exists(*target))
                .collect();
            if !marked.is_empty() {
                return marked;
            }
            self.player_ui_selected_targets()
                .into_iter()
                .filter(|target| self.player_ui_target_exists(*target))
                .collect()
        }

        /// Sincroniza los campos `selected_*_id` desde las marcas: por tipo
        /// manda la última marca de ese tipo en el vector.
        fn player_ui_sync_selected_from_marked(&mut self) {
            let mut text = None;
            let mut button = None;
            let mut image = None;
            let mut object = None;
            let mut text_input = None;
            let mut range = None;
            let mut select = None;
            let mut radio = None;
            let mut life_bar = None;
            for target in &self.player_ui_marked_elements {
                match *target {
                    PlayerUiHitTarget::Text(id) => text = Some(id),
                    PlayerUiHitTarget::Button(id) => button = Some(id),
                    PlayerUiHitTarget::Image(id) => image = Some(id),
                    PlayerUiHitTarget::Object(id) => object = Some(id),
                    PlayerUiHitTarget::TextInput(id) => text_input = Some(id),
                    PlayerUiHitTarget::Range(id) => range = Some(id),
                    PlayerUiHitTarget::Select(id) => select = Some(id),
                    PlayerUiHitTarget::Radio(id) => radio = Some(id),
                    PlayerUiHitTarget::LifeBar(id) => life_bar = Some(id),
                }
            }
            self.player_ui_selected_text_id = text;
            self.player_ui_selected_button_id = button;
            self.player_ui_selected_image_id = image;
            self.player_ui_selected_object_id = object;
            self.player_ui_selected_text_input_id = text_input;
            self.player_ui_selected_range_id = range;
            self.player_ui_selected_select_id = select;
            self.player_ui_selected_radio_id = radio;
            self.player_ui_selected_life_bar_id = life_bar;
        }

        /// Click sin Ctrl: ese elemento es la única marca (y selección).
        /// Al cambiar la selección única se avisa al editor
        /// (`PlayerUiElementSelected`): si su ventana de propiedades ya está
        /// abierta, su contenido sigue al elemento con foco sin reabrirla.
        /// Sin cambio (resize sobre el mismo elemento) no se emite nada, y
        /// deseleccionar (clic en vacío) tampoco: la mini conserva el último.
        fn player_ui_mark_only(&mut self, target: PlayerUiHitTarget) {
            let changed = self.player_ui_effective_marked() != vec![target];
            self.player_ui_marked_elements = vec![target];
            self.player_ui_sync_selected_from_marked();
            if changed {
                let (element_kind, id) = match target {
                    PlayerUiHitTarget::Text(id) => ("text", id),
                    PlayerUiHitTarget::Button(id) => ("button", id),
                    PlayerUiHitTarget::Image(id) => ("image", id),
                    PlayerUiHitTarget::Object(id) => ("object", id),
                    PlayerUiHitTarget::TextInput(id) => ("text_input", id),
                    PlayerUiHitTarget::Range(id) => ("range", id),
                    PlayerUiHitTarget::Select(id) => ("select", id),
                    PlayerUiHitTarget::Radio(id) => ("radio", id),
                    PlayerUiHitTarget::LifeBar(id) => ("life_bar", id),
                };
                send_event(&EngineEvent::PlayerUiElementSelected {
                    element_kind: element_kind.to_string(),
                    id,
                });
            }
        }

        /// Ctrl+click: alterna la marca sin borrar las demás. Si aún no hay
        /// marcas, siembra desde la selección heredada `selected_*_id`.
        fn player_ui_toggle_mark(&mut self, target: PlayerUiHitTarget) {
            let mut marked = self.player_ui_effective_marked();
            rai_engine_core::player_ui::text_input::hit_test::toggle_player_ui_mark(
                &mut marked,
                target,
            );
            self.player_ui_marked_elements = marked;
            self.player_ui_sync_selected_from_marked();
        }

        fn player_ui_target_locked(&self, target: PlayerUiHitTarget) -> bool {
            match target {
                PlayerUiHitTarget::Text(id) => self.player_ui_text_locked(id),
                PlayerUiHitTarget::Button(id) => self.player_ui_button_locked(id),
                PlayerUiHitTarget::Image(id) => self.player_ui_image_locked(id),
                PlayerUiHitTarget::Object(id) => self.player_ui_object_locked(id),
                PlayerUiHitTarget::LifeBar(id) => self.player_ui_life_bar_locked(id),
                PlayerUiHitTarget::TextInput(id) => self
                    .player_ui_text_key()
                    .and_then(|key| self.player_ui_text_inputs.get(&key))
                    .and_then(|list| list.iter().find(|e| e.id == id))
                    .is_some_and(|e| e.locked),
                PlayerUiHitTarget::Range(id) => self
                    .player_ui_text_key()
                    .and_then(|key| self.player_ui_ranges.get(&key))
                    .and_then(|list| list.iter().find(|e| e.id == id))
                    .is_some_and(|e| e.locked),
                PlayerUiHitTarget::Select(id) => self
                    .player_ui_text_key()
                    .and_then(|key| self.player_ui_selects.get(&key))
                    .and_then(|list| list.iter().find(|e| e.id == id))
                    .is_some_and(|e| e.locked),
                PlayerUiHitTarget::Radio(id) => self
                    .player_ui_text_key()
                    .and_then(|key| self.player_ui_radios.get(&key))
                    .and_then(|list| list.iter().find(|e| e.id == id))
                    .is_some_and(|e| e.locked),
            }
        }

        fn find_box_by_id<'a>(
            boxes: &'a [PlayerUiTextBox],
            id: u32,
        ) -> Option<&'a PlayerUiTextBox> {
            boxes.iter().find(|b| b.id == id)
        }

        fn find_box_by_id_mut<'a>(
            boxes: &'a mut [PlayerUiTextBox],
            id: u32,
        ) -> Option<&'a mut PlayerUiTextBox> {
            boxes.iter_mut().find(|b| b.id == id)
        }

        fn player_ui_shift_active(&self) -> bool {
            self.shift_held || query_shift_held_os()
        }

        fn player_ui_ctrl_active(&self) -> bool {
            // OS-authoritative on Windows: `ctrl_held` can stay stuck when a
            // keyup never reaches the engine (editor modal/text focus). Ctrl
            // now toggles multi-selection marks instead of snapping.
            rai_engine_core::platform::ctrl_snap_active(query_ctrl_held_os(), self.ctrl_held)
        }

        /// Snap del drag HUD con Shift (antes Ctrl). Misma fuente física
        /// autoritativa en Windows: `query_shift_held_os` (GetAsyncKeyState
        /// VK_SHIFT) manda sobre el campo `shift_held`, que puede quedarse
        /// pegado si un keyup no llega al motor.
        fn player_ui_snap_active(&self) -> bool {
            rai_engine_core::platform::shift_snap_active(query_shift_held_os(), self.shift_held)
        }

        fn hit_test_text_handle(
            &self,
            selected_id: u32,
            ndc: [f32; 2],
        ) -> Option<rai_engine_core::player_ui::config::PlayerUiResizeHandle> {
            let key = self.player_ui_text_key()?;
            let boxes = self.player_ui_text_boxes.get(&key)?;
            rai_engine_core::player_ui::text_input::hit_test::hit_test_text_handle(
                boxes,
                selected_id,
                ndc,
            )
        }

        fn hit_test_image_handle(
            &self,
            selected_id: u32,
            ndc: [f32; 2],
        ) -> Option<rai_engine_core::player_ui::config::PlayerUiResizeHandle> {
            let key = self.player_ui_text_key()?;
            let list = self.player_ui_images.get(&key)?;
            rai_engine_core::player_ui::text_input::hit_test::hit_test_image_handle(
                list,
                selected_id,
                ndc,
            )
        }

        fn hit_test_button_handle(
            &self,
            selected_id: u32,
            ndc: [f32; 2],
        ) -> Option<rai_engine_core::player_ui::config::PlayerUiResizeHandle> {
            let key = self.player_ui_text_key()?;
            let list = self.player_ui_buttons.get(&key)?;
            rai_engine_core::player_ui::text_input::hit_test::hit_test_button_handle(
                list,
                selected_id,
                ndc,
            )
        }

        fn hit_test_life_bar_handle(
            &self,
            selected_id: u32,
            ndc: [f32; 2],
        ) -> Option<rai_engine_core::player_ui::config::PlayerUiResizeHandle> {
            let key = self.player_ui_text_key()?;
            let list = self.player_ui_life_bars.get(&key)?;
            rai_engine_core::player_ui::text_input::hit_test::hit_test_life_bar_handle(
                list,
                selected_id,
                ndc,
            )
        }

        fn hit_test_top_hud(
            &self,
            ndc: [f32; 2],
        ) -> Option<rai_engine_core::player_ui::text_input::types::PlayerUiHitTarget> {
            let key = self.player_ui_text_key()?;
            let texts = self
                .player_ui_text_boxes
                .get(&key)
                .map(|v| v.as_slice())
                .unwrap_or(&[]);
            let buttons: Vec<_> = self
                .player_ui_buttons
                .get(&key)
                .into_iter()
                .flatten()
                .filter(|button| !self.player_ui_edit_hidden_button(&button.key))
                .cloned()
                .collect();
            let buttons = buttons.as_slice();
            let images = self
                .player_ui_images
                .get(&key)
                .map(|v| v.as_slice())
                .unwrap_or(&[]);
            let objects = self
                .player_ui_objects
                .get(&key)
                .map(|v| v.as_slice())
                .unwrap_or(&[]);
            rai_engine_core::player_ui::text_input::hit_test::hit_test_top_hud(
                texts, buttons, images, objects, ndc,
            )
        }
    };
}
