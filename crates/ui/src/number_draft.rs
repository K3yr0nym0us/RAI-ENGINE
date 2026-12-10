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
        self.text
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|value| value.is_finite())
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
        let min = if min.is_finite() { min } else { f32::MIN };
        let max = if max.is_finite() { max } else { f32::MAX };
        let (min, max) = if min <= max { (min, max) } else { (max, min) };
        let step = if step.is_finite() && step > 0.0 {
            step
        } else {
            1.0
        };
        let base = self.parsed().unwrap_or(current);
        let base = if base.is_finite() { base } else { 0.0 };
        let signed_step = if direction < 0.0 { -step } else { step };
        (base + signed_step).clamp(min, max)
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

fn format_stepped_value(value: f32) -> String {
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
    fn force_precise_keeps_the_step_decimals() {
        let mut draft = NumberDraft::default();
        draft.force_precise(0.015, 3);
        assert_eq!(draft.text, "0.015");
        assert_eq!(draft.parsed(), Some(0.015));
        draft.force_precise(160.0, 0);
        assert_eq!(draft.text, "160");
    }
}
