//! Build final del juego: empaqueta el estado actual a un `.raisave` temporal
//! (mismo camino que Ctrl+S) y lanza el cook + instalador de
//! `scripts/build-game.*` en segundo plano, con la salida como líneas de log.
//! Formato y flujo: docs/yaml/build/Game_Build.yaml.

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::mpsc;

use super::*;

use crate::editor::process::apply_no_window;

/// Plataforma destino del instalador del juego.
///
/// Las consolas de última generación (`Xbox`, `PlayStation`, `NintendoSwitch`)
/// están declaradas para mostrarlas como tarjetas individuales bloqueadas:
/// no tienen SDK ni toolchain en el repo (estado «not implemented»), nunca
/// son seleccionables y su `script_arg` es vacío.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildPlatform {
    Windows,
    Linux,
    MacOS,
    Android,
    Xbox,
    PlayStation,
    NintendoSwitch,
}

impl BuildPlatform {
    /// Fila superior de la modal: SO de escritorio y móvil.
    pub const PRIMARY: [BuildPlatform; 4] = [
        BuildPlatform::Windows,
        BuildPlatform::Linux,
        BuildPlatform::MacOS,
        BuildPlatform::Android,
    ];

    /// Fila inferior de la modal: consolas de última generación, todas
    /// bloqueadas hasta que exista SDK/toolchain (not implemented).
    pub const CONSOLES: [BuildPlatform; 3] = [
        BuildPlatform::Xbox,
        BuildPlatform::PlayStation,
        BuildPlatform::NintendoSwitch,
    ];

    /// Plataforma del host actual (única desde la que se puede cocinar hoy).
    pub fn host_platform() -> Option<BuildPlatform> {
        if cfg!(target_os = "windows") {
            Some(BuildPlatform::Windows)
        } else if cfg!(target_os = "linux") {
            Some(BuildPlatform::Linux)
        } else {
            None
        }
    }

    /// Selección por defecto de la modal: la del host.
    pub fn host_default() -> BuildPlatform {
        BuildPlatform::host_platform().unwrap_or(BuildPlatform::Windows)
    }

    /// Sin toolchain/SDK en este repo: se listan deshabilitadas, nunca generan nada.
    pub fn is_coming_soon(self) -> bool {
        matches!(
            self,
            BuildPlatform::MacOS
                | BuildPlatform::Android
                | BuildPlatform::Xbox
                | BuildPlatform::PlayStation
                | BuildPlatform::NintendoSwitch
        )
    }

    /// Consola de última generación: tarjeta informativa bloqueada (not implemented).
    #[cfg(test)]
    pub fn is_console(self) -> bool {
        matches!(
            self,
            BuildPlatform::Xbox | BuildPlatform::PlayStation | BuildPlatform::NintendoSwitch
        )
    }

    /// Solo se construye desde su host (sin cross-build fingido).
    pub fn available_on_host(self) -> bool {
        BuildPlatform::host_platform() == Some(self)
    }

    /// Argumento `--platform` del script de cook (vacío si no aplica).
    pub fn script_arg(self) -> &'static str {
        match self {
            BuildPlatform::Windows => "windows",
            BuildPlatform::Linux => "linux",
            _ => "",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            BuildPlatform::Windows => "Windows",
            BuildPlatform::Linux => "Linux",
            BuildPlatform::MacOS => "macOS",
            BuildPlatform::Android => "Android",
            BuildPlatform::Xbox => "Xbox Series X|S",
            BuildPlatform::PlayStation => "PlayStation 5",
            BuildPlatform::NintendoSwitch => "Nintendo Switch",
        }
    }
}

/// Build confirmado en la modal, esperando el empaquetado intermedio.
pub struct PendingBuild {
    pub platform: BuildPlatform,
    /// Carpeta elegida por el usuario: ahí cae el instalador.
    pub out_dir: PathBuf,
}

/// Evento del job de cook+instalador hacia la UI (se drena cada frame).
pub enum BuildEvent {
    Line(String),
    Finished(Result<String, String>),
}

fn temp_nonce() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0)
}

/// Id de paquete Velopack derivado del nombre del proyecto abierto.
fn project_pack_id(save_path: Option<&Path>) -> String {
    match save_path
        .and_then(|path| path.file_stem())
        .and_then(|stem| stem.to_str())
    {
        Some(stem) => sanitize_pack_id(stem),
        None => "rai-game".to_string(),
    }
}

fn sanitize_pack_id(stem: &str) -> String {
    let mapped: String = stem
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = mapped.trim_matches('-');
    if trimmed.is_empty() {
        "rai-game".to_string()
    } else {
        trimmed.to_string()
    }
}

