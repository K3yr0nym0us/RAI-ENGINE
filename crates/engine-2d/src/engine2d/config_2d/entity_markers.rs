#[derive(Debug, Clone)]
pub struct ScenarioMarker {
    pub img_width: u32,
    pub img_height: u32,
    /// Altura base en unidades de mundo (user_scale = 1.0).
    pub base_world_h: f32,
    /// Ruta del PNG original, necesaria para duplicar la entidad.
    pub path: String,
}

/// Marca una entidad como personaje PNG en una escena 2D.
#[derive(Debug, Clone)]
pub struct CharacterMarker {
    pub img_width: u32,
    pub img_height: u32,
    /// Altura base en unidades de mundo (user_scale = 1.0).
    pub base_world_h: f32,
    /// Bounds opacos del PNG original, usados como collider de arranque.
    pub tight_bounds: Option<[u32; 4]>,
    /// Ruta del PNG original, necesaria para duplicar la entidad.
    pub path: String,
}

/// Marca una entidad como plantilla de proyectil PNG en una escena 2D.
#[derive(Debug, Clone)]
pub struct ProjectileMarker {
    pub img_width: u32,
    pub img_height: u32,
    pub path: String,
}

// ── Herramientas de dibujo ─────────────────────────────────────────────────

/// Estado de la herramienta activa de dibujo (solo en modo 2D).
#[derive(Debug, Default)]
pub enum ActiveTool {
    #[default]
    None,
    DrawCollider {
        points_world: Vec<[f32; 2]>,
        cursor_world: Option<[f32; 2]>,
    },
    DrawExecutionArea {
        points_world: Vec<[f32; 2]>,
        cursor_world: Option<[f32; 2]>,
    },
    QuickBuildPlace {
        cursor_world: Option<[f32; 2]>,
    },
}

impl ActiveTool {
    pub fn is_active(&self) -> bool {
        !matches!(self, ActiveTool::None)
    }
}

/// Marca una entidad ECS como colisionador creado con la herramienta de dibujo.
#[derive(Debug, Clone)]
pub struct ColliderMarker {}

/// Marca una entidad ECS como área de ejecución (trigger sin física).
#[derive(Debug, Clone)]
pub struct ExecutionAreaMarker {}
