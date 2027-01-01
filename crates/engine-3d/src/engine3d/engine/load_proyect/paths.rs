use super::*;

// The same marker list the save side uses: one missing here would be resolved
// as a file path on load.
pub use crate::engine3d::entity_save_meta::entity_path_marker;

pub fn is_parkour_cylinder_path(p: &str) -> bool {
    entity_path_marker(p) == Some("[ParkourCylinder]")
}

pub fn is_parkour_wall_path(p: &str) -> bool {
    entity_path_marker(p) == Some("[ParkourWall]")
}

pub fn is_editor_box_path(p: &str) -> bool {
    entity_path_marker(p) == Some("[EditorBox]")
}

pub fn is_box_path(p: &str) -> bool {
    entity_path_marker(p) == Some("[Box]")
}

pub fn is_reflection_probe_path(p: &str) -> bool {
    entity_path_marker(p) == Some("[ReflectionProbe]")
}

pub fn is_ball_path(p: &str) -> bool {
    entity_path_marker(p) == Some("[Ball]")
}

pub fn is_collider_path(p: &str) -> bool {
    entity_path_marker(p) == Some("[Colisionador]")
}

pub fn is_execution_area_path(p: &str) -> bool {
    entity_path_marker(p) == Some("[ExecutionArea]")
}

/// Demo sign, material sample or interaction box, rebuilt from its marker path.
pub fn is_template_prop_path(p: &str) -> bool {
    p.contains('/')
        && matches!(
            entity_path_marker(p),
            Some(
                "[MatComparison]"
                    | "[ParticleDemoLabel]"
                    | "[InteractDemo]"
                    | "[InteractDemoLabel]"
                    | "[WeaponDemo]"
            )
        )
}

pub fn is_demo_invisible_wall_path(p: &str) -> bool {
    entity_path_marker(p) == Some("[DemoInvisibleWall]")
}

pub fn is_demo_trigger_wall_path(p: &str) -> bool {
    entity_path_marker(p) == Some("[DemoTriggerWall]")
}

pub fn is_model_3d_path(p: &str) -> bool {
    let lower = p.to_ascii_lowercase();
    lower.ends_with(".glb") || lower.ends_with(".gltf")
}

/// Primera ruta `.fbx` referenciada por el proyecto (entidades, jugador o blueprints).
pub fn project_fbx_reference(project: &ProjectSaveData) -> Option<String> {
    let is_fbx = |p: &str| {
        Path::new(p)
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("fbx"))
    };
    let entities = project
        .scenes
        .iter()
        .flat_map(|scene| scene.entities.iter().chain(scene.player.iter()))
        .map(|entity| &entity.model);
    let scene_models = project
        .scenes
        .iter()
        .flat_map(|scene| scene.models.iter().map(|model| &model.path));
    let blueprints = project.blueprints.iter().map(|bp| &bp.model);
    entities
        .chain(scene_models)
        .chain(blueprints)
        .find(|path| is_fbx(path))
        .cloned()
}

pub fn is_3d_model_file_entity(entity: &SavedEntity3D) -> bool {
    if entity.model_id.as_deref().is_some_and(|id| !id.is_empty()) {
        return entity_path_marker(&entity.model).is_none()
            && !matches!(entity.category.as_str(), "sun" | "ground" | "player");
    }
    if !is_model_3d_path(&entity.model) {
        return false;
    }
    entity_path_marker(&entity.model).is_none()
        && !matches!(entity.category.as_str(), "sun" | "ground" | "player")
}

/// Key that selects how a saved entity is restored: primitives are told apart
/// by category, merged entities by the marker stored as their model.
pub fn restore_route(entity: &SavedEntity3D) -> &str {
    if entity_path_marker(&entity.model) == Some(crate::engine3d::merge::MERGED_MARKER) {
        return crate::engine3d::merge::MERGED_MARKER;
    }
    entity.category.as_str()
}

