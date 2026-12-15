//! Android capture end to end below IPC, against `tests/fake-adb/adb` (a
//! shell script with synthetic devices): device list, refusing devices that
//! are not usable, one device out of two with the same model, the app's
//! lines only, app restart, unplug → gap → wait → replug without repeated
//! lines, pin + request search, clean stop.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use branchdesk_lib::capture::{CaptureInfo, CaptureState, ItemKind, LiveItem, StartRequest};
use branchdesk_lib::commands::android::{resolve, status};
use branchdesk_lib::commands::capture::{CaptureHost, SourceRequest, pin_lines, resolve_request};
use branchdesk_lib::commands::workspace::{sample_investigation_dto, workspace_dto};
use branchdesk_lib::sources::adb::DeviceState;
use branchdesk_lib::sources::sample::SAMPLE_ID;
use branchdesk_lib::storage::{DB_FILE, OpenOptions, Store};

fn fake_adb() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fake-adb/adb")
}

struct Devices(PathBuf);

impl Devices {
    fn new(tag: &str) -> Self {
        let d =
            std::env::temp_dir().join(format!("branchdesk-fakeadb-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        // SAFETY: set once per test process before any thread reads it; every test here uses the same value scheme.
        unsafe { std::env::set_var("FAKE_ADB_DIR", &d) };
        std::fs::write(
            d.join("devices"),
            "emulator-5554          device product:sdk_gphone64_arm64 model:sdk_gphone64_arm64 device:emu64a transport_id:1\n\
             emulator-5556          device product:sdk_gphone64_arm64 model:sdk_gphone64_arm64 device:emu64a transport_id:2\n\
             R58M40ABCDE            unauthorized usb:1-1 transport_id:3\n",
        )
        .unwrap();
        for (s, st, avd) in [
            ("emulator-5554", "device", "Pixel_A"),
            ("emulator-5556", "device", "Pixel_B"),
            ("R58M40ABCDE", "unauthorized", ""),
        ] {
            std::fs::write(d.join(format!("{s}.state")), st).unwrap();
            std::fs::write(d.join(format!("{s}.avd")), format!("{avd}\n")).unwrap();
        }
        std::fs::write(d.join("emulator-5554.pid"), "4100").unwrap();
        std::fs::write(d.join("emulator-5556.pid"), "5100").unwrap();
        Devices(d)
    }
    fn set(&self, file: &str, v: &str) {
        std::fs::write(self.0.join(file), v).unwrap();
    }
    fn logcat_pids(&self) -> Vec<i32> {
        std::fs::read_to_string(self.0.join("logcat.pids"))
            .unwrap_or_default()
            .split_whitespace()
            .filter_map(|p| p.parse().ok())
            .collect()
    }
}

impl Drop for Devices {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn alive(pid: i32) -> bool {
    std::process::Command::new("kill")
        .args(["-0", &pid.to_string()])
        .status()
        .is_ok_and(|s| s.success())
}

fn wait<T>(what: &str, f: impl Fn() -> Option<T>) -> T {
    let t = Instant::now();
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(t.elapsed() < Duration::from_secs(15), "timed out: {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn items(host: &CaptureHost, id: &str) -> Vec<LiveItem> {
    let mut out = Vec::new();
    let mut after = 0;
    loop {
        let p = host.supervisor.poll(id, after, 5000).unwrap();
        let Some(last) = p.items.last() else {
            return out;
        };
        after = last.seq;
        out.extend(p.items);
    }
}

fn info(host: &CaptureHost, id: &str) -> CaptureInfo {
    host.supervisor.info(id).unwrap()
}

#[test]
fn android_capture_with_a_fake_adb() {
    let dev = Devices::new("flow");
    let adb: &Path = &fake_adb();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let data = dev.0.join("data");
    std::fs::create_dir_all(&data).unwrap();
    let mut store = Store::open_with(&data.join(DB_FILE), OpenOptions::default()).unwrap();
    let ws = workspace_dto(&mut store).unwrap();
    let inv = sample_investigation_dto(&mut store, &ws.workspace.id, SAMPLE_ID).unwrap();
    let inv_id = inv.investigation.id.clone();
    let host = CaptureHost::new(&data).unwrap();
    let configured = || Some(adb.to_path_buf());

    // device list: states and names
    let st = rt.block_on(status(configured()));
    let info_adb = st.adb.unwrap();
    assert_eq!(
        (info_adb.version.as_str(), info_adb.found_by.as_str()),
        ("1.0.41 (99.0.0-fake)", "chosen in Branch Desk")
    );
    let names: Vec<_> = st
        .devices
        .iter()
        .map(branchdesk_lib::commands::android::device_name)
        .collect();
    assert_eq!(
        names,
        [
            "Pixel_A (emulator-5554)",
            "Pixel_B (emulator-5556)",
            "Android device (R58M40ABCDE)"
        ]
    );
    assert_eq!(st.devices[2].state, DeviceState::Unauthorized);

    // refused before anything starts
    let err =
        |s: &str, p: Option<&str>| rt.block_on(resolve(configured(), s, p, None)).unwrap_err();
    let e = err("R58M40ABCDE", None);
    assert_eq!(e.code, "device_not_ready");
    assert!(
        e.message.contains("accept the USB debugging prompt"),
        "{}",
        e.message
    );
    assert_eq!(err("emulator-9999", None).code, "device_not_found");
    assert_eq!(
        err("emulator-5556", Some("com.example.x; reboot")).code,
        "invalid"
    );
    assert_eq!(err("-s; reboot", None).code, "invalid");

    // capture the app on emulator-5556 only, through the request the WebView sends
    let req: SourceRequest = serde_json::from_value(serde_json::json!({
        "kind": "android", "serial": "emulator-5556", "package": "com.example.ledger", "tag": "  "
    }))
    .unwrap();
    let spec = rt
        .block_on(resolve_request(&req, configured(), false))
        .unwrap();
    assert_eq!(
        spec.label(),
        "Pixel_B (emulator-5556) · com.example.ledger",
        "blank tag means no tag filter"
    );
    let id = host
        .supervisor
        .start(StartRequest {
            owner: inv_id.clone(),
            run_id: None,
            spec,
            record: None,
        })
        .unwrap()
        .id;
    let first = wait("app lines", || {
        let v = items(&host, &id);
        (v.iter().filter(|i| i.kind == ItemKind::Line).count() >= 10).then_some(v)
    });
    assert!(
        first.iter().any(|i| i.kind == ItemKind::Lifecycle
            && i.text == "Following com.example.ledger (pid 5100)"),
        "{:?}",
        first.iter().map(|i| &i.text).take(3).collect::<Vec<_>>()
    );
    let lines: Vec<&LiveItem> = first.iter().filter(|i| i.kind == ItemKind::Line).collect();
    assert!(
        lines.iter().all(|i| i.log.as_ref().unwrap().pid == 5100),
        "only the app's pid"
    );
    assert!(
        lines.iter().all(|i| i
            .request_id
            .as_deref()
            .is_some_and(|r| r.starts_with("req_emulator-5556_"))),
        "only the chosen device"
    );
    assert!(
        lines
            .iter()
            .all(|i| !i.text.contains("not-a-real-secret") && i.text.contains("[REDACTED]"))
    );
    let l0 = lines[0];
    let meta = l0.log.as_ref().unwrap();
    assert_eq!(
        (meta.level.as_str(), meta.tag.as_str()),
        ("I", "ReactNativeJS")
    );
    assert_eq!(l0.operation.as_deref(), Some("refresh_transactions"));

    // request search + pin
    let rid = l0.request_id.clone().unwrap();
    let (found, _) = host.supervisor.find(&id, &rid, 10).unwrap();
    assert_eq!(found.len(), 1);
    let pin = pin_lines(
        &mut store,
        &host,
        &inv_id,
        &id,
        lines[0].seq,
        lines[2].seq,
        Some("three requests"),
    )
    .unwrap();
    assert_eq!(pin.evidence.kind, "log_lines");
    assert!(
        pin.evidence
            .title
            .starts_with("3 lines from Pixel_B (emulator-5556)"),
        "{}",
        pin.evidence.title
    );
    assert_eq!(pin.evidence.snapshot["lines"].as_array().unwrap().len(), 3);
    assert_eq!(pin.note.unwrap().body, "three requests");
    assert_eq!(
        pin_lines(
            &mut store,
            &host,
            "inv_other",
            &id,
            lines[0].seq,
            lines[0].seq,
            None
        )
        .unwrap_err()
        .code,
        "invalid"
    );

    // app restart: pid 5100 → 5200, lines follow the new pid
    dev.set("emulator-5556.restart", "");
    wait("restart marker", || {
        items(&host, &id)
            .into_iter()
            .find(|i| i.text == "com.example.ledger restarted: pid 5100 → 5200")
    });
    wait("new pid lines", || {
        items(&host, &id)
            .into_iter()
            .find(|i| i.log.as_ref().is_some_and(|l| l.pid == 5200))
    });

    // unplug: gap, waiting state, recorded in words
    let before_unplug = info(&host, &id).last_seq;
    dev.set("emulator-5556.state", "missing");
    let waiting = wait("waiting", || {
        let i = info(&host, &id);
        matches!(
            &i.state,
            CaptureState::Reconnecting {
                waiting: Some(_),
                ..
            }
        )
        .then_some(i)
    });
    assert_eq!(
        waiting.state,
        CaptureState::Reconnecting {
            attempt: 1,
            waiting: Some("emulator-5556 is not connected.".into())
        }
    );
    let after: Vec<LiveItem> = items(&host, &id)
        .into_iter()
        .filter(|i| i.seq > before_unplug)
        .collect();
    assert!(
        after.iter().any(|i| i.kind == ItemKind::Gap
            && i.text == "The source ended (exit code 255). Reconnecting (attempt 1)."),
        "{after:?}"
    );
    assert!(
        after
            .iter()
            .any(|i| i.text == "Waiting: emulator-5556 is not connected.")
    );
    assert!(waiting.stderr_tail.iter().any(|l| l.contains("not found")));
    // offline is named as such
    dev.set("emulator-5556.state", "offline");
    wait("offline", || {
        matches!(&info(&host, &id).state, CaptureState::Reconnecting { waiting: Some(w), .. } if w.contains("offline")).then_some(())
    });

    // replug: next generation; the 5 replayed lines are not shown twice
    dev.set("emulator-5556.state", "device");
    wait("running again", || {
        let i = info(&host, &id);
        (i.state == CaptureState::Running
            && i.generation == 2
            && i.counters.accepted > waiting.counters.accepted + 10)
            .then_some(())
    });
    let all = items(&host, &id);
    assert!(all.iter().any(|i| i.text == "The source is back"));
    let mut ids: Vec<&str> = all
        .iter()
        .filter(|i| i.kind == ItemKind::Line)
        .filter_map(|i| i.request_id.as_deref())
        .collect();
    let n = ids.len();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), n, "no line shown twice after reconnect");

    // stop: every logcat the fake ran is gone
    let stopped = rt.block_on(host.supervisor.stop(&id)).unwrap();
    assert_eq!(
        stopped.state,
        CaptureState::Stopped {
            reason: "stopped".into()
        }
    );
    std::thread::sleep(Duration::from_millis(200));
    let pids = dev.logcat_pids();
    assert!(pids.len() >= 2, "{pids:?}");
    for p in pids {
        assert!(!alive(p), "logcat {p} still running");
    }

    // an app that is not running yet is waited for, then followed
    std::fs::remove_file(dev.0.join("emulator-5554.pid")).unwrap();
    let spec = rt
        .block_on(resolve(
            configured(),
            "emulator-5554",
            Some("com.example.ledger"),
            None,
        ))
        .unwrap();
    let id2 = host
        .supervisor
        .start(StartRequest {
            owner: inv_id.clone(),
            run_id: None,
            spec,
            record: None,
        })
        .unwrap()
        .id;
    wait("waiting for app", || {
        items(&host, &id2)
            .into_iter()
            .find(|i| i.text == "com.example.ledger is not running; waiting for it to start")
    });
    dev.set("emulator-5554.pid", "4300");
    wait("app started", || {
        items(&host, &id2)
            .into_iter()
            .find(|i| i.text == "com.example.ledger started (pid 4300)")
    });
    wait("its lines", || {
        items(&host, &id2).into_iter().find(|i| {
            i.request_id
                .as_deref()
                .is_some_and(|r| r.starts_with("req_emulator-5554_"))
        })
    });
    rt.block_on(host.supervisor.stop_all());
    drop(store);
}
