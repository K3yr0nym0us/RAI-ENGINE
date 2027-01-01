use super::context::ScriptEngineProfile;
use super::preamble::{api_preamble, scene_script_preamble};

/// Candidato de autocompletado de la consola Rhai del editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsoleCompletionCandidate {
    /// Texto completo del candidato (p. ej. `engine.damage_life`).
    pub label: String,
    /// Último segmento (`damage_life`; en el namespace, el propio nombre).
    pub name: String,
    /// Es funcion (clausura en el preambulo)? Aceptarlo anade `(`.
    pub is_function: bool,
    /// Optional display-only detail (for project values such as item names).
    pub detail: String,
}

/// Catálogo de autocompletado para la consola Rhai, derivado de los mismos
/// preámbulos que el runtime envuelve en cada script (`wrap_ui_source` y
/// `wrap_scene_source`): el namespace de cada `let` de nivel superior (p. ej.
/// `engine`, sin paréntesis) y los miembros de su mapa `#{ ... }` (función si
/// el valor es una clausura `|args| { ... }`). Sin lista paralela: si el
/// preámbulo cambia, el catálogo cambia con él. Los natives internos
/// `__engine_*` no son candidatos (no se escriben en scripts).
#[must_use]
pub fn console_completion_candidates(
    profile: ScriptEngineProfile,
) -> Vec<ConsoleCompletionCandidate> {
    let mut out: Vec<ConsoleCompletionCandidate> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for preamble in [api_preamble(profile), scene_script_preamble(profile)] {
        let namespaces = parse_preamble_lets(preamble);
        for namespace in &namespaces {
            if seen.insert(namespace.clone()) {
                out.push(ConsoleCompletionCandidate {
                    label: namespace.clone(),
                    name: namespace.clone(),
                    is_function: false,
                    detail: String::new(),
                });
            }
        }
        // El mapa de cada preámbulo cuelga del primer `let` (hoy, solo `engine`).
        let Some(namespace) = namespaces.first() else {
            continue;
        };
        for (member, is_function) in parse_engine_map_members(preamble) {
            let label = format!("{namespace}.{member}");
            if seen.insert(label.clone()) {
                out.push(ConsoleCompletionCandidate {
                    label,
                    name: member,
                    is_function,
                    detail: String::new(),
                });
            }
        }
    }
    // Vida y consultas del mundo: natives globales por aridad (sin clave en el mapa, ver el
    // registro en `register_native_api`); se listan explícitamente para que
    // el catálogo siga mostrando los mismos nombres en ambos perfiles.
    for member in [
        "damage_life",
        "heal_life",
        "set_life",
        "set_max_life",
        "life",
        "get_position",
        "player_id",
        "set_var",
        "get_var",
        "give_item",
        "take_item",
        "item_count",
        "move_item",
        "select_slot",
        "selected_slot",
        "selected_item",
        "slot_item",
        "set_item_icon",
        "hud_set_text",
        "hud_set_visible",
    ] {
        let label = format!("engine.{member}");
        if seen.insert(label.clone()) {
            out.push(ConsoleCompletionCandidate {
                label,
                name: member.to_string(),
                is_function: true,
                detail: String::new(),
            });
        }
    }
    if profile == ScriptEngineProfile::Engine3d {
        for member in [
            "teleport",
            "restart_level",
            "load_scene",
            "add_particle_emitter",
        ] {
            out.push(ConsoleCompletionCandidate {
                label: format!("engine.{member}"),
                name: member.to_string(),
                is_function: true,
                detail: String::new(),
            });
        }
    }
    out
}

fn is_ident_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}

fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Nombres de los `let <nombre> =` de nivel superior (fuera de cualquier
/// mapa/clausura) del preámbulo, en orden de aparición.
fn parse_preamble_lets(preamble: &str) -> Vec<String> {
    let chars: Vec<char> = preamble.chars().collect();
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            _ if depth == 0 && is_ident_start(c) => {
                let start = i;
                while i < chars.len() && is_ident_char(chars[i]) {
                    i += 1;
                }
                let word: String = chars[start..i].iter().collect();
                if word == "let" {
                    while i < chars.len() && chars[i].is_whitespace() {
                        i += 1;
                    }
                    let name_start = i;
                    while i < chars.len() && is_ident_char(chars[i]) {
                        i += 1;
                    }
                    if name_start < i {
                        out.push(chars[name_start..i].iter().collect());
                    }
                }
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    out
}

/// Miembros `(nombre, es_función)` del mapa `#{ ... }` del preámbulo: claves
/// de primer nivel seguidas de `:`; función si el valor abre con `|`.
fn parse_engine_map_members(preamble: &str) -> Vec<(String, bool)> {
    let chars: Vec<char> = preamble.chars().collect();
    let Some(map_start) = chars
        .windows(2)
        .position(|pair| pair[0] == '#' && pair[1] == '{')
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut depth = 1usize;
    let mut prev_significant = '{';
    let mut i = map_start + 2;
    while i < chars.len() && depth > 0 {
        let c = chars[i];
        if c == '{' {
            depth += 1;
            prev_significant = c;
            i += 1;
        } else if c == '}' {
            depth -= 1;
            prev_significant = c;
            i += 1;
        } else if depth == 1
            && is_ident_start(c)
            && (prev_significant == '{' || prev_significant == ',')
        {
            let start = i;
            while i < chars.len() && is_ident_char(chars[i]) {
                i += 1;
            }
            let member: String = chars[start..i].iter().collect();
            let mut j = i;
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            if j < chars.len() && chars[j] == ':' {
                let mut k = j + 1;
                while k < chars.len() && chars[k].is_whitespace() {
                    k += 1;
                }
                let is_function = k < chars.len() && chars[k] == '|';
                out.push((member, is_function));
                prev_significant = ':';
                i = j + 1;
            } else {
                prev_significant = chars[i - 1];
            }
        } else {
            if !c.is_whitespace() {
                prev_significant = c;
            }
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod completion_catalog_tests {
    use super::{ConsoleCompletionCandidate, ScriptEngineProfile, console_completion_candidates};

    fn find<'a>(
        catalog: &'a [ConsoleCompletionCandidate],
        label: &str,
    ) -> Option<&'a ConsoleCompletionCandidate> {
        catalog.iter().find(|candidate| candidate.label == label)
    }

    #[test]
    fn catalog_profiles_differ_by_their_exclusive_members() {
        let catalog3d = console_completion_candidates(ScriptEngineProfile::Engine3d);
        let catalog2d = console_completion_candidates(ScriptEngineProfile::Engine2d);

        // Solo-3D: filtros de cámara (preámbulo 3D) — ausente en 2D.
        let filter = find(&catalog3d, "engine.set_camera_filter").expect("3D camera filter");
        assert!(filter.is_function);
        assert_eq!(filter.name, "set_camera_filter");
        assert!(find(&catalog2d, "engine.set_camera_filter").is_none());

        // Solo-2D: control/mundo 2D — ausente en 3D.
        assert!(find(&catalog2d, "engine.move_control").is_some());
        assert!(find(&catalog2d, "engine.mouse_world_x").is_some());
        assert!(find(&catalog3d, "engine.move_control").is_none());
        assert!(find(&catalog3d, "engine.mouse_world_x").is_none());
    }

    #[test]
    fn catalog_matches_preamble_members_without_invented_names() {
        for (profile, expected_members) in [
            (ScriptEngineProfile::Engine2d, 65usize),
            (ScriptEngineProfile::Engine3d, 127usize),
        ] {
            let catalog = console_completion_candidates(profile);
            // Namespace `engine` primero y sin paréntesis.
            let namespace = catalog.first().expect("namespace");
            assert_eq!(namespace.label, "engine");
            assert_eq!(namespace.name, "engine");
            assert!(!namespace.is_function);

            let members: Vec<_> = catalog
                .iter()
                .filter(|candidate| candidate.label.contains('.'))
                .collect();
            assert_eq!(members.len(), expected_members, "profile {profile:?}");
            for member in &members {
                assert!(member.label.starts_with("engine."));
                assert_eq!(member.label.rsplit('.').next(), Some(member.name.as_str()));
                assert!(
                    member.is_function,
                    "{} es clausura en el preámbulo",
                    member.label
                );
            }
            // Vida en ambos perfiles; nada inventado.
            for label in [
                "engine.damage_life",
                "engine.heal_life",
                "engine.life",
                "engine.set_max_life",
                "engine.set_belt_active",
                "engine.activate_ui",
                "engine.set_inventory_active",
                "engine.play_sound",
                "engine.ui_set_sound",
                "engine.ui_sound",
            ] {
                assert!(find(&catalog, label).is_some(), "missing {label}");
            }
            assert!(find(&catalog, "engine.nope").is_none());
            assert!(find(&catalog, "engine.teleport_home").is_none());
            // Sin duplicados (full + escena comparten preámbulo).
            let mut labels: Vec<_> = catalog.iter().map(|c| c.label.as_str()).collect();
            let total = labels.len();
            labels.sort_unstable();
            labels.dedup();
            assert_eq!(labels.len(), total);
        }
    }
}