/// Clave GPU (`model_id`) para spawn / caché al abrir un proyecto.
pub fn entity_model_cache_lookup(state: &State, entity: &SavedEntity3D) -> Result<String, String> {
    if let Some(id) = entity.model_id.as_deref().filter(|s| !s.is_empty())
        && state
            .imported_model_registry
            .get(id)
            .is_some_and(|e| e.state.is_usable())
    {
        return Ok(id.to_string());
    }
    if let Some(id) = state
        .imported_model_registry
        .model_id_for_path(&entity.model)
        && state
            .imported_model_registry
            .get(&id)
            .is_some_and(|e| e.state.is_usable())
    {
        return Ok(id);
    }
    Err(format!(
        "Sin asset importado para «{}» (requiere model_id + .raiasset en resources.models)",
        entity.model
    ))
}

pub fn entity_library_category(category: &str) -> Option<String> {
    match category {
        "environment" | "object" | "character" | "weapon" | "projectile" | "animal"
        | "creature" => Some(category.to_string()),
        _ => None,
    }
}

/// `model_*` del manifest v2 no es una ruta en disco bajo extract_dir.
pub fn is_imported_model_id(p: &str) -> bool {
    p.starts_with("model_")
}

/// Resuelve paths de assets en el manifiesto; preserva marcadores y `model_id`.
pub fn resolve_asset_path(p: &str, extracted_dir: &Path) -> String {
    if p.is_empty() {
        return p.to_string();
    }
    if entity_path_marker(p).is_some()
        || is_imported_model_id(p)
        || crate::engine3d::assets::registry::is_model_variant_key(p)
    {
        return p.to_string();
    }
    resolve_path(p, extracted_dir)
}

/// Misma referencia de asset importado (model_id o alias en registro).
pub fn models_refer_to_same_asset(state: &State, a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    state.model_cache_key(a) == state.model_cache_key(b)
}

pub fn source_path_for_imported_model(
    project: &ProjectSaveData,
    model_id: &str,
    extract_dir: &Path,
) -> String {
    for scene in &project.scenes {
        for entity in scene.entities.iter().chain(scene.player.iter()) {
            if entity.model_id.as_deref() == Some(model_id) && !entity.model.is_empty() {
                if is_imported_model_id(&entity.model) {
                    continue;
                }
                if is_model_3d_path(&entity.model) || entity.model.contains('/') {
                    return resolve_asset_path(&entity.model, extract_dir);
                }
            }
        }
    }
    model_id.to_string()
}

pub fn resolve_path(p: &str, extracted_dir: &Path) -> String {
    if p.is_empty() {
        return p.to_string();
    }
    if entity_path_marker(p).is_some() {
        return entity_path_marker(p).unwrap().to_string();
    }
    if Path::new(p).is_absolute() {
        log::error!("[load] manifest path must be relative to the project dir: {p}");
    }
    let normalized = p.replace('/', std::path::MAIN_SEPARATOR_STR);
    extracted_dir
        .join(normalized)
        .to_string_lossy()
        .into_owned()
}

pub fn resolve_optional_path(p: &Option<String>, extracted_dir: &Path) -> Option<String> {
    p.as_ref()
        .filter(|s| !s.trim().is_empty())
        .map(|s| resolve_path(s, extracted_dir))
}

pub fn resolve_script_source(source: &str, extracted_dir: &Path) -> String {
    if source.is_empty() {
        return String::new();
    }
    // Rhai embebido en manifest (sin referencia @file:scripting/...).
    if !source.starts_with(SCRIPT_FILE_PREFIX) {
        return source.to_string();
    }
    let rel = &source[SCRIPT_FILE_PREFIX.len()..];
    let normalized = rel.replace('/', std::path::MAIN_SEPARATOR_STR);
    let abs = extracted_dir.join(normalized);
    if !abs.is_file() {
        log::warn!("script referenciado no encontrado en el proyecto: {rel}");
        return String::new();
    }
    fs::read_to_string(&abs).unwrap_or_default()
}

pub fn resolve_scripts(
    scripts: &Option<Vec<SavedScript>>,
    extracted_dir: &Path,
) -> Option<Vec<SavedScript>> {
    scripts.as_ref().map(|list| {
        list.iter()
            .map(|s| SavedScript {
                id: s.id.clone(),
                name: s.name.clone(),
                source: resolve_script_source(&s.source, extracted_dir),
            })
            .collect()
    })
}

