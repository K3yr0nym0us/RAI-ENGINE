use super::types::align_up;
use super::*;
use std::fs;
use std::io::Cursor;
use std::path::PathBuf;

fn sample_entries() -> Vec<(String, EntryKind, Vec<u8>)> {
    vec![
        (
            MANIFEST_ENTRY.to_string(),
            EntryKind::Manifest,
            b"RAISAVE\0manifest-bytes-that-repeat-manifest-bytes-that-repeat".repeat(4),
        ),
        (
            "sounds/hit.wav".to_string(),
            EntryKind::Asset,
            b"RIFF....WAVEfmt ".repeat(16),
        ),
        (
            "imported/models/hero.raiasset".to_string(),
            EntryKind::Model,
            b"RAIA-baked-already-compressed-bytes".repeat(8),
        ),
        (
            "i18n/ui.json".to_string(),
            EntryKind::Catalog,
            br#"{"locale":"es","namespace":"ui","entries":{"hello":"hola"}}"#.to_vec(),
        ),
    ]
}

fn build(entries: &[(String, EntryKind, Vec<u8>)]) -> Vec<u8> {
    let inputs: Vec<EntryInput<'_>> = entries
        .iter()
        .map(|(name, kind, data)| EntryInput::bytes(name, *kind, data))
        .collect();
    let mut out = Vec::new();
    write_container(&mut out, &inputs).expect("write container");
    out
}

fn open(bytes: &[u8]) -> ContainerReader<Cursor<&[u8]>> {
    ContainerReader::open(Cursor::new(bytes)).expect("open container")
}

#[test]
fn roundtrips_entries_and_selective_read() {
    let entries = sample_entries();
    let bytes = build(&entries);
    let mut reader = open(&bytes);
    assert_eq!(reader.header().version, CONTAINER_FORMAT_VERSION);
    assert_eq!(reader.entries().len(), entries.len());
    for (name, kind, data) in &entries {
        let info = reader.entry(name).expect("entry in index");
        assert_eq!(info.kind, *kind);
        assert_eq!(info.raw_size as usize, data.len());
        let back = reader.read_entry(name).expect("read entry");
        assert_eq!(&back, data, "{name}");
    }
    // Selective: reading only the manifest works without touching others.
    let manifest = reader.read_entry(MANIFEST_ENTRY).unwrap();
    assert_eq!(manifest, entries[0].2);
}

#[test]
fn compresses_by_kind_model_stays_stored() {
    let bytes = build(&sample_entries());
    let reader = open(&bytes);
    let manifest = reader.entry(MANIFEST_ENTRY).unwrap();
    assert_eq!(manifest.codec, EntryCodec::Lz4);
    assert!(manifest.stored_size < manifest.raw_size);
    let model = reader.entry("imported/models/hero.raiasset").unwrap();
    assert_eq!(model.codec, EntryCodec::Store);
    assert_eq!(model.stored_size, model.raw_size);
}

#[test]
fn rejects_foreign_magic_distinguishable_from_manifest_errors() {
    let error = ContainerReader::open(Cursor::new(&b"not a container"[..]))
        .err()
        .expect("foreign file must be rejected");
    assert!(error.contains("contenedor .raisave"), "{error}");
    assert!(error.contains("RAIS"), "{error}");
    assert!(!error.contains("RAISAVE"), "{error}");
}

#[test]
fn rejects_unknown_version() {
    let mut bytes = build(&sample_entries());
    bytes[4..6].copy_from_slice(&(CONTAINER_FORMAT_VERSION + 1).to_le_bytes());
    let error = ContainerReader::open(Cursor::new(&bytes[..]))
        .err()
        .expect("unknown version must be rejected");
    assert!(error.contains("versión de contenedor .raisave"), "{error}");
    assert!(error.contains("no soportada"), "{error}");
}

#[test]
fn rejects_truncated_header_directory_and_data() {
    let bytes = build(&sample_entries());
    for cut in [
        8usize,
        CONTAINER_HEADER_SIZE - 1,
        CONTAINER_HEADER_SIZE + 10,
    ] {
        let error = ContainerReader::open(Cursor::new(&bytes[..cut]))
            .err()
            .expect("truncated container must be rejected");
        assert!(error.contains("contenedor .raisave"), "{error}");
    }
    // Truncated entry data: the index points past the end of the file.
    let truncated = &bytes[..bytes.len() - 3];
    let error = ContainerReader::open(Cursor::new(truncated))
        .err()
        .expect("truncated entry data must be rejected");
    assert!(error.contains("contenedor .raisave"), "{error}");
    assert!(error.contains("truncado"), "{error}");
}

#[test]
fn rejects_unknown_codec() {
    let mut bytes = build(&sample_entries());
    let codec_at = CONTAINER_HEADER_SIZE + 6;
    bytes[codec_at] = 99;
    let error = ContainerReader::open(Cursor::new(&bytes[..]))
        .err()
        .expect("unknown codec must be rejected");
    assert!(error.contains("códec desconocido"), "{error}");
}

