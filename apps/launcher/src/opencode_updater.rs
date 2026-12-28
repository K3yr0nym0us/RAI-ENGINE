//! Background OpenCode update check at launcher startup (Windows only).
//!
//! The editor resolves `opencode.exe` next to its own executable first
//! (`plugin_runtime/paths.rs`: bundled sibling, then the per-user data copy).
//! In both supported layouts the editor lives next to the launcher — dev
//! (`target-debug/debug`, where `yarn dev` also caches the ZIP under
//! `target-debug/opencode-cache/`) and installed (`dist`, Velopack's
//! per-user install dir) — so this check writes next to the running
//! launcher, or next to `RAI_EDITOR_PATH` when that override points at a
//! real editor binary (same resolution as `editor::editor_path`).
//!
//! Flow (background thread, never blocks startup or the UI, never kills
//! processes): probe the upstream "latest" ZIP with a cheap HEAD request;
//! if a sidecar (`opencode.sha256` next to the exe) proves the installed
//! exe is already the current upstream build, stop there. Otherwise reuse
//! the dev ZIP cache when the sidecar proves it is the current upstream
//! ZIP, or download the ZIP, extract `opencode.exe` to a temp file in the
//! destination directory and compare SHA-256 hashes exe-vs-exe. When they
//! differ, replace by rename (same directory); when Windows refuses
//! because a live OpenCode server is running from that path, log and defer
//! to the next launcher start. Note: a later Velopack update may ship an
//! older bundled `opencode.exe` (and reset the sidecar): this check simply
//! updates it again on the next open, downloading once to recreate the
//! sidecar validators. Accepted behavior.
//!
//! Every phase transition is also published to the shared status signal
//! (`rai_engine_core::platform::opencode_update_status_path()`, JSON --
//! see `OpenCodeUpdateStatus`): `checking`, `downloading` (heartbeat when
//! the percent changes) and `applying` while running, then terminal
//! `ready` (already current or installed) or `failed` (probe/download/
//! install failure, or a replace deferred because a server is using the
//! exe -- the check is over either way). Writes are atomic (tmp + rename)
//! and best-effort: a failed write only logs, exactly like the sidecar,
//! and never blocks or alters the check. The editor reads the file to
//! keep the assistant mascot hidden while a fresh in-progress heartbeat
//! says an update is still running.
//!
//! Linux: no artefact is bundled yet (see `scripts/build-dist.sh`), so the
//! check is a no-op there.

pub fn spawn_background_check() {
    #[cfg(windows)]
    imp::spawn();
    #[cfg(not(windows))]
    {
        // No Linux artefact in the current flow: nothing to check.
    }
}

#[cfg(windows)]
mod imp {
    use std::fs;
    use std::io::{Read, Write};
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use sha2::{Digest, Sha256};

    use rai_engine_core::platform::{OpenCodeUpdatePhase, OpenCodeUpdateStatus};

    /// Versionless upstream ZIP. Integrity is never checked by size: upstream
    /// publishes new versions unannounced here (a 302 to the versioned file).
    const OPENCODE_URL: &str =
        "https://opencode.ai/update/api/latest/cli/opencode/opencode-windows-x64.zip";
    const OPENCODE_EXE_NAME: &str = "opencode.exe";
    const SIDECAR_NAME: &str = "opencode.sha256";
    const ZIP_FILE_NAME: &str = "opencode-windows-x64.zip";

    /// Sidecar next to the installed exe: SHA-256 of the exe and of the ZIP it
    /// came from, the ZIP size, and the HTTP validators from the download
    /// response (ETag / Last-Modified) so later launches can HEAD-probe
    /// upstream and skip the download when nothing changed.
    #[derive(Debug, Default, PartialEq, Eq)]
    struct Sidecar {
        exe_sha256: Option<String>,
        zip_sha256: Option<String>,
        zip_size: Option<u64>,
        etag: Option<String>,
        last_modified: Option<String>,
    }

    /// HTTP validators describing the current upstream ZIP.
    #[derive(Debug, Default, PartialEq, Eq)]
    struct Validators {
        etag: Option<String>,
        last_modified: Option<String>,
        content_length: Option<u64>,
    }

