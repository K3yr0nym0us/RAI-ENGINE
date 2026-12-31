use crate::editor::ui::number_draft::NumberDraft;

use super::config::{
    EmitterValues, FieldRange, MATERIAL_OPTIONS, UNBOUNDED, WEATHER_OPTIONS, field_mask,
    field_ranges, preset_values,
};

/// Base de ids asignados por la UI: altos para no chocar con los autom�ticos del
/// motor (0, 1, 2.) ni con el id reservado del clima (u64::MAX).
const UI_ID_BASE: u64 = 0x6000_0000_0000_0000;
/// Size of the UI range: it ends where the default water source ids start.
const UI_ID_SPAN: u64 = 0x1000_0000_0000_0000;

/// Fila de un emisor de escena y borrador de la modal (una sola estructura: la modal
/// edita un clon y al confirmar reemplaza la fila). Los `NumberDraft` son la fuente
/// �nica del texto; el valor se lee con `values()` al confirmar.
#[derive(Clone, Debug)]
pub(crate) struct EmitterRow {
    pub(crate) id: u64,
    pub(crate) material: &'static str,
    pub(crate) enabled: bool,
    pub(crate) position: [NumberDraft; 3],
    pub(crate) rate: NumberDraft,
    pub(crate) size: NumberDraft,
    pub(crate) life: NumberDraft,
    pub(crate) gravity: NumberDraft,
    pub(crate) drag: NumberDraft,
    pub(crate) turbulence: NumberDraft,
    pub(crate) cohesion: NumberDraft,
    pub(crate) ground_y: NumberDraft,
    pub(crate) wind: [NumberDraft; 2],
    pub(crate) ground_collision: bool,
    pub(crate) accumulate: bool,
    pub(crate) splash: bool,
    pub(crate) cell_size: NumberDraft,
    pub(crate) color: [f32; 3],
    pub(crate) intensity: NumberDraft,
    pub(crate) range: NumberDraft,
    pub(crate) cast_shadows: bool,
    pub(crate) light_enabled: bool,
    pub(crate) flicker: NumberDraft,
    pub(crate) viscosity: NumberDraft,
    pub(crate) amount: NumberDraft,
    pub(crate) depth: NumberDraft,
    pub(crate) area: [NumberDraft; 2],
}

impl EmitterRow {
    /// Borrador nuevo con el preset del material (bot�n �A�adir emisor�).
    pub(crate) fn new_draft(material: &'static str) -> Self {
        let mut row = Self::from_values(&preset_values(material));
        row.material = material;
        row.pin_inapplicable_fields();
        row
    }

    pub(super) fn from_values(values: &EmitterValues) -> Self {
        let mut row = Self {
            id: 0,
            material: "fire",
            enabled: values.enabled,
            position: [
                NumberDraft::default(),
                NumberDraft::default(),
                NumberDraft::default(),
            ],
            rate: NumberDraft::default(),
            size: NumberDraft::default(),
            life: NumberDraft::default(),
            gravity: NumberDraft::default(),
            drag: NumberDraft::default(),
            turbulence: NumberDraft::default(),
            cohesion: NumberDraft::default(),
            ground_y: NumberDraft::default(),
            wind: [NumberDraft::default(), NumberDraft::default()],
            ground_collision: values.ground_collision,
            accumulate: values.accumulate,
            splash: values.splash,
            cell_size: NumberDraft::default(),
            color: values.color,
            intensity: NumberDraft::default(),
            range: NumberDraft::default(),
            cast_shadows: values.cast_shadows,
            light_enabled: values.light_enabled,
            flicker: NumberDraft::default(),
            viscosity: NumberDraft::default(),
            amount: NumberDraft::default(),
            depth: NumberDraft::default(),
            area: [NumberDraft::default(), NumberDraft::default()],
        };
        row.apply_values(values);
        row
    }

