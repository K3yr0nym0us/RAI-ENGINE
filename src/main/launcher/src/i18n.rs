//! Launcher strings (English source, Spanish translation).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Locale {
    En,
    Es,
}

impl Locale {
    pub fn parse(value: &str) -> Self {
        if value.trim().eq_ignore_ascii_case("es") {
            Self::Es
        } else {
            Self::En
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Es => "es",
        }
    }

    pub const fn toggle(self) -> Self {
        match self {
            Self::En => Self::Es,
            Self::Es => Self::En,
        }
    }
}

/// Footer caption.
pub const FOOTER_TEXT: &str = "Rust · Vulkan";

pub const fn select_project_title(locale: Locale) -> &'static str {
    match locale {
        Locale::En => "SELECT PROJECT TYPE",
        Locale::Es => "SELECCIONA EL TIPO DE PROYECTO",
    }
}

pub const fn open_badge(locale: Locale) -> &'static str {
    match locale {
        Locale::En => "OPEN",
        Locale::Es => "ABRIR",
    }
}

pub const fn open_title(locale: Locale) -> &'static str {
    match locale {
        Locale::En => "Existing project",
        Locale::Es => "Proyecto existente",
    }
}

pub const fn open_description(locale: Locale) -> &'static str {
    match locale {
        Locale::En => "Load a previously saved project from a .save file.",
        Locale::Es => "Carga un proyecto guardado anteriormente desde un archivo .save.",
    }
}

pub const fn two_d_title(locale: Locale) -> &'static str {
    match locale {
        Locale::En => "2D Project",
        Locale::Es => "Proyecto 2D",
    }
}

pub const fn two_d_description(locale: Locale) -> &'static str {
    match locale {
        Locale::En => {
            "Sprites, tilemaps and flat physics. Ideal for platformer, top-down or puzzle games."
        }
        Locale::Es => {
            "Sprites, tilemaps y física plana. Ideal para juegos plataformer, top-down o puzzle."
        }
    }
}

pub const fn three_d_title(locale: Locale) -> &'static str {
    match locale {
        Locale::En => "3D Project",
        Locale::Es => "Proyecto 3D",
    }
}

pub const fn three_d_description(locale: Locale) -> &'static str {
    match locale {
        Locale::En => {
            "Full engine with meshes, lights, shadows and 3D physics using Vulkan + Rapier."
        }
        Locale::Es => {
            "Motor completo con mallas, luces, sombras y física 3D usando Vulkan + Rapier."
        }
    }
}

/// Code shown on the toggle: the language the user can switch to.
pub const fn toggle_label(locale: Locale) -> &'static str {
    match locale {
        Locale::En => "ES",
        Locale::Es => "EN",
    }
}

pub const fn toggle_tooltip(locale: Locale) -> &'static str {
    match locale {
        Locale::En => "Switch to Spanish",
        Locale::Es => "Cambiar a inglés",
    }
}

pub const fn open_dialog_title(locale: Locale) -> &'static str {
    match locale {
        Locale::En => "Open project",
        Locale::Es => "Abrir proyecto",
    }
}

pub const fn update_checking(locale: Locale) -> &'static str {
    match locale {
        Locale::En => "Checking for updates…",
        Locale::Es => "Buscando actualizaciones…",
    }
}

pub fn update_downloading(locale: Locale, percent: u8) -> String {
    match locale {
        Locale::En => format!("Downloading update… {percent}%"),
        Locale::Es => format!("Descargando actualización… {percent}%"),
    }
}

pub fn update_ready(locale: Locale, version: &str) -> String {
    match locale {
        Locale::En => format!("Restart to update to v{version}"),
        Locale::Es => format!("Reiniciar para actualizar a v{version}"),
    }
}

pub const fn update_failed(locale: Locale) -> &'static str {
    match locale {
        Locale::En => "Could not download the update",
        Locale::Es => "No se pudo descargar la actualización",
    }
}

pub const fn update_restart_tooltip(locale: Locale) -> &'static str {
    match locale {
        Locale::En => "Applies the downloaded update and restarts RER-ENGINE.",
        Locale::Es => "Aplica la actualización descargada y reinicia RER-ENGINE.",
    }
}

pub const fn update_failed_tooltip(locale: Locale) -> &'static str {
    match locale {
        Locale::En => "The launcher will retry automatically in a few minutes.",
        Locale::Es => "El launcher volverá a intentarlo automáticamente en unos minutos.",
    }
}

#[cfg(test)]
mod tests {
    use super::Locale;

    #[test]
    fn parses_supported_locales() {
        assert_eq!(Locale::parse("es"), Locale::Es);
        assert_eq!(Locale::parse("ES"), Locale::Es);
        assert_eq!(Locale::parse("en"), Locale::En);
        assert_eq!(Locale::parse("fr"), Locale::En);
        assert_eq!(Locale::parse(""), Locale::En);
    }

    #[test]
    fn toggle_switches_between_both_locales() {
        assert_eq!(Locale::En.toggle(), Locale::Es);
        assert_eq!(Locale::Es.toggle(), Locale::En);
    }

    #[test]
    fn footer_mentions_only_rust_and_vulkan() {
        assert_eq!(super::FOOTER_TEXT, "Rust · Vulkan");
    }
}
