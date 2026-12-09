//! iOS Simulator capture below IPC, against `tests/fake-simctl/simctl`
//! (synthetic devices): device list with repeated names, refusing devices
//! that are not booted, one process followed across a restart, unknown event
//! types, shutdown → gap → wait → reboot, two simulators at once without
//! mixing, clean stop. The same flow ran on a real simulator (ios_device.rs).

use std::path::PathBuf;
use std::time::{Duration, Instant};

use branchdesk_lib::capture::{
    CaptureInfo, CaptureState, ItemKind, Limits, LiveItem, StartRequest, Supervisor,
};
use branchdesk_lib::commands::capture::{SourceRequest, resolve_request};
use branchdesk_lib::commands::ios::status;
use branchdesk_lib::sources::simctl;

const IPHONE: &str = "EB89737D-0000-4000-8000-000000000004";
const IPAD_NEW: &str = "C91BAD30-0000-4000-8000-000000000003";
const IPAD_OLD: &str = "B4E149F7-0000-4000-8000-000000000001";

fn devices(dir: &std::path::Path, iphone: &str) {
    let json = format!(
        "{{\"devices\":{{\n\"com.apple.CoreSimulator.SimRuntime.iOS-18-1\":[\n\
         {{\"udid\":\"{IPAD_OLD}\",\"isAvailable\":true,\"state\":\"Shutdown\",\"name\":\"iPad mini (A17 Pro)\"}}\n],\n\
         \"com.apple.CoreSimulator.SimRuntime.iOS-26-4\":[\n\
         {{\"udid\":\"{IPAD_NEW}\",\"isAvailable\":true,\"state\":\"Booted\",\"name\":\"iPad mini (A17 Pro)\"}},\n\
         {{\"udid\":\"{IPHONE}\",\"isAvailable\":true,\"state\":\"{iphone}\",\"name\":\"iPhone 17 Pro\"}}\n]}}}}\n"
    );
    std::fs::write(dir.join("devices.json"), json).unwrap();
}

fn wait<T>(what: &str, mut f: impl FnMut() -> Option<T>) -> T {
    let t = Instant::now();
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(t.elapsed() < Duration::from_secs(15), "timed out: {what}");
        std::thread::sleep(Duration::from_millis(30));
    }
}

fn items(s: &Supervisor, id: &str) -> Vec<LiveItem> {
    s.poll(id, 0, 5000).unwrap().items
}

fn info(s: &Supervisor, id: &str) -> CaptureInfo {
    s.info(id).unwrap()
}

fn alive(pid: i32) -> bool {
    std::process::Command::new("kill")
        .args(["-0", &pid.to_string()])
        .status()
        .is_ok_and(|s| s.success())
}

