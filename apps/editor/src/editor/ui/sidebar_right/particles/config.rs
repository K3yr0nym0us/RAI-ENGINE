use serde_json::json;

use super::state::EmitterRow;

/// Opciones de clima del dropdown (wire del comando `set_particle_environment`).
pub(super) const WEATHER_OPTIONS: [(&str, &str, &str); 4] = [
    ("none", "Ninguno", "None"),
    ("rain", "Lluvia", "Rain"),
    ("snow", "Nieve", "Snow"),
    ("fog", "Niebla", "Fog"),
];

/// Materiales para la alta manual de emisores. �Cubo de l�quidos� no es un
/// emisor GPU: es el aut�mata celular del m�dulo `water`.
/// Materiales con comportamiento de l�quido: comparten color, viscosidad y
/// tensi�n superficial aunque usen backends distintos (rejilla o GPU).
pub(crate) fn is_liquid_material(material: &str) -> bool {
    matches!(material, "water" | "liquid_cube")
}

/// `mass_water` is not an emitter either: level-defined water in bulk.
pub(crate) const MATERIAL_OPTIONS: [(&str, &str, &str); 8] = [
    ("fire", "Fuego", "Fire"),
    ("smoke", "Humo", "Smoke"),
    ("fog", "Niebla", "Fog"),
    ("light", "Luz", "Light"),
    ("sand", "Arena", "Arena"),
    ("water", "Agua", "Water"),
    ("liquid_cube", "Cubo de l�quidos", "Liquid cube"),
    ("mass_water", "Agua en masa", "Mass water"),
];

/// Valores planos de un emisor (preset o snapshot). Los borradores de la UI se
/// sincronizan desde aqu� y al confirmar se vuelven a leer de los drafts.
#[derive(Debug, Clone, Copy)]
pub(crate) struct EmitterValues {
    /// Off hides the orb, particles, light and shadows; settings are kept.
    pub enabled: bool,
    pub position: [f32; 3],
    pub rate: f32,
    pub size: f32,
    pub life: f32,
    pub gravity: f32,
    pub drag: f32,
    pub turbulence: f32,
    pub cohesion: f32,
    pub ground_y: f32,
    pub wind: [f32; 2],
    pub ground_collision: bool,
    pub accumulate: bool,
    pub splash: bool,
    /// Solo cubo de l�quidos: lado de la celda (m).
    pub cell_size: f32,
    /// Color RGB del l�quido (0..1) o de la luz `light`.
    pub color: [f32; 3],
    /// Solo `light`: intensidad de la luz puntual.
    pub intensity: f32,
    /// Solo `light`: alcance de la luz (m), la atenuaci�n llega a 0 en `range`.
    pub range: f32,
    /// Solo `light`: proyectar sombras omnidireccionales.
    pub cast_shadows: bool,
    /// Fire only: emit the point light from the flame body.
    pub light_enabled: bool,
    /// Fire only: deterministic flicker amount (0..1).
    pub flicker: f32,
    /// Solo cubo de l�quidos: viscosidad (0..1), escala la inercia del flujo.
    pub viscosity: f32,
    /// Liquid cube only: water cubes (volume).
    pub amount: f32,
    /// Liquid cube: fill the closed basin this deep (m); 0 = off. Mass water:
    /// height of the surface over the placed point.
    pub depth: f32,
    /// Mass water only: width and length (m); 0 = the whole world.
    pub area: [f32; 2],
}

