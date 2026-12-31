//! Logs compactos del motor: `[módulo] mensaje`.
//!
//! Sin editor se escriben en stderr y se filtran al emitir por capa/nivel.
//! El editor instala un `set_sink` y entonces se captura **todo** el historial:
//! el filtro dinámico (`3D`, `Vulkan`, `Assets`, nivel `Info/Debug/Trace`, …) se
//! aplica al pintar la consola, de modo que marcar o desmarcar un check vuelve
//! a mostrar u ocultar líneas ya emitidas. Los errores nunca se silencian; los
//! avisos respetan su capa para poder silenciar, p. ej., la validación de Vulkan.
//!
//! Para el motor sin editor se puede fijar el filtro inicial con
//! `RAI_LOG_LAYERS` (p. ej. `engine,world3d,physics` o `all`).

use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, Once};

use log::{Level, LevelFilter, Log, Metadata, Record};

/// Capas que el editor puede activar o desactivar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum LogLayer {
    /// Arranque, parada y errores del motor.
    Engine = 0,
    /// Escenas, entidades y acciones del editor.
    Editor = 1,
    /// Carga de proyecto/escena.
    Loading = 2,
    /// Render, modelos, luces y ajustes 3D.
    World3d = 3,
    /// Sprites, fondos, cámara y dibujo 2D.
    World2d = 4,
    /// Cuerpos, colisiones y triggers.
    Physics = 5,
    /// Logs de plugins: generación de mundo y plugins instalados.
    Plugins = 6,
    /// Carga de assets y listas internas (ruidoso).
    Assets = 7,
    /// Métricas, selección, play y eventos internos (ruidoso).
    Runtime = 8,
    /// Vulkan: validación, adaptador, pipelines y asignaciones (ruidoso).
    Vulkan = 9,
    /// Pulsaciones de teclado en modo juego (`on_press`/`on_keep`, muy ruidoso).
    PlayKeys = 10,
}

impl LogLayer {
    pub const ALL: [Self; 11] = [
        Self::Engine,
        Self::Editor,
        Self::Loading,
        Self::World3d,
        Self::World2d,
        Self::Physics,
        Self::Assets,
        Self::Runtime,
        Self::Vulkan,
        Self::Plugins,
        Self::PlayKeys,
    ];

    #[must_use]
    pub const fn bit(self) -> u32 {
        1 << self as u8
    }

    /// Clave estable para `RAI_LOG_LAYERS`.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Engine => "engine",
            Self::Editor => "editor",
            Self::Loading => "loading",
            Self::World3d => "3d",
            Self::World2d => "2d",
            Self::Physics => "physics",
            Self::Plugins => "plugins",
            Self::Assets => "assets",
            Self::Runtime => "runtime",
            Self::Vulkan => "vulkan",
            Self::PlayKeys => "play_keys",
        }
    }

    /// Etiqueta corta con la que la consola prefija las líneas de esta capa.
    #[must_use]
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Engine => "Motor",
            Self::Editor => "Editor",
            Self::Loading => "Carga",
            Self::World3d => "3D",
            Self::World2d => "2D",
            Self::Physics => "Física",
            Self::Plugins => "Plugins",
            Self::Assets => "Assets",
            Self::Runtime => "Runtime",
            Self::Vulkan => "Vulkan",
            Self::PlayKeys => "Teclas",
        }
    }

    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        match key.trim().to_ascii_lowercase().as_str() {
            "engine" | "motor" => Some(Self::Engine),
            "editor" => Some(Self::Editor),
            "loading" | "carga" => Some(Self::Loading),
            "3d" | "world3d" | "engine3d" => Some(Self::World3d),
            "2d" | "world2d" | "engine2d" => Some(Self::World2d),
            "physics" | "fisica" | "física" => Some(Self::Physics),
            "plugins" | "plugin" | "worldgen" | "world-gen" => Some(Self::Plugins),
            "assets" => Some(Self::Assets),
            "runtime" | "ruido" => Some(Self::Runtime),
            "vulkan" | "gpu" => Some(Self::Vulkan),
            "play_keys" | "teclas" => Some(Self::PlayKeys),
            _ => None,
        }
    }
}

