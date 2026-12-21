use super::rect::impl_hud_rect;
use crate::player_ui::animation::HudElementAnimation;

/// Barra de vida HUD: fondo completo + relleno según `current_health / max_health`.
///
/// `current_health` es el valor persistido al crear/editar (inicial en play);
/// en play los scripts lo mutan vía `engine.damage_life`/`heal_life`/`set_life`
/// (clamp `0..=max_health` siempre, ver métodos). Sin sistema de muerte:
/// llegar a 0 solo clampea. El diseño (colores/borde/radio/fuente) sigue el
/// patrón del botón: RGBA con el alfa en `color[3]` multiplicado por la
/// transparencia correspondiente (`transparency_background`/`transparency_fill`/
/// `transparency_text`), que se fija a `1.0` al aplicar un color nuevo desde
/// el editor (macro `hud_props`).
#[derive(Clone, Debug)]
pub struct PlayerUiLifeBar {
    pub id: u32,
    /// Clave estable de la barra (informativa; el daño va a la activa).
    pub key: String,
    pub visible: bool,
    /// Script Rhai opcional (`fn on_life_change(key, value, max) { ... }`),
    /// ejecutado al cambiar la vida en play (mismo contexto UI que el botón).
    pub script_rhai: String,
    /// Barra activa de su pantalla (una por pantalla): es la que resuelven
    /// `engine.damage_life`/`heal_life`/`set_life`/`life`, ignorando la clave
    /// que pase el script. Se marca desde la mini-modal (radio).
    pub active: bool,
    /// Vida máxima; saneada al importar/aplicar (`> 0`, si no: 100).
    pub max_health: f32,
    /// Vida actual (inicial persistida); clamp `0..=max_health` siempre.
    pub current_health: f32,
    /// Mostrar el texto `actual/max` centrado sobre la barra.
    pub show_text: bool,
    pub background_color: [f32; 4],
    pub transparency_background: f32,
    /// Color del relleno (fracción actual de la barra).
    pub fill_color: [f32; 4],
    pub transparency_fill: f32,
    pub text_color: [f32; 4],
    pub transparency_text: f32,
    pub border_color: [f32; 4],
    pub border_weight: f32,
    pub round: f32,
    pub font_path: String,
    pub font_name: String,
    /// Px lógicos a 1080p (misma convención que el botón).
    pub font_size: f32,
    pub center_x: f32,
    pub center_y: f32,
    pub width: f32,
    pub height: f32,
    pub source_aspect: f32,
    pub z_index: i32,
    pub locked: bool,
    /// Animación de entrada/salida del elemento.
    pub animation: HudElementAnimation,
    pub animation_duration: f32,
    pub animation_delay: f32,
    pub animation_loop: bool,
    pub exit_animation: HudElementAnimation,
    pub exit_animation_duration: f32,
    pub exit_animation_delay: f32,
    pub exit_animation_loop: bool,
}

/// Vida máxima por defecto de una barra nueva.
pub const DEFAULT_LIFE_MAX_HEALTH: f32 = 100.0;
/// Fondo por defecto (track vacío), mismo tono que el fondo de botón nuevo.
pub const DEFAULT_LIFE_BACKGROUND_COLOR: [f32; 4] = [0.09, 0.10, 0.14, 1.0];
/// Relleno por defecto (verde de vida llena).
pub const DEFAULT_LIFE_FILL_COLOR: [f32; 4] = [0.16, 0.75, 0.35, 1.0];
/// Borde por defecto, mismo azul que el del botón nuevo.
pub const DEFAULT_LIFE_BORDER_COLOR: [f32; 4] = [0.25, 0.52, 0.92, 1.0];

/// Clave canónica de la barra de vida por defecto: es la que usan los
/// ejemplos (`engine.damage_life(50)`) y la consola. Una barra nueva
/// nace con esta clave si está libre en su pantalla; si otra barra ya la
/// ocupa, se cae al fallback autogenerado `life_{id}` para no colisionar.
pub const DEFAULT_LIFE_BAR_KEY: &str = "life";

/// Clave para una barra de vida nueva con `id`: [`DEFAULT_LIFE_BAR_KEY`] si
/// ninguna barra existente en la pantalla la usa; si no, `life_{id}`.
pub fn life_bar_key_for_new(id: u32, existing: &[PlayerUiLifeBar]) -> String {
    if existing.iter().any(|bar| bar.key == DEFAULT_LIFE_BAR_KEY) {
        format!("life_{id}")
    } else {
        DEFAULT_LIFE_BAR_KEY.to_string()
    }
}

/// Migración de la clave autogenerada histórica a la canónica: si ninguna
/// barra usa [`DEFAULT_LIFE_BAR_KEY`] y existe una cuya clave es exactamente
/// `life_<su propio id>` (la huella del alta automática anterior), se renombra
/// a `"life"` y devuelve `true`. Idempotente; no toca claves puestas por el
/// usuario ni renombra si `"life"` ya está ocupada por otra barra. Si el
/// usuario renombra la barra a mano después, su clave manda (esta función ya
/// no la reconoce como autogenerada).
pub fn migrate_default_life_bar_key(bars: &mut [PlayerUiLifeBar]) -> bool {
    if bars.iter().any(|bar| bar.key == DEFAULT_LIFE_BAR_KEY) {
        return false;
    }
    let Some(bar) = bars
        .iter_mut()
        .find(|bar| bar.key == format!("life_{}", bar.id))
    else {
        return false;
    };
    bar.key = DEFAULT_LIFE_BAR_KEY.to_string();
    true
}