    /// Sincroniza los drafts con valores externos (preset o snapshot) sin borrar el
    /// texto que el usuario est� editando.
    pub(crate) fn apply_values(&mut self, values: &EmitterValues) {
        self.enabled = values.enabled;
        for (index, value) in values.position.iter().enumerate() {
            self.position[index].sync(*value);
        }
        self.rate.sync(values.rate);
        self.size.sync(values.size);
        self.life.sync(values.life);
        self.gravity.sync(values.gravity);
        self.drag.sync(values.drag);
        self.turbulence.sync(values.turbulence);
        self.cohesion.sync(values.cohesion);
        self.ground_y.sync(values.ground_y);
        self.wind[0].sync(values.wind[0]);
        self.wind[1].sync(values.wind[1]);
        self.ground_collision = values.ground_collision;
        self.accumulate = values.accumulate;
        self.splash = values.splash;
        self.cell_size.sync(values.cell_size);
        self.color = values.color;
        self.intensity.sync(values.intensity);
        self.range.sync(values.range);
        self.cast_shadows = values.cast_shadows;
        self.light_enabled = values.light_enabled;
        self.flicker.sync(values.flicker);
        self.viscosity.sync(values.viscosity);
        self.amount.sync(values.amount);
        self.depth.sync(values.depth);
        self.area[0].sync(values.area[0]);
        self.area[1].sync(values.area[1]);
    }

    /// Aplica una posici�n elegida con el ghost del viewport a los drafts X/Y/Z.
    pub(crate) fn set_position(&mut self, position: [f32; 3]) {
        for (draft, value) in self.position.iter_mut().zip(position) {
            draft.force(value);
        }
    }

    /// Fija el plano de suelo detectado por el ghost (altura del punto de impacto).
    pub(crate) fn set_ground_y(&mut self, ground_y: f32) {
        self.ground_y.force(ground_y);
    }

    /// Fija los campos que el kernel ignora para este material al valor del preset
    /// y deja el resto dentro de los l�mites seguros del slider.
    pub(crate) fn pin_inapplicable_fields(&mut self) {
        let preset = preset_values(self.material);
        let mask = field_mask(self.material);
        if !mask.rate {
            self.rate.force(preset.rate);
        }
        if !mask.gravity {
            self.gravity.force(preset.gravity);
        }
        if !mask.drag {
            self.drag.force(preset.drag);
        }
        if !mask.turbulence {
            self.turbulence.force(preset.turbulence);
        }
        if !mask.cohesion {
            self.cohesion.force(preset.cohesion);
        }
        // `ground_y` no se restablece: no tiene slider, lo fija el ghost al
        // colocar el emisor (o viene del snapshot) y debe viajar intacto al motor.
        if !mask.wind {
            self.wind[0].force(preset.wind[0]);
            self.wind[1].force(preset.wind[1]);
        }
        if !mask.ground_collision {
            self.ground_collision = preset.ground_collision;
        }
        if !mask.accumulate {
            self.accumulate = preset.accumulate;
        }
        if !mask.splash {
            self.splash = preset.splash;
        }
        if !mask.cell_size {
            self.cell_size.force(preset.cell_size);
        }
        if !mask.color {
            self.color = preset.color;
        }
        if !mask.light && !mask.fire_light {
            self.intensity.force(preset.intensity);
            self.range.force(preset.range);
            self.cast_shadows = preset.cast_shadows;
        }
        if !mask.fire_light {
            self.light_enabled = preset.light_enabled;
            self.flicker.force(preset.flicker);
        }
        if !mask.viscosity {
            self.viscosity.force(preset.viscosity);
        }
        self.clamp_fields();
    }

    /// Reajusta los drafts a los rangos seguros del material. Cubre snapshots
    /// con valores fuera del rango de los sliders.
    pub(crate) fn clamp_fields(&mut self) {
        let ranges = field_ranges(self.material);
        let clamp = |draft: &mut NumberDraft, range: FieldRange| {
            let Some(value) = draft.parsed() else {
                return;
            };
            let clamped = range.clamp(value);
            if (clamped - value).abs() > 1e-6 {
                draft.force(clamped);
            }
        };
        clamp(&mut self.rate, ranges.rate);
        clamp(&mut self.size, ranges.size);
        clamp(&mut self.life, ranges.life);
        clamp(&mut self.gravity, ranges.gravity);
        clamp(&mut self.drag, ranges.drag);
        clamp(&mut self.turbulence, ranges.turbulence);
        clamp(&mut self.cohesion, ranges.cohesion);
        // `ground_y` no tiene slider: lo fija el raycast del ghost, así que no se
        // recorta a un rango (el suelo puede estar fuera de ±10 m).
        clamp(&mut self.wind[0], ranges.wind);
        clamp(&mut self.wind[1], ranges.wind);
        clamp(&mut self.cell_size, ranges.cell_size);
        clamp(&mut self.viscosity, ranges.viscosity);
        clamp(&mut self.amount, ranges.amount);
        clamp(&mut self.depth, ranges.depth);
        clamp(&mut self.area[0], ranges.area);
        clamp(&mut self.area[1], ranges.area);
        clamp(&mut self.intensity, ranges.intensity);
        clamp(&mut self.range, ranges.range);
        clamp(&mut self.flicker, ranges.flicker);
    }

