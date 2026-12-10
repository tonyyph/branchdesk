//! Stage 15 gate: a real full disk (not a simulated error). A 4 MB disk image
//! is created with `hdiutil`, attached without showing in Finder
//! (`-nobrowse`) and detached at the end. On it: the store and a capture
//! recording run until the disk is full.
//!
//! Not part of `pnpm test` (it mounts a volume). Run:
//! `BRANCHDESK_DISK_GATE=1 cargo test --manifest-path src-tauri/Cargo.toml --test disk_full -- --ignored --nocapture`

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use branchdesk_lib::capture::recorder::{RecordStatus, Recorder, file_opener};
use branchdesk_lib::capture::{ItemKind, LiveItem};
use branchdesk_lib::storage::{DB_FILE, Store, StoreError};

struct Volume {
    mount: PathBuf,
    image: PathBuf,
}

impl Volume {
    fn create(tag: &str) -> Self {
        let base =
            std::env::temp_dir().join(format!("branchdesk-disk-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let image = base.join("tiny.dmg");
        let mount = base.join("mnt");
        std::fs::create_dir_all(&mount).unwrap();
        let ok = Command::new("hdiutil")
            .args([
                "create", "-size", "4m", "-fs", "HFS+", "-volname", "BDFULL", "-layout", "NONE",
            ])
            .arg(&image)
            .status()
            .unwrap()
            .success();
        assert!(ok, "hdiutil create");
        let ok = Command::new("hdiutil")
            .args(["attach", "-nobrowse", "-noautoopen", "-mountpoint"])
            .arg(&mount)
            .arg(&image)
            .status()
            .unwrap()
            .success();
        assert!(ok, "hdiutil attach");
        Self { mount, image }
    }
}

impl Drop for Volume {
    fn drop(&mut self) {
        let _ = Command::new("hdiutil")
            .args(["detach", "-force"])
            .arg(&self.mount)
            .status();
        let _ = std::fs::remove_file(&self.image);
        if let Some(p) = self.image.parent() {
            let _ = std::fs::remove_dir_all(p);
        }
    }
}

fn free_bytes(p: &Path) -> u64 {
    let out = Command::new("df").arg("-k").arg(p).output().unwrap();
    let s = String::from_utf8_lossy(&out.stdout);
    let line = s.lines().nth(1).unwrap_or("");
    line.split_whitespace()
        .nth(3)
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0)
        * 1024
}

fn line(seq: u64) -> LiveItem {
    LiveItem {
        seq,
        generation: 1,
        at_ms: 0,
        kind: ItemKind::Line,
        text: format!("{{\"seq\":{seq},\"pad\":\"{}\"}}", "z".repeat(400)),
        operation: None,
        step: None,
        request_id: None,
        invalid_utf8: false,
        truncated: false,
        partial: false,
        log: None,
        stream: None,
    }
}

#[test]
#[ignore = "mounts a disk image; run with BRANCHDESK_DISK_GATE=1"]
fn a_really_full_disk() {
    if std::env::var_os("BRANCHDESK_DISK_GATE").is_none() {
        eprintln!("BRANCHDESK_DISK_GATE not set: skipped");
        return;
    }
    let vol = Volume::create("full");
    eprintln!(
        "volume {} free {} bytes",
        vol.mount.display(),
        free_bytes(&vol.mount)
    );

    // 1) recording until the disk is full: stops recording, says why, live goes on
    let path = vol.mount.join("capture.jsonl");
    let mut rec = Recorder::start(path.clone(), 64 * 1024 * 1024, file_opener());
    let mut offered = 0;
    for seq in 1..=20_000 {
        rec.offer(&line(seq));
        offered += 1;
        if seq % 500 == 0 {
            std::thread::sleep(Duration::from_millis(5));
            if rec.snapshot().status == RecordStatus::DiskFull {
                break;
            }
        }
    }
    rec.finish(Duration::from_secs(5));
    let snap = rec.snapshot();
    eprintln!(
        "recorder: offered {offered}, {:?}, {} lines, {} bytes, message {:?}",
        snap.status, snap.lines, snap.bytes, snap.message
    );
    assert_eq!(snap.status, RecordStatus::DiskFull);
    assert!(snap.lines > 1000, "it filled the disk with lines first");
    // every complete line in the file parses (no torn JSON before the last line)
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    assert!(text.ends_with('\n'), "the file ends on a whole line");
    assert_eq!(
        snap.lines,
        lines.len() as u64,
        "reported lines = lines in the file"
    );
    assert_eq!(snap.bytes, text.len() as u64, "reported bytes = file size");
    for l in &lines {
        assert!(
            serde_json::from_str::<serde_json::Value>(l).is_ok(),
            "torn line: {}",
            &l[..l.len().min(80)]
        );
    }

    let rec_file_bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    eprintln!(
        "recording file: {rec_file_bytes} bytes, {} whole lines parsed",
        lines.len()
    );
    // free the space the recording took before the store test
    let _ = std::fs::remove_file(&path);

    // 2) store: notes until the disk refuses
    let db = vol.mount.join("data").join(DB_FILE);
    let mut store = Store::open(&db).unwrap();
    // room to give back later: freed in step 3
    std::fs::write(vol.mount.join("filler"), vec![0u8; 512 * 1024]).unwrap();
    let ws = store.open_default_workspace().unwrap();
    let inv = store.create_investigation(&ws.id, "disk full").unwrap();
    let first = store
        .create_note(&inv.id, None, "written before the disk filled")
        .unwrap();
    let mut saved = 1usize;
    let err = loop {
        match store.create_note(&inv.id, None, &"n".repeat(50_000)) {
            Ok(_) => saved += 1,
            Err(e) => break e,
        }
        assert!(saved < 1000, "the disk never filled");
    };
    eprintln!("store: {saved} notes saved, then: {err} ({})", err.code());
    assert_eq!(err, StoreError::DiskFull);
    // what was acknowledged is readable, from this connection and a new one
    assert_eq!(
        store.note(&first.id).unwrap().body,
        "written before the disk filled"
    );
    assert_eq!(store.notes(&inv.id).unwrap().len(), saved);
    drop(store);

    // 3) space freed: the store writes again and the data is intact
    let _ = std::fs::remove_file(vol.mount.join("filler"));
    let mut store = Store::open(&db).unwrap();
    assert!(store.integrity_ok().unwrap());
    store
        .create_note(&inv.id, None, "after freeing space")
        .unwrap();
    assert_eq!(store.notes(&inv.id).unwrap().len(), saved + 1);
    eprintln!("after freeing space: saved again, integrity ok");
}