pub fn resolve_control_bindings(
    bindings: &Option<SavedControlBindings>,
    extracted_dir: &Path,
) -> Option<SavedControlBindings> {
    bindings.as_ref().map(|b| SavedControlBindings {
        keyboard_mouse: b
            .keyboard_mouse
            .iter()
            .map(|(k, s)| {
                (
                    k.clone(),
                    super::schema::SavedControlScript {
                        name: s.name.clone(),
                        source: resolve_script_source(&s.source, extracted_dir),
                    },
                )
            })
            .collect(),
        gamepad: b
            .gamepad
            .iter()
            .map(|(k, s)| {
                (
                    k.clone(),
                    super::schema::SavedControlScript {
                        name: s.name.clone(),
                        source: resolve_script_source(&s.source, extracted_dir),
                    },
                )
            })
            .collect(),
    })
}

pub fn resolve_entity_3d(entity: &SavedEntity3D, extracted_dir: &Path) -> SavedEntity3D {
    SavedEntity3D {
        model: resolve_asset_path(&entity.model, extracted_dir),
        scripts: resolve_scripts(&entity.scripts, extracted_dir),
        controls: resolve_control_bindings(&entity.controls, extracted_dir),
        ..entity.clone()
    }
}

pub fn resolve_player_entity(
    player: &Option<SavedEntity3D>,
    extracted_dir: &Path,
) -> Option<SavedEntity3D> {
    player.as_ref().map(|p| resolve_entity_3d(p, extracted_dir))
}