/// Nivel máximo de detalle que llega a la consola.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum LogVerbosity {
    /// Info, avisos y errores.
    #[default]
    Info = 0,
    /// Añade `debug!`.
    Debug = 1,
    /// Añade `trace!` (máxima verbosidad).
    Trace = 2,
}

impl LogVerbosity {
    /// Clave estable para persistencia y combo de la consola.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Debug => "debug",
            Self::Trace => "trace",
        }
    }

    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        match key.trim().to_ascii_lowercase().as_str() {
            "info" => Some(Self::Info),
            "debug" => Some(Self::Debug),
            "trace" => Some(Self::Trace),
            _ => None,
        }
    }

    /// Nivel más verboso que se muestra.
    #[must_use]
    pub const fn max_level(self) -> Level {
        match self {
            Self::Info => Level::Info,
            Self::Debug => Level::Debug,
            Self::Trace => Level::Trace,
        }
    }
}

/// Máscara de capas activas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LogLayers(u32);

impl LogLayers {
    const ALL_MASK: u32 = (1 << LogLayer::ALL.len()) - 1;
    /// Arranque por defecto: núcleo, editor, carga y escena activa.
    /// Física, plugins, recursos, debug y Vulkan arrancan apagados.
    pub const DEFAULT_MASK: u32 = LogLayer::Engine.bit()
        | LogLayer::Editor.bit()
        | LogLayer::Loading.bit()
        | LogLayer::World3d.bit()
        | LogLayer::World2d.bit();

    #[must_use]
    pub const fn none() -> Self {
        Self(0)
    }

    #[must_use]
    pub const fn all() -> Self {
        Self(Self::ALL_MASK)
    }

    #[must_use]
    pub const fn mask(self) -> u32 {
        self.0
    }

    #[must_use]
    pub const fn contains(self, layer: LogLayer) -> bool {
        self.0 & layer.bit() != 0
    }

    pub fn set(&mut self, layer: LogLayer, enabled: bool) {
        if enabled {
            self.0 |= layer.bit();
        } else {
            self.0 &= !layer.bit();
        }
    }

    #[must_use]
    pub fn with(mut self, layer: LogLayer, enabled: bool) -> Self {
        self.set(layer, enabled);
        self
    }

    /// `all`, `none`, o lista separada por comas (`3d,physics,plugins`).
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        let mut layers = Self::none();
        let mut recognized = false;
        for token in value.split(',') {
            let token = token.trim();
            if token.is_empty() {
                continue;
            }
            match token.to_ascii_lowercase().as_str() {
                "all" | "*" => return Some(Self::all()),
                "none" | "off" => return Some(Self::none()),
                _ => {
                    if let Some(layer) = LogLayer::from_key(token) {
                        layers.set(layer, true);
                        recognized = true;
                    }
                }
            }
        }
        recognized.then_some(layers)
    }

    /// Lee `RAI_LOG_LAYERS`; `None` si no está definido o no contiene claves.
    #[must_use]
    pub fn from_env() -> Option<Self> {
        std::env::var("RAI_LOG_LAYERS")
            .ok()
            .and_then(|value| Self::parse(&value))
    }
}

impl Default for LogLayers {
    fn default() -> Self {
        Self(Self::DEFAULT_MASK)
    }
}

static LAYERS: AtomicU32 = AtomicU32::new(LogLayers::DEFAULT_MASK);
static VERBOSITY: AtomicU8 = AtomicU8::new(LogVerbosity::Info as u8);
/// Con el editor conectado se captura todo el historial y el filtrado se hace
/// al pintar la consola. Sin sink se mantiene el filtro al emitir (stderr).
static CAPTURE_ALL: AtomicBool = AtomicBool::new(false);
static INIT: Once = Once::new();
static LOGGER: EngineLogger = EngineLogger;

