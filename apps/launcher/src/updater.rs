//! Non-blocking Velopack updater.
//!
//! Checks GitHub Releases on a background thread so the winit/egui loop never
//! blocks. The UI reads [`UpdateStatus`] and, when the download is ready, asks
//! the application to apply it after the Vulkan resources are dropped.

use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use velopack::sources::GithubSource;
use velopack::{UpdateCheck, UpdateManager, UpdateOptions, VelopackAsset};
use winit::event_loop::EventLoopProxy;

use crate::UserEvent;

/// Public repository that hosts the Velopack releases.
pub const GITHUB_REPO: &str = "https://github.com/K3yr0nym0us/RAI-ENGINE";
/// Environment variable that opts this install into the beta channel
/// (`RAI_UPDATE_CHANNEL=beta`). Unset, `stable` or any other value keeps the
/// Velopack default: the channel embedded in the installed package when it
/// was packed (`win` on Windows, `linux` on Linux; see `docs/RELEASE.md`).
pub const UPDATE_CHANNEL_ENV: &str = "RAI_UPDATE_CHANNEL";
const CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
/// Shorter retry after a network or download failure.
const RETRY_INTERVAL: Duration = Duration::from_secs(15 * 60);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdatePhase {
    /// The app is not installed by Velopack (dev build or portable run).
    Disabled,
    Idle,
    Checking,
    Downloading(u8),
    Ready,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateStatus {
    pub phase: UpdatePhase,
    pub version: Option<String>,
    pub error: Option<String>,
}

impl Default for UpdateStatus {
    fn default() -> Self {
        Self {
            phase: UpdatePhase::Idle,
            version: None,
            error: None,
        }
    }
}

/// Update channel selected for this process (see [`UPDATE_CHANNEL_ENV`]).
///
/// The channel resolved here drives every `UpdateManager` built by this
/// process — the background check/download thread and the later apply — so
/// an update is never downloaded from one channel and applied from another.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ChannelConfig {
    /// `ExplicitChannel` override; `None` follows the installed package.
    explicit_channel: Option<String>,
    /// Whether GitHub prereleases are considered by `GithubSource`.
    prerelease: bool,
}

/// Resolves the channel for a raw `RAI_UPDATE_CHANNEL` value. Only `beta`
/// (any case, surrounding whitespace ignored) opts in; everything else is
/// the stable default. Beta publishes under `<os>-beta` (`win-beta` on
/// Windows, `linux-beta` on Linux) so its `releases.<channel>.json` feed
/// never collides with the stable feed of the other OS in the same
/// GitHub release.
fn channel_config(value: Option<&str>) -> ChannelConfig {
    let normalized = value.map(|value| value.trim().to_ascii_lowercase());
    match normalized.as_deref() {
        Some("beta") => ChannelConfig {
            explicit_channel: Some(format!("{}-beta", os_channel())),
            prerelease: true,
        },
        _ => ChannelConfig {
            explicit_channel: None,
            prerelease: false,
        },
    }
}

fn os_channel() -> &'static str {
    if cfg!(windows) { "win" } else { "linux" }
}

fn resolve_channel_config() -> ChannelConfig {
    let raw = std::env::var(UPDATE_CHANNEL_ENV).ok();
    let config = channel_config(raw.as_deref());
    match raw.as_deref().map(str::trim) {
        Some(value)
            if !value.is_empty()
                && !value.eq_ignore_ascii_case("beta")
                && !value.eq_ignore_ascii_case("stable") =>
        {
            eprintln!(
                "[launcher] canal de actualizaciones desconocido '{value}'; se usa el estable"
            );
        }
        Some(value) if value.eq_ignore_ascii_case("beta") => {
            if let Some(channel) = &config.explicit_channel {
                eprintln!("[launcher] canal de actualizaciones: beta ({channel})");
            }
        }
        _ => {}
    }
    config
}

fn update_options(config: &ChannelConfig) -> UpdateOptions {
    UpdateOptions {
        // Opting into another channel can be a lateral move (same version,
        // different channel) or a downgrade relative to the installed
        // package; Velopack only offers those when downgrades are allowed
        // for a non-default channel. Stable installs never downgrade.
        AllowVersionDowngrade: config.explicit_channel.is_some(),
        ExplicitChannel: config.explicit_channel.clone(),
        // 0 lets Velopack apply its own default (10 deltas).
        MaximumDeltasBeforeFallback: 0,
    }
}

