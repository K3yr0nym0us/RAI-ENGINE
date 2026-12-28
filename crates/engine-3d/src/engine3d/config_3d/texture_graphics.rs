//! Nivel gráfico global de texturas (modelos GLB, `.raiasset`, terreno del
//! worldgen y cualquier otra textura del motor). La distancia la cubren los mips.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum TextureGraphicsTier {
    #[default]
    Low,
    Medium,
    High,
    Ultra,
}

/// Tier con el que arranca el motor sin ajuste guardado: siempre el más bajo.
/// Subirlo es una decisión manual del usuario.
pub const DEFAULT_TEXTURE_GRAPHICS_TIER: TextureGraphicsTier = TextureGraphicsTier::Low;

impl TextureGraphicsTier {
    pub fn from_wire(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "low" | "bajo" => Some(Self::Low),
            "medium" | "medio" => Some(Self::Medium),
            "high" | "alto" => Some(Self::High),
            "ultra" => Some(Self::Ultra),
            _ => None,
        }
    }

    pub fn wire(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Ultra => "ultra",
        }
    }

    pub fn max_dimension(self) -> u32 {
        match self {
            Self::Low => 512,
            Self::Medium => 1024,
            Self::High => 2048,
            Self::Ultra => 4096,
        }
    }
}

/// Elige la variante embebida más cercana al tope: mayor resolución ≤ cap, o la menor disponible si todas superan cap.
pub fn pick_image_index_for_cap(variants: &[(u32, u32, u32)], cap_px: u32) -> Option<u32> {
    if variants.is_empty() {
        return None;
    }
    let cap = u64::from(cap_px.max(1));
    let mut best_under: Option<(u32, u64)> = None;
    let mut best_over: Option<(u64, u32)> = None;
    for &(idx, w, h) in variants {
        let max_dim = u64::from(w.max(h));
        let area = u64::from(w) * u64::from(h);
        if max_dim <= cap {
            if best_under.is_none_or(|(_, a)| area > a) {
                best_under = Some((idx, area));
            }
        } else if best_over.is_none_or(|(md, _)| max_dim < md) {
            best_over = Some((max_dim, idx));
        } else if best_over.is_some_and(|(md, _)| max_dim == md)
            && let Some((_, prev_idx)) = best_over
        {
            let prev_area = variants
                .iter()
                .find(|(i, _, _)| *i == prev_idx)
                .map(|(_, w, h)| u64::from(*w) * u64::from(*h))
                .unwrap_or(u64::MAX);
            if area < prev_area {
                best_over = Some((max_dim, idx));
            }
        }
    }
    best_under
        .map(|(i, _)| i)
        .or_else(|| best_over.map(|(_, i)| i))
}
