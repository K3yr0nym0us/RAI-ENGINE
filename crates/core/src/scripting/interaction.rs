//! Estado de interacción compartido entre el motor 3D y los scripts Rhai.
//!
//! El motor lo actualiza cada frame en play (objetivo bajo la mira, distancia y
//! flanco de pulsación) y los scripts lo leen a través de la API `engine.*`.

/// Estado de la interacción en play.
#[derive(Debug, Clone, Default)]
pub struct InteractionState {
    /// Entidad interactuable actualmente bajo la mira (`None` si no hay).
    pub target: Option<u32>,
    /// Entidad que interactúa (jugador), si hay una.
    pub actor: Option<u32>,
    /// `true` solo el frame en que se pulsa la tecla de interacción.
    pub pressed: bool,
    /// Distancia en metros hasta el objetivo (0 si no hay).
    pub distance: f32,
}

/// A projectile impact, passed to `on_projectile_hit`.
#[derive(Debug, Clone, Copy)]
pub struct ProjectileImpact {
    pub projectile_id: u32,
    pub template_id: u32,
    pub shooter_id: Option<u32>,
    pub target_id: Option<u32>,
    pub position: [f32; 3],
    pub bounced: bool,
}

impl ProjectileImpact {
    pub(super) fn to_map(self) -> rhai::Map {
        let int = |id: u32| rhai::Dynamic::from(rhai::INT::from(id));
        let mut map = rhai::Map::new();
        map.insert("id".into(), int(self.projectile_id));
        map.insert("template_id".into(), int(self.template_id));
        map.insert(
            "shooter_id".into(),
            self.shooter_id
                .map_or_else(|| (-1 as rhai::INT).into(), int),
        );
        for (key, value) in ["x", "y", "z"].into_iter().zip(self.position) {
            map.insert(key.into(), rhai::Dynamic::from(f64::from(value)));
        }
        map.insert("bounced".into(), self.bounced.into());
        map
    }
}
