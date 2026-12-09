//! Parsers against transcripts shaped like real adb 36 / Android 12–14 output
//! (recorded on emulators, then rewritten with made-up packages and serials).

use super::*;

const DEVICES: &str = "List of devices attached
emulator-5554          device product:sdk_gphone64_arm64 model:sdk_gphone64_arm64 device:emu64a transport_id:2
emulator-5556          device product:sdk_gphone64_arm64 model:sdk_gphone64_arm64 device:emulator64_arm64 transport_id:3
R58M40ABCDE            unauthorized usb:1-1 transport_id:4
192.168.1.20:5555      offline transport_id:5
0123456789ABCDEF       no permissions (missing udev rules? user is in the plugdev group); see [http://developer.android.com/tools/device.html] usb:1-2 transport_id:6
ZY22FAKE               recovery product:fake model:Moto_X device:fake transport_id:7

";

#[test]
fn devices_with_every_state() {
    let d = parse_devices(DEVICES);
    let summary: Vec<_> = d
        .iter()
        .map(|d| {
            (
                d.serial.as_str(),
                d.state.clone(),
                d.model.as_deref(),
                d.transport_id.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            (
                "emulator-5554",
                DeviceState::Device,
                Some("sdk_gphone64_arm64"),
                Some("2")
            ),
            (
                "emulator-5556",
                DeviceState::Device,
                Some("sdk_gphone64_arm64"),
                Some("3")
            ),
            ("R58M40ABCDE", DeviceState::Unauthorized, None, Some("4")),
            ("192.168.1.20:5555", DeviceState::Offline, None, Some("5")),
            (
                "0123456789ABCDEF",
                DeviceState::NoPermissions,
                None,
                Some("6")
            ),
            (
                "ZY22FAKE",
                DeviceState::Other("recovery".into()),
                Some("Moto_X"),
                Some("7")
            ),
        ]
    );
    assert!(d[0].emulator && !d[2].emulator);
    assert_eq!(d[0].problem, None);
    assert!(
        d[2].problem
            .as_deref()
            .unwrap()
            .contains("accept the USB debugging prompt")
    );
    assert!(parse_devices("List of devices attached\n\n").is_empty());
    assert!(parse_devices("* daemon not running; starting now at tcp:5037\n* daemon started successfully\nList of devices attached\n").is_empty());
    assert_eq!(
        parse_avd_name("Pixel_8_API_34\r\nOK\r\n".replace("\r\n", "\n").as_str()),
        Some("Pixel_8_API_34".into())
    );
}

#[test]
fn version_and_epoch() {
    let v = "Android Debug Bridge version 1.0.41\nVersion 36.0.0-13206524\nInstalled as /x/adb\nRunning on Darwin 25.4.0 (arm64)\n";
    assert_eq!(
        parse_version(v).as_deref(),
        Some("1.0.41 (36.0.0-13206524)")
    );
    assert_eq!(parse_version("git version 2.49.0\n"), None);
    assert_eq!(parse_epoch_ms("1796798032.734"), Some(1_796_798_032_734));
    assert_eq!(parse_epoch_ms("1796798026.185454"), Some(1_796_798_026_185));
    assert_eq!(parse_epoch_ms("1796798026.2"), Some(1_796_798_026_200));
    assert_eq!(parse_epoch_ms("17967"), Some(17_967_000));
    for bad in ["", ".5", "12a.3", "1.2.3", "-1.0", "1.1234567890"] {
        assert_eq!(parse_epoch_ms(bad), None, "{bad:?}");
    }
}

#[test]
fn inputs_that_reach_argv_are_checked() {
    for ok in [
        "emulator-5554",
        "R58M40ABCDE",
        "192.168.1.20:5555",
        "adb-R58M._adb-tls-connect._tcp",
    ] {
        assert!(check_serial(ok).is_ok(), "{ok}");
    }
    for bad in [
        "",
        "-s",
        "a b",
        "x;rm",
        "emu$(id)",
        "a\nb",
        &"x".repeat(129),
    ] {
        assert!(check_serial(bad).is_err(), "{bad:?}");
    }
    for ok in [
        "com.example.ledger",
        "com.example.ledger:sync",
        "io.app_1.x",
    ] {
        assert!(check_package(ok).is_ok(), "{ok}");
    }
    for bad in [
        "ledger",
        "com..x",
        "com.example.x; reboot",
        "com.ex ample",
        "1com.x",
        "com.x:",
        "$(id).x",
        "com.x:a b",
    ] {
        assert!(check_package(bad).is_err(), "{bad:?}");
    }
    assert!(
        check_tag("ReactNativeJS").is_ok()
            && check_tag("a b").is_err()
            && check_tag("x'y").is_err()
    );
    let adb = Adb {
        path: "/x/adb".into(),
        timeout: TIMEOUT,
    };
    assert_eq!(
        adb.logcat_argv("emulator-5554", "1796798026.185454")
            .unwrap(),
        [
            "/x/adb",
            "-s",
            "emulator-5554",
            "logcat",
            "-v",
            "epoch",
            "-b",
            "main,system,crash",
            "-T",
            "1796798026.185454"
        ]
    );
    assert!(adb.logcat_argv("emulator-5554", "now; reboot").is_err());
    assert!(ShellCmd::Pidof("x; reboot").argv().is_err());
}

#[tokio::test]
async fn only_allowlisted_commands_run() {
    let adb = Adb {
        path: "/bin/echo".into(),
        timeout: TIMEOUT,
    };
    for args in [
        vec!["install", "x.apk"],
        vec!["-s", "e-1", "reboot"],
        vec!["-s", "e-1", "emu", "kill"],
        vec!["root"],
        vec!["-s", "e-1", "uninstall", "x"],
    ] {
        let a: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
        let e = adb.run_raw(&a, "x").await.unwrap_err();
        assert_eq!(e.code(), "invalid", "{args:?}");
    }
    // allowed ones reach the binary
    let out = adb
        .run_raw(
            &[
                "-s".into(),
                "e-1".into(),
                "emu".into(),
                "avd".into(),
                "name".into(),
            ],
            "x",
        )
        .await
        .unwrap();
    assert_eq!(out.stdout.trim(), "-s e-1 emu avd name");
}

#[test]
fn processes_and_packages() {
    let ps = "USER           PID NAME\nroot             1 init\nsystem         554 system_server\nu0_a169        941 com.android.systemui\nu0_a201       2210 com.example.ledger\nu0_a201       2244 com.example.ledger:sync\nshell        19951 log\nu0_a90        3001 com.example.other\n";
    let pkgs = "package:com.example.ledger\npackage:com.example.notes\npackage:not a package\n";
    let apps = merge_apps(&parse_ps(ps), &parse_packages(pkgs));
    let summary: Vec<_> = apps
        .iter()
        .map(|a| (a.package.as_str(), a.pids.clone(), a.installed_by_user))
        .collect();
    assert_eq!(
        summary,
        [
            ("com.example.ledger", vec![2210, 2244], true),
            ("com.android.systemui", vec![941], false),
            ("com.example.other", vec![3001], false),
            ("com.example.notes", vec![], true),
        ]
    );
}

const LOGCAT: &str = r#"--------- beginning of main
         1796798032.620 19557 19557 I BranchdeskDemo: {"operation":"sync","correlation":{"request_id":"req_42"}}
         1796798032.665  1176  1176 D CarrierSvcBindHelper: onHandleForceStop: [com.example.ledger]
--------- beginning of system
         1796798032.668   354   354 I Zygote  : Process 19458 exited due to signal 9 (Killed)
         1796798032.669   554  2865 V ActivityManager: Got obituary of 19458:com.example.ledger
         1796798032.734   554   588 I ActivityManager: Start proc 19568:com.example.ledger/u0a201 for next-top-activity {com.example.ledger/com.example.ledger.Main}
         1796798033.157   554   588 I ActivityManager: Start proc 19593:com.example.ledger:sync/u0a201 for service {x}
         1796798033.200 19568 19590 W ReactNativeJS: token=abc: retry
         1796798033.201 19568 19590 E My Tag With Spaces: boom: still message
"#;

#[test]
fn logcat_epoch_lines() {
    let lines: Vec<_> = LOGCAT.lines().map(|l| parse_logcat(l.as_bytes())).collect();
    assert_eq!(lines[0], None);
    let demo = lines[1].clone().unwrap();
    assert_eq!(
        (demo.time, demo.ms, demo.pid, demo.tid, demo.level, demo.tag),
        (
            "1796798032.620",
            1_796_798_032_620,
            19557,
            19557,
            'I',
            "BranchdeskDemo"
        )
    );
    assert_eq!(
        demo.message,
        br#"{"operation":"sync","correlation":{"request_id":"req_42"}}"#
    );
    assert_eq!(lines[4].as_ref().unwrap().tag, "Zygote");
    let spaced = lines[9].clone().unwrap();
    assert_eq!(
        (spaced.tag, spaced.message),
        ("My Tag With Spaces", &b"boom: still message"[..])
    );
    // invalid UTF-8 in the message is kept as bytes
    let raw = b"  1796798033.300 19568 19590 I App: caf\xe9\r\n";
    assert_eq!(parse_logcat(raw).unwrap().message, b"caf\xe9");
    for bad in [
        &b"garbage"[..],
        b"1.0 x y I T: m",
        b"1.0 1 2 Q T: m",
        b"",
        b"         1796798032.620 19557",
    ] {
        assert_eq!(
            parse_logcat(bad),
            None,
            "{:?}",
            String::from_utf8_lossy(bad)
        );
    }

    let events: Vec<_> = lines.iter().flatten().filter_map(proc_event).collect();
    assert_eq!(
        events,
        [
            ProcEvent::Died { pid: 19458 },
            ProcEvent::Died { pid: 19458 },
            ProcEvent::Started {
                pid: 19568,
                process: "com.example.ledger".into()
            },
            ProcEvent::Started {
                pid: 19593,
                process: "com.example.ledger:sync".into()
            },
        ]
    );
    assert!(belongs("com.example.ledger:sync", "com.example.ledger"));
    assert!(belongs("com.example.ledger", "com.example.ledger"));
    assert!(!belongs("com.example.ledgerx", "com.example.ledger"));
}