#[test]
fn rejects_entry_whose_size_mismatches_the_index() {
    // LZ4 carries no checksum, so a payload/index disagreement is caught
    // by comparing the decompressed size against the directory.
    let mut bytes = build(&sample_entries());
    let at = CONTAINER_HEADER_SIZE + 8; // raw_size of the first entry
    let raw_size = u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap());
    bytes[at..at + 8].copy_from_slice(&(raw_size + 1).to_le_bytes());
    let mut reader = open(&bytes);
    let error = reader
        .read_entry(MANIFEST_ENTRY)
        .expect_err("size mismatch must be rejected");
    assert!(error.contains("contenedor .raisave"), "{error}");
    // The prepended size no longer matches the (tampered) directory size.
    assert!(error.contains("tamaño LZ4 distinto"), "{error}");
}

#[test]
fn writer_rejects_traversal_duplicates_and_absolute_names() {
    for name in [
        "../evil.txt",
        "/abs.txt",
        "a//b.txt",
        "C:/evil.txt",
        "",
        "CON.txt",
        "sounds/com1.wav",
        "file.txt:stream",
        "nul",
    ] {
        let entries = [EntryInput::bytes(name, EntryKind::Asset, b"x")];
        let mut out = Vec::new();
        let error = write_container(&mut out, &entries).expect_err("invalid name must be rejected");
        assert!(error.contains("inválido"), "{error}");
    }
    let dup = [
        EntryInput::bytes("a.wav", EntryKind::Asset, b"x"),
        EntryInput::bytes("a.wav", EntryKind::Asset, b"y"),
    ];
    let mut out = Vec::new();
    let error = write_container(&mut out, &dup).expect_err("duplicate must be rejected");
    assert!(error.contains("duplicada"), "{error}");
}