fn build_script_name() -> &'static str {
    if cfg!(windows) {
        "build-game.ps1"
    } else {
        "build-game.sh"
    }
}

/// Localiza `scripts/build-game.*`: `RAI_BUILD_GAME_SCRIPT` o subiendo desde
/// el ejecutable / el directorio actual (desarrollo en el repo).
fn resolve_build_script() -> Option<PathBuf> {
    if let Ok(value) = std::env::var("RAI_BUILD_GAME_SCRIPT")
        && !value.trim().is_empty()
    {
        let path = PathBuf::from(value);
        if path.is_file() {
            return Some(path);
        }
    }
    let name = build_script_name();
    let starts: Vec<PathBuf> = [
        std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(Path::to_path_buf)),
        std::env::current_dir().ok(),
    ]
    .into_iter()
    .flatten()
    .collect();
    for start in starts {
        let mut current: Option<&Path> = Some(start.as_path());
        for _ in 0..8 {
            let Some(dir) = current else { break };
            let candidate = dir.join("scripts").join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
            current = dir.parent();
        }
    }
    None
}

/// Decisión pura de selección de card: solo cambia si la plataforma es
/// construible desde este host (las deshabilitadas nunca seleccionan).
pub fn selectable_platform(current: BuildPlatform, clicked: BuildPlatform) -> BuildPlatform {
    if clicked.available_on_host() {
        clicked
    } else {
        current
    }
}

impl EditorApp {
    /// Selecciona la plataforma de una card pulsada (ignora las deshabilitadas).
    pub fn select_build_platform(&mut self, platform: BuildPlatform) {
        self.build_platform = selectable_platform(self.build_platform, platform);
    }

    pub fn can_build(&self) -> bool {
        self.status == EditorStatus::Ready && !self.saving && !self.build_running
    }

    /// Carpeta de salida por defecto: junto al proyecto guardado.
    fn default_build_out_dir(&self) -> PathBuf {
        match self.save_path.as_ref().and_then(|path| path.parent()) {
            Some(parent) if !parent.as_os_str().is_empty() => parent.join("build"),
            _ => std::env::temp_dir().join("rai-game-build"),
        }
    }

    /// Abre el selector de plataforma sembrando host y salida por defecto.
    pub fn open_build_modal(&mut self) {
        if !self.can_build() {
            return;
        }
        self.build_platform = BuildPlatform::host_default();
        if self.build_out_draft.trim().is_empty() {
            self.build_out_draft = self.default_build_out_dir().to_string_lossy().into_owned();
        }
        self.build_modal_open = true;
    }

    fn missing_texture_tiers_for_build(&self) -> Vec<String> {
        let mut problems = Vec::new();
        for model in &self.assets.models {
            let Some(model_id) = model.model_id.as_deref() else {
                continue;
            };
            if !model.is_visible_in_scene(self.project_state.active_scene_id.unwrap_or_default()) {
                continue;
            }
            let missing = crate::editor::save::pack::missing_required_texture_tiers_for_model(
                None,
                model_id,
                model.asset.as_deref(),
            );
            if !missing.is_empty() {
                let sides = missing
                    .iter()
                    .map(|side| side.to_string())
                    .collect::<Vec<_>>()
                    .join(", ");
                problems.push(format!("{model_id} (faltan: {sides})"));
            }
        }
        problems
    }

    /// Confirmación de la modal: empaqueta el estado actual a un temporal y,
    /// al terminar ese guardado, arranca el job de cook+instalador.
    pub fn begin_build_from_modal(&mut self) -> bool {
        let out_dir = PathBuf::from(self.build_out_draft.trim());
        if !self.can_build()
            || out_dir.as_os_str().is_empty()
            || !self.build_platform.available_on_host()
        {
            return false;
        }
        let missing_tiers = self.missing_texture_tiers_for_build();
        if !missing_tiers.is_empty() {
            self.push_log(
                format!(
                    "[Build] error: faltan tiers de textura para el build (se requieren 512/1024/2048/4096): {}. Espera a que termine el bake o reimporta el modelo.",
                    missing_tiers.join("; ")
                ),
                true,
            );
            return false;
        }
        let temp_save = std::env::temp_dir().join(format!(
            "rai-build-{}-{}.raisave",
            std::process::id(),
            temp_nonce()
        ));
        self.pending_build = Some(PendingBuild {
            platform: self.build_platform,
            out_dir,
        });
        self.push_log(
            "[Build] empaquetando el estado actual del proyecto…".to_string(),
            false,
        );
        let started = self.begin_save_to(temp_save, true).is_some();
        if !started {
            self.pending_build = None;
        }
        started
    }

