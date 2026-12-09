//! iOS Simulator gate on a real simulator (and a real Android emulator for
//! the comparison). Not part of `pnpm test`: it needs Xcode, a booted
//! simulator, and it shuts that simulator down and boots it again. Run:
//!
//! BRANCHDESK_IOS_GATE=1 BRANCHDESK_GATE_UDID=<booted udid> [BRANCHDESK_GATE_SERIAL=emulator-5554] \
//!   cargo test --manifest-path src-tauri/Cargo.toml --test ios_device -- --ignored --nocapture
//!
//! The simulator runs `tests/sim-emitter/emitter.c` (built here with the
//! iphonesimulator SDK), a tiny process that logs JSON events with os_log.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use branchdesk_lib::capture::{CaptureState, ItemKind, LiveItem};
use branchdesk_lib::commands::capture::{
    CaptureHost, SourceRequest, finalize, resolve_request, start,
};
use branchdesk_lib::commands::recorded::{compare_recorded, read_recorded};
use branchdesk_lib::commands::workspace::{sample_investigation_dto, workspace_dto};
use branchdesk_lib::sources::sample::SAMPLE_ID;
use branchdesk_lib::storage::{DB_FILE, OpenOptions, Store};

thread_local! { static START: Instant = Instant::now(); }

fn log(msg: &str) {
    eprintln!(
        "[ios gate +{:>6.1}s] {msg}",
        START.with(|s| s.elapsed().as_secs_f64())
    );
}