/// Preset de valores por material para la alta nueva. Los emisores coinciden
/// con los presets del motor; `liquid_cube` usa posici�n, celda y propiedades
/// del l�quido (color, viscosidad y tensi�n superficial).
pub(crate) fn preset_values(material: &'static str) -> EmitterValues {
    let (position, rate, size, life, gravity, drag, turbulence, cohesion) = match material {
        "smoke" => ([0.0, 0.3, 0.0], 60.0, 0.75, 2.7, 1.4, 0.55, 1.2, 0.0),
        "fog" => ([0.0, 1.2, 0.0], 8.0, 5.0, 10.0, 0.0, 0.0, 0.0, 0.0),
        "sand" => ([0.0, 2.0, 0.0], 160.0, 0.010, 1.5, -9.8, 0.35, 0.3, 0.0),
        "water" => ([0.0, 2.0, 0.0], 380.0, 0.06, 3.5, -9.8, 0.35, 0.2, 0.5),
        "liquid_cube" => ([0.0, 0.0, 0.0], 0.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.35),
        "mass_water" => ([0.0, 0.0, 0.0], 0.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0),
        "light" => ([0.0, 2.0, 0.0], 0.0, 0.5, 1.0e9, 0.0, 0.0, 0.0, 0.0),
        // fuego - coincide con `EmitterConfig::fire_demo()` del motor.
        _ => ([0.0, 0.35, 0.0], 120.0, 0.35, 0.50, 7.9, 0.50, 5.1, 0.0),
    };
    EmitterValues {
        enabled: true,
        position,
        rate,
        size,
        life,
        gravity,
        drag,
        turbulence,
        cohesion,
        ground_y: 0.0,
        wind: if material == "fog" {
            [0.22, 0.14]
        } else {
            [0.0, 0.0]
        },
        ground_collision: matches!(material, "sand" | "water"),
        accumulate: false,
        splash: material == "water",
        cell_size: 0.5,
        amount: 1.0,
        depth: if material == "mass_water" { 2.0 } else { 0.0 },
        area: [32.0, 32.0],
        color: match material {
            "liquid_cube" => [0.22, 0.55, 0.87],
            // The engine default of the liquid surface.
            "mass_water" => [0.08, 0.28, 0.42],
            // Azul del preset GPU `EmitterConfig::water()`.
            "water" => [0.62, 0.82, 1.0],
            // Warm white of `EmitterConfig::light()`.
            "light" => [1.0, 0.94, 0.82],
            _ => [1.0, 1.0, 1.0],
        },
        intensity: if matches!(material, "light" | "fire") {
            4.0
        } else {
            1.0
        },
        range: match material {
            "light" => 15.0,
            "fire" => 8.0,
            _ => 0.0,
        },
        cast_shadows: matches!(material, "light" | "fire"),
        light_enabled: matches!(material, "light" | "fire"),
        flicker: if material == "fire" { 0.35 } else { 0.0 },
        viscosity: match material {
            // `drag` del preset `EmitterConfig::water()`.
            "water" => 0.18,
            "liquid_cube" => 0.15,
            _ => 0.5,
        },
    }
}

/// Qu� campos de la modal usa de verdad este material. El resto no se
/// renderiza en la UI (queda fijado al preset del kernel).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct EmitterFieldMask {
    pub rate: bool,
    pub gravity: bool,
    pub drag: bool,
    pub turbulence: bool,
    pub cohesion: bool,
    pub ground_y: bool,
    pub wind: bool,
    pub ground_collision: bool,
    pub accumulate: bool,
    pub splash: bool,
    pub cell_size: bool,
    pub color: bool,
    pub viscosity: bool,
    /// `light`: owns color, size, intensity, range and cast_shadows.
    pub light: bool,
    /// `fire`: also exposes light enable, intensity, range, shadows and flicker.
    pub fire_light: bool,
}

pub(crate) fn field_mask(material: &str) -> EmitterFieldMask {
    match material {
        "mass_water" => EmitterFieldMask {
            rate: false,
            gravity: false,
            drag: false,
            turbulence: false,
            cohesion: false,
            ground_y: false,
            wind: false,
            ground_collision: false,
            accumulate: false,
            splash: false,
            cell_size: false,
            color: true,
            viscosity: false,
            light: false,
            fire_light: false,
        },
        "light" => EmitterFieldMask {
            rate: false,
            gravity: false,
            drag: false,
            turbulence: false,
            cohesion: false,
            ground_y: false,
            wind: false,
            ground_collision: false,
            accumulate: false,
            splash: false,
            cell_size: false,
            color: true,
            viscosity: false,
            light: true,
            fire_light: false,
        },
        "liquid_cube" => EmitterFieldMask {
            rate: false,
            gravity: false,
            drag: false,
            turbulence: false,
            cohesion: false,
            ground_y: false,
            wind: false,
            ground_collision: false,
            accumulate: false,
            splash: false,
            cell_size: true,
            color: true,
            viscosity: false,
            light: false,
            fire_light: false,
        },
        "fog" => EmitterFieldMask {
            rate: true,
            gravity: false,
            drag: false,
            turbulence: false,
            cohesion: false,
            ground_y: true,
            wind: true,
            ground_collision: false,
            accumulate: false,
            splash: false,
            cell_size: false,
            color: false,
            viscosity: false,
            light: false,
            fire_light: false,
        },
        "sand" => EmitterFieldMask {
            rate: true,
            gravity: true,
            drag: true,
            turbulence: false,
            cohesion: true,
            ground_y: true,
            wind: false,
            ground_collision: true,
            accumulate: false,
            splash: false,
            cell_size: false,
            color: false,
            viscosity: false,
            light: false,
            fire_light: false,
        },
        "water" => EmitterFieldMask {
            rate: true,
            gravity: true,
            // En l�quidos el arrastre se presenta como viscosidad.
            drag: false,
            turbulence: false,
            cohesion: true,
            ground_y: true,
            wind: false,
            ground_collision: true,
            accumulate: false,
            splash: true,
            cell_size: false,
            color: true,
            viscosity: true,
            light: false,
            fire_light: false,
        },
        // fuego y humo: flotabilidad, drag, curl y viento. Sin suelo ni cohesi�n.
        "fire" => EmitterFieldMask {
            rate: true,
            gravity: true,
            drag: true,
            turbulence: true,
            cohesion: false,
            ground_y: false,
            wind: true,
            ground_collision: false,
            accumulate: false,
            splash: false,
            cell_size: false,
            color: false,
            viscosity: false,
            light: false,
            fire_light: true,
        },
        _ => EmitterFieldMask {
            rate: true,
            gravity: true,
            drag: true,
            turbulence: true,
            cohesion: false,
            ground_y: false,
            wind: true,
            ground_collision: false,
            accumulate: false,
            splash: false,
            cell_size: false,
            color: false,
            viscosity: false,
            light: false,
            fire_light: false,
        },
    }
}

