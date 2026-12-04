//! Launcher strings (English source, Spanish translation), taken from the React
//! launcher catalog.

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

/// Footer caption. Single edit point for the future Electron-free launcher.
pub const FOOTER_TEXT: &str = "Rust · Electron · Vulkan";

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
}