/// Línea ya emitida que el editor guarda en su historial.
#[derive(Clone, Debug)]
pub struct LogLine {
    pub level: Level,
    /// Capa de la consola; `None` para dependencias externas.
    pub layer: Option<LogLayer>,
    pub module: String,
    /// Etiqueta corta de la consola (`Vulkan`, `Motor`, …), sin el módulo entero.
    pub tag: String,
    pub text: String,
}

type LogSink = Arc<dyn Fn(LogLine) + Send + Sync>;
static SINK: Mutex<Option<LogSink>> = Mutex::new(None);

/// Instala (o quita, con `None`) el destino de los logs. El editor lo usa para
/// llevarlos a su consola en vez de al stderr del proceso editor.
pub fn set_sink(sink: Option<LogSink>) {
    CAPTURE_ALL.store(sink.is_some(), Ordering::Relaxed);
    if let Ok(mut current) = SINK.lock() {
        *current = sink;
    }
}

/// Capa activa para una línea: `play_keys` y `runtime` (Debug) no tienen check
/// propio y solo se muestran con nivel Debug/Trace; `assets` no tiene check y
/// se registra siempre; el resto depende de su checkbox.
fn layer_allows(layer: LogLayer, layers: LogLayers, verbosity: LogVerbosity) -> bool {
    if matches!(layer, LogLayer::PlayKeys | LogLayer::Runtime) {
        verbosity.max_level() >= Level::Debug
    } else if layer == LogLayer::Assets {
        true
    } else {
        layers.contains(layer)
    }
}

struct EngineLogger;

impl Log for EngineLogger {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        // Los errores nunca se silencian.
        if metadata.level() == Level::Error {
            return true;
        }
        // El editor captura todo el historial: el filtrado por capa y nivel se
        // aplica al pintar la consola, no al emitir. Las dependencias externas
        // siguen limitadas a avisos/errores para no inundar el historial.
        if CAPTURE_ALL.load(Ordering::Relaxed) {
            return match layer_for_target(metadata.target()) {
                Some(_) => true,
                None => metadata.level() <= Level::Warn,
            };
        }
        // Sin editor (stderr) se mantiene el filtro al emitir.
        if metadata.level() > verbosity().max_level() {
            return false;
        }
        match layer_for_target(metadata.target()) {
            Some(layer) => layer_allows(layer, layers(), verbosity()),
            None => metadata.level() <= Level::Warn,
        }
    }

    fn log(&self, record: &Record<'_>) {
        #[cfg(target_os = "linux")]
        if record
            .target()
            .starts_with("winit::platform_impl::linux::x11::util::randr")
            && is_xrandr_zero_size_warning(record.target(), &record.args().to_string())
        {
            return;
        }
        if !self.enabled(record.metadata()) {
            return;
        }
        // `egui-ash-renderer` registra cada textura y descriptor set con
        // `trace!`/`debug!`: spam interno de una dependencia, no de nuestro
        // Vulkan. Sus avisos reales sí pasan.
        if record.target().starts_with("egui_ash_renderer") && record.level() >= Level::Info {
            return;
        }
        let module = record.module_path().unwrap_or(record.target()).to_owned();
        // La capa y la etiqueta salen del `target` para respetar `target: "..."`.
        let layer = layer_for_target(record.target());
        let tag = tag_for_module(record.target()).to_owned();
        let raw = record.args().to_string();
        // `gilrs` avisa en inglés cuando un mando no tiene mapeo conocido: se
        // anuncia en español conservando su UUID. Solo ese aviso (`Warn`); el
        // resto de sus mensajes pasa intacto.
        let text = if record.level() == Level::Warn {
            gilrs_unmapped_message(record.target(), &raw)
                .unwrap_or_else(|| strip_tag_prefix(&tag, &raw).to_owned())
        } else {
            strip_tag_prefix(&tag, &raw).to_owned()
        };
        let line = LogLine {
            level: record.level(),
            layer,
            tag,
            module,
            text,
        };
        let sink = SINK.lock().ok().and_then(|current| current.clone());
        if let Some(sink) = sink {
            sink(line);
            return;
        }
        let stderr = std::io::stderr();
        let mut handle = stderr.lock();
        let _ = writeln!(handle, "[{}] {}", line.tag, line.text);
    }

    fn flush(&self) {
        let _ = std::io::stderr().flush();
    }
}