pub fn resolve_loaded_paths(project: &mut ProjectSaveData, extracted_dir: &Path) {
    project.sounds = project
        .sounds
        .iter()
        .map(|s| NamedPath {
            id: s.id.clone(),
            name: s.name.clone(),
            path: resolve_path(&s.path, extracted_dir),
            category: None,
            model_id: None,
            asset: None,
        })
        .collect();
    project.fonts = project
        .fonts
        .iter()
        .map(|f| NamedPath {
            id: f.id.clone(),
            name: f.name.clone(),
            path: resolve_path(&f.path, extracted_dir),
            category: None,
            model_id: None,
            asset: None,
        })
        .collect();
    project.backgrounds = project
        .backgrounds
        .iter()
        .map(|b| NamedPath {
            id: b.id.clone(),
            name: b.name.clone(),
            path: resolve_path(&b.path, extracted_dir),
            category: None,
            model_id: None,
            asset: None,
        })
        .collect();
    project.hud_images = project
        .hud_images
        .iter()
        .map(|h| NamedPath {
            id: h.id.clone(),
            name: h.name.clone(),
            path: resolve_path(&h.path, extracted_dir),
            category: None,
            model_id: None,
            asset: None,
        })
        .collect();
    project.player_ui_text_boxes = project
        .player_ui_text_boxes
        .iter()
        .map(|b| crate::engine3d::ipc::SavePlayerUiTextBoxSnapshot {
            font_path: resolve_path(&b.font_path, extracted_dir),
            ..b.clone()
        })
        .collect();
    project.player_ui_buttons = project
        .player_ui_buttons
        .iter()
        .map(|b| crate::engine3d::ipc::SavePlayerUiButtonSnapshot {
            font_path: resolve_path(&b.font_path, extracted_dir),
            texture_path: resolve_optional_path(&b.texture_path, extracted_dir),
            ..b.clone()
        })
        .collect();
    project.player_ui_images = project
        .player_ui_images
        .iter()
        .map(|img| crate::engine3d::ipc::SavePlayerUiImageSnapshot {
            image_path: resolve_path(&img.image_path, extracted_dir),
            ..img.clone()
        })
        .collect();
    project.player_ui_objects = project
        .player_ui_objects
        .iter()
        .map(|obj| crate::engine3d::ipc::SavePlayerUiObjectSnapshot {
            texture_path: resolve_optional_path(&obj.texture_path, extracted_dir),
            ..obj.clone()
        })
        .collect();
    project.player_ui_text_inputs = project
        .player_ui_text_inputs
        .iter()
        .map(|b| crate::engine3d::ipc::SavePlayerUiTextInputSnapshot {
            font_path: resolve_path(&b.font_path, extracted_dir),
            ..b.clone()
        })
        .collect();
    project.player_ui_selects = project
        .player_ui_selects
        .iter()
        .map(|b| crate::engine3d::ipc::SavePlayerUiSelectSnapshot {
            font_path: resolve_path(&b.font_path, extracted_dir),
            ..b.clone()
        })
        .collect();
    project.player_ui_radios = project
        .player_ui_radios
        .iter()
        .map(|b| crate::engine3d::ipc::SavePlayerUiRadioGroupSnapshot {
            font_path: resolve_path(&b.font_path, extracted_dir),
            ..b.clone()
        })
        .collect();

    project.scenes = project
        .scenes
        .iter()
        .map(|scene| SavedScene {
            backgroundPath: resolve_optional_path(&scene.backgroundPath, extracted_dir),
            models: Vec::new(),
            entities: scene
                .entities
                .iter()
                .map(|e| resolve_entity_3d(e, extracted_dir))
                .collect(),
            player: resolve_player_entity(&scene.player, extracted_dir),
            ..scene.clone()
        })
        .collect();

    project.blueprints = project
        .blueprints
        .iter()
        .map(|bp| SavedBlueprint {
            model: resolve_asset_path(&bp.model, extracted_dir),
            scripts: resolve_scripts(&bp.scripts, extracted_dir),
            ..bp.clone()
        })
        .collect();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn box_markers_roundtrip_as_paths() {
        assert!(is_editor_box_path("[EditorBox]"));
        assert!(!is_editor_box_path("[Box]"));
        assert!(is_box_path("[Box]"));
        assert!(!is_box_path("[EditorBox]"));
        assert!(is_reflection_probe_path("[ReflectionProbe]"));
    }

    #[test]
    fn a_saved_merged_entity_is_restored_as_merged() {
        let entity: SavedEntity3D = serde_json::from_value(serde_json::json!({
            "id": 4, "name": "Key", "category": "object", "model": "[Merged]",
            "position": [0.0, 0.0, 0.0], "scale": [1.0, 1.0, 1.0]
        }))
        .expect("entity");
        // Opening a project resolves every asset path against the extract dir.
        let loaded = resolve_entity_3d(&entity, Path::new("extracted"));
        assert_eq!(loaded.model, "[Merged]");
        assert_eq!(
            restore_route(&loaded),
            crate::engine3d::merge::MERGED_MARKER
        );
    }

    #[test]
    fn only_gltf_paths_are_model_files_and_fbx_references_are_reported() {
        assert!(is_model_3d_path("C:/models/hero.glb"));
        assert!(is_model_3d_path("C:/models/hero.GLTF"));
        assert!(!is_model_3d_path("C:/models/hero.fbx"));

        let project: ProjectSaveData = serde_json::from_value(serde_json::json!({
            "gameStyle": "first-person",
            "scenes": [{
                "id": 1,
                "world": {
                    "worldWidth": 10.0, "worldHeight": 10.0, "worldCenterX": 0.0,
                    "worldCenterZ": 0.0, "gridVisible": false, "gridCellSize": 1.0,
                    "targetFps": 60.0
                },
                "entities": [{
                    "id": 1, "name": "Hero", "category": "object",
                    "model": "C:/models/hero.fbx", "position": [0.0, 0.0, 0.0],
                    "scale": [1.0, 1.0, 1.0]
                }]
            }]
        }))
        .expect("project");
        assert_eq!(
            project_fbx_reference(&project).as_deref(),
            Some("C:/models/hero.fbx")
        );
    }
}

#[cfg(test)]
mod template_prop_tests {
    use super::*;

    #[test]
    fn template_props_are_told_apart_from_other_content() {
        for path in [
            "sphere/0/[MatComparison]",
            "FIRE/[ParticleDemoLabel]",
            "box/[InteractDemo]",
            "pistol/[WeaponDemo]",
            "MOVE/[InteractDemoLabel]",
        ] {
            assert!(is_template_prop_path(path), "{path}");
        }
        for path in ["[Box]", "[Ball]", "models/hero.glb", "C:/x/[Player]"] {
            assert!(!is_template_prop_path(path), "{path}");
        }
    }
}
