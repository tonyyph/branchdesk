//! A recorded iOS Simulator run and a recorded Android run (both through the
//! fake tools) opened in the same comparison as the sample: the two mobile
//! sources pair by kind, events come from each run's own device only, and a
//! gap in a capture marks the interval as incomplete.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use branchdesk_lib::commands::capture::{
    CaptureHost, SourceRequest, finalize, resolve_request, start,
};
use branchdesk_lib::commands::recorded::{compare_recorded, read_recorded};
use branchdesk_lib::commands::workspace::{sample_investigation_dto, workspace_dto};
use branchdesk_lib::sources::sample::SAMPLE_ID;
use branchdesk_lib::storage::{DB_FILE, OpenOptions, Store};

const IPHONE: &str = "EB89737D-0000-4000-8000-000000000004";

fn wait(what: &str, mut f: impl FnMut() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(15), "timed out: {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn ios_and_android_recordings_in_one_comparison() {
    let root = std::env::temp_dir().join(format!("branchdesk-xplat-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (sim, adb, data) = (root.join("sim"), root.join("adb"), root.join("data"));
    for d in [&sim, &adb, &data] {
        std::fs::create_dir_all(d).unwrap();
    }
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    // SAFETY: the only test in this binary; set before any thread reads them.
    unsafe {
        std::env::set_var("FAKE_SIMCTL_DIR", &sim);
        std::env::set_var(
            "BRANCHDESK_SIMCTL",
            manifest.join("tests/fake-simctl/simctl"),
        );
        std::env::set_var("FAKE_ADB_DIR", &adb);
    }
    std::fs::write(
        sim.join("devices.json"),
        format!("{{\"devices\":{{\n\"com.apple.CoreSimulator.SimRuntime.iOS-26-4\":[\n{{\"udid\":\"{IPHONE}\",\"isAvailable\":true,\"state\":\"Booted\",\"name\":\"iPhone 17 Pro\"}}\n]}}}}\n"),
    )
    .unwrap();
    std::fs::write(sim.join(format!("{IPHONE}.pid")), "7100").unwrap();
    std::fs::write(adb.join("devices"), "emulator-5556          device product:x model:sdk_gphone64_arm64 device:x transport_id:2\n").unwrap();
    std::fs::write(adb.join("emulator-5556.state"), "device").unwrap();
    std::fs::write(adb.join("emulator-5556.avd"), "Pixel_B\n").unwrap();
    std::fs::write(adb.join("emulator-5556.pid"), "5100").unwrap();

    let mut store = Store::open_with(&data.join(DB_FILE), OpenOptions::default()).unwrap();
    let ws = workspace_dto(&mut store).unwrap().workspace.id;
    let inv = sample_investigation_dto(&mut store, &ws, SAMPLE_ID)
        .unwrap()
        .investigation
        .id;
    let host = CaptureHost::new(&data).unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let req = |v: serde_json::Value| -> SourceRequest { serde_json::from_value(v).unwrap() };
    let ios_spec = rt
        .block_on(resolve_request(&req(serde_json::json!({"kind": "ios", "udid": IPHONE, "process": "Ledger", "subsystem": null})), None, false))
        .unwrap();
    let android_spec = rt
        .block_on(resolve_request(
            &req(serde_json::json!({"kind": "android", "serial": "emulator-5556", "package": "com.example.ledger", "tag": null})),
            Some(manifest.join("tests/fake-adb/adb")),
            false,
        ))
        .unwrap();
    let ios = start(&mut store, &host, &inv, ios_spec, true).unwrap();
    let android = start(&mut store, &host, &inv, android_spec, true).unwrap();
    wait("lines on both", || {
        [&ios.id, &android.id]
            .iter()
            .all(|id| host.supervisor.info(id).unwrap().counters.accepted >= 20)
    });
    // the simulator goes away for a moment: a gap in the iOS recording
    let shut = |state: &str| {
        std::fs::write(
            sim.join("devices.json"),
            format!("{{\"devices\":{{\n\"com.apple.CoreSimulator.SimRuntime.iOS-26-4\":[\n{{\"udid\":\"{IPHONE}\",\"isAvailable\":true,\"state\":\"{state}\",\"name\":\"iPhone 17 Pro\"}}\n]}}}}\n"),
        )
        .unwrap()
    };
    shut("Shutdown");
    wait("ios waiting", || {
        host.supervisor.info(&ios.id).unwrap().generation == 1
            && host.supervisor.info(&ios.id).unwrap().counters.gaps >= 2
    });
    shut("Booted");
    wait("ios back", || {
        let i = host.supervisor.info(&ios.id).unwrap();
        i.generation == 2 && i.counters.accepted >= 30
    });
    let mut runs = Vec::new();
    for c in [&ios, &android] {
        let info = rt.block_on(host.supervisor.stop(&c.id)).unwrap();
        let run = finalize(&mut store, &info).unwrap().unwrap();
        assert_eq!(run.persistence, "recorded");
        runs.push(run);
    }
    let (ios_run, android_run) = (&runs[0], &runs[1]);
    assert_eq!(ios_run.sources[0].source_id, format!("ios:{IPHONE}"));
    assert_eq!(android_run.sources[0].source_id, "android:emulator-5556");

    let r = read_recorded(&mut store, &data, &ios_run.id).unwrap();
    assert!(r.events.len() >= 30);
    assert!(
        r.events.iter().all(|e| e
            .correlation
            .request_id
            .as_deref()
            .is_some_and(|x| x.starts_with("req_EB89737D_"))),
        "iOS run: iPhone events only"
    );
    assert!(
        r.events.iter().any(|e| e.quality.gap.is_some()),
        "the shutdown is a gap on the next event"
    );
    assert!(
        r.events
            .iter()
            .all(|e| !e.payload.values().any(|v| v == "not-a-real-secret"))
    );
    let a = read_recorded(&mut store, &data, &android_run.id).unwrap();
    assert!(a.events.iter().all(|e| {
        e.correlation
            .request_id
            .as_deref()
            .is_some_and(|x| x.starts_with("req_emulator-5556_"))
    }));

    let dto = compare_recorded(&mut store, &data, &android_run.id, &ios_run.id).unwrap();
    let v = serde_json::to_value(&dto).unwrap();
    assert_eq!(v["sample_id"], "recorded");
    let sources = v["sources"].as_array().unwrap();
    assert_eq!(sources.len(), 1, "{sources:?}");
    assert_eq!(sources[0]["kind"], "mobile");
    assert_eq!(
        sources[0]["matched_by"], "kind",
        "android ↔ ios paired as the one mobile source on each side"
    );
    assert_eq!(
        v["baseline"]["event_count"].as_u64().unwrap() as usize,
        a.events.len()
    );
    assert_eq!(
        v["candidate"]["event_count"].as_u64().unwrap() as usize,
        r.events.len()
    );
    assert!(!v["rows"].as_array().unwrap().is_empty());
    println!(
        "verdict {} · {} rows · first difference {}",
        v["verdict"],
        v["rows"].as_array().unwrap().len(),
        v["first_difference"]
    );
    assert!(compare_recorded(&mut store, &data, &ios_run.id, &ios_run.id).is_err());
    rt.block_on(host.supervisor.stop_all());
    drop(store);
    let _ = std::fs::remove_dir_all(&root);
}