/// Inicializa el logger una sola vez y aplica `RAI_LOG_LAYERS` si existe.
pub fn init(default_layers: LogLayers) {
    let layers = LogLayers::from_env().unwrap_or(default_layers);
    LAYERS.store(layers.mask(), Ordering::Relaxed);
    INIT.call_once(|| {
        let _ = log::set_logger(&LOGGER);
        log::set_max_level(LevelFilter::Trace);
    });
}

#[must_use]
pub fn layers() -> LogLayers {
    LogLayers(LAYERS.load(Ordering::Relaxed))
}

pub fn set_layers(layers: LogLayers) {
    LAYERS.store(layers.mask(), Ordering::Relaxed);
}

pub fn set_layer(layer: LogLayer, enabled: bool) {
    let mut current = layers();
    current.set(layer, enabled);
    set_layers(current);
}

/// Nivel máximo de detalle que se emite a la consola.
#[must_use]
pub fn verbosity() -> LogVerbosity {
    let value = VERBOSITY.load(Ordering::Relaxed);
    if value == LogVerbosity::Trace as u8 {
        LogVerbosity::Trace
    } else if value == LogVerbosity::Debug as u8 {
        LogVerbosity::Debug
    } else {
        LogVerbosity::Info
    }
}

/// Ajusta cuánto detalle (`info`, `debug`, `trace`) llega a la consola.
pub fn set_verbosity(level: LogVerbosity) {
    VERBOSITY.store(level as u8, Ordering::Relaxed);
}

/// Recorta un valor dinámico para una línea de log: sin saltos de línea ni
/// caracteres de control y con un máximo de `max_chars` caracteres.
#[must_use]
pub fn short_value(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let mut out = String::new();
    let mut written = 0usize;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if written + 1 == max_chars && chars.peek().is_some() {
            out.push('…');
            return out;
        }
        out.push(if ch.is_control() { ' ' } else { ch });
        written += 1;
    }
    out
}

/// WSLg/xpra pueden anunciar monitores virtuales de `0mm`; winit ya usa escala
/// 1.0 en ese caso. Silenciamos solo ese aviso concreto, no otros errores de X11.
#[cfg(target_os = "linux")]
fn is_xrandr_zero_size_warning(target: &str, message: &str) -> bool {
    target.starts_with("winit::platform_impl::linux::x11::util::randr")
        && message.starts_with("XRandR reported that the display's 0mm in size")
}

/// Traduce el aviso de mapeo no encontrado de `gilrs` a español, conservando
/// el UUID del mensaje original. El UUID cero es un marcador sin información,
/// así que se anuncia sin ID en vez de imprimir ceros. Devuelve `None` para
/// cualquier otro `target` o mensaje, que pasa intacto.
fn gilrs_unmapped_message(target: &str, raw: &str) -> Option<String> {
    if !target.starts_with("gilrs") {
        return None;
    }
    let rest = raw.strip_prefix("No mapping found for UUID ")?;
    let token = rest
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .trim_end_matches(['.', ',', ';']);
    let is_uuid = token.len() == 36
        && token.bytes().enumerate().all(|(index, byte)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                byte == b'-'
            } else {
                byte.is_ascii_hexdigit()
            }
        });
    if !is_uuid || token.bytes().all(|byte| byte == b'0' || byte == b'-') {
        return Some(
            "Mando detectado sin ID reconocido; se aplicará la configuración por defecto."
                .to_owned(),
        );
    }
    Some(format!(
        "Mando detectado con ID {token} no reconocido; se aplicará la configuración por defecto."
    ))
}