/// L�mites de un campo num�rico de la modal. Los sliders no pueden salir del
/// rango y los comandos se acotan al confirmar aunque el borrador venga de un
/// snapshot antiguo o manipulado.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct FieldRange {
    pub min: f32,
    pub max: f32,
    pub step: f32,
}

impl FieldRange {
    pub(crate) fn clamp(self, value: f32) -> f32 {
        value.clamp(self.min, self.max)
    }

    /// Decimales que muestra el slider para este paso (0.005  3).
    pub(crate) fn decimals(self) -> usize {
        if self.step >= 1.0 {
            0
        } else if self.step >= 0.1 {
            1
        } else if self.step >= 0.01 {
            2
        } else {
            3
        }
    }
}

/// Posici�n del emisor: sin l�mites (el ghost puede colocar en cualquier sitio).
pub(super) const UNBOUNDED: FieldRange = FieldRange {
    min: f32::NEG_INFINITY,
    max: f32::INFINITY,
    step: 0.0,
};

/// Rangos seguros por material para los sliders de la modal. La cantidad no
/// sube la capacidad del pool (la fija el preset del motor), pero el tama�o s�
/// dispara el overdraw: por eso los topes de `size` son los m�s estrictos.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct EmitterRanges {
    pub rate: FieldRange,
    pub size: FieldRange,
    pub life: FieldRange,
    pub gravity: FieldRange,
    pub drag: FieldRange,
    pub turbulence: FieldRange,
    pub cohesion: FieldRange,
    pub ground_y: FieldRange,
    pub wind: FieldRange,
    pub cell_size: FieldRange,
    pub viscosity: FieldRange,
    pub amount: FieldRange,
    pub depth: FieldRange,
    pub area: FieldRange,
    pub intensity: FieldRange,
    pub range: FieldRange,
    pub flicker: FieldRange,
}

/// Construye el comando de alta/upsert para una fila de emisor.
/// Compartido por la modal de emisores y por la pesta�a de part�culas del inspector.
pub(crate) fn emitter_command_for(row: &EmitterRow) -> serde_json::Value {
    let mut row = row.clone();
    row.pin_inapplicable_fields();
    let values = row.values();
    if row.material == "mass_water" {
        return json!({
            "cmd": "add_mass_water",
            "id": row.id,
            "position": values.position,
            "size": values.area,
            "level": values.position[1] + values.depth,
            "color": values.color,
        });
    }
    if row.material == "liquid_cube" {
        let fill_level = (values.depth > 0.0).then(|| values.position[1] + values.depth);
        return json!({
            "cmd": "add_water_source",
            "amount": values.amount,
            "fill_level": fill_level,
            "id": row.id,
            "position": values.position,
            "cell_size": values.cell_size,
            "color": values.color,
            "viscosity": values.viscosity,
            "cohesion": values.cohesion,
        });
    }
    let liquid = is_liquid_material(row.material);
    let mut command = json!({
        "cmd": "add_particle_emitter",
        "id": row.id,
        "material": row.material,
        "enabled": values.enabled,
        "position": values.position,
        "rate": values.rate,
        "size": values.size,
        "life": values.life,
        "gravity": values.gravity,
        // En l�quidos el shader interpreta `drag` como viscosidad.
        "drag": if liquid { values.viscosity } else { values.drag },
        "turbulence": values.turbulence,
        "cohesion": values.cohesion,
        "ground_y": values.ground_y,
        "wind": values.wind,
        "ground_collision": values.ground_collision,
        "accumulate": values.accumulate,
        "splash": values.splash,
    });
    if liquid {
        command["color"] = json!(values.color);
    }
    if matches!(row.material, "light" | "fire") {
        if row.material == "light" {
            command["color"] = json!(values.color);
        }
        command["intensity"] = json!(values.intensity);
        command["range"] = json!(values.range);
        command["cast_shadows"] = json!(values.cast_shadows);
        if row.material == "fire" {
            command["light_enabled"] = json!(values.light_enabled);
            command["flicker"] = json!(values.flicker);
        }
    }
    command
}