    impl Validators {
        fn from_response(response: &ureq::Response) -> Self {
            Self {
                etag: response.header("ETag").map(str::to_owned),
                last_modified: response.header("Last-Modified").map(str::to_owned),
                content_length: response
                    .header("Content-Length")
                    .and_then(|value| value.trim().parse().ok()),
            }
        }
    }

    enum InstallOutcome {
        /// Extracted exe is byte-identical to the installed one: no replace.
        AlreadyCurrent {
            exe_sha256: String,
            zip_sha256: String,
            zip_size: Option<u64>,
        },
        /// Extracted exe replaced the destination.
        Installed {
            exe_sha256: String,
            zip_sha256: String,
            zip_size: Option<u64>,
        },
        /// Destination could not be replaced (in use by a running server, or
        /// no permission): retry at the next launcher start. Nothing killed.
        Deferred { error: String },
    }

    pub(super) fn spawn() {
        if let Err(error) = std::thread::Builder::new()
            .name("rai-opencode-check".to_owned())
            .spawn(run_check)
        {
            // The check never ran: publish the terminal phase so a stale
            // in-progress file from a previous launcher cannot linger.
            write_update_status_best_effort(OpenCodeUpdatePhase::Failed, None);
            eprintln!(
                "[launcher] OpenCode: no se pudo iniciar el chequeo en segundo plano: {error}"
            );
        }
    }

    /// Publishes one phase of this check to the shared status signal the
    /// editor reads. Best-effort by contract: logging only, never an
    /// error path for the check itself.
    fn write_update_status_best_effort(phase: OpenCodeUpdatePhase, progress_percent: Option<u8>) {
        let status = OpenCodeUpdateStatus::new(phase, progress_percent);
        let path = rai_engine_core::platform::opencode_update_status_path();
        write_update_status_best_effort_to(&path, &status);
    }

    fn write_update_status_best_effort_to(path: &Path, status: &OpenCodeUpdateStatus) {
        if let Err(error) = write_update_status_file(path, status) {
            eprintln!(
                "[launcher] OpenCode: no se pudo escribir el estado de actualización: {error}"
            );
        }
    }

