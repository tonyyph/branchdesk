//! Week-3 gate on real devices (emulators count). Not part of `pnpm test`:
//! it needs two booted devices and changes their state (app restart, one
//! emulator closed and booted again). Run:
//!
//! BRANCHDESK_ANDROID_GATE=1 BRANCHDESK_GATE_SERIALS=emulator-5554,emulator-5556 \
//! BRANCHDESK_GATE_AVD=Pixel_4_XL_API_32 \
//!   cargo test --manifest-path src-tauri/Cargo.toml --test android_device -- --ignored --nocapture
//!
//! The second serial is the one that gets unplugged (emulator closed) and,
//! when BRANCHDESK_GATE_AVD is set, booted again with that AVD.

use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use branchdesk_lib::capture::{CaptureInfo, CaptureState, ItemKind, LiveItem, StartRequest};
use branchdesk_lib::commands::android::{resolve, status};
use branchdesk_lib::commands::capture::{CaptureHost, pin_lines};
use branchdesk_lib::commands::workspace::{sample_investigation_dto, workspace_dto};
use branchdesk_lib::sources::sample::SAMPLE_ID;
use branchdesk_lib::storage::{DB_FILE, OpenOptions, Store};

fn gate() -> Option<(String, String)> {
    if std::env::var("BRANCHDESK_ANDROID_GATE").ok().as_deref() != Some("1") {
        eprintln!("skipped: set BRANCHDESK_ANDROID_GATE=1 with two devices attached");
        return None;
    }
    let s = std::env::var("BRANCHDESK_GATE_SERIALS")
        .unwrap_or_else(|_| "emulator-5554,emulator-5556".into());
    let (a, b) = s.split_once(',').expect("two serials");
    Some((a.to_owned(), b.to_owned()))
}

fn log(msg: &str) {
    eprintln!(
        "[gate +{:>6.1}s] {msg}",
        START.with(|s| s.elapsed().as_secs_f64())
    );
}

thread_local! { static START: Instant = Instant::now(); }