#[test]
fn ios_simulator_capture_with_a_fake_simctl() {
    let dir = std::env::temp_dir().join(format!("branchdesk-fakesim-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // SAFETY: the only test in this binary; set before any thread reads them.
    unsafe {
        std::env::set_var("FAKE_SIMCTL_DIR", &dir);
        std::env::set_var(
            "BRANCHDESK_SIMCTL",
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fake-simctl/simctl"),
        );
    }
    devices(&dir, "Booted");
    std::fs::write(dir.join(format!("{IPHONE}.pid")), "7100").unwrap();
    std::fs::write(dir.join(format!("{IPAD_NEW}.pid")), "8100").unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();

    // list: repeated names told apart, booted first
    let st = rt.block_on(status());
    assert_eq!(st.xcode.unwrap().found_by, "BRANCHDESK_SIMCTL");
    let names: Vec<String> = st.devices.iter().map(simctl::SimDevice::display).collect();
    assert_eq!(
        names,
        [
            "iPad mini (A17 Pro) · iOS 26.4 (C91BAD30)",
            "iPhone 17 Pro · iOS 26.4 (EB89737D)",
            "iPad mini (A17 Pro) · iOS 18.1 (B4E149F7)"
        ]
    );
    assert!(st.hint.is_none());

    // refused before anything starts
    let req = |udid: &str, process: Option<&str>| -> SourceRequest {
        serde_json::from_value(
            serde_json::json!({"kind": "ios", "udid": udid, "process": process, "subsystem": null}),
        )
        .unwrap()
    };
    let e = rt
        .block_on(resolve_request(&req(IPAD_OLD, None), None, false))
        .unwrap_err();
    assert_eq!(e.code, "device_not_ready");
    assert!(
        e.message
            .contains("xcrun simctl boot B4E149F7-0000-4000-8000-000000000001"),
        "{}",
        e.message
    );
    assert_eq!(
        rt.block_on(resolve_request(
            &req("00000000-0000-4000-8000-000000000000", None),
            None,
            false
        ))
        .unwrap_err()
        .code,
        "device_not_found"
    );
    assert_eq!(
        rt.block_on(resolve_request(
            &req(IPHONE, Some("x\" OR 1==1")),
            None,
            false
        ))
        .unwrap_err()
        .code,
        "invalid"
    );
    assert_eq!(
        rt.block_on(resolve_request(&req("booted", None), None, false))
            .unwrap_err()
            .code,
        "invalid"
    );

    // running apps with their executables
    let apps = rt
        .block_on(branchdesk_lib::commands::ios::ios_apps(IPHONE.into()))
        .unwrap()
        .apps;
    let ledger = apps
        .iter()
        .find(|a| a.bundle_id == "com.example.ledger")
        .unwrap();
    assert_eq!(
        (ledger.pid, ledger.executable.as_deref()),
        (Some(7100), Some("Ledger"))
    );
    assert_eq!(apps[0].bundle_id, "com.example.ledger", "user apps first");

    let s = Supervisor::new(Limits {
        restart_backoff: Duration::from_millis(50),
        ..Limits::default()
    })
    .unwrap();
    let start = |r: SourceRequest| {
        let spec = rt.block_on(resolve_request(&r, None, false)).unwrap();
        s.start(StartRequest {
            owner: "inv".into(),
            run_id: None,
            spec,
            record: None,
        })
        .unwrap()
        .id
    };
    let phone = start(req(IPHONE, Some("Ledger")));
    let tablet = start(req(IPAD_NEW, None));
    let first = wait("phone lines", || {
        let v = items(&s, &phone);
        (v.iter().filter(|i| i.kind == ItemKind::Line).count() >= 10).then_some(v)
    });
    let texts: Vec<&str> = first.iter().map(|i| i.text.as_str()).collect();
    assert!(texts.contains(&"Following Ledger (pid 7100)"), "{texts:?}");
    assert!(texts.contains(&"Skipping activityCreateEvent events (not log messages)"));
    assert!(texts.contains(&"A line in an unknown format was skipped (counted)"));
    assert!(
        first
            .iter()
            .any(|i| i.kind == ItemKind::Gap && i.text == "The simulator's log dropped 3 messages")
    );
    let lines: Vec<&LiveItem> = first.iter().filter(|i| i.kind == ItemKind::Line).collect();
    for l in &lines {
        let m = l.log.as_ref().unwrap();
        assert_eq!(
            (m.pid, m.level.as_str(), m.tag.as_str()),
            (7100, "N", "com.example.ledger:events")
        );
        assert!(
            l.request_id
                .as_deref()
                .unwrap()
                .starts_with("req_EB89737D_"),
            "only the iPhone's lines"
        );
        assert!(!l.text.contains("not-a-real-secret"));
    }
    assert_eq!(lines[0].operation.as_deref(), Some("refresh_transactions"));
    assert!(m_ms_close(lines[0].log.as_ref().unwrap().device_ms));
    assert_eq!(info(&s, &phone).source_kind, "ios");

    // the other simulator: all processes, its own lines only
    let ipad = wait("ipad lines", || {
        let v = items(&s, &tablet);
        (v.iter().filter(|i| i.kind == ItemKind::Line).count() >= 6).then_some(v)
    });
    assert!(
        ipad.iter().any(|i| i
            .log
            .as_ref()
            .is_some_and(|m| m.tag == "com.apple.springboard:events")),
        "no process filter"
    );
    assert!(
        ipad.iter()
            .filter_map(|i| i.request_id.as_deref())
            .all(|r| r.starts_with("req_C91BAD30_")),
        "two simulators do not mix"
    );

    // app restart
    std::fs::write(dir.join(format!("{IPHONE}.restart")), "").unwrap();
    wait("restart marker", || {
        items(&s, &phone)
            .into_iter()
            .find(|i| i.text == "Ledger restarted: pid 7100 → 7200")
    });

    // shutdown → gap → waiting; reboot → next generation, no repeated lines
    let before = info(&s, &phone).last_seq;
    devices(&dir, "Shutdown");
    let w = wait("waiting", || {
        let i = info(&s, &phone);
        matches!(
            &i.state,
            CaptureState::Reconnecting {
                waiting: Some(_),
                ..
            }
        )
        .then_some(i)
    });
    let CaptureState::Reconnecting {
        waiting: Some(why), ..
    } = &w.state
    else {
        unreachable!()
    };
    assert_eq!(
        why,
        "iPhone 17 Pro · iOS 26.4 (EB89737D) is shutdown. Boot it in Simulator.app or run `xcrun simctl boot EB89737D-0000-4000-8000-000000000004`"
    );
    let after: Vec<LiveItem> = items(&s, &phone)
        .into_iter()
        .filter(|i| i.seq > before)
        .collect();
    assert!(
        after
            .iter()
            .any(|i| i.kind == ItemKind::Gap
                && i.text.starts_with("The source ended (exit code 137)")),
        "{after:?}"
    );
    assert_eq!(
        info(&s, &tablet).state,
        CaptureState::Running,
        "the other simulator keeps going"
    );
    devices(&dir, "Booted");
    wait("generation 2", || {
        let i = info(&s, &phone);
        (i.state == CaptureState::Running
            && i.generation == 2
            && i.counters.accepted > w.counters.accepted + 5)
            .then_some(())
    });
    let all = items(&s, &phone);
    assert!(all.iter().any(|i| {
        i.text
            .starts_with("Events logged while the simulator was not streaming are not available")
    }));
    let mut ids: Vec<&str> = all.iter().filter_map(|i| i.request_id.as_deref()).collect();
    let n = ids.len();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), n, "no repeated lines after reboot");

    // stop: every stream the fake ran is gone
    rt.block_on(s.stop_all());
    std::thread::sleep(Duration::from_millis(200));
    let pids: Vec<i32> = std::fs::read_to_string(dir.join("stream.pids"))
        .unwrap()
        .split_whitespace()
        .filter_map(|p| p.parse().ok())
        .collect();
    assert!(pids.len() >= 3, "{pids:?}");
    for p in pids {
        assert!(!alive(p), "stream {p} still running");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The fake stamps lines with the current UTC time.
fn m_ms_close(ms: i64) -> bool {
    (branchdesk_lib::capture::now_ms() - ms).abs() < 120_000
}
