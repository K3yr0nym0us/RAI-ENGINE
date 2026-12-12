//! Borrador de un campo numérico sincronizado con el valor del motor.
//!
//! El texto solo se reescribe cuando el valor externo cambia, para no borrar lo
//! que el usuario está escribiendo.

#[derive(Clone, Debug, Default)]
pub struct NumberDraft {
    pub text: String,
    last_value: f32,
}

impl NumberDraft {
    pub fn sync(&mut self, value: f32) {
        if self.text.is_empty() || (self.last_value - value).abs() > 0.0001 {
            self.text = format_number(value);
            self.last_value = value;
        }
    }

    pub fn parsed(&self) -> Option<f32> {
        parse_number_text(&self.text)
    }

    /// Último valor sincronizado/confirmado (el que `sync` cree vigente).
    /// Sirve como valor externo a un stepper cuando el texto se edita
    /// directamente (p. ej. el `text` de este draft a través de
    /// `axis_number_input`): teclear no lo mueve, solo `sync`/`force`/step.
    pub fn synced_value(&self) -> f32 {
        self.last_value
    }

    /// Marca `value` como último sincronizado sin reescribir el texto.
    /// Lo usa el núcleo del stepper tras escribir el texto con su propia
    /// precisión (paso/clampeo), para que el siguiente `sync` no lo pise
    /// con `format_number`.
    pub fn adopt_committed(&mut self, value: f32) {
        self.last_value = value;
    }

    /// Reescribe el texto aunque el usuario estuviera editando (campos bloqueados).
    pub fn force(&mut self, value: f32) {
        self.text = format_number(value);
        self.last_value = value;
    }

    /// Reescribe con los decimales exactos del paso de un slider (0.005 → «0.010»).
    pub fn force_precise(&mut self, value: f32, decimals: usize) {
        self.text = format!("{value:.decimals$}");
        self.last_value = value;
    }

    /// Valor al dar un paso desde lo tecleado (o desde `current` si el texto
    /// no parsea), clampado a `[min, max]`. `direction` solo importa el signo.
    /// Con el texto inválido cae a `current` para no inventar un valor.
    pub fn stepped(&self, current: f32, step: f32, min: f32, max: f32, direction: f32) -> f32 {
        stepped_from_text(&self.text, current, step, min, max, direction)
    }

    /// Da un paso y lo deja escrito con la precisión del paso (0.015, no
    /// «0.01» de `format_number`), para que clics repetidos no se estanquen.
    /// Devuelve el valor aplicado.
    pub fn step_by(&mut self, current: f32, step: f32, min: f32, max: f32, direction: f32) -> f32 {
        let next = self.stepped(current, step, min, max, direction);
        self.text = format_stepped_value(next);
        self.last_value = next;
        next
    }
}

/// Parsea el texto de un campo numérico: `None` si no es un `f32` finito.
pub(crate) fn parse_number_text(text: &str) -> Option<f32> {
    text.trim()
        .parse::<f32>()
        .ok()
        .filter(|value| value.is_finite())
}

/// Valor tras un paso desde el texto (o desde `current` si el texto no
/// parsea), clampado a `[min, max]`, con la normalización de rango/paso del
/// stepper. Núcleo puro compartido por `NumberDraft::stepped` y por el
/// núcleo de pintado de `number_input_stepper`/`axis_number_input`.
pub(crate) fn stepped_from_text(
    text: &str,
    current: f32,
    step: f32,
    min: f32,
    max: f32,
    direction: f32,
) -> f32 {
    let min = if min.is_finite() { min } else { f32::MIN };
    let max = if max.is_finite() { max } else { f32::MAX };
    let (min, max) = if min <= max { (min, max) } else { (max, min) };
    let step = if step.is_finite() && step > 0.0 {
        step
    } else {
        1.0
    };
    let base = parse_number_text(text).unwrap_or(current);
    let base = if base.is_finite() { base } else { 0.0 };
    let signed_step = if direction < 0.0 { -step } else { step };
    (base + signed_step).clamp(min, max)
}

