//! Non-blocking Velopack updater.
//!
//! Checks GitHub Releases on a background thread so the winit/egui loop never
//! blocks. The UI reads [`UpdateStatus`] and, when the download is ready, asks
//! the application to apply it after the Vulkan resources are dropped.

use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use velopack::sources::GithubSource;
use velopack::{UpdateCheck, UpdateManager, VelopackAsset};
use winit::event_loop::EventLoopProxy;

use crate::UserEvent;

/// Public repository that hosts the Velopack releases.
pub const GITHUB_REPO: &str = "https://github.com/K3yr0nym0us/RAI-ENGINE";
/// Stable channel. Velopack resolves `win`/`linux` from the installed package.
const PRERELEASE: bool = false;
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

/// Handle shared between the launcher UI and the background update thread.
#[derive(Clone)]
pub struct Updater {
    status: Arc<Mutex<UpdateStatus>>,
    asset: Arc<Mutex<Option<VelopackAsset>>>,
}

impl Updater {
    pub fn start(proxy: EventLoopProxy<UserEvent>) -> Self {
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
        if let Err(error) = std::thread::Builder::new()
            .name("rai-updater".to_owned())
            .spawn(move || run(thread_status, thread_asset, notify))
        {
            eprintln!("[launcher] no se pudo iniciar el actualizador: {error}");
        }

        Self { status, asset }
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
        let source = GithubSource::new(GITHUB_REPO, None, PRERELEASE);
        let manager = UpdateManager::new(source, None, None)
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
) {
    let source = GithubSource::new(GITHUB_REPO, None, PRERELEASE);
    let manager = match UpdateManager::new(source, None, None) {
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
    if let Ok(mut status) = status.lock() {
        status.phase = phase;
        status.version = version;
        status.error = error;
    }
}