pub(crate) fn field_ranges(material: &str) -> EmitterRanges {
    let (rate, size, life) = match material {
        "smoke" => (
            FieldRange {
                min: 20.0,
                max: 180.0,
                step: 5.0,
            },
            FieldRange {
                min: 0.3,
                max: 1.5,
                step: 0.05,
            },
            FieldRange {
                min: 0.5,
                max: 8.0,
                step: 0.1,
            },
        ),
        "fog" => (
            FieldRange {
                min: 4.0,
                max: 70.0,
                step: 2.0,
            },
            FieldRange {
                min: 0.5,
                max: 10.0,
                step: 0.1,
            },
            FieldRange {
                min: 2.0,
                max: 24.0,
                step: 0.5,
            },
        ),
        "sand" => (
            FieldRange {
                min: 40.0,
                max: 600.0,
                step: 10.0,
            },
            FieldRange {
                min: 0.01,
                max: 0.1,
                step: 0.005,
            },
            FieldRange {
                min: 0.5,
                max: 8.0,
                step: 0.1,
            },
        ),
        "water" => (
            FieldRange {
                min: 40.0,
                max: 600.0,
                step: 10.0,
            },
            FieldRange {
                min: 0.01,
                max: 0.1,
                step: 0.005,
            },
            FieldRange {
                min: 0.5,
                max: 6.0,
                step: 0.1,
            },
        ),
        // Luz: orbe estacionaria; `size` es el radio de la orbe.
        "light" => (
            FieldRange {
                min: 0.0,
                max: 0.0,
                step: 0.0,
            },
            FieldRange {
                min: 0.1,
                max: 5.0,
                step: 0.05,
            },
            FieldRange {
                min: 1.0e9,
                max: 1.0e9,
                step: 0.0,
            },
        ),
        // Cubo de l�quidos: el aut�mata no tiene emisi�n ni tama�o de part�cula;
        // sus campos se fijan al preset y solo se edita `cell_size`.
        "liquid_cube" | "mass_water" => (
            FieldRange {
                min: 0.0,
                max: 0.0,
                step: 0.0,
            },
            FieldRange {
                min: 0.5,
                max: 0.5,
                step: 0.0,
            },
            FieldRange {
                min: 0.0,
                max: 0.0,
                step: 0.0,
            },
        ),
        // fuego
        _ => (
            FieldRange {
                min: 40.0,
                max: 400.0,
                step: 5.0,
            },
            FieldRange {
                min: 0.15,
                max: 1.0,
                step: 0.05,
            },
            FieldRange {
                min: 0.3,
                max: 3.0,
                step: 0.05,
            },
        ),
    };
    EmitterRanges {
        rate,
        size,
        life,
        gravity: FieldRange {
            min: -20.0,
            max: 10.0,
            step: 0.1,
        },
        drag: FieldRange {
            min: 0.0,
            max: 3.0,
            step: 0.05,
        },
        turbulence: FieldRange {
            min: 0.0,
            max: 6.0,
            step: 0.1,
        },
        cohesion: FieldRange {
            min: 0.0,
            max: 1.0,
            step: 0.01,
        },
        ground_y: FieldRange {
            min: -10.0,
            max: 10.0,
            step: 0.1,
        },
        wind: FieldRange {
            min: -6.0,
            max: 6.0,
            step: 0.1,
        },
        cell_size: FieldRange {
            min: 0.25,
            max: 2.0,
            step: 0.05,
        },
        viscosity: FieldRange {
            min: 0.0,
            max: 1.0,
            step: 0.01,
        },
        amount: FieldRange {
            min: 1.0,
            max: 64.0,
            step: 1.0,
        },
        depth: if material == "mass_water" {
            FieldRange {
                min: -20.0,
                max: 60.0,
                step: 0.25,
            }
        } else {
            FieldRange {
                min: 0.0,
                max: 8.0,
                step: 0.25,
            }
        },
        area: FieldRange {
            min: 0.0,
            max: 2048.0,
            step: 1.0,
        },
        intensity: FieldRange {
            min: 0.0,
            max: 20.0,
            step: 0.1,
        },
        range: FieldRange {
            min: 0.5,
            max: 60.0,
            step: 0.5,
        },
        flicker: FieldRange {
            min: 0.0,
            max: 1.0,
            step: 0.05,
        },
    }
}