    /// Hilo del job: lanza el script de cook (misma ruta que la terminal) y
    /// reenvía su salida línea a línea. Sin cancelación: el patrón de jobs
    /// del editor no expone un Child compartido seguro y el cook es acotado.
    pub fn start_build_job(&mut self, temp_save: PathBuf, pending: PendingBuild) {
        let PendingBuild { platform, out_dir } = pending;
        let Some(script) = resolve_build_script() else {
            self.push_log(
                "[Build] error: no se encontró scripts/build-game.ps1 (define RAI_BUILD_GAME_SCRIPT o ejecuta el editor desde el repo)".to_string(),
                true,
            );
            let _ = std::fs::remove_file(&temp_save);
            return;
        };
        let staging = std::env::temp_dir().join(format!(
            "rai-build-out-{}-{}",
            std::process::id(),
            temp_nonce()
        ));
        let pack_id = project_pack_id(self.save_path.as_deref());
        let (tx, rx) = mpsc::channel::<BuildEvent>();
        self.build_running = true;
        self.build_events = Some(rx);
        self.push_log(
            format!(
                "[Build] cocinando instalador {} → {}",
                platform.label(),
                out_dir.display()
            ),
            false,
        );

        let thread_tx = tx.clone();
        let temp_save_for_thread = temp_save.clone();
        let spawned =
            std::thread::Builder::new()
                .name("game-build".into())
                .spawn(move || {
                    let platform_arg = platform.script_arg();
                    let script_arg = script.to_string_lossy().into_owned();
                    let temp_arg = temp_save_for_thread.to_string_lossy().into_owned();
                    let staging_arg = staging.to_string_lossy().into_owned();
                    let out_arg = out_dir.to_string_lossy().into_owned();
                    let mut command = if cfg!(windows) {
                        let mut cmd = Command::new("pwsh");
                        cmd.args([
                            "-NoProfile",
                            "-File",
                            script_arg.as_str(),
                            "-Save",
                            temp_arg.as_str(),
                            "-Out",
                            staging_arg.as_str(),
                            "-Platform",
                            platform_arg,
                            "-Installer",
                            "-InstallerOut",
                            out_arg.as_str(),
                            "-PackId",
                            pack_id.as_str(),
                            "-Version",
                            "1.0.0",
                        ]);
                        cmd
                    } else {
                        let mut cmd = Command::new("bash");
                        cmd.args([
                            script_arg.as_str(),
                            "--save",
                            temp_arg.as_str(),
                            "--out",
                            staging_arg.as_str(),
                            "--platform",
                            platform_arg,
                            "--installer",
                            "--installer-out",
                            out_arg.as_str(),
                            "--pack-id",
                            pack_id.as_str(),
                            "--version",
                            "1.0.0",
                        ]);
                        cmd
                    };
                    apply_no_window(&mut command);
                    command.stdout(Stdio::piped()).stderr(Stdio::piped());
                    let mut child = match command.spawn() {
                        Ok(child) => child,
                        Err(error) => {
                            let _ = thread_tx.send(BuildEvent::Finished(Err(format!(
                                "no se pudo lanzar el script de build ({}): {error}",
                                script.display()
                            ))));
                            return;
                        }
                    };
                    let mut readers = Vec::new();
                    if let Some(stdout) = child.stdout.take() {
                        let tx = thread_tx.clone();
                        readers.push(std::thread::spawn(move || {
                            for line in BufReader::new(stdout).lines() {
                                let Ok(line) = line else { break };
                                let line = line.trim_end().to_string();
                                if !line.is_empty() {
                                    let _ = tx.send(BuildEvent::Line(line));
                                }
                            }
                        }));
                    }
                    if let Some(stderr) = child.stderr.take() {
                        let tx = thread_tx.clone();
                        readers.push(std::thread::spawn(move || {
                            for line in BufReader::new(stderr).lines() {
                                let Ok(line) = line else { break };
                                let line = line.trim_end().to_string();
                                if !line.is_empty() {
                                    let _ = tx.send(BuildEvent::Line(line));
                                }
                            }
                        }));
                    }
                    let status = child.wait();
                    for reader in readers {
                        let _ = reader.join();
                    }
                    let _ = std::fs::remove_file(&temp_save_for_thread);
                    match status {
                        Ok(status) if status.success() => {
                            let _ = std::fs::remove_dir_all(&staging);
                            let _ = thread_tx.send(BuildEvent::Finished(Ok(format!(
                                "Instalador generado en {}",
                                out_dir.display()
                            ))));
                        }
                        Ok(status) => {
                            let _ = thread_tx.send(BuildEvent::Finished(Err(format!(
                            "el cook terminó con código {} (carpeta intermedia conservada en {})",
                            status.code().map_or_else(|| "?".to_string(), |code| code.to_string()),
                            staging.display()
                        ))));
                        }
                        Err(error) => {
                            let _ = thread_tx.send(BuildEvent::Finished(Err(format!(
                                "no se pudo esperar al proceso de build: {error}"
                            ))));
                        }
                    }
                });
        if let Err(error) = spawned {
            self.build_running = false;
            self.build_events = None;
            self.push_log(
                format!("[Build] error: no se pudo crear el hilo de build: {error}"),
                true,
            );
            let _ = std::fs::remove_file(&temp_save);
        }
    }