/// The harness drives the devices directly (the app never runs these).
fn adb(adb: &str, serial: &str, args: &[&str]) -> String {
    let out = Command::new(adb)
        .arg("-s")
        .arg(serial)
        .args(args)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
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

fn items(host: &CaptureHost, id: &str) -> Vec<LiveItem> {
    host.supervisor.poll(id, 0, 5000).unwrap().items
}

fn info(host: &CaptureHost, id: &str) -> CaptureInfo {
    host.supervisor.info(id).unwrap()
}

fn json_line(adb_path: &str, serial: &str, request_id: &str) {
    let msg = format!(
        r#"'{{"operation":"gate","step":"http.request","correlation":{{"request_id":"{request_id}"}},"payload":{{"token":"not-a-real-secret"}}}}'"#
    );
    adb(
        adb_path,
        serial,
        &["shell", "log", "-t", "BranchdeskGate", &msg],
    );
}

#[test]
#[ignore = "needs two Android devices or emulators; see the header for how to run it"]
fn two_devices_pick_one_unplug_and_reconnect() {
    let Some((keep, unplug)) = gate() else { return };
    START.with(|_| ());
    let rt = tokio::runtime::Runtime::new().unwrap();
    let data = std::env::temp_dir().join(format!("branchdesk-android-gate-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(&data).unwrap();
    let mut store = Store::open_with(&data.join(DB_FILE), OpenOptions::default()).unwrap();
    let ws = workspace_dto(&mut store).unwrap();
    let inv = sample_investigation_dto(&mut store, &ws.workspace.id, SAMPLE_ID).unwrap();
    let inv_id = inv.investigation.id.clone();
    let host = CaptureHost::new(&data).unwrap();

    // 1. both devices listed, told apart
    let st = rt.block_on(status(None));
    let adb_info = st.adb.expect("adb found");
    log(&format!(
        "adb {} at {} ({})",
        adb_info.version, adb_info.path, adb_info.found_by
    ));
    let adb_path = adb_info.path.clone();
    for d in &st.devices {
        log(&format!(
            "device {} state {:?} model {:?} avd {:?}",
            d.serial, d.state, d.model, d.avd
        ));
    }
    let names: Vec<String> = st
        .devices
        .iter()
        .map(branchdesk_lib::commands::android::device_name)
        .collect();
    assert!(
        st.devices.iter().any(|d| d.serial == keep)
            && st.devices.iter().any(|d| d.serial == unplug),
        "{names:?}"
    );
    let mut uniq = names.clone();
    uniq.sort();
    uniq.dedup();
    assert_eq!(
        uniq.len(),
        names.len(),
        "device names are distinct: {names:?}"
    );

    // 2. capture the second device only: tag filter, and settings app by package
    let start = |spec| {
        host.supervisor
            .start(StartRequest {
                owner: inv_id.clone(),
                run_id: None,
                spec,
                record: None,
            })
            .unwrap()
            .id
    };
    let by_tag = start(
        rt.block_on(resolve(None, &unplug, None, Some("BranchdeskGate")))
            .unwrap(),
    );
    adb(
        &adb_path,
        &unplug,
        &[
            "shell",
            "am",
            "start",
            "-W",
            "-n",
            "com.android.settings/.Settings",
        ],
    );
    let by_app = start(
        rt.block_on(resolve(None, &unplug, Some("com.android.settings"), None))
            .unwrap(),
    );
    wait("both running", 20, || {
        (info(&host, &by_tag).state == CaptureState::Running
            && info(&host, &by_app).state == CaptureState::Running)
            .then_some(())
    });
    log(&format!(
        "capturing {} and {}",
        info(&host, &by_tag).label,
        info(&host, &by_app).label
    ));

    json_line(&adb_path, &keep, "req_on_keep");
    json_line(&adb_path, &unplug, "req_on_target_1");
    let line = wait("tagged line from the chosen device", 20, || {
        items(&host, &by_tag)
            .into_iter()
            .find(|i| i.request_id.as_deref() == Some("req_on_target_1"))
    });
    std::thread::sleep(Duration::from_secs(1));
    let all = items(&host, &by_tag);
    assert!(
        !all.iter().any(|i| i.text.contains("req_on_keep")),
        "lines of the other device leaked"
    );
    let leaked: Vec<_> = all
        .iter()
        .filter(|i| i.text.contains("not-a-real-secret"))
        .map(|i| i.text.clone())
        .collect();
    assert!(leaked.is_empty(), "payload redacted: {leaked:?}");
    let meta = line.log.clone().expect("log meta");
    assert_eq!(
        (meta.tag.as_str(), meta.level.as_str()),
        ("BranchdeskGate", "I")
    );
    log(&format!(
        "tag capture got req_on_target_1 (device pid {}), none from {keep}",
        meta.pid
    ));

    // 3. request id search
    let (found, _) = host
        .supervisor
        .find(&by_tag, "req_on_target_1", 10)
        .unwrap();
    assert_eq!(found.len(), 1);

    // 4. app restart: pid changes, the capture says so and keeps following
    let old_pid = adb(
        &adb_path,
        &unplug,
        &["shell", "pidof", "com.android.settings"],
    );
    adb(
        &adb_path,
        &unplug,
        &["shell", "am", "force-stop", "com.android.settings"],
    );
    adb(
        &adb_path,
        &unplug,
        &[
            "shell",
            "am",
            "start",
            "-W",
            "-n",
            "com.android.settings/.Settings",
        ],
    );
    let new_pid = adb(
        &adb_path,
        &unplug,
        &["shell", "pidof", "com.android.settings"],
    );
    let marker = wait("restart marker", 20, || {
        items(&host, &by_app)
            .into_iter()
            .find(|i| i.kind == ItemKind::Lifecycle && i.text.contains(&format!("→ {new_pid}")))
    });
    log(&format!(
        "app restart {old_pid} → {new_pid}: {:?}",
        marker.text
    ));
    let from_new = wait("lines from the new pid", 20, || {
        let n = items(&host, &by_app)
            .iter()
            .filter(|i| i.log.as_ref().is_some_and(|l| l.pid.to_string() == new_pid))
            .count();
        (n > 0).then_some(n)
    });
    log(&format!("{from_new} lines from pid {new_pid}"));
    assert!(
        items(&host, &by_app)
            .iter()
            .filter_map(|i| i.log.as_ref())
            .all(|l| l.pid.to_string() == old_pid || l.pid.to_string() == new_pid)
    );

    // 5. unplug the device mid-capture
    let before: Vec<u64> = vec![info(&host, &by_tag).last_seq, info(&host, &by_app).last_seq];
    let t_unplug = Instant::now();
    adb(&adb_path, &unplug, &["emu", "kill"]);
    for id in [&by_tag, &by_app] {
        let i = wait("waiting for the device", 30, || {
            let i = info(&host, id);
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
            "{} after {:.1}s: {:?}",
            i.label,
            t_unplug.elapsed().as_secs_f64(),
            i.state
        ));
    }
    let gap = items(&host, &by_tag)
        .into_iter()
        .find(|i| i.kind == ItemKind::Gap && i.seq > before[0])
        .expect("gap marker");
    log(&format!("gap: {:?}", gap.text));
    // the workspace keeps working meanwhile: pin the captured line with a note, reopen
    let pin = pin_lines(
        &mut store,
        &host,
        &inv_id,
        &by_tag,
        line.seq,
        line.seq,
        Some("seen on the chosen device before unplug"),
    )
    .unwrap();
    let reopened = store.open_investigation(&inv_id).unwrap();
    assert!(
        reopened
            .evidence
            .iter()
            .any(|e| e.id == pin.evidence.id && e.kind == "log_lines")
    );
    assert!(
        !pin.evidence
            .snapshot
            .to_string()
            .contains("not-a-real-secret")
    );
    log(&format!("pinned while unplugged: {:?}", pin.evidence.title));
    // the other device is untouched
    assert_eq!(adb(&adb_path, &keep, &["get-state"]), "device");

    // 6. plug back in (boot the emulator again), capture continues
    if let Ok(avd) = std::env::var("BRANCHDESK_GATE_AVD") {
        let port = unplug.trim_start_matches("emulator-");
        let emu = PathBuf::from(&adb_path)
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("emulator/emulator");
        use std::os::unix::process::CommandExt;
        // the device stays booted after the test, like a phone plugged back in
        #[allow(clippy::zombie_processes)]
        Command::new(emu)
            .args([
                "-avd",
                &avd,
                "-read-only",
                "-no-window",
                "-no-audio",
                "-no-boot-anim",
                "-no-snapshot-save",
                "-port",
                port,
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .process_group(0)
            .spawn()
            .unwrap();
        wait("device booted", 240, || {
            (adb(
                &adb_path,
                &unplug,
                &["shell", "getprop", "sys.boot_completed"],
            ) == "1")
                .then_some(())
        });
        log(&format!(
            "device back after {:.1}s",
            t_unplug.elapsed().as_secs_f64()
        ));
        let i = wait("capture running again", 60, || {
            let i = info(&host, &by_tag);
            (i.state == CaptureState::Running && i.generation >= 2).then_some(i)
        });
        log(&format!(
            "tag capture: generation {}, {:?}",
            i.generation, i.state
        ));
        json_line(&adb_path, &unplug, "req_on_target_2");
        wait("line after reconnect", 30, || {
            items(&host, &by_tag)
                .into_iter()
                .find(|i| i.request_id.as_deref() == Some("req_on_target_2"))
        });
        let n1 = items(&host, &by_tag)
            .iter()
            .filter(|i| i.request_id.as_deref() == Some("req_on_target_1"))
            .count();
        assert_eq!(n1, 1, "no line repeated after reconnect");
        log("req_on_target_2 arrived after reconnect; req_on_target_1 still once");
    } else {
        log("BRANCHDESK_GATE_AVD not set: not booting the device again");
    }

    // 7. stop cleanly: no logcat of ours left
    let stopped = rt.block_on(host.supervisor.stop_all());
    assert!(stopped.iter().all(|i| i.state.is_final()));
    std::thread::sleep(Duration::from_millis(300));
    let ours = Command::new("pgrep")
        .args(["-f", "logcat -v epoch -b main,system,crash"])
        .output()
        .unwrap();
    let left = String::from_utf8_lossy(&ours.stdout).trim().to_owned();
    assert!(left.is_empty(), "logcat processes left: {left}");
    log("stopped; no logcat process left");
    drop(store);
    let _ = std::fs::remove_dir_all(&data);
}