    /// Valores actuales (lo escrito en los drafts, con respaldo si est�n vac�os),
    /// ya acotados a los rangos seguros del material.
    pub(super) fn values(&self) -> EmitterValues {
        let ranges = field_ranges(self.material);
        let preset = preset_values(self.material);
        let parse = |draft: &NumberDraft, fallback: f32, range: FieldRange| {
            range.clamp(draft.parsed().unwrap_or(fallback))
        };
        EmitterValues {
            enabled: self.enabled,
            position: [
                parse(&self.position[0], 0.0, UNBOUNDED),
                parse(&self.position[1], 0.0, UNBOUNDED),
                parse(&self.position[2], 0.0, UNBOUNDED),
            ],
            rate: parse(&self.rate, 100.0, ranges.rate),
            size: parse(&self.size, 0.3, ranges.size),
            life: parse(&self.life, 3.0, ranges.life),
            gravity: parse(&self.gravity, -9.8, ranges.gravity),
            drag: parse(&self.drag, 0.5, ranges.drag),
            turbulence: parse(&self.turbulence, 0.0, ranges.turbulence),
            cohesion: parse(&self.cohesion, 0.0, ranges.cohesion),
            ground_y: self.ground_y.parsed().unwrap_or(0.0),
            wind: [
                parse(&self.wind[0], 0.0, ranges.wind),
                parse(&self.wind[1], 0.0, ranges.wind),
            ],
            ground_collision: self.ground_collision,
            accumulate: self.accumulate,
            splash: self.splash,
            cell_size: parse(&self.cell_size, 0.5, ranges.cell_size),
            color: [
                self.color[0].clamp(0.0, 1.0),
                self.color[1].clamp(0.0, 1.0),
                self.color[2].clamp(0.0, 1.0),
            ],
            intensity: parse(&self.intensity, preset.intensity, ranges.intensity),
            range: parse(&self.range, preset.range, ranges.range),
            cast_shadows: self.cast_shadows,
            light_enabled: self.light_enabled,
            flicker: parse(&self.flicker, preset.flicker, ranges.flicker),
            viscosity: parse(&self.viscosity, 0.15, ranges.viscosity),
            amount: parse(&self.amount, 1.0, ranges.amount),
            depth: parse(&self.depth, 0.0, ranges.depth),
            area: [
                parse(&self.area[0], 0.0, ranges.area),
                parse(&self.area[1], 0.0, ranges.area),
            ],
        }
    }
}