    /// Drena la salida del job (se llama cada frame desde `EditorApp::ui`).
    pub fn poll_build_events(&mut self) {
        // Se recolecta primero y se procesa después: `push_log` necesita
        // `&mut self` y el receptor vive dentro de `self`.
        let mut events: Vec<BuildEvent> = Vec::new();
        let mut disconnected = false;
        if let Some(rx) = self.build_events.as_ref() {
            loop {
                match rx.try_recv() {
                    Ok(event) => events.push(event),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
        }
        for event in events {
            match event {
                BuildEvent::Line(line) => {
                    self.push_log(format!("[Build] {line}"), false);
                }
                BuildEvent::Finished(Ok(message)) => {
                    self.build_running = false;
                    self.build_events = None;
                    self.push_log(format!("[Build] {message}"), false);
                    return;
                }
                BuildEvent::Finished(Err(message)) => {
                    self.build_running = false;
                    self.build_events = None;
                    self.push_log(format!("[Build] error: {message}"), true);
                    return;
                }
            }
        }
        if disconnected && self.build_events.is_some() {
            self.build_running = false;
            self.build_events = None;
            self.push_log(
                "[Build] error: se perdió el canal del job de build".to_string(),
                true,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{BuildPlatform, sanitize_pack_id, selectable_platform};

    #[test]
    fn pack_id_sanitizes_project_names() {
        assert_eq!(sanitize_pack_id("Mi Juego!"), "Mi-Juego");
        assert_eq!(sanitize_pack_id("space_game"), "space_game");
        assert_eq!(sanitize_pack_id(""), "rai-game");
        assert_eq!(sanitize_pack_id("---"), "rai-game");
    }

    #[test]
    fn coming_soon_platforms_never_build() {
        for platform in [
            BuildPlatform::MacOS,
            BuildPlatform::Android,
            BuildPlatform::Xbox,
            BuildPlatform::PlayStation,
            BuildPlatform::NintendoSwitch,
        ] {
            assert!(
                platform.is_coming_soon(),
                "{platform:?} debe estar deshabilitada"
            );
            assert_eq!(platform.script_arg(), "");
            assert!(!platform.available_on_host());
        }
        assert_eq!(BuildPlatform::Windows.script_arg(), "windows");
        assert_eq!(BuildPlatform::Linux.script_arg(), "linux");
    }

    #[test]
    fn console_row_lists_each_console_locked_and_not_implemented() {
        assert_eq!(BuildPlatform::CONSOLES.len(), 3);
        for platform in BuildPlatform::CONSOLES {
            assert!(platform.is_console(), "{platform:?} debe ser consola");
            assert!(
                platform.is_coming_soon(),
                "{platform:?} debe estar bloqueada"
            );
            assert_eq!(platform.script_arg(), "");
            assert!(!platform.available_on_host());
        }
        assert!(BuildPlatform::PRIMARY.iter().all(|p| !p.is_console()));
    }

    #[test]
    fn selection_ignores_unbuildable_cards() {
        let current = BuildPlatform::host_default();
        // La plataforma por defecto es la del host y es construible en hosts soportados.
        if BuildPlatform::host_platform().is_some() {
            assert!(current.available_on_host());
            assert_eq!(current, BuildPlatform::host_platform().unwrap());
        }
        for platform in BuildPlatform::PRIMARY
            .into_iter()
            .chain(BuildPlatform::CONSOLES)
        {
            let next = selectable_platform(current, platform);
            if platform.available_on_host() {
                assert_eq!(next, platform, "{platform:?} debería poder seleccionarse");
            } else {
                assert_eq!(
                    next, current,
                    "{platform:?} deshabilitada no debe cambiar la selección"
                );
            }
        }
    }
}
