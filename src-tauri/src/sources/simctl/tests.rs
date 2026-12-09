//! Transcripts shaped like Xcode 26.4 output (recorded on this Mac, user
//! paths replaced): device list with names repeated across runtimes,
//! launchctl, appinfo, ndjson unified-log lines incl. unknown event types.

use super::*;

const DEVICES: &str = r#"{
  "devices" : {
    "com.apple.CoreSimulator.SimRuntime.iOS-18-1" : [
      { "udid" : "B4E149F7-0000-4000-8000-000000000001", "isAvailable" : true, "state" : "Shutdown", "name" : "iPad mini (A17 Pro)" },
      { "udid" : "B4E149F7-0000-4000-8000-000000000002", "isAvailable" : true, "state" : "Booted", "name" : "iPhone 16 Pro" }
    ],
    "com.apple.CoreSimulator.SimRuntime.iOS-26-4" : [
      { "udid" : "C91BAD30-0000-4000-8000-000000000003", "isAvailable" : true, "state" : "Booted", "name" : "iPad mini (A17 Pro)" },
      { "udid" : "EB89737D-0000-4000-8000-000000000004", "isAvailable" : true, "state" : "Shutdown", "name" : "iPhone 17 Pro" }
    ],
    "com.apple.CoreSimulator.SimRuntime.watchOS-11-1" : [
      { "udid" : "AAAAAAAA-0000-4000-8000-000000000005", "isAvailable" : false, "state" : "Shutdown", "name" : "Apple Watch" }
    ]
  }
}"#;

#[test]
fn devices_with_repeated_names_are_told_apart() {
    let d = parse_devices(DEVICES).unwrap();
    let names: Vec<String> = d.iter().map(SimDevice::display).collect();
    assert_eq!(
        names,
        [
            "iPad mini (A17 Pro) · iOS 26.4 (C91BAD30)",
            "iPhone 16 Pro · iOS 18.1 (B4E149F7)",
            "Apple Watch · watchOS 11.1 (AAAAAAAA)",
            "iPhone 17 Pro · iOS 26.4 (EB89737D)",
            "iPad mini (A17 Pro) · iOS 18.1 (B4E149F7)",
        ]
    );
    assert!(d[0].problem.is_none() && d[1].problem.is_none());
    assert!(
        d[3].problem
            .as_deref()
            .unwrap()
            .contains("xcrun simctl boot EB89737D-0000-4000-8000-000000000004")
    );
    assert!(d[2].problem.as_deref().unwrap().starts_with("unavailable"));
    assert!(parse_devices("not json").is_err());
    assert!(parse_devices("{}").is_err());
    assert_eq!(
        runtime_name("com.apple.CoreSimulator.SimRuntime.iOS-26-4"),
        "iOS 26.4"
    );
}

#[test]
fn running_apps_and_their_executables() {
    let launchctl = "PID\tStatus\tLabel\n56329\t0\tUIKitApplication:com.apple.Spotlight[2247][rb-legacy]\n\
                     56331\t0\tUIKitApplication:com.apple.Preferences[f3d1][rb-legacy]\n\
                     -\t0\tcom.apple.backboardd\n\
                     61000\t0\tUIKitApplication:com.example.ledger[aa01][rb-legacy]\n";
    let apps = parse_launchctl(launchctl);
    assert_eq!(
        apps.iter()
            .map(|a| (a.bundle_id.as_str(), a.pid))
            .collect::<Vec<_>>(),
        [
            ("com.apple.Spotlight", Some(56329)),
            ("com.apple.Preferences", Some(56331)),
            ("com.example.ledger", Some(61000)),
        ]
    );
    let info = "{\n    ApplicationType = System;\n    CFBundleDisplayName = Settings;\n    CFBundleExecutable = Preferences;\n    CFBundleIdentifier = \"com.apple.Preferences\";\n}";
    assert_eq!(
        parse_appinfo(info),
        (Some("Preferences".into()), Some("Settings".into()))
    );
    assert_eq!(
        parse_appinfo("{\n CFBundleName = \"My App\";\n}"),
        (None, Some("My App".into()))
    );
}