fn build_manager(config: &ChannelConfig) -> Result<UpdateManager, velopack::Error> {
    let source = GithubSource::new(GITHUB_REPO, None, config.prerelease);
    UpdateManager::new(source, Some(update_options(config)), None)
}

/// Handle shared between the launcher UI and the background update thread.
#[derive(Clone)]
pub struct Updater {
    status: Arc<Mutex<UpdateStatus>>,
    asset: Arc<Mutex<Option<VelopackAsset>>>,
    channel: ChannelConfig,
}

impl Updater {
    pub fn start(proxy: EventLoopProxy<UserEvent>) -> Self {
        let channel = resolve_channel_config();
        let status = Arc::new(Mutex::new(UpdateStatus::default()));
        let asset = Arc::new(Mutex::new(None));
        let notify: Arc<dyn Fn() + Send + Sync> = {
            let proxy = Mutex::new(proxy);
            Arc::new(move || {
                if let Ok(proxy) = proxy.lock() {
                    let _ = proxy.send_event(UserEvent::UpdateChanged);
                }
            })
        };

        let thread_status = Arc::clone(&status);
        let thread_asset = Arc::clone(&asset);
        let thread_channel = channel.clone();
        if let Err(error) = std::thread::Builder::new()
            .name("rai-updater".to_owned())
            .spawn(move || run(thread_status, thread_asset, notify, thread_channel))
        {
            eprintln!("[launcher] no se pudo iniciar el actualizador: {error}");
        }

        Self {
            status,
            asset,
            channel,
        }
    }

    pub fn status(&self) -> UpdateStatus {
        self.status.lock().map(|s| s.clone()).unwrap_or_default()
    }

    /// Applies the downloaded update and restarts. Must run only after the
    /// launcher window and Vulkan resources have been released.
    pub fn apply_and_restart(&self) -> Result<(), String> {
        let asset = self
            .asset
            .lock()
            .ok()
            .and_then(|slot| slot.clone())
            .ok_or_else(|| "No hay ninguna actualización descargada".to_owned())?;
        let manager = build_manager(&self.channel)
            .map_err(|error| format!("No se pudo abrir el actualizador: {error}"))?;
        manager
            .apply_updates_and_restart(&asset)
            .map_err(|error| format!("No se pudo aplicar la actualización: {error}"))
    }
}

fn run(
    status: Arc<Mutex<UpdateStatus>>,
    asset: Arc<Mutex<Option<VelopackAsset>>>,
    notify: Arc<dyn Fn() + Send + Sync>,
    channel: ChannelConfig,
) {
    let manager = match build_manager(&channel) {
        Ok(manager) => manager,
        Err(error) => {
            eprintln!("[launcher] actualizaciones desactivadas: {error}");
            set(&status, UpdatePhase::Disabled, None, None);
            notify();
            return;
        }
    };

    loop {
        // A downloaded update waiting for the user must stay visible; do not
        // replace it with a new check/Downloading cycle.
        if asset.lock().ok().is_some_and(|slot| slot.is_some()) {
            std::thread::sleep(CHECK_INTERVAL);
            continue;
        }

        set(&status, UpdatePhase::Checking, None, None);
        notify();

        let mut delay = CHECK_INTERVAL;
        match manager.check_for_updates() {
            Ok(UpdateCheck::UpdateAvailable(update)) => {
                if !download(&manager, *update, &status, &asset, &notify) {
                    delay = RETRY_INTERVAL;
                }
            }
            Ok(UpdateCheck::NoUpdateAvailable | UpdateCheck::RemoteIsEmpty) => {
                set(&status, UpdatePhase::Idle, None, None);
                notify();
            }
            Err(error) => {
                // A transient network failure must not leave a permanent banner.
                eprintln!("[launcher] no se pudieron comprobar actualizaciones: {error}");
                set(&status, UpdatePhase::Idle, None, None);
                notify();
                delay = RETRY_INTERVAL;
            }
        }

        std::thread::sleep(delay);
    }
}

