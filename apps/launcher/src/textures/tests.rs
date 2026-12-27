use std::cell::Cell;
use std::io::Cursor;
use std::path::PathBuf;

use super::*;

/// Serves ranges of an in-memory archive; `cut` truncates the next data range.
struct Archive {
    bytes: Vec<u8>,
    cut: Cell<Option<usize>>,
    requested: Cell<u64>,
}

impl Source for Archive {
    fn range(&self, _url: &str, range: &str) -> Result<Box<dyn Read>, Error> {
        let (from, to) = range.split_once('-').expect("range");
        let len = self.bytes.len();
        let (from, to) = if from.is_empty() {
            (len.saturating_sub(to.parse().expect("suffix")), len)
        } else {
            let to: usize = to.parse().expect("to");
            (from.parse().expect("from"), to + 1)
        };
        let mut data = self.bytes[from..to.min(len)].to_vec();
        // Entry data starts right after its local header; the tail starts at 0.
        if data.len() > 1000 && from > 0 && from < 1000 {
            self.requested.set(data.len() as u64);
            if let Some(cut) = self.cut.take() {
                data.truncate(cut);
            }
        }
        Ok(Box::new(Cursor::new(data)))
    }
}

/// Incompressible enough that the entry spans several kilobytes.
fn content() -> Vec<u8> {
    (0..5000u32)
        .flat_map(|i| i.wrapping_mul(2_654_435_761).to_le_bytes())
        .collect()
}

fn fixture(name: &str) -> (PathBuf, Archive, Vec<Job>) {
    let dir = std::env::temp_dir().join(format!("rai-textures-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file("A_Color.jpg", zip::write::SimpleFileOptions::default())
        .expect("entry");
    zip.write_all(&content()).expect("bytes");
    let archive = Archive {
        bytes: zip.finish().expect("zip").into_inner(),
        cut: Cell::new(None),
        requested: Cell::new(0),
    };
    let jobs = vec![Job {
        url: "https://example.invalid/a.zip".to_owned(),
        files: vec![LibraryFile {
            url: "https://example.invalid/a.zip".into(),
            name: "a.jpg".to_owned(),
            entry: "A_Color.jpg".to_owned(),
            size: content().len() as u64,
            sha256: hex::encode(Sha256::digest(content())),
        }],
    }];
    (dir, archive, jobs)
}

fn run(archive: &Archive, jobs: &[Job], dir: &Path) -> Result<(), Error> {
    download(archive, jobs, dir, &AtomicBool::new(false), &mut |_| {})
}

#[test]
fn resumes_an_interrupted_download() {
    let (dir, archive, jobs) = fixture("resume");
    archive.cut.set(Some(1500));
    assert!(run(&archive, &jobs, &dir).is_err());
    assert_eq!(fs::metadata(dir.join("a.jpg.part")).unwrap().len(), 1500);
    assert!(!dir.join("a.jpg").exists());
    let first = archive.requested.get();

    run(&archive, &jobs, &dir).expect("resume");
    assert_eq!(fs::read(dir.join("a.jpg")).unwrap(), content());
    assert!(!dir.join("a.jpg.part").exists());
    assert!(first > 1500);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_a_wrong_hash() {
    let (dir, archive, mut jobs) = fixture("hash");
    jobs[0].files[0].sha256 = "0".repeat(64);
    assert!(run(&archive, &jobs, &dir).is_err());
    assert!(!dir.join("a.jpg").exists());
    assert!(!dir.join("a.jpg.part").exists());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_content_larger_than_pinned() {
    let (dir, archive, mut jobs) = fixture("size");
    jobs[0].files[0].size = 10;
    assert!(run(&archive, &jobs, &dir).is_err());
    assert!(!dir.join("a.jpg").exists());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn cancel_stops_before_writing() {
    let (dir, archive, jobs) = fixture("cancel");
    let cancel = AtomicBool::new(true);
    let result = download(&archive, &jobs, &dir, &cancel, &mut |_| {});
    assert_eq!(result, Err(Error::Cancelled));
    assert!(!dir.join("a.jpg").exists());
    let _ = fs::remove_dir_all(dir);
}