fn wait<T>(what: &str, secs: u64, mut f: impl FnMut() -> Option<T>) -> T {
    let t = Instant::now();
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(t.elapsed() < Duration::from_secs(secs), "timed out: {what}");
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn sh(prog: &str, args: &[&str]) -> String {
    let out = Command::new(prog).args(args).output().unwrap();
    assert!(
        out.status.success(),
        "{prog} {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn build_emitter(out: &Path) {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/sim-emitter/emitter.c");
    sh(
        "/usr/bin/xcrun",
        &[
            "--sdk",
            "iphonesimulator",
            "clang",
            "-target",
            "arm64-apple-ios17.0-simulator",
            src.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
        ],
    );
}

#[test]
#[ignore = "needs Xcode and a booted simulator (shuts it down and boots it again); see the header"]
fn real_simulator_capture_restart_reboot_and_compare_with_android() {
    if std::env::var("BRANCHDESK_IOS_GATE").ok().as_deref() != Some("1") {
        eprintln!("skipped: set BRANCHDESK_IOS_GATE=1");
        return;
    }
    START.with(|_| ());
    let udid = std::env::var("BRANCHDESK_GATE_UDID").expect("BRANCHDESK_GATE_UDID");
    let dir = std::env::temp_dir().join(format!("branchdesk-ios-gate-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let emitter = dir.join("bd-emitter");
    build_emitter(&emitter);
    let rt = tokio::runtime::Runtime::new().unwrap();

    let st = rt.block_on(branchdesk_lib::commands::ios::status());
    let x = st.xcode.expect("xcode");
    log(&format!(
        "Xcode {} ({}); {} simulators, booted: {:?}",
        x.developer_dir,
        x.found_by,
        st.devices.len(),
        st.devices
            .iter()
            .filter(|d| d.state == "Booted")
            .map(|d| d.display())
            .collect::<Vec<_>>()
    ));
    let mut names: Vec<String> = st.devices.iter().map(|d| d.display()).collect();
    let n = names.len();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), n, "every simulator has a distinct label");
    let dup = st
        .devices
        .iter()
        .filter(|d| st.devices.iter().filter(|e| e.name == d.name).count() > 1)
        .count();
    log(&format!(
        "{dup} simulators share a name with another one; labels still differ"
    ));

    let mut store = Store::open_with(&dir.join(DB_FILE), OpenOptions::default()).unwrap();
    let ws = workspace_dto(&mut store).unwrap().workspace.id;
    let inv = sample_investigation_dto(&mut store, &ws, SAMPLE_ID)
        .unwrap()
        .investigation
        .id;
    let host = CaptureHost::new(&dir).unwrap();
    let req: SourceRequest = serde_json::from_value(serde_json::json!({"kind": "ios", "udid": udid, "process": "bd-emitter", "subsystem": null})).unwrap();
    let spec = rt.block_on(resolve_request(&req, None, false)).unwrap();
    let ios = start(&mut store, &host, &inv, spec, true).unwrap();
    let items = |id: &str| -> Vec<LiveItem> { host.supervisor.poll(id, 0, 5000).unwrap().items };
    wait("stream running", 20, || {
        (host.supervisor.info(&ios.id).unwrap().state == CaptureState::Running).then_some(())
    });
    std::thread::sleep(Duration::from_secs(2)); // log stream needs a moment to attach

    let spawn = |tag: &str, count: &str| {
        sh(
            "/usr/bin/xcrun",
            &[
                "simctl",
                "spawn",
                &udid,
                emitter.to_str().unwrap(),
                tag,
                count,
                "20",
            ],
        )
    };
    spawn("ios", "20");
    let lines = wait("20 emitter lines", 30, || {
        let v: Vec<LiveItem> = items(&ios.id)
            .into_iter()
            .filter(|i| i.kind == ItemKind::Line && i.operation.is_some())
            .collect();
        (v.len() >= 20).then_some(v)
    });
    let m = lines[0].log.clone().unwrap();
    log(&format!(
        "{} event lines; first: level {}, tag {}, pid {}, request {:?}",
        lines.len(),
        m.level,
        m.tag,
        m.pid,
        lines[0].request_id
    ));
    assert_eq!(m.tag, "dev.branchdesk.emitter:events");
    assert!(
        lines.iter().all(|i| !i.text.contains("not-a-real-secret")),
        "redacted"
    );
    assert!(lines.iter().all(|i| {
        i.request_id
            .as_deref()
            .is_some_and(|r| r.starts_with("req_ios_"))
    }));
    let delay: Vec<i64> = lines
        .iter()
        .filter_map(|i| i.log.as_ref().map(|l| i.at_ms - l.device_ms))
        .collect();
    log(&format!(
        "device time → read: min {} ms, max {} ms",
        delay.iter().min().unwrap(),
        delay.iter().max().unwrap()
    ));

    // a second run of the process: new pid
    spawn("ios_again", "5");
    let restart = wait("restart marker", 30, || {
        items(&ios.id)
            .into_iter()
            .find(|i| i.text.starts_with("bd-emitter restarted: pid"))
    });
    log(&restart.text);

    // shutdown mid-capture, then boot again
    let t = Instant::now();
    sh("/usr/bin/xcrun", &["simctl", "shutdown", &udid]);
    let w = wait("waiting", 60, || {
        let i = host.supervisor.info(&ios.id).unwrap();
        matches!(
            &i.state,
            CaptureState::Reconnecting {
                waiting: Some(_),
                ..
            }
        )
        .then_some(i)
    });
    log(&format!(
        "after shutdown ({:.1}s): {:?}",
        t.elapsed().as_secs_f64(),
        w.state
    ));
    let gap = items(&ios.id)
        .into_iter()
        .rev()
        .find(|i| i.kind == ItemKind::Gap)
        .unwrap();
    log(&format!("gap: {:?}", gap.text));
    sh("/usr/bin/xcrun", &["simctl", "boot", &udid]);
    sh("/usr/bin/xcrun", &["simctl", "bootstatus", &udid]);
    let i = wait("generation 2", 120, || {
        let i = host.supervisor.info(&ios.id).unwrap();
        (i.state == CaptureState::Running && i.generation >= 2).then_some(i)
    });
    log(&format!(
        "booted again after {:.1}s; capture generation {}",
        t.elapsed().as_secs_f64(),
        i.generation
    ));
    std::thread::sleep(Duration::from_secs(3));
    spawn("ios_after", "10");
    wait("lines after reboot", 60, || {
        items(&ios.id)
            .into_iter()
            .find(|i| i.request_id.as_deref() == Some("req_ios_after_9"))
    });
    log("lines after reboot arrived");

    // Android run (real emulator), then both in one comparison
    let mut android_run = None;
    if let Ok(serial) = std::env::var("BRANCHDESK_GATE_SERIAL") {
        let areq: SourceRequest = serde_json::from_value(serde_json::json!({"kind": "android", "serial": serial, "package": null, "tag": "BranchdeskGate"})).unwrap();
        let aspec = rt.block_on(resolve_request(&areq, None, false)).unwrap();
        let android = start(&mut store, &host, &inv, aspec, true).unwrap();
        wait("android running", 30, || {
            (host.supervisor.info(&android.id).unwrap().state == CaptureState::Running)
                .then_some(())
        });
        std::thread::sleep(Duration::from_secs(1));
        let adb = branchdesk_lib::sources::adb::candidates(None)
            .into_iter()
            .find(|(p, _)| p.is_file())
            .unwrap()
            .0;
        for k in 0..20 {
            let step = if k % 4 == 3 {
                "cache.merge"
            } else {
                "http.request"
            };
            let msg = format!(
                r#"'{{"schema_version":1,"operation":"refresh_transactions","step":"{step}","correlation":{{"request_id":"req_android_{k}"}},"payload":{{"n":{k}}}}}'"#
            );
            sh(
                adb.to_str().unwrap(),
                &["-s", &serial, "shell", "log", "-t", "BranchdeskGate", &msg],
            );
        }
        wait("android lines", 30, || {
            (host.supervisor.info(&android.id).unwrap().counters.accepted >= 20).then_some(())
        });
        let info = rt.block_on(host.supervisor.stop(&android.id)).unwrap();
        android_run = finalize(&mut store, &info).unwrap();
        log(&format!(
            "android run recorded: {} lines",
            info.counters.accepted
        ));
    } else {
        log("BRANCHDESK_GATE_SERIAL not set: no Android run");
    }
    let info = rt.block_on(host.supervisor.stop(&ios.id)).unwrap();
    let ios_run = finalize(&mut store, &info).unwrap().unwrap();
    let r = read_recorded(&mut store, &dir, &ios_run.id).unwrap();
    log(&format!(
        "iOS run recorded: {} lines → {} events ({} other lines left out), gap on {} event(s)",
        info.counters.accepted,
        r.events.len(),
        r.skipped_lines,
        r.events.iter().filter(|e| e.quality.gap.is_some()).count()
    ));
    assert!(r.events.iter().any(|e| e.quality.gap.is_some()));
    if let Some(a) = android_run {
        let dto = compare_recorded(&mut store, &dir, &a.id, &ios_run.id).unwrap();
        let v = serde_json::to_value(&dto).unwrap();
        log(&format!(
            "Compare android ↔ iOS: verdict {}, {} rows, sources {}, first difference: {}",
            v["verdict"],
            v["rows"].as_array().unwrap().len(),
            v["sources"],
            v["first_difference"]["reason"]
        ));
        assert_eq!(v["sources"][0]["matched_by"], "kind");
    }
    rt.block_on(host.supervisor.stop_all());
    std::thread::sleep(Duration::from_millis(300));
    let left = Command::new("pgrep")
        .args(["-f", "log stream --style ndjson"])
        .output()
        .unwrap();
    assert!(
        String::from_utf8_lossy(&left.stdout).trim().is_empty(),
        "log stream left running"
    );
    log("stopped; no log stream left");
    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
}