fn download(
    manager: &UpdateManager,
    update: velopack::UpdateInfo,
    status: &Arc<Mutex<UpdateStatus>>,
    asset: &Arc<Mutex<Option<VelopackAsset>>>,
    notify: &Arc<dyn Fn() + Send + Sync>,
) -> bool {
    let version = update.TargetFullRelease.Version.clone();
    set(
        status,
        UpdatePhase::Downloading(0),
        Some(version.clone()),
        None,
    );
    notify();

    let (tx, rx) = mpsc::channel::<i16>();
    let progress_status = Arc::clone(status);
    let progress_notify = Arc::clone(notify);
    let progress_version = version.clone();
    let progress = std::thread::Builder::new()
        .name("rai-updater-progress".to_owned())
        .spawn(move || {
            for percent in rx {
                let percent = u8::try_from(percent.clamp(0, 100)).unwrap_or(100);
                set(
                    &progress_status,
                    UpdatePhase::Downloading(percent),
                    Some(progress_version.clone()),
                    None,
                );
                progress_notify();
            }
        });

    let result = manager.download_updates(&update, Some(tx));
    if let Ok(handle) = progress {
        let _ = handle.join();
    }

    match result {
        Ok(()) => {
            if let Ok(mut slot) = asset.lock() {
                *slot = Some(update.TargetFullRelease.clone());
            }
            set(status, UpdatePhase::Ready, Some(version), None);
            notify();
            true
        }
        Err(error) => {
            eprintln!("[launcher] no se pudo descargar la actualización: {error}");
            set(
                status,
                UpdatePhase::Failed,
                Some(version),
                Some(error.to_string()),
            );
            notify();
            false
        }
    }
}

fn set(
    status: &Arc<Mutex<UpdateStatus>>,
    phase: UpdatePhase,
    version: Option<String>,
    error: Option<String>,
) {
    write_status_file(&phase, version.as_deref(), error.as_deref());
    if let Ok(mut status) = status.lock() {
        status.phase = phase;
        status.version = version;
        status.error = error;
    }
}

fn write_status_file(phase: &UpdatePhase, version: Option<&str>, error: Option<&str>) {
    let (phase_name, percent) = match phase {
        UpdatePhase::Disabled => ("disabled", 0u8),
        UpdatePhase::Idle => ("idle", 0u8),
        UpdatePhase::Checking => ("checking", 0u8),
        UpdatePhase::Downloading(percent) => ("downloading", *percent),
        UpdatePhase::Ready => ("ready", 0u8),
        UpdatePhase::Failed => ("failed", 0u8),
    };
    let mut json = format!("{{\"phase\":\"{phase_name}\",\"percent\":{percent}");
    if let Some(version) = version {
        json.push_str(",\"version\":\"");
        json.push_str(&json_escape(version));
        json.push('"');
    }
    if let Some(error) = error {
        json.push_str(",\"error\":\"");
        json.push_str(&json_escape(error));
        json.push('"');
    }
    json.push('}');

    let path = rai_engine_core::platform::user_data_dir().join("launcher-update-status.json");
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, json);
}

fn json_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stable() -> ChannelConfig {
        ChannelConfig {
            explicit_channel: None,
            prerelease: false,
        }
    }

    #[test]
    fn unset_or_stable_env_keeps_the_installed_channel() {
        for value in [None, Some(""), Some("stable"), Some(" STABLE ")] {
            assert_eq!(channel_config(value), stable(), "value: {value:?}");
        }
    }

    #[test]
    fn beta_env_selects_the_os_beta_channel_and_prereleases() {
        let expected = format!("{}-beta", os_channel());
        for value in [Some("beta"), Some("BETA"), Some(" beta ")] {
            let config = channel_config(value);
            assert_eq!(config.explicit_channel.as_deref(), Some(expected.as_str()));
            assert!(config.prerelease, "value: {value:?}");
        }
    }

    #[test]
    fn unknown_channel_falls_back_to_stable() {
        assert_eq!(channel_config(Some("nightly")), stable());
    }

    #[test]
    fn downgrades_are_only_allowed_after_explicitly_switching_channel() {
        let beta = update_options(&channel_config(Some("beta")));
        assert!(beta.AllowVersionDowngrade);
        assert_eq!(
            beta.ExplicitChannel.as_deref(),
            Some(format!("{}-beta", os_channel()).as_str())
        );

        let stable_options = update_options(&channel_config(None));
        assert!(!stable_options.AllowVersionDowngrade);
        assert_eq!(stable_options.ExplicitChannel, None);
    }
}