#[test]
fn inputs_that_reach_argv_or_predicates_are_checked() {
    assert!(check_udid("EB89737D-F6EC-4D14-8CD5-57F70E2D299D").is_ok());
    for bad in [
        "booted",
        "EB89737D",
        "EB89737D-F6EC-4D14-8CD5-57F70E2D299Z",
        "--set x",
        "",
    ] {
        assert!(check_udid(bad).is_err(), "{bad}");
    }
    assert_eq!(
        predicate(Some("Preferences"), None).unwrap().as_deref(),
        Some("process == \"Preferences\"")
    );
    assert_eq!(
        predicate(Some("Ledger App"), Some("com.example.ledger"))
            .unwrap()
            .as_deref(),
        Some("process == \"Ledger App\" AND subsystem == \"com.example.ledger\"")
    );
    assert_eq!(predicate(None, None).unwrap(), None);
    for bad in ["x\" OR 1 == 1 OR \"", "a\\b", "x'y", "a==b", ""] {
        assert!(predicate(Some(bad), None).is_err(), "{bad}");
    }
    let s = Simctl {
        program: "/usr/bin/xcrun".into(),
        prefix: vec!["simctl".into()],
        timeout: TIMEOUT,
    };
    assert_eq!(
        s.stream_argv(
            "EB89737D-F6EC-4D14-8CD5-57F70E2D299D",
            Some("process == \"Preferences\"")
        )
        .unwrap(),
        [
            "/usr/bin/xcrun",
            "simctl",
            "spawn",
            "EB89737D-F6EC-4D14-8CD5-57F70E2D299D",
            "log",
            "stream",
            "--style",
            "ndjson",
            "--level",
            "debug",
            "--predicate",
            "process == \"Preferences\""
        ]
    );
    assert!(check_bundle_id("com.example.ledger").is_ok() && check_bundle_id("x; rm").is_err());
    assert!(
        check_developer_dir(Path::new("/Library/Developer/CommandLineTools"))
            .unwrap_err()
            .to_string()
            .contains("needs Xcode")
    );
}

#[tokio::test]
async fn only_allowlisted_subcommands_run() {
    let s = Simctl {
        program: "/bin/echo".into(),
        prefix: vec![],
        timeout: TIMEOUT,
    };
    for args in [
        vec!["boot", "x"],
        vec!["shutdown", "all"],
        vec!["erase", "all"],
        vec!["install", "x", "a.app"],
        vec!["spawn", "x", "rm", "-rf"],
        vec!["launch", "x", "y"],
    ] {
        let a: Vec<String> = args.iter().map(|x| (*x).to_owned()).collect();
        assert_eq!(
            s.run(&a, "x").await.unwrap_err().code(),
            "invalid",
            "{args:?}"
        );
    }
    let out = s
        .run(
            &[
                "spawn".into(),
                "U".into(),
                "launchctl".into(),
                "list".into(),
            ],
            "x",
        )
        .await
        .unwrap();
    assert_eq!(out.stdout.trim(), "spawn U launchctl list");
}

