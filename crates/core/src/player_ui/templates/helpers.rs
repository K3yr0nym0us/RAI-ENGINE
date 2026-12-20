pub(super) fn approx_eq(a: f32, b: f32) -> bool {
    (a - b).abs() <= 1e-3
}

/// Número de una clave de slot de plantilla (`belt_1..` / `slot_1..`), si lo es.
pub(super) fn template_slot_number(key: &str, prefix: &str) -> Option<usize> {
    key.strip_prefix(prefix)
        .and_then(|suffix| suffix.parse::<usize>().ok())
}
