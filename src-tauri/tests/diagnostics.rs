//! Stage 15: the diagnostics text has numbers and states, never what the
//! person wrote, secrets, or paths in their home folder.

use branchdesk_lib::capture::reaper::ReapReport;
use branchdesk_lib::commands::capture::CaptureHost;
use branchdesk_lib::commands::diagnostics::{render, scrub, startup_note};
use branchdesk_lib::commands::workspace::StoreState;
use branchdesk_lib::storage::{DB_FILE, Store};

#[test]
fn diagnostics_hold_counts_only() {
    let home = std::env::var("HOME").unwrap();
    let dir = std::path::PathBuf::from(&home)
        .join(format!(".branchdesk-diag-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    {
        let mut s = Store::open(&dir.join(DB_FILE)).unwrap();
        let ws = s.open_default_workspace().unwrap();
        let inv = s
            .create_investigation(&ws.id, "Secret project Falcon")
            .unwrap();
        s.create_note(&inv.id, None, "password=hunter2-diag in the payment step")
            .unwrap();
    }
    let store = StoreState::open(&dir);
    let caps = CaptureHost::new(&dir).unwrap();
    let notes = vec![
        format!("could not read {home}/Library/thing with Authorization: Bearer abc.def.ghi"),
        startup_note(&ReapReport {
            listed: 2,
            ended_groups: 1,
            ended_processes: 3,
            skipped_reused: 1,
        })
        .unwrap(),
    ];
    let text = render(&store, &caps, &notes, 0);
    let _ = std::fs::remove_dir_all(&dir);

    for bad in [
        "Falcon",
        "hunter2",
        "payment step",
        home.as_str(),
        "abc.def.ghi",
    ] {
        assert!(!text.contains(bad), "diagnostics contain {bad:?}:\n{text}");
    }
    for want in [
        "investigation: 1",
        "note: 1",
        "quick integrity check ok",
        "schema supported: v",
        "ended 1 process group(s) (3 process(es))",
        "~/Library/thing",
    ] {
        assert!(text.contains(want), "missing {want:?}:\n{text}");
    }
    assert_eq!(
        scrub("token=sk_live_x1234567890abcdef"),
        scrub(&scrub("token=sk_live_x1234567890abcdef"))
    );
}