/// Clave centinela del readback de scripts para la vida de la barra activa
/// resuelta (`engine.life(...)` la devuelve sea cual sea la clave pasada).
pub const LIFE_BAR_ACTIVE_READBACK_KEY: &str = "\u{0}active_life_bar";

/// Barra activa resuelta de una pantalla: la marcada `active`; si un save
/// editado a mano marca varias, manda la de menor id. `None` si ninguna.
pub fn resolved_active_life_bar(bars: &[PlayerUiLifeBar]) -> Option<&PlayerUiLifeBar> {
    bars.iter()
        .filter(|bar| bar.active)
        .min_by_key(|bar| bar.id)
}

/// Marca una barra como activa (radio): desmarca todas las demás de la
/// pantalla en la misma operación. Devuelve `false` si el id no existe.
pub fn set_active_life_bar(bars: &mut [PlayerUiLifeBar], id: u32) -> bool {
    if !bars.iter().any(|bar| bar.id == id) {
        return false;
    }
    for bar in bars.iter_mut() {
        bar.active = bar.id == id;
    }
    true
}

/// Garantiza exactamente una barra activa en la pantalla: si ninguna lo está,
/// marca la de clave canónica `"life"` si existe, o la de menor id; si hay
/// varias marcadas (save a mano), deja solo la de menor id activa. Devuelve
/// `true` si cambió algo. Idempotente.
pub fn ensure_active_life_bar(bars: &mut [PlayerUiLifeBar]) -> bool {
    if bars.is_empty() {
        return false;
    }
    let marked: Vec<u32> = bars
        .iter()
        .filter(|bar| bar.active)
        .map(|bar| bar.id)
        .collect();
    if marked.len() == 1 {
        return false;
    }
    if marked.len() > 1 {
        let keep = *marked.iter().min().expect("hay marcadas");
        return set_active_life_bar(bars, keep);
    }
    let target_id = bars
        .iter()
        .find(|bar| bar.key == DEFAULT_LIFE_BAR_KEY)
        .map(|bar| bar.id)
        .or_else(|| bars.iter().map(|bar| bar.id).min())
        .expect("lista no vacía");
    set_active_life_bar(bars, target_id)
}

/// Sanea un máximo de salud: finito y `> 0` se conserva; cualquier otro
/// valor (≤ 0 o no finito) cae al máximo por defecto.
pub fn sanitized_life_max_health(max_health: f32) -> f32 {
    if max_health.is_finite() && max_health > 0.0 {
        max_health
    } else {
        DEFAULT_LIFE_MAX_HEALTH
    }
}

/// Clamp de la vida actual al rango vivo `0..=max` (máximo ya saneado).
pub fn clamped_life_current_health(current_health: f32, max_health: f32) -> f32 {
    let max = sanitized_life_max_health(max_health);
    if current_health.is_finite() {
        current_health.clamp(0.0, max)
    } else {
        0.0
    }
}

/// Formatea un monto de vida: sin decimales cuando es entero
/// (`75` → `"75"`, `75.5` → `"75.5"`).
pub fn format_life_value(value: f32) -> String {
    if value.is_finite() && value.fract() == 0.0 && value.abs() < 1.0e15 {
        format!("{}", value.round() as i64)
    } else {
        format!("{value}")
    }
}

impl PlayerUiLifeBar {
    pub fn sync_height_for_viewport(&mut self, viewport_w: f32, viewport_h: f32) {
        super::rect::sync_height_for_viewport(
            &mut self.height,
            self.width,
            self.source_aspect,
            viewport_w,
            viewport_h,
        );
    }

    /// Sanea `max_health` (> 0) y clampea `current_health` a `0..=max`.
    /// Se aplica al importar desde save y al editar/aplicar props.
    pub fn sanitize_health(&mut self) {
        self.max_health = sanitized_life_max_health(self.max_health);
        self.current_health = clamped_life_current_health(self.current_health, self.max_health);
    }

    /// Fracción de barra `current/max` en `0.0..=1.0` (0 si el máximo no es válido).
    pub fn fraction(&self) -> f32 {
        let max = sanitized_life_max_health(self.max_health);
        clamped_life_current_health(self.current_health, max) / max
    }

    /// Aplica daño (monto ≤ 0 o no finito = sin efecto) y devuelve la vida actual.
    pub fn damage(&mut self, amount: f32) -> f32 {
        let amount = if amount.is_finite() {
            amount.max(0.0)
        } else {
            0.0
        };
        self.set_current_health(self.current_health - amount)
    }

    /// Aplica curación (monto ≤ 0 o no finito = sin efecto) y devuelve la vida actual.
    pub fn heal(&mut self, amount: f32) -> f32 {
        let amount = if amount.is_finite() {
            amount.max(0.0)
        } else {
            0.0
        };
        self.set_current_health(self.current_health + amount)
    }

    /// Fija la vida actual con clamp `0..=max` y devuelve el valor aplicado.
    pub fn set_current_health(&mut self, value: f32) -> f32 {
        self.max_health = sanitized_life_max_health(self.max_health);
        self.current_health = clamped_life_current_health(value, self.max_health);
        self.current_health
    }

    /// Texto numérico centrado `actual/max` (enteros sin decimales cuando aplica).
    pub fn display_text(&self) -> String {
        format!(
            "{}/{}",
            format_life_value(self.current_health),
            format_life_value(sanitized_life_max_health(self.max_health))
        )
    }
}

impl_hud_rect!(PlayerUiLifeBar);