/// UI row of one saved emitter or water element.
fn row_from_saved(saved: &serde_json::Value) -> Option<EmitterRow> {
    let material = saved.get("material").and_then(serde_json::Value::as_str);
    let material = MATERIAL_OPTIONS
        .iter()
        .find(|(wire, _, _)| Some(*wire) == material)
        .map(|option| option.0)?;
    let get_f = |key: &str, fallback: f32| {
        saved
            .get(key)
            .and_then(serde_json::Value::as_f64)
            .unwrap_or(fallback as f64) as f32
    };
    let get_bool = |key: &str| {
        saved
            .get(key)
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
    };
    let position = saved
        .get("position")
        .and_then(serde_json::Value::as_array)
        .map(|axis| {
            [
                axis.first()
                    .and_then(serde_json::Value::as_f64)
                    .unwrap_or(0.0) as f32,
                axis.get(1)
                    .and_then(serde_json::Value::as_f64)
                    .unwrap_or(0.0) as f32,
                axis.get(2)
                    .and_then(serde_json::Value::as_f64)
                    .unwrap_or(0.0) as f32,
            ]
        })
        .unwrap_or([0.0; 3]);
    let wind = saved
        .get("wind")
        .and_then(serde_json::Value::as_array)
        .map(|axis| {
            [
                axis.first()
                    .and_then(serde_json::Value::as_f64)
                    .unwrap_or(0.0) as f32,
                axis.get(1)
                    .and_then(serde_json::Value::as_f64)
                    .unwrap_or(0.0) as f32,
            ]
        })
        .unwrap_or([0.0, 0.0]);
    let preset = preset_values(material);
    let legacy_fire = material == "fire" && saved.get("light_enabled").is_none();
    let saved_intensity = get_f("intensity", preset.intensity);
    let intensity = if legacy_fire && saved_intensity <= 1.0 {
        preset.intensity
    } else {
        saved_intensity
    };
    let saved_range = get_f("range", preset.range);
    let range = if matches!(material, "fire" | "light") && saved_range <= 0.0 {
        preset.range
    } else {
        saved_range
    };
    let light_enabled = saved
        .get("light_enabled")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(preset.light_enabled);
    let mut cast_shadows = saved
        .get("cast_shadows")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(preset.cast_shadows);
    if legacy_fire {
        cast_shadows = true;
    }
    let mut row = EmitterRow::from_values(&EmitterValues {
        enabled: saved
            .get("enabled")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true),
        position,
        rate: get_f("rate", 100.0),
        size: get_f("size", 0.3),
        life: get_f("life", 3.0),
        gravity: get_f("gravity", -9.8),
        drag: get_f("drag", 0.5),
        turbulence: get_f("turbulence", 0.0),
        cohesion: get_f("cohesion", 0.0),
        ground_y: get_f("ground_y", 0.0),
        wind,
        ground_collision: get_bool("ground_collision"),
        accumulate: get_bool("accumulate"),
        splash: get_bool("splash"),
        cell_size: get_f("cell_size", 0.5),
        color: saved
            .get("color")
            .and_then(serde_json::Value::as_array)
            .and_then(|rgb| {
                let channel = |index| {
                    rgb.get(index)
                        .and_then(serde_json::Value::as_f64)
                        .map(|value| value as f32)
                };
                Some([channel(0)?, channel(1)?, channel(2)?])
            })
            .unwrap_or(preset.color),
        intensity,
        range,
        cast_shadows,
        light_enabled,
        flicker: get_f("flicker", preset.flicker),
        viscosity: get_f("viscosity", preset.viscosity),
        amount: get_f("amount", 1.0),
        depth: saved
            .get("fill_level")
            .and_then(serde_json::Value::as_f64)
            .map_or(0.0, |level| level as f32 - position[1]),
        area: saved
            .get("area")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or([0.0, 0.0]),
    });
    row.id = saved
        .get("id")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0);
    row.material = material;
    row.pin_inapplicable_fields();
    Some(row)
}

#[derive(Default)]
pub struct ParticlesUiState {
    /// Clima activo seg�n la �ltima selecci�n (o snapshot): `None` = ninguno.
    pub(super) weather: Option<&'static str>,
    /// Intensidad 1-10 (densidad: capacidad+tasa en lluvia/nieve, espesor en niebla).
    pub(super) weather_intensity: f32,
    /// Multiplicador de velocidad de ca�da (lluvia/nieve).
    pub(super) weather_fall: f32,
    /// Viento horizontal X (m/s): negativo = hacia la izquierda.
    pub(super) weather_wind: f32,
    /// Emisores de escena creados desde la UI (o restaurados del snapshot).
    pub(crate) emitters: Vec<EmitterRow>,
    pub(super) next_ui_id: u64,
    /// Modal de alta/edici�n abierta: un clon de la fila (o preset nuevo).
    pub(crate) modal: Option<EmitterRow>,
    /// `true` = alta nueva; `false` = edici�n del emisor con ese id.
    pub(crate) modal_is_new: bool,
    /// Borrador confirmado en la modal, esperando a elegir posici�n en el
    /// viewport con el ghost. `Some` mantiene el ghost activo.
    pub(crate) pending_placement: Option<EmitterRow>,
    /// `true` tras confirmar la modal de SOLO selecci�n (alta nueva en 3D):
    /// el ghost coloca el emisor y el click abre la modal de propiedades
    /// (que al confirmar aplica al motor) en vez de crearlo directamente.
    pub(crate) awaiting_config: bool,
    /// `true` cuando la modal abierta es el paso de configuraci�n posterior a
    /// la colocaci�n: al confirmar se env�a el comando al motor directamente
    /// (la posici�n ya la puso el ghost), sin reabrir el ghost.
    pub(crate) modal_configure: bool,
}

