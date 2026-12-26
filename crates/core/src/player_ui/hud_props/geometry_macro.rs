//! Position and size of HUD elements set by number, and their listing.
//! Geometry is in NDC: the screen spans -1..1 on both axes, +y up.

/// Centre and size must be finite and reasonably close to the screen.
pub fn validate_hud_geometry(
    center: Option<[f32; 2]>,
    size: Option<[f32; 2]>,
) -> Result<(), String> {
    if center.is_some_and(|c| c.iter().any(|v| !(-2.0..=2.0).contains(v))) {
        return Err("center must be within -2..2 (NDC)".into());
    }
    if size.is_some_and(|s| s.iter().any(|v| !(*v > 0.0 && *v <= 4.0))) {
        return Err("size must be greater than 0 and at most 4 (NDC)".into());
    }
    Ok(())
}

/// Generates the geometry methods on an engine `State`.
#[doc(hidden)]
#[macro_export]
macro_rules! __rai_player_ui_hud_geometry {
    ($state:ty $(,)?) => {
        impl $state {
            /// Applies centre and/or size the way a drag or resize would.
            fn __hud_props_apply_geometry(
                &mut self,
                key: &str,
                element_kind: &str,
                id: u32,
                center: Option<[f32; 2]>,
                size: Option<[f32; 2]>,
            ) -> Result<(), String> {
                let vw = self.size.width.max(1) as f32;
                let vh = self.size.height.max(1) as f32;
                let missing = || format!("HUD element not found: {element_kind} {id}");
                macro_rules! apply_rect {
                    ($map:ident) => {{
                        let e = self
                            .$map
                            .get_mut(key)
                            .and_then(|list| list.iter_mut().find(|e| e.id == id))
                            .ok_or_else(missing)?;
                        if let Some([x, y]) = center {
                            e.center_x = x;
                            e.center_y = y;
                        }
                        if let Some([w, h]) = size {
                            e.width = w;
                            e.height = h;
                            e.source_aspect =
                                rai_engine_core::player_ui::source_aspect_from_ndc_rect(
                                    w, h, vw, vh,
                                );
                        }
                    }};
                }
                match element_kind {
                    "text" => apply_rect!(player_ui_text_boxes),
                    "button" => apply_rect!(player_ui_buttons),
                    "image" => apply_rect!(player_ui_images),
                    "text_input" => apply_rect!(player_ui_text_inputs),
                    "range" => apply_rect!(player_ui_ranges),
                    "select" => apply_rect!(player_ui_selects),
                    "radio" => apply_rect!(player_ui_radios),
                    "life_bar" => apply_rect!(player_ui_life_bars),
                    "object" => {
                        let object = self
                            .player_ui_objects
                            .get_mut(key)
                            .and_then(|list| list.iter_mut().find(|o| o.id == id))
                            .ok_or_else(missing)?;
                        let Some(rect) =
                            rai_engine_core::player_ui::vertices_bbox(&object.vertices)
                        else {
                            return Err(missing());
                        };
                        let [x, y] = center.unwrap_or([rect.center_x, rect.center_y]);
                        let [w, h] = size.unwrap_or([rect.width, rect.height]);
                        let scale_x = w / rect.width.max(f32::EPSILON);
                        let scale_y = h / rect.height.max(f32::EPSILON);
                        for vertex in &mut object.vertices {
                            vertex[0] = x + (vertex[0] - rect.center_x) * scale_x;
                            vertex[1] = y + (vertex[1] - rect.center_y) * scale_y;
                        }
                        object.source_aspect =
                            rai_engine_core::player_ui::source_aspect_from_vertices(
                                &object.vertices,
                                vw,
                                vh,
                            );
                    }
                    _ => return Err(format!("unknown HUD element kind: {element_kind}")),
                }
                Ok(())
            }

            /// Every element of every screen with its geometry.
            pub(crate) fn player_ui_elements(&self) -> Vec<serde_json::Value> {
                let mut elements = Vec::new();
                macro_rules! collect_rects {
                    ($map:ident, $kind:literal) => {
                        for (screen, list) in &self.$map {
                            let (scope, screen_id) = screen.split_once(':').unwrap_or(("", screen));
                            for e in list {
                                elements.push(serde_json::json!({
                                    "scope": scope,
                                    "screen_id": screen_id,
                                    "element_kind": $kind,
                                    "id": e.id,
                                    "center": [e.center_x, e.center_y],
                                    "size": [e.width, e.height],
                                    "z_index": e.z_index,
                                    "locked": e.locked,
                                }));
                            }
                        }
                    };
                }
                collect_rects!(player_ui_text_boxes, "text");
                collect_rects!(player_ui_buttons, "button");
                collect_rects!(player_ui_images, "image");
                collect_rects!(player_ui_text_inputs, "text_input");
                collect_rects!(player_ui_ranges, "range");
                collect_rects!(player_ui_selects, "select");
                collect_rects!(player_ui_radios, "radio");
                collect_rects!(player_ui_life_bars, "life_bar");
                for (screen, list) in &self.player_ui_objects {
                    let (scope, screen_id) = screen.split_once(':').unwrap_or(("", screen));
                    for o in list {
                        let Some(rect) = rai_engine_core::player_ui::vertices_bbox(&o.vertices)
                        else {
                            continue;
                        };
                        elements.push(serde_json::json!({
                            "scope": scope,
                            "screen_id": screen_id,
                            "element_kind": "object",
                            "id": o.id,
                            "center": [rect.center_x, rect.center_y],
                            "size": [rect.width, rect.height],
                            "z_index": o.z_index,
                            "locked": o.locked,
                        }));
                    }
                }
                elements.sort_by_cached_key(|e| {
                    format!("{}:{}:{:010}", e["scope"], e["screen_id"], e["id"])
                });
                elements
            }
        }
    };
}

#[cfg(test)]
mod tests {
    use super::validate_hud_geometry;

    #[test]
    fn rejects_out_of_range_or_non_finite_geometry() {
        assert!(validate_hud_geometry(Some([0.0, 0.5]), Some([0.4, 0.1])).is_ok());
        assert!(validate_hud_geometry(Some([f32::NAN, 0.0]), None).is_err());
        assert!(validate_hud_geometry(None, Some([0.0, 0.1])).is_err());
        assert!(validate_hud_geometry(Some([3.0, 0.0]), None).is_err());
    }
}
