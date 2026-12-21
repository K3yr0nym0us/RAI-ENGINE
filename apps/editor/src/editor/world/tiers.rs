#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextureTier {
    Low,
    Medium,
    High,
    Ultra,
}

impl TextureTier {
    pub const ALL: [Self; 4] = [Self::Low, Self::Medium, Self::High, Self::Ultra];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Ultra => "ultra",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value.trim().to_lowercase().as_str() {
            "medium" | "medio" => Self::Medium,
            "high" | "alto" => Self::High,
            "ultra" => Self::Ultra,
            // Ausente o ilegible: se arranca en el tier más bajo.
            _ => Self::Low,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReflectionTier {
    Off,
    Low,
    Medium,
    High,
    Ultra,
}

impl ReflectionTier {
    /// Tiers de la fila de botones: el on/off lo manda el switch, no un botón Off.
    pub const SELECTABLE: [Self; 4] = [Self::Low, Self::Medium, Self::High, Self::Ultra];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Ultra => "ultra",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value.trim().to_lowercase().as_str() {
            "low" => Self::Low,
            "medium" | "medio" => Self::Medium,
            "high" => Self::High,
            "ultra" => Self::Ultra,
            _ => Self::Off,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShadowTier {
    Off,
    Low,
    Medium,
    High,
    Ultra,
}

impl ShadowTier {
    pub const ALL: [Self; 5] = [Self::Off, Self::Low, Self::Medium, Self::High, Self::Ultra];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Ultra => "ultra",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value.trim().to_lowercase().as_str() {
            "off" | "apagado" => Self::Off,
            "medium" | "medio" => Self::Medium,
            "high" | "alto" => Self::High,
            "ultra" => Self::Ultra,
            _ => Self::Low,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MsaaTier {
    Low,
    Medium,
    High,
    Ultra,
}

impl MsaaTier {
    pub const ALL: [Self; 4] = [Self::Low, Self::Medium, Self::High, Self::Ultra];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Ultra => "ultra",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value.trim().to_lowercase().as_str() {
            "medium" | "medio" => Self::Medium,
            "high" | "alto" => Self::High,
            "ultra" => Self::Ultra,
            _ => Self::Low,
        }
    }

    /// Muestras que pide el tier antes del clamp del adaptador.
    pub fn desired_sample_count(self) -> u32 {
        match self {
            Self::Low => 1,
            Self::Medium => 2,
            Self::High => 4,
            Self::Ultra => 8,
        }
    }
}

/// Nivel de SSAA (supersampling) del editor. Mismas muestras lógicas que MSAA (1/2/4/8), pero
/// la escala lineal de render es `sqrt(muestras)` (1×, √2×, 2×, √8×).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SsaaTier {
    Low,
    Medium,
    High,
    Ultra,
}

impl SsaaTier {
    pub const ALL: [Self; 4] = [Self::Low, Self::Medium, Self::High, Self::Ultra];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Ultra => "ultra",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value.trim().to_lowercase().as_str() {
            "medium" | "medio" => Self::Medium,
            "high" | "alto" => Self::High,
            "ultra" => Self::Ultra,
            _ => Self::Low,
        }
    }

    /// Muestras lógicas pedidas por el tier antes del clamp del adaptador.
    pub fn desired_samples(self) -> u32 {
        match self {
            Self::Low => 1,
            Self::Medium => 2,
            Self::High => 4,
            Self::Ultra => 8,
        }
    }

    /// Escala lineal de supersampling derivada de las muestras lógicas.
    pub fn desired_scale(self) -> f32 {
        (self.desired_samples() as f32).sqrt()
    }
}

/// Vistas de depuración de reflejos (mismas claves que el motor).
pub const REFLECTION_DEBUG_VIEWS: [(&str, &str); 13] = [
    ("final", "Final"),
    ("ssr_debug", "SSR debug"),
    ("rt_debug", "RT debug"),
    ("ssr_miss_green", "SSR miss (verde)"),
    ("ssr_exit_reason", "SSR motivo de salida"),
    ("ssr_vector_rgb", "SSR vector RGB"),
    ("ssr_hit_class", "SSR clase de impacto"),
    ("ssr_path_px", "SSR recorrido (px)"),
    ("ssr_march_refl_dir", "SSR dirección reflejada"),
    ("ssr_hit_uv", "SSR UV de impacto"),
    ("ssr_hit_sample_color", "SSR color muestreado"),
    ("ssr_proj_depth_delta", "SSR delta de profundidad"),
    ("ssr_ray_overlay", "SSR overlay de rayos"),
];

pub fn normalize_debug_view(value: &str) -> &'static str {
    let value = value.trim().to_lowercase();
    REFLECTION_DEBUG_VIEWS
        .iter()
        .map(|(key, _)| *key)
        .find(|key| *key == value)
        .unwrap_or("final")
}