impl ParticlesUiState {
    /// Aplica `world.particles` del snapshot del motor (sincronizaci�n al cargar).
    pub(crate) fn apply_snapshot(&mut self, particles: &serde_json::Value) {
        self.emitters.clear();
        self.weather = None;
        self.weather_intensity = 1.0;
        self.weather_fall = 1.0;
        self.weather_wind = 0.0;
        let Some(map) = particles.as_object() else {
            return;
        };
        if let Some(weather) = map.get("weather") {
            let kind = weather.get("kind").and_then(serde_json::Value::as_str);
            let intensity = weather
                .get("intensity")
                .and_then(serde_json::Value::as_f64)
                .unwrap_or(1.0) as f32;
            if let Some(option) = WEATHER_OPTIONS
                .iter()
                .find(|(wire, _, _)| Some(*wire) == kind)
            {
                self.weather = Some(option.0);
            }
            self.weather_intensity = intensity.clamp(1.0, 10.0);
            self.weather_fall = weather
                .get("fall_speed")
                .and_then(serde_json::Value::as_f64)
                .unwrap_or(1.0) as f32;
            self.weather_wind = weather
                .get("wind_x")
                .and_then(serde_json::Value::as_f64)
                .unwrap_or(0.0) as f32;
        }
        if let Some(list) = map.get("emitters").and_then(serde_json::Value::as_array) {
            self.emitters.extend(list.iter().filter_map(row_from_saved));
        }
    }

    /// Upserts or removes the row of an element changed by undo or redo.
    pub(crate) fn apply_restored(&mut self, id: u64, saved: Option<&serde_json::Value>) {
        let row = saved.and_then(row_from_saved);
        match (self.emitters.iter().position(|r| r.id == id), row) {
            (Some(index), Some(row)) => self.emitters[index] = row,
            (Some(index), None) => {
                self.emitters.remove(index);
            }
            (None, Some(row)) => self.emitters.push(row),
            (None, None) => {}
        }
    }

    /// Comando de alta para la fila: emisores GPU o fuente de l�quido
    /// (upsert por id en ambos casos).
    pub(crate) fn emitter_command(&self, row: &EmitterRow) -> serde_json::Value {
        super::config::emitter_command_for(row)
    }

    /// Quita la fila demo del sidebar al �Limpiar escena�.
    pub(crate) fn remove_demo_showcase(&mut self) {
        let is_demo = |row: &EmitterRow| {
            let x = row.position[0].parsed().unwrap_or(0.0);
            let z = row.position[2].parsed().unwrap_or(0.0);
            rai_engine_3d::particles::is_demo_showcase_wire(row.material, [x, 0.0, z], row.id)
        };
        if self.modal.as_ref().is_some_and(is_demo) {
            self.modal = None;
        }
        self.emitters.retain(|row| !is_demo(row));
    }
}

/// Asigna el siguiente id de UI al confirmar una alta nueva (la modal lo invoca).
pub(crate) fn next_ui_id(state: &mut ParticlesUiState) -> u64 {
    // The counter starts over each session: stay above the loaded rows too.
    let offset = state
        .emitters
        .iter()
        .filter_map(|row| row.id.checked_sub(UI_ID_BASE))
        .filter(|offset| *offset < UI_ID_SPAN)
        .map(|offset| offset + 1)
        .fold(state.next_ui_id, u64::max);
    state.next_ui_id = offset + 1;
    UI_ID_BASE + offset
}
