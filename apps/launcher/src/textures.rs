//! On-demand download of the CC0 figure textures.
//!
//! Only the files listed in the embedded manifest are read from each archive
//! (HTTP ranges into the ZIP), and every destination name comes from the
//! manifest, never from the archive. Partial downloads resume from
//! `<file>.part` and nothing is published before its SHA-256 matches.

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flate2::read::DeflateDecoder;
use rai_engine_core::texture_library::{self, LibraryFile};
use sha2::{Digest, Sha256};

/// Generic on purpose: requests carry nothing about the user or the machine.
const USER_AGENT: &str = "asset-fetcher/1.0";
const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_DIRECTORY_BYTES: u64 = 1024 * 1024;
/// ZIP end record plus the longest possible comment.
const TAIL_BYTES: u64 = 65_557;
const NETWORK_TIMEOUT: Duration = Duration::from_secs(60);
/// Consecutive failed materials before giving up (offline).
const MAX_FAILURES_IN_A_ROW: u32 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TexturePhase {
    Missing {
        remaining: u64,
    },
    Downloading {
        received: u64,
        total: u64,
    },
    Failed {
        remaining: u64,
        error: String,
    },
    /// `now` is set when this session downloaded them.
    Installed {
        now: bool,
    },
}

/// Files of one archive that are still missing.
struct Job {
    url: String,
    files: Vec<LibraryFile>,
}

#[derive(Debug, PartialEq, Eq)]
enum Error {
    Cancelled,
    Failed(String),
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::Failed(error.to_string())
    }
}

fn failed(message: impl Into<String>) -> Error {
    Error::Failed(message.into())
}

/// Byte-range reader of a remote archive.
trait Source {
    /// `range` is the value after `bytes=`.
    fn range(&self, url: &str, range: &str) -> Result<Box<dyn Read>, Error>;
}

struct Http(ureq::Agent);

impl Http {
    fn new() -> Self {
        Self(
            ureq::AgentBuilder::new()
                .https_only(true)
                .user_agent(USER_AGENT)
                .timeout_connect(NETWORK_TIMEOUT)
                .timeout_read(NETWORK_TIMEOUT)
                .build(),
        )
    }
}

impl Source for Http {
    fn range(&self, url: &str, range: &str) -> Result<Box<dyn Read>, Error> {
        let response = self
            .0
            .get(url)
            .set("Range", &format!("bytes={range}"))
            .call()
            .map_err(|error| failed(error.to_string()))?;
        // Anything but 206 would hand us the whole archive.
        if response.status() != 206 {
            return Err(failed(format!(
                "HTTP {} for a range request",
                response.status()
            )));
        }
        Ok(Box::new(response.into_reader()))
    }
}

/// Handle shared by the UI and the download thread.
#[derive(Clone)]
pub struct TextureDownload {
    phase: Arc<Mutex<TexturePhase>>,
    cancel: Arc<AtomicBool>,
}