/// Mapea el `target` de `log` a la capa visible en la consola.
fn layer_for_target(target: &str) -> Option<LogLayer> {
    if target.contains("play_keys") {
        return Some(LogLayer::PlayKeys);
    }
    if target.contains("worldgen") || target.contains("plugin") {
        return Some(LogLayer::Plugins);
    }
    if target.contains("physics") {
        return Some(LogLayer::Physics);
    }
    if target.contains("load_proyect") || target.contains("load_project") {
        return Some(LogLayer::Loading);
    }
    if target.contains("model_asset")
        || target.contains("static_model_cache")
        || target.contains("::assets::")
    {
        return Some(LogLayer::Assets);
    }
    if target.contains("vulkan") {
        return Some(LogLayer::Vulkan);
    }
    if target.contains("play_character")
        || target.contains("play_controller")
        || target.contains("fps_camera")
        || target.contains("animation")
        || target.contains("metrics")
        || target.contains("tick")
        || target.contains("_dbg")
    {
        return Some(LogLayer::Runtime);
    }
    // Los crates reales se llaman `rai_engine_3d`/`rai_engine_2d`/`rai_engine_editor`;
    // se aceptan también los nombres `rai_engine::...`.
    if target.starts_with("rai_engine_3d") || target.starts_with("rai_engine::engine3d") {
        return Some(LogLayer::World3d);
    }
    if target.starts_with("rai_engine_2d") || target.starts_with("rai_engine::engine2d") {
        return Some(LogLayer::World2d);
    }
    if target.starts_with("rai_engine_editor") || target.starts_with("rai_engine::editor") {
        return Some(LogLayer::Editor);
    }
    if target.starts_with("rai_engine_core") || target.starts_with("rai_engine::") {
        return Some(LogLayer::Engine);
    }
    None
}

/// Etiqueta corta de una línea: la de su capa (`[Vulkan]`, `[Motor]`, …) o, si
/// el módulo no pertenece a ninguna, el crate de origen (`winit`, `ash`, …).
#[must_use]
pub fn tag_for_module(module: &str) -> &str {
    match layer_for_target(module) {
        Some(layer) => layer.tag(),
        None => module.split("::").next().unwrap_or(module),
    }
}