pub(crate) fn format_stepped_value(value: f32) -> String {
    if (value - value.round()).abs() < 0.0001 {
        return format_number(value);
    }
    let trimmed = format!("{value:.6}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_string();
    if trimmed == "-0" {
        "0".to_string()
    } else {
        trimmed
    }
}

pub fn format_number(value: f32) -> String {
    if (value - value.round()).abs() < 0.0001 {
        format!("{value:.0}")
    } else {
        format!("{value:.2}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_does_not_overwrite_an_edit() {
        let mut draft = NumberDraft::default();
        draft.sync(50.0);
        assert_eq!(draft.text, "50");
        draft.text = "12.5".to_string();
        draft.sync(50.0);
        assert_eq!(draft.text, "12.5");
        draft.sync(60.0);
        assert_eq!(draft.text, "60");
    }

    #[test]
    fn format_keeps_integers_clean() {
        assert_eq!(format_number(50.0), "50");
        assert_eq!(format_number(0.25), "0.25");
    }

    #[test]
    fn force_overwrites_an_edit() {
        let mut draft = NumberDraft::default();
        draft.sync(50.0);
        draft.text = "12.5".to_string();
        draft.force(0.0);
        assert_eq!(draft.text, "0");
        assert_eq!(draft.parsed(), Some(0.0));
    }

    #[test]
    fn stepped_adds_a_step_from_the_typed_text_and_clamps() {
        let mut draft = NumberDraft::default();
        draft.sync(5.0);
        assert_eq!(draft.stepped(5.0, 1.0, 0.0, 10.0, 1.0), 6.0);
        assert_eq!(draft.stepped(5.0, 1.0, 0.0, 10.0, -1.0), 4.0);
        draft.text = "12.5".to_string();
        assert_eq!(draft.stepped(5.0, 1.0, 0.0, 100.0, 1.0), 13.5);
        draft.text = "10".to_string();
        assert_eq!(draft.stepped(10.0, 1.0, 0.0, 10.0, 1.0), 10.0);
        draft.text = "0".to_string();
        assert_eq!(draft.stepped(0.0, 1.0, 0.0, 10.0, -1.0), 0.0);
    }

    #[test]
    fn stepped_falls_back_to_current_on_invalid_text() {
        let draft = NumberDraft {
            text: "abc".to_string(),
            ..NumberDraft::default()
        };
        assert_eq!(draft.stepped(50.0, 1.0, 0.0, 100.0, 1.0), 51.0);
        assert_eq!(draft.stepped(50.0, 0.0, 0.0, 100.0, -1.0), 49.0);
    }

    #[test]
    fn step_by_keeps_fractional_step_precision() {
        let mut draft = NumberDraft::default();
        draft.sync(0.01);
        let next = draft.step_by(0.01, 0.005, 0.0, 1.0, 1.0);
        assert!((next - 0.015).abs() < 1e-6);
        assert_eq!(draft.text, "0.015");
        let next = draft.step_by(next, 0.005, 0.0, 1.0, 1.0);
        assert!((next - 0.02).abs() < 1e-6);
        assert_eq!(draft.text, "0.02");
    }

    #[test]
    fn stepped_from_text_normalizes_range_and_step() {
        // Rango invertido y paso inválido: misma normalización que el stepper.
        assert_eq!(stepped_from_text("abc", 50.0, 0.0, 100.0, 0.0, 1.0), 51.0);
        assert_eq!(stepped_from_text("10", 0.0, 1.0, 10.0, 0.0, 1.0), 10.0);
        assert_eq!(stepped_from_text("-1", 0.0, 0.1, -1.0, 1.0, -1.0), -1.0);
        assert_eq!(parse_number_text(" 2.5 "), Some(2.5));
        assert_eq!(parse_number_text("NaN"), None);
        assert_eq!(parse_number_text(""), None);
    }

    #[test]
    fn adopt_committed_keeps_text_and_marks_synced() {
        let mut draft = NumberDraft::default();
        draft.sync(5.0);
        draft.text = "5.15".to_string();
        draft.adopt_committed(5.15);
        assert_eq!(draft.synced_value(), 5.15);
        // El siguiente sync con el valor adoptado no pisa el texto del paso…
        draft.sync(5.15);
        assert_eq!(draft.text, "5.15");
        // …pero un valor externo distinto sí.
        draft.sync(6.0);
        assert_eq!(draft.text, "6");
        assert_eq!(draft.synced_value(), 6.0);
    }

    #[test]
    fn force_precise_keeps_the_step_decimals() {
        let mut draft = NumberDraft::default();
        draft.force_precise(0.015, 3);
        assert_eq!(draft.text, "0.015");
        assert_eq!(draft.parsed(), Some(0.015));
        draft.force_precise(160.0, 0);
        assert_eq!(draft.text, "160");
    }
}
