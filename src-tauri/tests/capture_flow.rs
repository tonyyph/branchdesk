//! Capture + store below IPC: runs are temporary while live, recorded when
//! their recording kept lines, dropped at the next start otherwise. Also
//! writes the golden the UI mocks use for `capture_poll`.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use branchdesk_lib::capture::source::{Profile, SourceSpec, SyntheticSpec};
use branchdesk_lib::capture::{CaptureInfo, Limits, Supervisor};
use branchdesk_lib::commands::capture::{
    CaptureHost, PollDto, SourceRequest, finalize, resolve, start,
};
use branchdesk_lib::commands::workspace::{sample_investigation_dto, workspace_dto};
use branchdesk_lib::sources::sample::SAMPLE_ID;
use branchdesk_lib::storage::{DB_FILE, OpenOptions, Store};

fn tmp(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("branchdesk-capflow-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn wait(host: &CaptureHost, id: &str, f: impl Fn(&CaptureInfo) -> bool) -> CaptureInfo {
    let t = Instant::now();
    loop {
        let i = host.supervisor.info(id).unwrap();
        if f(&i) {
            return i;
        }
        assert!(t.elapsed() < Duration::from_secs(10), "{i:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn live_runs_are_temporary_until_their_recording_is_kept() {
    let data = tmp("data");
    let mut store = Store::open_with(&data.join(DB_FILE), OpenOptions::default()).unwrap();
    let ws = workspace_dto(&mut store).unwrap();
    let inv = sample_investigation_dto(&mut store, &ws.workspace.id, SAMPLE_ID).unwrap();
    let host = CaptureHost::new(&data).unwrap();
    let steady = || {
        SourceSpec::Synthetic(SyntheticSpec {
            profile: Profile::Steady,
            rate_per_sec: 1000,
            lines_before_exit: None,
        })
    };

    let recorded = start(&mut store, &host, &inv.investigation.id, steady(), true).unwrap();
    let live_only = start(&mut store, &host, &inv.investigation.id, steady(), false).unwrap();
    let run_id = recorded.run_id.clone().unwrap();
    assert_eq!(store.run(&run_id).unwrap().persistence, "temporary");
    wait(&host, &recorded.id, |i| i.counters.accepted > 300);

    let infos = host
        .supervisor
        .block_on(host.supervisor.stop_owner(&inv.investigation.id));
    assert_eq!(infos.len(), 2);
    for i in &infos {
        finalize(&mut store, i).unwrap();
    }
    let run = store.run(&run_id).unwrap();
    let info = infos.iter().find(|i| i.id == recorded.id).unwrap();
    assert_eq!(run.persistence, "recorded");
    assert_eq!(run.event_count as u64, info.counters.accepted);
    assert_eq!(run.origin["recording"]["status"], "finished");
    let file = data.join("captures").join(format!("{run_id}.jsonl"));
    assert_eq!(
        std::fs::read_to_string(&file).unwrap().lines().count() as u64,
        info.recording.as_ref().unwrap().lines
    );

    let other = live_only.run_id.unwrap();
    assert_eq!(store.run(&other).unwrap().persistence, "temporary");
    // next start: the live-only run's buffer is gone, so is its row
    store.discard_temporary_runs().unwrap();
    assert!(store.run(&other).is_err());
    assert!(store.run(&run_id).is_ok());

    // unknown investigation: nothing started, no run left behind
    let before = host.supervisor.list(None).len();
    assert_eq!(
        start(&mut store, &host, "inv_missing", steady(), false)
            .unwrap_err()
            .code,
        "not_found"
    );
    assert_eq!(host.supervisor.list(None).len(), before);
    // sources the WebView may ask for
    assert!(
        resolve(&SourceRequest::SmokeProcess, false).is_err(),
        "smoke source only in smoke mode"
    );
    assert_eq!(
        resolve(
            &SourceRequest::Synthetic {
                profile: Profile::Steady,
                rate_per_sec: 0
            },
            false
        )
        .unwrap_err()
        .code,
        "invalid"
    );
    drop(store);
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn capture_poll_v1_matches_golden() {
    let host = CaptureHost {
        supervisor: Supervisor::new(Limits {
            max_restarts: 0,
            ..Limits::default()
        })
        .unwrap(),
        data_dir: tmp("golden"),
    };
    let script = concat!(
        r#"printf '%s\n' '{"schema_version":1,"operation":"refresh_transactions","step":"http.request","correlation":{"request_id":"req_1"},"payload":{"authorization":"Bearer x"}}' "#,
        r#"'plain line with token=abc123' ; printf 'partial'"#
    );
    let info = host
        .supervisor
        .start(branchdesk_lib::capture::StartRequest {
            owner: "inv_golden".into(),
            run_id: Some("run_golden".into()),
            spec: SourceSpec::Process {
                label: "Fixture process".into(),
                argv: vec!["/bin/sh".into(), "-c".into(), script.into()],
            },
            record: None,
        })
        .unwrap();
    wait(&host, &info.id, |i| i.state.is_final());
    let p = host.supervisor.poll(&info.id, 0, 100).unwrap();
    let dto = PollDto {
        dto_version: 1,
        items: p.items,
        missed: p.missed,
        info: p.info,
    };
    let mut v = serde_json::to_value(&dto).unwrap();
    // machine-specific values
    v["info"]["id"] = "cap_golden".into();
    v["info"]["started_at_ms"] = 1_765_184_400_000i64.into();
    // depends on how many digits the real pid has
    v["info"]["retained_bytes"] = 800.into();
    for item in v["items"].as_array_mut().unwrap() {
        item["at_ms"] = 1_765_184_400_100i64.into();
        let t = item["text"].as_str().unwrap().to_owned();
        if let Some(i) = t.find(", pid ") {
            item["text"] = format!("{}, pid 4242)", &t[..i]).into();
        }
    }
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/capture_poll.v1.json");
    let actual = serde_json::to_string_pretty(&v).unwrap() + "\n";
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, &actual).unwrap();
    } else {
        let expected =
            std::fs::read_to_string(&path).expect("missing golden; run with UPDATE_GOLDEN=1");
        assert!(
            expected == actual,
            "capture_poll.v1.json drifted; regenerate deliberately with UPDATE_GOLDEN=1"
        );
    }
    assert!(!actual.contains("abc123") && !actual.contains("Bearer x"));
}