impl TextureDownload {
    pub fn new() -> Self {
        let remaining = remaining_bytes(&pending_jobs(), &texture_library::download_dir());
        let phase = if remaining == 0 {
            TexturePhase::Installed { now: false }
        } else {
            TexturePhase::Missing { remaining }
        };
        Self {
            phase: Arc::new(Mutex::new(phase)),
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn phase(&self) -> TexturePhase {
        self.phase
            .lock()
            .map_or(TexturePhase::Installed { now: false }, |p| p.clone())
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// Starts or resumes the download; ignored while one is running.
    pub fn start(&self) {
        if matches!(self.phase(), TexturePhase::Downloading { .. }) {
            return;
        }
        self.cancel.store(false, Ordering::Relaxed);
        set(
            &self.phase,
            TexturePhase::Downloading {
                received: 0,
                total: pending_bytes(&pending_jobs()),
            },
        );
        let shared = self.clone();
        let spawn = std::thread::Builder::new()
            .name("rai-texture-download".to_owned())
            .spawn(move || shared.run());
        if let Err(error) = spawn {
            set(
                &self.phase,
                TexturePhase::Failed {
                    remaining: pending_bytes(&pending_jobs()),
                    error: error.to_string(),
                },
            );
        }
    }

    fn run(&self) {
        let dir = texture_library::download_dir();
        let jobs = pending_jobs();
        let total = pending_bytes(&jobs);
        let result = download(&Http::new(), &jobs, &dir, &self.cancel, &mut |received| {
            set(&self.phase, TexturePhase::Downloading { received, total });
        });
        let remaining = remaining_bytes(&pending_jobs(), &dir);
        set(
            &self.phase,
            match result {
                Ok(()) => TexturePhase::Installed { now: true },
                Err(Error::Cancelled) => TexturePhase::Missing { remaining },
                Err(Error::Failed(error)) => {
                    eprintln!("[launcher] texturas: {error}");
                    TexturePhase::Failed { remaining, error }
                }
            },
        );
    }
}

fn set(phase: &Mutex<TexturePhase>, next: TexturePhase) {
    if let Ok(mut phase) = phase.lock() {
        *phase = next;
    }
}

fn pending_jobs() -> Vec<Job> {
    let mut jobs: Vec<Job> = Vec::new();
    for material in texture_library::materials() {
        for file in material.files() {
            if file.is_present() {
                continue;
            }
            match jobs.iter_mut().find(|job| job.url == file.url) {
                Some(job) => job.files.push(file),
                None => jobs.push(Job {
                    url: file.url.clone(),
                    files: vec![file],
                }),
            }
        }
    }
    jobs
}

fn pending_bytes(jobs: &[Job]) -> u64 {
    jobs.iter()
        .flat_map(|job| &job.files)
        .map(|file| file.size)
        .sum()
}

/// Pending size minus what partial downloads already hold.
fn remaining_bytes(jobs: &[Job], dir: &Path) -> u64 {
    jobs.iter()
        .flat_map(|job| &job.files)
        .map(|file| {
            let part = fs::metadata(dir.join(format!("{}.part", file.name)));
            file.size.saturating_sub(part.map_or(0, |m| m.len()))
        })
        .sum()
}

/// `progress` receives the bytes obtained so far, out of [`pending_bytes`].
fn download(
    source: &dyn Source,
    jobs: &[Job],
    dir: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64),
) -> Result<(), Error> {
    fs::create_dir_all(dir)?;
    let mut done = 0;
    let mut failures = 0;
    let mut last_error = None;
    for job in jobs {
        let result = (|| {
            let entries = read_directory(source, &job.url, cancel)?;
            let mut finished = done;
            for file in &job.files {
                let entry = entries
                    .get(&file.entry)
                    .ok_or_else(|| failed(format!("{} is not in the archive", file.entry)))?;
                fetch_file(source, &job.url, entry, file, dir, cancel, &mut |bytes| {
                    progress(finished + bytes);
                })?;
                finished += file.size;
                progress(finished);
            }
            Ok(())
        })();
        done += job.files.iter().map(|file| file.size).sum::<u64>();
        match result {
            Ok(()) => failures = 0,
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            Err(error) => {
                failures += 1;
                last_error = Some(error);
                if failures == MAX_FAILURES_IN_A_ROW {
                    break;
                }
            }
        }
    }
    last_error.map_or(Ok(()), Err)
}

struct Entry {
    method: u16,
    compressed: u64,
    header: u64,
}

fn u16_at(data: &[u8], at: usize) -> Result<u16, Error> {
    data.get(at..at + 2)
        .and_then(|b| b.try_into().ok())
        .map(u16::from_le_bytes)
        .ok_or_else(|| failed("truncated ZIP"))
}

fn u32_at(data: &[u8], at: usize) -> Result<u32, Error> {
    data.get(at..at + 4)
        .and_then(|b| b.try_into().ok())
        .map(u32::from_le_bytes)
        .ok_or_else(|| failed("truncated ZIP"))
}

/// Reads a range into memory, never more than `limit` bytes.
fn read_range(
    source: &dyn Source,
    url: &str,
    range: &str,
    limit: u64,
    cancel: &AtomicBool,
) -> Result<Vec<u8>, Error> {
    if cancel.load(Ordering::Relaxed) {
        return Err(Error::Cancelled);
    }
    let mut data = Vec::new();
    source
        .range(url, range)?
        .take(limit)
        .read_to_end(&mut data)?;
    Ok(data)
}

/// Central directory of the remote ZIP (no ZIP64: archives are below 4 GB).
fn read_directory(
    source: &dyn Source,
    url: &str,
    cancel: &AtomicBool,
) -> Result<HashMap<String, Entry>, Error> {
    let tail = read_range(source, url, &format!("-{TAIL_BYTES}"), TAIL_BYTES, cancel)?;
    let end = tail
        .windows(4)
        .rposition(|w| w == b"PK\x05\x06")
        .ok_or_else(|| failed("not a ZIP archive"))?;
    let size = u64::from(u32_at(&tail, end + 12)?);
    let offset = u64::from(u32_at(&tail, end + 16)?);
    if size == 0 || size > MAX_DIRECTORY_BYTES {
        return Err(failed("unexpected ZIP directory"));
    }
    let range = format!("{offset}-{}", offset + size - 1);
    let directory = read_range(source, url, &range, size, cancel)?;

    let mut entries = HashMap::new();
    let mut at = 0;
    while at + 46 <= directory.len() {
        if u32_at(&directory, at)? != 0x0201_4b50 {
            return Err(failed("corrupt ZIP directory"));
        }
        let name_length = usize::from(u16_at(&directory, at + 28)?);
        let name = directory
            .get(at + 46..at + 46 + name_length)
            .ok_or_else(|| failed("truncated ZIP"))?;
        entries.insert(
            String::from_utf8_lossy(name).into_owned(),
            Entry {
                method: u16_at(&directory, at + 10)?,
                compressed: u64::from(u32_at(&directory, at + 20)?),
                header: u64::from(u32_at(&directory, at + 42)?),
            },
        );
        at += 46
            + name_length
            + usize::from(u16_at(&directory, at + 30)?)
            + usize::from(u16_at(&directory, at + 32)?);
    }
    Ok(entries)
}

fn fetch_file(
    source: &dyn Source,
    url: &str,
    entry: &Entry,
    file: &LibraryFile,
    dir: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64),
) -> Result<(), Error> {
    if file.size > MAX_FILE_BYTES || entry.compressed > MAX_FILE_BYTES || entry.compressed == 0 {
        return Err(failed(format!("{} has an unexpected size", file.entry)));
    }
    if entry.method != 0 && entry.method != 8 {
        return Err(failed(format!("{} uses unknown compression", file.entry)));
    }

    let part = dir.join(format!("{}.part", file.name));
    let mut done = fs::metadata(&part).map_or(0, |m| m.len());
    if done > entry.compressed {
        fs::remove_file(&part)?;
        done = 0;
    }
    if done < entry.compressed {
        let range = format!("{}-{}", entry.header, entry.header + 29);
        let header = read_range(source, url, &range, 30, cancel)?;
        let start =
            entry.header + 30 + u64::from(u16_at(&header, 26)?) + u64::from(u16_at(&header, 28)?);
        let range = format!("{}-{}", start + done, start + entry.compressed - 1);
        let mut reader = source.range(url, &range)?.take(entry.compressed - done);
        let mut output = OpenOptions::new().create(true).append(true).open(&part)?;
        let mut buffer = [0u8; 64 * 1024];
        while done < entry.compressed {
            if cancel.load(Ordering::Relaxed) {
                return Err(Error::Cancelled);
            }
            let read = reader.read(&mut buffer)?;
            if read == 0 {
                return Err(failed("connection closed early"));
            }
            output.write_all(&buffer[..read])?;
            done += read as u64;
            progress(done.saturating_mul(file.size) / entry.compressed);
        }
    }

    let data = unpack(&part, entry.method, file.size);
    if !data.as_ref().is_ok_and(|data| {
        data.len() as u64 == file.size && hex::encode(Sha256::digest(data)) == file.sha256
    }) {
        fs::remove_file(&part)?;
        return Err(failed(format!(
            "{} does not match the pinned SHA-256",
            file.entry
        )));
    }
    let staged = dir.join(format!("{}.tmp", file.name));
    fs::write(&staged, data?)?;
    fs::rename(&staged, dir.join(&file.name))?;
    fs::remove_file(&part)?;
    Ok(())
}

/// Decompresses a finished part, reading at most one byte past `size`.
fn unpack(part: &Path, method: u16, size: u64) -> Result<Vec<u8>, Error> {
    let input = File::open(part)?;
    let mut data = Vec::new();
    if method == 8 {
        DeflateDecoder::new(input)
            .take(size + 1)
            .read_to_end(&mut data)?;
    } else {
        input.take(size + 1).read_to_end(&mut data)?;
    }
    Ok(data)
}

#[cfg(test)]
mod tests;