    /// Atomic status write (tmp file + rename, same pattern as the
    /// sidecar) so the editor never reads a half-written JSON body.
    fn write_update_status_file(path: &Path, status: &OpenCodeUpdateStatus) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| format!("no se pudo crear {}: {error}", parent.display()))?;
        }
        let tmp = path.with_file_name(format!(
            "opencode-update-status.json.tmp-{}",
            std::process::id()
        ));
        fs::write(&tmp, status.to_json())
            .map_err(|error| format!("no se pudo escribir {}: {error}", tmp.display()))?;
        if let Err(error) = fs::rename(&tmp, path) {
            let _ = fs::remove_file(&tmp);
            return Err(format!(
                "no se pudo renombrar el estado de actualización: {error}"
            ));
        }
        Ok(())
    }

    /// Decides when a progressing download refreshes the `downloading`
    /// heartbeat: whenever the whole percent changes (total size known),
    /// or every 4 MiB when the total is unknown (percent stays `None`).
    /// `observe` returns `Some(percent)` when the caller must publish.
    struct DownloadHeartbeat {
        last_percent: Option<u8>,
        last_received: u64,
    }

    impl DownloadHeartbeat {
        fn new() -> Self {
            Self {
                last_percent: None,
                last_received: 0,
            }
        }

        fn observe(&mut self, received: u64, total: Option<u64>) -> Option<Option<u8>> {
            let percent = total
                .filter(|total| *total > 0)
                .map(|total| (received.saturating_mul(100) / total).min(100) as u8);
            let progressed = match percent {
                Some(percent) => self.last_percent != Some(percent),
                None => received.saturating_sub(self.last_received) >= 4 * 1024 * 1024,
            };
            if !progressed {
                return None;
            }
            self.last_percent = percent;
            self.last_received = received;
            Some(percent)
        }
    }

    fn run_check() {
        write_update_status_best_effort(OpenCodeUpdatePhase::Checking, None);
        let Some(dir) = destination_dir() else {
            write_update_status_best_effort(OpenCodeUpdatePhase::Failed, None);
            eprintln!(
                "[launcher] OpenCode: no se pudo resolver el directorio del editor; se salta el chequeo"
            );
            return;
        };
        cleanup_stale_temps(&dir);

        let dest_exe = dir.join(OPENCODE_EXE_NAME);
        let sidecar_path = dir.join(SIDECAR_NAME);
        let sidecar = read_sidecar(&sidecar_path);
        let dest_hash = match sha256_of_file(&dest_exe) {
            Ok(hash) => Some(hash),
            Err(error) if dest_exe.is_file() => {
                eprintln!("[launcher] OpenCode: no se pudo leer el exe instalado: {error}");
                None
            }
            Err(_) => None,
        };

        let head = match probe_latest() {
            Ok(validators) => Some(validators),
            Err(error) => {
                eprintln!(
                    "[launcher] OpenCode: no se pudo comprobar la versión más reciente ({error}); se conserva el exe actual"
                );
                None
            }
        };

        if let Some(head) = &head {
            // Fast path: installed exe matches the sidecar and the sidecar
            // matches upstream HEAD validators. No download.
            if dest_hash.as_deref() == sidecar.exe_sha256.as_deref()
                && dest_hash.is_some()
                && same_upstream_zip(&sidecar, head)
            {
                write_update_status_best_effort(OpenCodeUpdatePhase::Ready, None);
                eprintln!("[launcher] OpenCode ya está actualizado");
                return;
            }

            // Dev reuse: the ZIP cached by `yarn dev` is the current upstream
            // ZIP (sidecar hash + HEAD validators agree), so extract from it
            // instead of downloading again.
            if same_upstream_zip(&sidecar, head)
                && let Some(cache_zip) = dev_cache_zip(&dir)
                && sha256_of_file(&cache_zip).ok().as_deref() == sidecar.zip_sha256.as_deref()
            {
                write_update_status_best_effort(OpenCodeUpdatePhase::Applying, None);
                match install_from_zip(&cache_zip, &dir, &dest_exe, dest_hash.as_deref(), head) {
                    Ok(outcome) => {
                        report_outcome(outcome, &sidecar_path, head);
                        return;
                    }
                    Err(error) => {
                        eprintln!(
                            "[launcher] OpenCode: ZIP cacheado no utilizable ({error}); se descarga la versión actual"
                        );
                    }
                }
            }

            // Download the current upstream ZIP to a temp file in the
            // destination directory (same volume as the final rename).
            let zip_tmp = dir.join(format!(".opencode-update-{}.zip.tmp", std::process::id()));
            write_update_status_best_effort(OpenCodeUpdatePhase::Downloading, None);
            let mut heartbeat = DownloadHeartbeat::new();
            let downloaded = download_zip(&zip_tmp, &mut |received, total| {
                if let Some(percent) = heartbeat.observe(received, total) {
                    write_update_status_best_effort(OpenCodeUpdatePhase::Downloading, percent);
                }
            })
            .and_then(|downloaded| {
                // Validators missing from the GET response fall back to HEAD.
                let merged = Validators {
                    etag: downloaded.etag.clone().or_else(|| head.etag.clone()),
                    last_modified: downloaded
                        .last_modified
                        .clone()
                        .or_else(|| head.last_modified.clone()),
                    content_length: downloaded.content_length.or(head.content_length),
                };
                write_update_status_best_effort(OpenCodeUpdatePhase::Applying, None);
                install_from_zip(&zip_tmp, &dir, &dest_exe, dest_hash.as_deref(), &merged)
                    .map(|outcome| (outcome, merged))
            });
            match downloaded {
                Ok((outcome, merged)) => {
                    let replaced = matches!(outcome, InstallOutcome::Installed { .. });
                    report_outcome(outcome, &sidecar_path, &merged);
                    if replaced {
                        mirror_to_dev_cache(&zip_tmp, &dir);
                    }
                }
                Err(error) => {
                    write_update_status_best_effort(OpenCodeUpdatePhase::Failed, None);
                    eprintln!(
                        "[launcher] OpenCode: no se pudo descargar/validar la actualización ({error}); se conserva el exe actual"
                    );
                }
            }
            let _ = fs::remove_file(&zip_tmp);
            return;
        }

        // Offline (HEAD failed): only install from the dev cache when there is
        // no installed exe at all — something beats nothing, and a present exe
        // is never downgraded to an unverified cache copy.
        if dest_hash.is_none()
            && let Some(cache_zip) = dev_cache_zip(&dir)
        {
            let validators = Validators::default();
            write_update_status_best_effort(OpenCodeUpdatePhase::Applying, None);
            match install_from_zip(
                &cache_zip,
                &dir,
                &dest_exe,
                dest_hash.as_deref(),
                &validators,
            ) {
                // `report_outcome` publishes the terminal phase.
                Ok(outcome) => report_outcome(outcome, &sidecar_path, &validators),
                Err(error) => {
                    write_update_status_best_effort(OpenCodeUpdatePhase::Failed, None);
                    eprintln!("[launcher] OpenCode: ZIP cacheado no utilizable ({error})");
                }
            }
        } else {
            // Offline with nothing installed from the cache (an exe is
            // present, or no cache exists): the check failed terminally
            // and whatever exe is installed stays untouched.
            write_update_status_best_effort(OpenCodeUpdatePhase::Failed, None);
        }
    }

    /// Directory the editor resolves `opencode.exe` from: next to the editor
    /// binary (`RAI_EDITOR_PATH` override when it is a real file, otherwise
    /// next to this launcher — editor and launcher are siblings in dev and
    /// in the Velopack install dir).
    fn destination_dir() -> Option<PathBuf> {
        if let Some(override_path) = std::env::var_os("RAI_EDITOR_PATH") {
            let path = PathBuf::from(override_path);
            if path.is_file()
                && let Some(parent) = path.parent()
            {
                return Some(parent.to_path_buf());
            }
        }
        std::env::current_exe()
            .ok()?
            .parent()
            .map(Path::to_path_buf)
    }

    /// ZIP cache written by `yarn dev`: `target-<profile>/opencode-cache/`
    /// sits next to the profile dir holding the executables.
    fn dev_cache_zip(dir: &Path) -> Option<PathBuf> {
        let mut candidates = Vec::new();
        if let Some(parent) = dir.parent() {
            candidates.push(parent.join("opencode-cache").join(ZIP_FILE_NAME));
        }
        candidates.push(dir.join("opencode-cache").join(ZIP_FILE_NAME));
        candidates.into_iter().find(|candidate| candidate.is_file())
    }

    /// Best-effort: after a successful download+install in dev, refresh the
    /// `yarn dev` ZIP cache so the next `yarn dev` (exe removed) reuses it.
    fn mirror_to_dev_cache(zip_tmp: &Path, dir: &Path) {
        let Some(parent) = dir.parent() else {
            return;
        };
        let cache_dir = parent.join("opencode-cache");
        if !cache_dir.is_dir() {
            return;
        }
        let tmp = cache_dir.join(format!("{ZIP_FILE_NAME}.tmp"));
        let dest = cache_dir.join(ZIP_FILE_NAME);
        let _ = fs::remove_file(&tmp);
        if fs::copy(zip_tmp, &tmp).is_ok() {
            let _ = fs::rename(&tmp, &dest);
        }
        let _ = fs::remove_file(&tmp);
    }

    fn cleanup_stale_temps(dir: &Path) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let ours = (name.starts_with(".opencode") || name.starts_with("opencode.sha256.tmp-"))
                && name.contains(".tmp");
            if ours {
                let _ = fs::remove_file(entry.path());
            }
        }
    }

    fn probe_latest() -> Result<Validators, String> {
        let response = ureq::head(OPENCODE_URL)
            .timeout(Duration::from_secs(30))
            .call()
            .map_err(|error| error.to_string())?;
        if response.status() >= 300 {
            return Err(format!("HTTP {}", response.status()));
        }
        Ok(Validators::from_response(&response))
    }

    fn download_zip(
        zip_tmp: &Path,
        on_progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<Validators, String> {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(15))
            // Stall timeout per read: a progressing download may take a while.
            .timeout_read(Duration::from_secs(180))
            .build();
        let response = agent
            .get(OPENCODE_URL)
            .call()
            .map_err(|error| format!("descarga fallida: {error}"))?;
        if response.status() >= 300 {
            return Err(format!("HTTP {}", response.status()));
        }
        let validators = Validators::from_response(&response);
        let mut reader = response.into_reader();
        let mut file = fs::File::create(zip_tmp)
            .map_err(|error| format!("no se pudo crear el temporal: {error}"))?;
        let mut buffer = [0u8; 64 * 1024];
        let mut received: u64 = 0;
        loop {
            let read = reader
                .read(&mut buffer)
                .map_err(|error| format!("descarga interrumpida: {error}"))?;
            if read == 0 {
                break;
            }
            file.write_all(&buffer[..read])
                .map_err(|error| format!("no se pudo escribir el temporal: {error}"))?;
            received += read as u64;
            on_progress(
                received,
                validators.content_length.filter(|total| *total > 0),
            );
        }
        if received == 0 {
            return Err("respuesta vacía".to_owned());
        }
        Ok(validators)
    }

    /// Extracts `opencode.exe` (root entry) from a ZIP to `exe_tmp`, next to
    /// the destination so the replace is a same-directory rename.
    fn extract_opencode_exe(zip_path: &Path, exe_tmp: &Path) -> Result<(), String> {
        let file = fs::File::open(zip_path)
            .map_err(|error| format!("no se pudo abrir el ZIP: {error}"))?;
        let mut archive = zip::ZipArchive::new(file)
            .map_err(|error| format!("ZIP de OpenCode inválido o corrupto: {error}"))?;
        let mut entry = archive
            .by_name(OPENCODE_EXE_NAME)
            .map_err(|_| "el ZIP de OpenCode no contiene opencode.exe en la raíz".to_owned())?;
        let mut output = fs::File::create(exe_tmp)
            .map_err(|error| format!("no se pudo crear el temporal del exe: {error}"))?;
        std::io::copy(&mut entry, &mut output)
            .map_err(|error| format!("no se pudo extraer opencode.exe: {error}"))?;
        output
            .flush()
            .map_err(|error| format!("no se pudo cerrar el temporal del exe: {error}"))?;
        if output.metadata().map(|meta| meta.len()).unwrap_or(0) == 0 {
            return Err("el opencode.exe extraído está vacío".to_owned());
        }
        Ok(())
    }

    /// Validates a ZIP by structure, extracts its exe next to the destination
    /// and replaces the installed exe when the SHA-256 hashes differ.
    fn install_from_zip(
        zip_path: &Path,
        dir: &Path,
        dest_exe: &Path,
        dest_hash: Option<&str>,
        _validators: &Validators,
    ) -> Result<InstallOutcome, String> {
        let exe_tmp = dir.join(format!(".opencode.exe.tmp-{}", std::process::id()));
        let extracted = extract_opencode_exe(zip_path, &exe_tmp).and_then(|()| {
            sha256_of_file(&exe_tmp)
                .map_err(|error| format!("no se pudo calcular el hash del exe extraído: {error}"))
        });
        let exe_hash = match extracted {
            Ok(hash) => hash,
            Err(error) => {
                let _ = fs::remove_file(&exe_tmp);
                return Err(error);
            }
        };
        let zip_hash = match sha256_of_file(zip_path) {
            Ok(hash) => hash,
            Err(error) => {
                let _ = fs::remove_file(&exe_tmp);
                return Err(format!("no se pudo calcular el hash del ZIP: {error}"));
            }
        };
        let zip_size = fs::metadata(zip_path).map(|meta| meta.len()).ok();

        if dest_hash == Some(exe_hash.as_str()) {
            let _ = fs::remove_file(&exe_tmp);
            return Ok(InstallOutcome::AlreadyCurrent {
                exe_sha256: exe_hash,
                zip_sha256: zip_hash,
                zip_size,
            });
        }

        match fs::rename(&exe_tmp, dest_exe) {
            Ok(()) => Ok(InstallOutcome::Installed {
                exe_sha256: exe_hash,
                zip_sha256: zip_hash,
                zip_size,
            }),
            Err(error) => {
                // Windows refuses to replace a running exe (live OpenCode
                // server) or a non-writable install dir: defer, kill nothing.
                let _ = fs::remove_file(&exe_tmp);
                Ok(InstallOutcome::Deferred {
                    error: error.to_string(),
                })
            }
        }
    }

    fn report_outcome(outcome: InstallOutcome, sidecar_path: &Path, validators: &Validators) {
        match outcome {
            InstallOutcome::AlreadyCurrent {
                exe_sha256,
                zip_sha256,
                zip_size,
            } => {
                write_sidecar_best_effort(
                    sidecar_path,
                    &Sidecar {
                        exe_sha256: Some(exe_sha256),
                        zip_sha256: Some(zip_sha256),
                        zip_size,
                        etag: validators.etag.clone(),
                        last_modified: validators.last_modified.clone(),
                    },
                );
                write_update_status_best_effort(OpenCodeUpdatePhase::Ready, None);
                eprintln!("[launcher] OpenCode ya está actualizado");
            }
            InstallOutcome::Installed {
                exe_sha256,
                zip_sha256,
                zip_size,
            } => {
                write_sidecar_best_effort(
                    sidecar_path,
                    &Sidecar {
                        exe_sha256: Some(exe_sha256),
                        zip_sha256: Some(zip_sha256),
                        zip_size,
                        etag: validators.etag.clone(),
                        last_modified: validators.last_modified.clone(),
                    },
                );
                write_update_status_best_effort(OpenCodeUpdatePhase::Ready, None);
                eprintln!("[launcher] OpenCode actualizado a la última versión");
            }
            InstallOutcome::Deferred { error } => {
                // Replace deferred to the next launcher start, but this
                // check is finished: publish the terminal phase so the
                // editor stops waiting on this run's heartbeat.
                write_update_status_best_effort(OpenCodeUpdatePhase::Failed, None);
                eprintln!(
                    "[launcher] OpenCode: no se pudo reemplazar opencode.exe ({error}); \
                     se reintentará en el próximo arranque del launcher"
                );
            }
        }
    }

    /// True when the sidecar proves the upstream ZIP is unchanged: at least
    /// one strong validator agrees (ETag, or Last-Modified + length) and no
    /// comparable validator contradicts. Length alone is too weak as proof.
    fn same_upstream_zip(sidecar: &Sidecar, upstream: &Validators) -> bool {
        fn comparable<T: PartialEq>(a: &Option<T>, b: &Option<T>) -> Option<bool> {
            match (a, b) {
                (Some(x), Some(y)) => Some(x == y),
                _ => None,
            }
        }
        let etag = comparable(&sidecar.etag, &upstream.etag);
        let last_modified = comparable(&sidecar.last_modified, &upstream.last_modified);
        let length = comparable(&sidecar.zip_size, &upstream.content_length);
        if etag == Some(false) || last_modified == Some(false) || length == Some(false) {
            return false;
        }
        etag == Some(true)
            || (last_modified == Some(true) && (length == Some(true) || length.is_none()))
    }

    fn sha256_of_file(path: &Path) -> Result<String, String> {
        let mut file = fs::File::open(path).map_err(|error| error.to_string())?;
        let mut hasher = Sha256::new();
        let mut buffer = [0u8; 64 * 1024];
        loop {
            let read = file.read(&mut buffer).map_err(|error| error.to_string())?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
        }
        Ok(hex::encode(hasher.finalize()))
    }

    fn read_sidecar(path: &Path) -> Sidecar {
        match fs::read_to_string(path) {
            Ok(text) => parse_sidecar(&text),
            Err(_) => Sidecar::default(),
        }
    }

    fn parse_sidecar(text: &str) -> Sidecar {
        let mut sidecar = Sidecar::default();
        // Tolerate a UTF-8 BOM (PowerShell 5.1 Set-Content -Encoding utf8).
        for line in text.trim_start_matches('\u{feff}').lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim().to_owned();
            match key.trim() {
                "exe_sha256" => sidecar.exe_sha256 = Some(value),
                "zip_sha256" => sidecar.zip_sha256 = Some(value),
                "zip_size" => sidecar.zip_size = value.parse().ok(),
                "etag" => sidecar.etag = Some(value),
                "last_modified" => sidecar.last_modified = Some(value),
                _ => {}
            }
        }
        sidecar
    }

    fn render_sidecar(sidecar: &Sidecar) -> String {
        let mut lines = Vec::new();
        if let Some(value) = &sidecar.exe_sha256 {
            lines.push(format!("exe_sha256={value}"));
        }
        if let Some(value) = &sidecar.zip_sha256 {
            lines.push(format!("zip_sha256={value}"));
        }
        if let Some(value) = sidecar.zip_size {
            lines.push(format!("zip_size={value}"));
        }
        if let Some(value) = &sidecar.etag {
            lines.push(format!("etag={value}"));
        }
        if let Some(value) = &sidecar.last_modified {
            lines.push(format!("last_modified={value}"));
        }
        format!("{}\n", lines.join("\n"))
    }

    fn write_sidecar_best_effort(path: &Path, sidecar: &Sidecar) {
        if let Err(error) = write_sidecar(path, sidecar) {
            eprintln!("[launcher] OpenCode: no se pudo escribir el sidecar: {error}");
        }
    }

    fn write_sidecar(path: &Path, sidecar: &Sidecar) -> Result<(), String> {
        let tmp = path.with_file_name(format!("opencode.sha256.tmp-{}", std::process::id()));
        fs::write(&tmp, render_sidecar(sidecar))
            .map_err(|error| format!("no se pudo escribir {}: {error}", tmp.display()))?;
        if let Err(error) = fs::rename(&tmp, path) {
            let _ = fs::remove_file(&tmp);
            return Err(format!("no se pudo renombrar el sidecar: {error}"));
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn test_dir(name: &str) -> PathBuf {
            let dir = std::env::temp_dir().join(format!(
                "rai-opencode-updater-{name}-{}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).expect("temp dir");
            dir
        }

        fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
            let file = fs::File::create(path).expect("zip file");
            let mut writer = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default();
            for (name, bytes) in entries {
                writer.start_file(*name, options).expect("zip entry");
                writer.write_all(bytes).expect("zip bytes");
            }
            writer.finish().expect("finish zip");
        }

        #[test]
        fn sidecar_roundtrips_and_tolerates_a_bom() {
            let sidecar = Sidecar {
                exe_sha256: Some("ab12".to_owned()),
                zip_sha256: Some("cd34".to_owned()),
                zip_size: Some(135_743_746),
                etag: Some("\"etag-1\"".to_owned()),
                last_modified: Some("Wed, 09 Dec 2026 20:35:49 GMT".to_owned()),
            };
            let rendered = format!("\u{feff}{}", render_sidecar(&sidecar));
            assert_eq!(parse_sidecar(&rendered), sidecar);
        }

        #[test]
        fn same_upstream_zip_requires_strong_evidence() {
            let sidecar = Sidecar {
                etag: Some("e1".to_owned()),
                last_modified: Some("lm1".to_owned()),
                zip_size: Some(100),
                ..Sidecar::default()
            };
            let etag_match = Validators {
                etag: Some("e1".to_owned()),
                last_modified: Some("other".to_owned()),
                content_length: Some(100),
            };
            // Contradicting Last-Modified vetoes even a matching ETag pair.
            assert!(!same_upstream_zip(&sidecar, &etag_match));

            let lm_and_length = Validators {
                etag: None,
                last_modified: Some("lm1".to_owned()),
                content_length: Some(100),
            };
            assert!(same_upstream_zip(&sidecar, &lm_and_length));

            let length_only = Validators {
                etag: None,
                last_modified: None,
                content_length: Some(100),
            };
            assert!(!same_upstream_zip(&sidecar, &length_only));

            // Sidecar shipped by build-dist has hashes but no validators.
            let shipped = Sidecar {
                exe_sha256: Some("aa".to_owned()),
                zip_sha256: Some("bb".to_owned()),
                zip_size: Some(100),
                ..Sidecar::default()
            };
            assert!(!same_upstream_zip(&shipped, &lm_and_length));
        }

        #[test]
        fn extract_opencode_exe_requires_the_root_entry() {
            let dir = test_dir("extract");
            let zip_path = dir.join("good.zip");
            write_zip(&zip_path, &[("opencode.exe", b"fake-exe-bytes")]);
            let exe_tmp = dir.join("out.exe");
            extract_opencode_exe(&zip_path, &exe_tmp).expect("extract");
            assert_eq!(
                fs::read(&exe_tmp).expect("read extracted"),
                b"fake-exe-bytes"
            );

            let no_exe = dir.join("no-exe.zip");
            write_zip(&no_exe, &[("readme.txt", b"hi")]);
            let error = extract_opencode_exe(&no_exe, &exe_tmp).expect_err("must fail");
            assert!(error.contains("no contiene opencode.exe"), "{error}");

            let corrupt = dir.join("corrupt.zip");
            fs::write(&corrupt, b"not a zip").expect("write corrupt");
            let error = extract_opencode_exe(&corrupt, &exe_tmp).expect_err("must fail");
            assert!(error.contains("inválido o corrupto"), "{error}");

            let _ = fs::remove_dir_all(&dir);
        }

        #[test]
        fn install_from_zip_covers_current_installed_and_deferred() {
            let dir = test_dir("install");
            let zip_path = dir.join("opencode.zip");
            write_zip(&zip_path, &[("opencode.exe", b"new-exe-bytes")]);
            let dest_exe = dir.join("opencode.exe");
            let validators = Validators::default();

            // Missing destination: installs.
            let outcome =
                install_from_zip(&zip_path, &dir, &dest_exe, None, &validators).expect("install");
            assert!(matches!(outcome, InstallOutcome::Installed { .. }));
            assert_eq!(fs::read(&dest_exe).expect("installed"), b"new-exe-bytes");

            // Identical destination hash: AlreadyCurrent, file untouched.
            let dest_hash = sha256_of_file(&dest_exe).expect("dest hash");
            let outcome =
                install_from_zip(&zip_path, &dir, &dest_exe, Some(&dest_hash), &validators)
                    .expect("current");
            assert!(matches!(outcome, InstallOutcome::AlreadyCurrent { .. }));

            // Destination blocked (a directory where the exe should land):
            // rename fails and the outcome is Deferred, not an error.
            let blocked = dir.join("blocked");
            fs::create_dir_all(blocked.join("opencode.exe")).expect("blocked dest");
            let outcome = install_from_zip(
                &zip_path,
                &blocked,
                &blocked.join("opencode.exe"),
                Some("stale-hash"),
                &validators,
            )
            .expect("deferred is not an error");
            assert!(matches!(outcome, InstallOutcome::Deferred { .. }));

            let _ = fs::remove_dir_all(&dir);
        }

        #[test]
        fn update_status_file_roundtrips_every_phase_and_replaces_atomically() {
            let dir = test_dir("status");
            let path = dir.join("opencode-update-status.json");
            for phase in [
                OpenCodeUpdatePhase::Checking,
                OpenCodeUpdatePhase::Downloading,
                OpenCodeUpdatePhase::Applying,
                OpenCodeUpdatePhase::Ready,
                OpenCodeUpdatePhase::Failed,
            ] {
                let status = OpenCodeUpdateStatus {
                    phase,
                    updated_unix_ms: 1_700_000_000_000,
                    pid: Some(4242),
                    progress_percent: Some(37),
                };
                write_update_status_file(&path, &status).expect("write status");
                let text = fs::read_to_string(&path).expect("read status");
                assert!(
                    text.contains(&format!(r#""phase":"{}""#, phase.as_str())),
                    "phase {phase:?} persisted: {text}"
                );
                assert_eq!(
                    OpenCodeUpdateStatus::from_json(&text),
                    Some(status),
                    "phase {phase:?} roundtrip"
                );
            }
            // Atomic replaces leave no tmp files behind.
            let leftovers: Vec<String> = fs::read_dir(&dir)
                .expect("status dir")
                .flatten()
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .filter(|name| name.contains(".tmp-"))
                .collect();
            assert!(leftovers.is_empty(), "tmp leftovers: {leftovers:?}");

            let _ = fs::remove_dir_all(&dir);
        }

        #[test]
        fn download_heartbeat_reports_percent_changes() {
            let mut heartbeat = DownloadHeartbeat::new();
            // Known total: publish at the first chunk, then only when the
            // whole percent changes, and reach exactly 100 at the end.
            assert_eq!(heartbeat.observe(100, Some(1000)), Some(Some(10)));
            assert_eq!(heartbeat.observe(109, Some(1000)), None);
            assert_eq!(heartbeat.observe(110, Some(1000)), Some(Some(11)));
            assert_eq!(heartbeat.observe(1000, Some(1000)), Some(Some(100)));
            assert_eq!(heartbeat.observe(1000, Some(1000)), None);
        }

        #[test]
        fn download_heartbeat_reports_bytes_when_total_is_unknown() {
            let mib = 1024 * 1024;
            let mut heartbeat = DownloadHeartbeat::new();
            assert_eq!(heartbeat.observe(mib, None), None);
            assert_eq!(heartbeat.observe(4 * mib, None), Some(None));
            assert_eq!(heartbeat.observe(5 * mib, None), None);
            assert_eq!(heartbeat.observe(8 * mib, None), Some(None));
        }
    }
}
