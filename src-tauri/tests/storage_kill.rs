//! Kill/reopen: a child process saves a note as fast as it can and prints
//! `committed <n>` after each `save_note` returns. The parent SIGKILLs it
//! mid-stream, reopens the database and checks that it is intact and that
//! every acknowledged save is there. 10 rounds on the same file.

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use branchdesk_lib::storage::{DB_FILE, Store};

const CHILD_ENV: &str = "BRANCHDESK_KILL_CHILD_DB";
const ROUNDS: usize = 10;

#[test]
fn kill_child_writer() {
    // Only does work when spawned by `kill_and_reopen_keeps_acknowledged_saves`.
    let Some(path) = std::env::var_os(CHILD_ENV) else {
        return;
    };
    let note_id = std::env::var("BRANCHDESK_KILL_CHILD_NOTE").unwrap();
    let mut store = Store::open(&PathBuf::from(path)).unwrap();
    let mut note = store.note(&note_id).unwrap();
    loop {
        let n = note.revision; // the body records which revision it was written on top of
        note = store
            .save_note(&note_id, &format!("edit on top of r{n}"), n)
            .unwrap();
        println!("committed {}", note.revision);
    }
}

#[test]
fn kill_and_reopen_keeps_acknowledged_saves() {
    let dir = std::env::temp_dir().join(format!("branchdesk-kill-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join(DB_FILE);

    let note_id = {
        let mut s = Store::open(&db).unwrap();
        let ws = s.open_default_workspace().unwrap();
        let inv = s.create_investigation(&ws.id, "kill test").unwrap();
        s.create_note(&inv.id, None, "start").unwrap().id
    };

    let exe = std::env::current_exe().unwrap();
    let mut last_acked = 1;
    for round in 1..=ROUNDS {
        let mut child = Command::new(&exe)
            .args([
                "--exact",
                "kill_child_writer",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(CHILD_ENV, &db)
            .env("BRANCHDESK_KILL_CHILD_NOTE", &note_id)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        // vary the kill point a little per round
        let target_acks = 20 + round * 7;
        let mut acks = 0;
        let deadline = Instant::now() + Duration::from_secs(30);
        while acks < target_acks {
            assert!(Instant::now() < deadline, "round {round}: child too slow");
            let Some(Ok(line)) = lines.next() else {
                panic!("round {round}: child exited early");
            };
            if let Some(n) = line.strip_prefix("committed ") {
                last_acked = n.trim().parse().unwrap();
                acks += 1;
            }
        }
        child.kill().unwrap(); // SIGKILL on Unix
        child.wait().unwrap();

        let s = Store::open(&db).unwrap();
        assert!(
            s.integrity_ok().unwrap(),
            "round {round}: integrity_check failed"
        );
        let note = s.note(&note_id).unwrap();
        assert!(
            note.revision >= last_acked,
            "round {round}: acknowledged revision {last_acked} lost (found {})",
            note.revision
        );
        // the stored body matches its revision: no torn write
        assert_eq!(note.body, format!("edit on top of r{}", note.revision - 1));
    }
    let _ = std::fs::remove_dir_all(&dir);
}