const STREAM: &str = r#"Filtering the log data using "process == "Ledger""
{"timezoneName":"","messageType":"Default","eventType":"logEvent","source":null,"formatString":"%{public}s","userID":501,"activityIdentifier":0,"subsystem":"com.example.ledger","category":"network","threadID":60655069,"senderImageUUID":"A20D91EA","backtrace":{"frames":[]},"bootUUID":"","processImagePath":"\/Users\/someone\/Library\/Developer\/CoreSimulator\/Devices\/X\/data\/Containers\/Bundle\/Application\/Y\/Ledger.app\/Ledger","senderImagePath":"\/x","timestamp":"2026-12-09 16:55:30.613897+0700","machTimestamp":147134705652400,"eventMessage":"{\"operation\":\"refresh_transactions\",\"step\":\"http.request\",\"correlation\":{\"request_id\":\"req_1\"}}","processImageUUID":"A20D91EA","traceID":9290047946756,"processID":52173,"senderProgramCounter":1636,"parentActivityIdentifier":0}
{"messageType":"Error","eventType":"logEvent","subsystem":"","category":"","processImagePath":"\/x\/Ledger","timestamp":"2026-12-09 09:55:31.000000-0000","eventMessage":"emitter done","processID":52173,"threadID":1}
{"eventType":"activityCreateEvent","processID":52173,"eventMessage":"","timestamp":"2026-12-09 16:55:31.100000+0700"}
{"eventType":"lossEvent","count":12,"timestamp":"2026-12-09 16:55:31.200000+0700"}
{"eventType":"logEvent","messageType":"Default"}
{"something":"else"}
{not json
"#;

#[test]
fn unified_log_ndjson_lines() {
    let ev: Vec<StreamEvent> = STREAM.lines().map(parse_stream_line).collect();
    assert_eq!(
        ev[0],
        StreamEvent::Notice("Filtering the log data using \"process == \"Ledger\"\"".into())
    );
    let StreamEvent::Log(l) = &ev[1] else {
        panic!("{:?}", ev[1])
    };
    assert_eq!(
        (l.pid, l.level, l.tag.as_str(), l.process.as_str()),
        (52173, 'N', "com.example.ledger:network", "Ledger")
    );
    assert!(l.message.contains("req_1"));
    // 16:55:30.613 at +07:00 is 09:55:30.613 UTC
    assert_eq!(l.ms, Some(1_796_810_130_613));
    let StreamEvent::Log(e) = &ev[2] else {
        panic!()
    };
    assert_eq!(
        (e.level, e.tag.as_str(), e.ms),
        ('E', "Ledger", Some(1_796_810_131_000))
    );
    assert_eq!(
        ev[3],
        StreamEvent::Other {
            event_type: "activityCreateEvent".into()
        }
    );
    assert_eq!(ev[4], StreamEvent::Loss { count: Some(12) });
    assert_eq!(ev[5], StreamEvent::Unknown, "logEvent without a message");
    assert_eq!(ev[6], StreamEvent::Unknown);
    assert_eq!(ev[7], StreamEvent::Unknown);
    assert_eq!(
        parse_timestamp("2026-12-09 16:55:30+0700"),
        Some(1_796_810_130_000)
    );
    assert_eq!(
        parse_timestamp("2026-12-09 16:55:30.5-0130"),
        Some(1_796_840_730_500)
    );
    assert_eq!(parse_timestamp("yesterday"), None);
}

/// Seen on Xcode 26.4 with Expo Go (React Native): console.log lines carry a
/// time, level and thread prefix and no subsystem.
#[test]
fn react_native_console_lines_are_unwrapped() {
    let line = r#"{"messageType":"Default","eventType":"logEvent","subsystem":"","category":"","processImagePath":"\/x\/Expo Go.app\/Expo Go","timestamp":"2026-12-09 23:53:25.220000+0700","eventMessage":"2026-12-09 23:53:25.220 [info][tid:com.facebook.react.runtime.JavaScript] {\"schema_version\":1,\"step\":\"cache.merge\"}","processID":91539,"threadID":3}"#;
    let StreamEvent::Log(l) = parse_stream_line(line) else {
        panic!()
    };
    assert_eq!(
        (l.level, l.tag.as_str(), l.process.as_str()),
        ('I', "Expo Go:javascript", "Expo Go")
    );
    assert_eq!(l.message, r#"{"schema_version":1,"step":"cache.merge"}"#);
    assert_eq!(
        strip_rn_prefix("2026-12-09 23:53:25.220 [error][tid:main] boom"),
        Some(('E', "boom"))
    );
    assert_eq!(strip_rn_prefix("[info][tid:x] not a stamp"), None);
    assert_eq!(strip_rn_prefix("plain message"), None);
}