/// Quita el `[etiqueta]` inicial del mensaje cuando repite la etiqueta de la
/// capa (`[vulkan-validación] …` → `…`) para no duplicarla en la consola.
fn strip_tag_prefix<'a>(tag: &str, text: &'a str) -> &'a str {
    let Some(rest) = text.strip_prefix('[') else {
        return text;
    };
    let Some((inner, rest)) = rest.split_once("] ") else {
        return text;
    };
    let same = inner.eq_ignore_ascii_case(tag);
    // Variantes del tipo `vulkan-validación` o `vulkan_message`.
    let variant = inner
        .get(..tag.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(tag))
        && inner
            .get(tag.len()..)
            .is_some_and(|suffix| suffix.starts_with('-') || suffix.starts_with('_'));
    if same || variant { rest } else { text }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_layers_include_core_editor_loading_and_scene() {
        let layers = LogLayers::default();
        assert!(layers.contains(LogLayer::Engine));
        assert!(layers.contains(LogLayer::Editor));
        assert!(layers.contains(LogLayer::World3d));
        assert!(layers.contains(LogLayer::World2d));
        assert!(layers.contains(LogLayer::Loading));
        assert!(!layers.contains(LogLayer::Physics));
        assert!(!layers.contains(LogLayer::Plugins));
        assert!(!layers.contains(LogLayer::Assets));
        assert!(!layers.contains(LogLayer::Runtime));
        assert!(!layers.contains(LogLayer::Vulkan));
        assert!(!layers.contains(LogLayer::PlayKeys));
    }

    #[test]
    fn layer_list_parses_aliases_and_all() {
        let layers = LogLayers::parse("motor,3d,world-gen,ruido").unwrap();
        assert!(layers.contains(LogLayer::Engine));
        assert!(layers.contains(LogLayer::World3d));
        assert!(layers.contains(LogLayer::Plugins));
        assert!(layers.contains(LogLayer::Runtime));
        assert!(!layers.contains(LogLayer::World2d));

        assert!(
            LogLayers::parse("vulkan,gpu")
                .unwrap()
                .contains(LogLayer::Vulkan)
        );
        assert_eq!(LogLayers::parse("all"), Some(LogLayers::all()));
        assert_eq!(LogLayers::parse("none"), Some(LogLayers::none()));
        assert_eq!(LogLayers::parse("  "), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn ignora_solo_el_aviso_de_monitor_virtual_sin_tamano() {
        let target = "winit::platform_impl::linux::x11::util::randr";
        assert!(is_xrandr_zero_size_warning(
            target,
            "XRandR reported that the display's 0mm in size, which is certifiably insane",
        ));
        assert!(!is_xrandr_zero_size_warning(
            target,
            "Failed to get output info"
        ));
        assert!(!is_xrandr_zero_size_warning(
            "winit::platform_impl::linux::x11::window",
            "XRandR reported that the display's 0mm in size",
        ));
    }

    #[test]
    fn gilrs_unmapped_message_translates_uuid_and_zero_uuid() {
        assert_eq!(
            gilrs_unmapped_message(
                "gilrs::gamepad",
                "No mapping found for UUID 03000000-5e04-0000-ff02-000001000000\n\tDefault mapping will be used."
            ),
            Some(
                "Mando detectado con ID 03000000-5e04-0000-ff02-000001000000 no reconocido; se aplicará la configuración por defecto."
                    .to_owned()
            )
        );
        assert_eq!(
            gilrs_unmapped_message(
                "gilrs::gamepad",
                "No mapping found for UUID 00000000-0000-0000-0000-000000000000\n\tDefault mapping will be used."
            ),
            Some(
                "Mando detectado sin ID reconocido; se aplicará la configuración por defecto."
                    .to_owned()
            )
        );
    }

    #[test]
    fn gilrs_unmapped_message_ignores_other_messages_and_targets() {
        // Otros mensajes de `gilrs` pasan intactos.
        assert_eq!(
            gilrs_unmapped_message("gilrs::gamepad", "Force feedback not supported"),
            None
        );
        assert_eq!(
            gilrs_unmapped_message(
                "gilrs::gamepad",
                "Unable to parse SDL mapping for UUID 03000000-5e04-0000-ff02-000001000000"
            ),
            None
        );
        // El mismo texto fuera de `gilrs` no se toca.
        assert_eq!(
            gilrs_unmapped_message(
                "otra_crate",
                "No mapping found for UUID 03000000-5e04-0000-ff02-000001000000\n\tDefault mapping will be used."
            ),
            None
        );
    }

    #[test]
    fn targets_map_to_the_right_layer() {
        // Nombres reales de crate (hyphen → underscore).
        assert_eq!(
            layer_for_target("rai_engine_3d::engine3d::config_base"),
            Some(LogLayer::World3d)
        );
        assert_eq!(
            layer_for_target("rai_engine_2d::engine2d::engine::init"),
            Some(LogLayer::World2d)
        );
        assert_eq!(
            layer_for_target("rai_engine_editor::editor::host"),
            Some(LogLayer::Editor)
        );
        assert_eq!(
            layer_for_target("rai_engine_3d::engine3d::assets::bundled"),
            Some(LogLayer::Assets)
        );
        assert_eq!(
            layer_for_target("rai_engine::engine3d::config_3d::physics_3d"),
            Some(LogLayer::Physics)
        );
        assert_eq!(
            layer_for_target("rai_engine::engine3d::config_3d::worldgen::mod"),
            Some(LogLayer::Plugins)
        );
        assert_eq!(
            layer_for_target("rai_plugin_host::install::release"),
            Some(LogLayer::Plugins)
        );
        assert_eq!(
            layer_for_target("rai_engine::engine2d::config_2d"),
            Some(LogLayer::World2d)
        );
        assert_eq!(
            layer_for_target("rai_engine::editor::ui"),
            Some(LogLayer::Editor)
        );
        assert_eq!(
            layer_for_target("crate::vulkan::gpu::context"),
            Some(LogLayer::Vulkan)
        );
        assert_eq!(
            layer_for_target("rai_engine::engine3d::config_3d::plane_tool_rotate_dbg"),
            Some(LogLayer::Runtime)
        );
        assert_eq!(layer_for_target("play_keys"), Some(LogLayer::PlayKeys));
        assert_eq!(LogLayer::Vulkan.key(), "vulkan");
        assert_eq!(LogLayer::PlayKeys.key(), "play_keys");
    }

    #[test]
    fn verbosity_keys_roundtrip_and_order_by_detail() {
        assert_eq!(LogVerbosity::default(), LogVerbosity::Info);
        assert_eq!(LogVerbosity::Info.key(), "info");
        assert_eq!(LogVerbosity::from_key(" DEBUG "), Some(LogVerbosity::Debug));
        assert_eq!(LogVerbosity::from_key("trace"), Some(LogVerbosity::Trace));
        assert_eq!(LogVerbosity::from_key("warn"), None);
        assert!(LogVerbosity::Info.max_level() < LogVerbosity::Debug.max_level());
        assert!(LogVerbosity::Debug.max_level() < LogVerbosity::Trace.max_level());
    }

    #[test]
    fn play_keys_and_runtime_follow_the_level_instead_of_a_checkbox() {
        assert!(layer_allows(
            LogLayer::PlayKeys,
            LogLayers::none(),
            LogVerbosity::Debug
        ));
        assert!(layer_allows(
            LogLayer::PlayKeys,
            LogLayers::none(),
            LogVerbosity::Trace
        ));
        assert!(!layer_allows(
            LogLayer::PlayKeys,
            LogLayers::all(),
            LogVerbosity::Info
        ));
        assert!(layer_allows(
            LogLayer::Runtime,
            LogLayers::none(),
            LogVerbosity::Debug
        ));
        assert!(!layer_allows(
            LogLayer::Runtime,
            LogLayers::all(),
            LogVerbosity::Info
        ));
        assert!(layer_allows(
            LogLayer::Assets,
            LogLayers::all(),
            LogVerbosity::Info
        ));
        // Sin checkbox: los recursos se registran siempre.
        assert!(layer_allows(
            LogLayer::Assets,
            LogLayers::none(),
            LogVerbosity::Trace
        ));
    }

    #[test]
    fn console_tags_are_short_and_reuse_the_layer_name() {
        assert_eq!(LogLayer::Vulkan.tag(), "Vulkan");
        assert_eq!(LogLayer::Engine.tag(), "Motor");
        assert_eq!(
            tag_for_module("egui_ash_renderer::renderer::vulkan"),
            "Vulkan"
        );
        assert_eq!(tag_for_module("rai_engine_core::scripting::api"), "Motor");
        assert_eq!(tag_for_module("winit::platform_impl::windows"), "winit");
    }

    #[test]
    fn short_value_flattens_and_truncates() {
        assert_eq!(short_value("a\nb\tc", 20), "a b c");
        assert_eq!(short_value("abcde", 5), "abcde");
        assert_eq!(short_value("abcdef", 5), "abcd…");
        assert_eq!(short_value("abc", 0), "");
    }

    #[test]
    fn messages_do_not_repeat_the_console_tag() {
        assert_eq!(
            strip_tag_prefix("Vulkan", "[vulkan] no se pudo liberar un buffer"),
            "no se pudo liberar un buffer"
        );
        assert_eq!(
            strip_tag_prefix("Vulkan", "[vulkan-validación] capa ACTIVADA"),
            "capa ACTIVADA"
        );
        assert_eq!(
            strip_tag_prefix("Editor", "[save] script omitido"),
            "[save] script omitido"
        );
        assert_eq!(
            strip_tag_prefix("Vulkan", "sin etiqueta inicial"),
            "sin etiqueta inicial"
        );
    }
}