#[test]
fn extracts_to_a_directory_tree() {
    let entries = sample_entries();
    let bytes = build(&entries);
    let mut reader = open(&bytes);
    let dir = std::env::temp_dir().join(format!(
        "rai-container-extract-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let count = reader.extract_to(&dir).expect("extract container");
    assert_eq!(count, entries.len());
    for (name, _, data) in &entries {
        let mut path = PathBuf::from(&dir);
        for part in name.split('/') {
            path.push(part);
        }
        assert_eq!(&fs::read(&path).unwrap(), data, "{name}");
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn empty_container_roundtrips() {
    let mut out = Vec::new();
    let report = write_container(&mut out, &[]).expect("write empty container");
    assert_eq!(report.entries, 0);
    let reader = open(&out);
    assert!(reader.entries().is_empty());
    assert!(has_container_magic(&out));
}

// --- Crafted containers: bytes built by hand (not via the writer) ---
struct Crafted<'a> {
    name: &'a str,
    kind: u8,
    codec: u8,
    raw_size: u64,
    stored_size: u64,
    body: &'a [u8],
}

fn crafted(entries: &[Crafted<'_>]) -> Vec<u8> {
    let count = entries.len() as u64;
    let directory_offset = CONTAINER_HEADER_SIZE as u64;
    let names_offset = directory_offset + count * CONTAINER_ENTRY_SIZE as u64;
    let names_len: u64 = entries.iter().map(|e| e.name.len() as u64).sum();
    let data_offset = align_up(names_offset + names_len, CONTAINER_ALIGNMENT);
    let mut offsets = Vec::with_capacity(entries.len());
    let mut cursor = data_offset;
    for entry in entries {
        cursor = align_up(cursor, CONTAINER_ALIGNMENT);
        offsets.push(cursor);
        cursor += entry.body.len() as u64;
    }
    let mut out = vec![0u8; CONTAINER_HEADER_SIZE];
    out[0..4].copy_from_slice(CONTAINER_MAGIC);
    out[4..6].copy_from_slice(&CONTAINER_FORMAT_VERSION.to_le_bytes());
    out[6..8].copy_from_slice(&(CONTAINER_HEADER_SIZE as u16).to_le_bytes());
    out[8..16].copy_from_slice(&count.to_le_bytes());
    out[16..24].copy_from_slice(&directory_offset.to_le_bytes());
    out[24..32].copy_from_slice(&names_offset.to_le_bytes());
    out[32..40].copy_from_slice(&names_len.to_le_bytes());
    out[40..48].copy_from_slice(&data_offset.to_le_bytes());
    let mut name_offset = 0u32;
    for (entry, offset) in entries.iter().zip(&offsets) {
        let mut record = [0u8; CONTAINER_ENTRY_SIZE];
        record[0..4].copy_from_slice(&name_offset.to_le_bytes());
        record[4..6].copy_from_slice(&(entry.name.len() as u16).to_le_bytes());
        record[6] = entry.codec;
        record[7] = entry.kind;
        record[8..16].copy_from_slice(&entry.raw_size.to_le_bytes());
        record[16..24].copy_from_slice(&entry.stored_size.to_le_bytes());
        record[24..32].copy_from_slice(&offset.to_le_bytes());
        out.extend_from_slice(&record);
        name_offset += entry.name.len() as u32;
    }
    for entry in entries {
        out.extend_from_slice(entry.name.as_bytes());
    }
    for (entry, offset) in entries.iter().zip(&offsets) {
        out.resize(*offset as usize, 0);
        out.extend_from_slice(entry.body);
    }
    out
}

fn crafted_entry(name: &str) -> Crafted<'_> {
    Crafted {
        name,
        kind: 1,
        codec: 0,
        raw_size: 1,
        stored_size: 1,
        body: b"x",
    }
}

#[test]
fn reader_rejects_zip_slip_and_absolute_names() {
    for name in ["../evil.txt", "/abs.txt"] {
        let bytes = crafted(&[crafted_entry(name)]);
        let error = ContainerReader::open(Cursor::new(&bytes[..]))
            .err()
            .expect("crafted dangerous name must be rejected");
        assert!(error.contains("inválido"), "{name}: {error}");
    }
}

#[test]
fn reader_rejects_duplicate_entries() {
    let bytes = crafted(&[crafted_entry("a.wav"), crafted_entry("a.wav")]);
    let error = ContainerReader::open(Cursor::new(&bytes[..]))
        .err()
        .expect("crafted duplicates must be rejected");
    assert!(error.contains("duplicada"), "{error}");
}

#[test]
fn reader_rejects_unknown_entry_kind() {
    let entry = Crafted {
        kind: 99,
        ..crafted_entry("a.wav")
    };
    let bytes = crafted(&[entry]);
    let error = ContainerReader::open(Cursor::new(&bytes[..]))
        .err()
        .expect("unknown kind must be rejected");
    assert!(error.contains("tipo de entrada desconocido"), "{error}");
}

#[test]
fn reader_rejects_store_size_mismatch() {
    let entry = Crafted {
        raw_size: 5,
        stored_size: 3,
        body: b"abc",
        ..crafted_entry("a.wav")
    };
    let bytes = crafted(&[entry]);
    let error = ContainerReader::open(Cursor::new(&bytes[..]))
        .err()
        .expect("stored/raw mismatch must be rejected");
    assert!(error.contains("tamaños no coinciden"), "{error}");
}

#[test]
fn rejects_a_malicious_lz4_prepended_size_without_allocating() {
    // A prepended u32 of 4 GiB must be rejected against the directory
    // size before any decompression buffer is allocated from it.
    let mut bytes = build(&sample_entries());
    let reader = open(&bytes);
    let offset = reader.entry(MANIFEST_ENTRY).unwrap().offset as usize;
    drop(reader);
    bytes[offset..offset + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    let mut reader = open(&bytes);
    let error = reader
        .read_entry(MANIFEST_ENTRY)
        .expect_err("malicious prepended size must be rejected");
    assert!(error.contains("tamaño LZ4 distinto"), "{error}");
}

#[test]
fn manifest_entry_stays_opaque_to_the_container() {
    // The manifest entry carries its own RAISAVE framing; the container
    // must not interpret it, and container validation must not be
    // satisfied by a bare manifest document.
    let manifest =
        crate::save_format::encode(&serde_json::json!({"type": "2D"})).expect("encode manifest");
    let bytes = build(&[(
        MANIFEST_ENTRY.to_string(),
        EntryKind::Manifest,
        manifest.clone(),
    )]);
    let mut reader = open(&bytes);
    let back = reader.read_entry(MANIFEST_ENTRY).unwrap();
    assert_eq!(back, manifest);
    assert!(crate::save_format::decode_value(&back).is_ok());
    let error = ContainerReader::open(Cursor::new(&manifest[..]))
        .err()
        .expect("a bare manifest is not a container");
    assert!(error.contains("contenedor .raisave"), "{error}");
}

#[test]
fn saving_from_a_folder_replaces_the_project_and_keeps_it_on_failure() {
    let root = std::env::temp_dir().join(format!("rai-container-atomic-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let staging = root.join("staging");
    fs::create_dir_all(&staging).unwrap();
    let out = root.join("out");
    let target = out.join("game.raisave");
    fs::write(staging.join(MANIFEST_ENTRY), b"first").unwrap();
    write_container_from_dir(&staging, &target, |_| EntryKind::Asset).unwrap();
    fs::write(staging.join(MANIFEST_ENTRY), b"second").unwrap();
    write_container_from_dir(&staging, &target, |_| EntryKind::Asset).unwrap();

    // A save that cannot replace the file leaves it, and nothing else, behind.
    let original = fs::metadata(&target).unwrap().permissions();
    let mut locked = original.clone();
    locked.set_readonly(true);
    fs::set_permissions(&target, locked).unwrap();
    fs::write(staging.join(MANIFEST_ENTRY), b"third").unwrap();
    assert!(write_container_from_dir(&staging, &target, |_| EntryKind::Asset).is_err());
    fs::set_permissions(&target, original).unwrap();

    let mut reader = ContainerReader::open(fs::File::open(&target).unwrap()).unwrap();
    assert_eq!(reader.read_entry(MANIFEST_ENTRY).unwrap(), b"second");
    assert_eq!(fs::read_dir(&out).unwrap().count(), 1);
    let _ = fs::remove_dir_all(root);
}
