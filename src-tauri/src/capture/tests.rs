//! Supervisor tests: real child processes (`/bin/sh`), the synthetic source,
//! injected slow/failing recorders. No device, no Tauri.

use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::framer::{Framer, RawLine};
use super::recorder::{Opener, RecordStatus, file_opener};
use super::source::{Profile, SourceSpec, SyntheticSpec};
use super::*;

fn sup() -> Supervisor {
    Supervisor::new(Limits {
        restart_backoff: Duration::from_millis(50),
        ..Limits::default()
    })
    .unwrap()
}

fn steady(rate: u32) -> SourceSpec {
    SourceSpec::Synthetic(SyntheticSpec {
        profile: Profile::Steady,
        rate_per_sec: rate,
        lines_before_exit: None,
    })
}

fn sh(script: &str) -> SourceSpec {
    SourceSpec::Process {
        label: "sh".into(),
        argv: vec!["/bin/sh".into(), "-c".into(), script.into()],
    }
}

fn req(owner: &str, spec: SourceSpec) -> StartRequest {
    StartRequest {
        owner: owner.into(),
        run_id: None,
        spec,
        record: None,
    }
}

fn alive(pid: i32) -> bool {
    // SAFETY: signal 0 only checks existence.
    unsafe { libc::kill(pid, 0) == 0 }
}

/// Polls until `f` holds for the capture, or panics after `secs`.
fn wait_until(
    s: &Supervisor,
    id: &str,
    secs: u64,
    what: &str,
    f: impl Fn(&CaptureInfo) -> bool,
) -> CaptureInfo {
    let deadline = Instant::now() + Duration::from_secs(secs);
    loop {
        let i = s.info(id).unwrap();
        if f(&i) {
            return i;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {what}: {i:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn all_items(s: &Supervisor, id: &str) -> Vec<LiveItem> {
    let mut out = Vec::new();
    let mut after = 0;
    loop {
        let p = s.poll(id, after, 5000).unwrap();
        if p.items.is_empty() {
            return out;
        }
        after = p.items.last().unwrap().seq;
        out.extend(p.items);
    }
}

fn tmpdir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("branchdesk-capture-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

// ---- pure parts -------------------------------------------------------------------

#[test]
fn framer_handles_chunks_crlf_long_and_partial_lines() {
    let input = b"one\r\ntwo\n\nlong-line-here\npartial";
    let mut whole = Vec::new();
    let mut f = Framer::new(8);
    f.push(input, &mut whole);
    whole.extend(f.finish());
    // the same stream one byte at a time gives the same lines
    let mut bytewise = Vec::new();
    let mut f = Framer::new(8);
    for b in input {
        f.push(&[*b], &mut bytewise);
    }
    bytewise.extend(f.finish());
    assert_eq!(whole, bytewise);
    let texts: Vec<_> = whole
        .iter()
        .map(|l| {
            (
                String::from_utf8_lossy(&l.bytes).into_owned(),
                l.truncated,
                l.partial,
                l.len,
            )
        })
        .collect();
    assert_eq!(
        texts,
        [
            ("one".to_owned(), false, false, 4),
            ("two".to_owned(), false, false, 3),
            (String::new(), false, false, 0),
            ("long-lin".to_owned(), true, false, 14),
            ("partial".to_owned(), false, true, 7),
        ]
    );
    assert_eq!(Framer::new(8).finish(), None);
}

#[test]
fn items_are_sanitized_and_correlated() {
    let raw = |s: &[u8]| RawLine {
        bytes: s.to_vec(),
        truncated: false,
        partial: false,
        len: s.len(),
    };
    let i = to_item(
        raw(br#"{"operation":"sync","step":"http.request","correlation":{"request_id":"req_9"},"payload":{"password":"hunter2","n":1}}"#),
        1,
        5,
    );
    assert_eq!(
        (
            i.operation.as_deref(),
            i.step.as_deref(),
            i.request_id.as_deref()
        ),
        (Some("sync"), Some("http.request"), Some("req_9"))
    );
    assert!(!i.text.contains("hunter2") && i.text.contains("[REDACTED]"));
    let i = to_item(raw(b"\xff Authorization: Bearer abc"), 1, 5);
    assert!(i.invalid_utf8 && !i.text.contains("abc") && i.text.contains('\u{fffd}'));
    let i = to_item(raw(br#"{"request_id":"top"}"#), 1, 5);
    assert_eq!(i.request_id.as_deref(), Some("top"));
    let i = to_item(raw(b"{not json"), 1, 5);
    assert_eq!(i.text, "{not json");
}

#[test]
fn ring_bounds_by_items_and_bytes_and_reports_missed() {
    let item = |n: usize| LiveItem::marker(ItemKind::Line, 1, "x".repeat(n));
    let mut r = Ring::new(3, 1_000_000);
    for seq in 1..=5 {
        let mut i = item(1);
        i.seq = seq;
        r.push(i);
    }
    assert_eq!((r.len(), r.evicted), (3, 2));
    let (items, missed) = r.after(0, 10);
    assert_eq!(
        (items.iter().map(|i| i.seq).collect::<Vec<_>>(), missed),
        (vec![3, 4, 5], 2)
    );
    assert_eq!(r.after(3, 10).0.len(), 2);
    assert_eq!(r.after(4, 1).0.len(), 1);
    assert_eq!(r.after(5, 10), (vec![], 0));

    let mut r = Ring::new(100, 1000);
    for seq in 1..=10 {
        let mut i = item(200);
        i.seq = seq;
        r.push(i);
    }
    assert!(
        r.bytes() <= 1000 && r.len() == 3,
        "{} items, {} bytes",
        r.len(),
        r.bytes()
    );
}

#[test]
fn late_lines_from_an_old_generation_are_counted_not_shown() {
    let mut s = Shared::new(&Limits::default(), None);
    let line = |t: &str| RawLine {
        bytes: t.as_bytes().to_vec(),
        truncated: false,
        partial: false,
        len: t.len(),
    };
    s.ingest(
        vec![(1, 0, line("a")), (2, 0, line("b")), (1, 0, line("late"))],
        2,
    );
    assert_eq!(s.counters.stale, 2);
    assert_eq!(
        s.ring
            .after(0, 10)
            .0
            .iter()
            .map(|i| i.text.as_str())
            .collect::<Vec<_>>(),
        ["b"]
    );
}

#[test]
fn reader_never_blocks_and_counts_drops_when_the_channel_is_full() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let data: Vec<u8> = (0..1000)
            .flat_map(|i| format!("line {i}\n").into_bytes())
            .collect();
        let (tx, _rx) = mpsc::channel(10); // nobody receives
        let (dropped, received, bytes) = (
            Arc::new(AtomicU64::new(0)),
            Arc::new(AtomicU64::new(0)),
            Arc::new(AtomicU64::new(0)),
        );
        tokio::time::timeout(
            Duration::from_secs(2),
            read_stream(
                1,
                Box::new(std::io::Cursor::new(data)),
                tx,
                dropped.clone(),
                received.clone(),
                bytes.clone(),
                1024,
            ),
        )
        .await
        .expect("reader finished although the consumer is stuck");
        assert_eq!(received.load(Ordering::Relaxed), 1000);
        assert_eq!(dropped.load(Ordering::Relaxed), 990);
    });
}

// ---- synthetic source ---------------------------------------------------------------

#[test]
fn steady_500_lines_per_second_without_drops() {
    let s = sup();
    let id = s.start(req("inv", steady(500))).unwrap().id;
    std::thread::sleep(Duration::from_secs(2));
    let info = s.block_on(s.stop(&id)).unwrap();
    assert_eq!(
        info.state,
        CaptureState::Stopped {
            reason: "stopped".into()
        }
    );
    let c = &info.counters;
    assert!(
        (800..=1300).contains(&c.accepted),
        "accepted {} in ~2 s at 500/s",
        c.accepted
    );
    assert_eq!((c.dropped, c.stale, c.gaps), (0, 0, 0));
    assert_eq!(c.received, c.accepted);
    let items = all_items(&s, &id);
    assert!(
        items.windows(2).all(|w| w[1].seq == w[0].seq + 1),
        "seq has no holes"
    );
    let lines: Vec<_> = items.iter().filter(|i| i.kind == ItemKind::Line).collect();
    assert!(
        lines
            .iter()
            .all(|i| i.request_id.is_some() && !i.text.contains("not-a-real-secret"))
    );
}

#[test]
fn faults_burst_bad_bytes_long_line_partial_exit_and_reconnect() {
    let s = sup();
    let spec = SourceSpec::Synthetic(SyntheticSpec {
        profile: Profile::Faults,
        rate_per_sec: 1000,
        lines_before_exit: Some(50),
    });
    let id = s.start(req("inv", spec)).unwrap().id;
    let info = wait_until(&s, &id, 10, "generation 2", |i| {
        i.generation >= 2 && i.state == CaptureState::Running
    });
    let c = &info.counters;
    assert!(c.accepted >= 5050, "burst + steady lines: {}", c.accepted);
    assert_eq!((c.invalid_utf8, c.truncated, c.partial), (1, 1, 1));
    assert!(c.bytes_in > 300_000);
    let gen2 = info.counters.accepted;
    wait_until(&s, &id, 10, "generation 2 lines", |i| {
        i.counters.accepted > gen2 + 20
    });
    let info = s.block_on(s.stop(&id)).unwrap();
    assert!(info.state.is_final());
    let items = all_items(&s, &id);
    let texts: String = items
        .iter()
        .map(|i| i.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        !texts.contains("abc123secret") && !texts.contains("not-a-real-secret"),
        "secrets redacted"
    );
    let long = items.iter().find(|i| i.truncated).unwrap();
    assert_eq!(
        long.text.len(),
        Limits::default().max_line_bytes,
        "long line cut at the limit"
    );
    let partial = items.iter().find(|i| i.partial).unwrap();
    assert_eq!(partial.text, "partial line without newline");
    assert!(items.iter().any(|i| {
        i.kind == ItemKind::Gap
            && i.text
                .starts_with("The source ended. Reconnecting (attempt 1)")
    }));
    assert!(
        items
            .iter()
            .any(|i| i.kind == ItemKind::Line && i.generation == 2)
    );
}

#[test]
fn a_source_that_keeps_ending_stops_after_the_restart_budget() {
    let s = Supervisor::new(Limits {
        max_restarts: 2,
        restart_backoff: Duration::from_millis(10),
        ..Limits::default()
    })
    .unwrap();
    let id = s.start(req("inv", sh("echo once"))).unwrap().id;
    let info = wait_until(&s, &id, 10, "final state", |i| i.state.is_final());
    assert_eq!(
        info.state,
        CaptureState::Stopped {
            reason: "the source ended 3 times in a row".into()
        }
    );
    assert_eq!(info.generation, 3);
    assert_eq!(info.counters.accepted, 3);

    let id = s
        .start(req(
            "inv",
            SourceSpec::Process {
                label: "missing".into(),
                argv: vec!["/nonexistent/adb".into()],
            },
        ))
        .unwrap()
        .id;
    let info = wait_until(&s, &id, 10, "failed", |i| i.state.is_final());
    assert!(
        matches!(&info.state, CaptureState::Failed { message } if message.contains("could not start")),
        "{info:?}"
    );
}

#[test]
fn wake_marks_a_gap_and_starts_a_new_generation() {
    let s = sup();
    let id = s.start(req("inv", steady(200))).unwrap().id;
    wait_until(&s, &id, 5, "lines", |i| i.counters.accepted > 20);
    s.wake();
    let info = wait_until(&s, &id, 5, "generation 2", |i| {
        i.generation == 2 && i.counters.accepted > 60
    });
    assert_eq!(info.state, CaptureState::Running);
    let items = all_items(&s, &id);
    assert!(
        items
            .iter()
            .any(|i| i.kind == ItemKind::Gap && i.text.contains("asleep"))
    );
    s.block_on(s.stop(&id)).unwrap();
}

// ---- child processes ----------------------------------------------------------------

/// Reads "pids <child> <grandchild>" from the first line.
fn pids(s: &Supervisor, id: &str) -> (i32, i32) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(i) = all_items(s, id)
            .into_iter()
            .find(|i| i.text.starts_with("pids "))
        {
            let v: Vec<i32> = i
                .text
                .split(' ')
                .skip(1)
                .map(|x| x.parse().unwrap())
                .collect();
            return (v[0], v[1]);
        }
        assert!(Instant::now() < deadline, "no pid line");
        std::thread::sleep(Duration::from_millis(10));
    }
}

const WITH_GRANDCHILD: &str =
    "sleep 300 & echo \"pids $$ $!\"; while :; do echo tick; sleep 0.01; done";

#[test]
fn stop_ends_the_child_and_its_grandchildren() {
    let s = sup();
    let id = s.start(req("inv", sh(WITH_GRANDCHILD))).unwrap().id;
    let (child, grand) = pids(&s, &id);
    assert!(alive(child) && alive(grand));
    let t = Instant::now();
    let info = s.block_on(s.stop(&id)).unwrap();
    assert!(t.elapsed() < Duration::from_secs(3));
    assert!(info.state.is_final());
    std::thread::sleep(Duration::from_millis(100));
    assert!(!alive(child), "child {child} still running");
    assert!(!alive(grand), "grandchild {grand} still running");
}

#[test]
fn a_child_ignoring_sigterm_is_killed_after_the_grace_period() {
    let s = Supervisor::new(Limits {
        stop_grace: Duration::from_millis(300),
        ..Limits::default()
    })
    .unwrap();
    let id = s
        .start(req(
            "inv",
            sh("trap '' TERM; echo \"pids $$ $$\"; while :; do echo tick; sleep 0.01; done"),
        ))
        .unwrap()
        .id;
    let (child, _) = pids(&s, &id);
    let t = Instant::now();
    s.block_on(s.stop(&id)).unwrap();
    assert!(t.elapsed() >= Duration::from_millis(300) && t.elapsed() < Duration::from_secs(3));
    assert!(!alive(child));
    let items = all_items(&s, &id);
    assert!(
        items.iter().any(|i| i.text.contains("after SIGKILL")),
        "{:?}",
        items.last()
    );
}

#[test]
fn a_child_that_exits_while_a_grandchild_holds_stdout_counts_as_ended() {
    let s = Supervisor::new(Limits {
        max_restarts: 0,
        ..Limits::default()
    })
    .unwrap();
    // the shell exits at once; its background loop keeps the pipe open
    let id = s
        .start(req(
            "inv",
            sh("(while :; do echo late; sleep 0.01; done) & echo \"pids $$ $!\"; exit 3"),
        ))
        .unwrap()
        .id;
    let (_, grand) = pids(&s, &id);
    let info = wait_until(&s, &id, 10, "final", |i| i.state.is_final());
    assert!(matches!(info.state, CaptureState::Stopped { .. }));
    std::thread::sleep(Duration::from_millis(100));
    assert!(!alive(grand), "the group was ended with the child");
    assert!(
        all_items(&s, &id)
            .iter()
            .any(|i| i.text.contains("exit code 3"))
    );
}

#[test]
fn stderr_is_drained_and_kept_short() {
    let s = sup();
    let id = s
        .start(req("inv", sh("i=0; while [ $i -lt 200 ]; do echo \"warn $i password=x\" >&2; i=$((i+1)); done; echo done; sleep 5")))
        .unwrap()
        .id;
    let info = wait_until(&s, &id, 5, "stderr", |i| {
        i.stderr_tail
            .last()
            .is_some_and(|l| l.starts_with("warn 199"))
    });
    assert_eq!(info.stderr_tail.len(), Limits::default().stderr_lines);
    assert!(info.stderr_tail.iter().all(|l| l.contains("[REDACTED]")));
    s.block_on(s.stop(&id)).unwrap();
}

#[test]
fn thirty_start_stop_rounds_leave_no_process() {
    let s = sup();
    let mut seen = Vec::new();
    for _ in 0..30 {
        let id = s.start(req("inv", sh(WITH_GRANDCHILD))).unwrap().id;
        seen.push(pids(&s, &id));
        let info = s.block_on(s.stop(&id)).unwrap();
        assert!(info.state.is_final());
    }
    std::thread::sleep(Duration::from_millis(200));
    for (c, g) in seen {
        assert!(!alive(c) && !alive(g), "leftover {c}/{g}");
    }
    assert!(s.list(None).len() <= 16 + 1, "finished captures are pruned");
}

#[test]
fn concurrent_start_stop_and_owner_switch_race() {
    let s = Arc::new(sup());
    let started = Arc::new(Mutex::new(Vec::new()));
    let threads: Vec<_> = (0..24)
        .map(|n| {
            let (s, started) = (s.clone(), started.clone());
            std::thread::spawn(move || {
                let owner = if n % 2 == 0 { "inv_a" } else { "inv_b" };
                let spec = if n % 3 == 0 {
                    steady(300)
                } else {
                    sh("echo \"pids $$ $$\"; while :; do echo x; sleep 0.01; done")
                };
                let Ok(info) = s.start(req(owner, spec)) else {
                    return;
                };
                started.lock().unwrap().push(info.id.clone());
                if n % 4 == 0 {
                    // stop immediately, possibly before the source started
                    s.block_on(s.stop(&info.id)).unwrap();
                }
            })
        })
        .collect();
    // owner switch while starts are still in flight
    let switcher = {
        let s = s.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            s.block_on(s.stop_owner("inv_a"))
        })
    };
    for t in threads {
        t.join().unwrap();
    }
    switcher.join().unwrap();
    let late_a = s.block_on(s.stop_owner("inv_a"));
    assert!(late_a.iter().all(|i| i.state.is_final()));
    // inv_b keeps running until stopped
    let b_running = s
        .list(Some("inv_b"))
        .iter()
        .filter(|i| !i.state.is_final())
        .count();
    assert!(b_running > 0, "stopping inv_a must not stop inv_b");
    let pids_b: Vec<i32> = s
        .list(Some("inv_b"))
        .iter()
        .filter_map(|i| {
            all_items(&s, &i.id)
                .into_iter()
                .find(|x| x.text.starts_with("pids "))
        })
        .map(|x| x.text.split(' ').nth(1).unwrap().parse().unwrap())
        .collect();
    s.block_on(s.stop_all());
    assert!(
        s.list(None).iter().all(|i| i.state.is_final()),
        "{:?}",
        s.list(None)
    );
    std::thread::sleep(Duration::from_millis(200));
    for p in pids_b {
        assert!(!alive(p), "leftover {p}");
    }
    assert!(!started.lock().unwrap().is_empty());
}

#[test]
fn too_many_captures_is_refused() {
    let s = Supervisor::new(Limits {
        max_captures: 2,
        ..Limits::default()
    })
    .unwrap();
    s.start(req("a", steady(10))).unwrap();
    s.start(req("a", steady(10))).unwrap();
    assert_eq!(
        s.start(req("a", steady(10))).unwrap_err().code(),
        "too_many_captures"
    );
    s.block_on(s.stop_all());
    s.start(req("a", steady(10))).unwrap();
    s.block_on(s.stop_all());
}

// ---- recording ----------------------------------------------------------------------

fn record_to(dir: &Path, opener: Opener) -> Option<RecordTarget> {
    Some(RecordTarget {
        path: dir.join("cap.jsonl"),
        opener,
    })
}

#[test]
fn records_sequentially_and_fsyncs_on_stop() {
    let dir = tmpdir("rec");
    let s = sup();
    let mut r = req("inv", steady(1000));
    r.record = record_to(&dir, file_opener());
    let id = s.start(r).unwrap().id;
    wait_until(&s, &id, 5, "lines", |i| i.counters.accepted > 500);
    let info = s.block_on(s.stop(&id)).unwrap();
    let rec = info.recording.unwrap();
    assert_eq!(rec.status, RecordStatus::Finished);
    assert_eq!(rec.dropped, 0);
    let text = std::fs::read_to_string(dir.join("cap.jsonl")).unwrap();
    let lines: Vec<serde_json::Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len() as u64, rec.lines);
    assert_eq!(text.len() as u64, rec.bytes);
    assert_eq!(
        lines.len() as u64,
        info.last_seq,
        "every item recorded, in order"
    );
    assert!(
        lines
            .windows(2)
            .all(|w| w[1]["seq"].as_u64() == w[0]["seq"].as_u64().map(|x| x + 1))
    );
    assert!(!text.contains("not-a-real-secret"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn record_limit_stops_recording_not_the_capture() {
    let dir = tmpdir("limit");
    let s = Supervisor::new(Limits {
        record_max_bytes: 20_000,
        ..Limits::default()
    })
    .unwrap();
    let mut r = req("inv", steady(1000));
    r.record = record_to(&dir, file_opener());
    let id = s.start(r).unwrap().id;
    let info = wait_until(&s, &id, 5, "limit", |i| {
        i.recording
            .as_ref()
            .is_some_and(|r| r.status == RecordStatus::LimitReached)
    });
    assert_eq!(info.state, CaptureState::Running);
    let more = wait_until(&s, &id, 5, "live continues", |i| {
        i.counters.accepted > info.counters.accepted + 100
    });
    let info = s.block_on(s.stop(&id)).unwrap();
    let rec = info.recording.unwrap();
    assert!(rec.bytes <= 20_000 && rec.dropped > 0);
    assert!(std::fs::metadata(dir.join("cap.jsonl")).unwrap().len() <= 20_000);
    assert!(more.counters.accepted > 0);
    let _ = std::fs::remove_dir_all(dir);
}

struct FullDisk(usize);
impl Write for FullDisk {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        if self.0 < b.len() {
            return Err(std::io::Error::from_raw_os_error(libc::ENOSPC));
        }
        self.0 -= b.len();
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn disk_full_is_reported_and_live_continues() {
    let s = sup();
    let mut r = req("inv", steady(2000));
    r.record = Some(RecordTarget {
        path: "/dev/null/cap.jsonl".into(),
        opener: Box::new(|_: &Path| Ok(Box::new(FullDisk(300_000)) as Box<dyn Write + Send>)),
    });
    let id = s.start(r).unwrap().id;
    let info = wait_until(&s, &id, 10, "disk full", |i| {
        i.state == CaptureState::Running
            && i.recording
                .as_ref()
                .is_some_and(|r| r.status == RecordStatus::DiskFull)
    });
    assert_eq!(info.state, CaptureState::Running);
    assert!(
        info.recording
            .as_ref()
            .unwrap()
            .message
            .as_deref()
            .unwrap()
            .contains("disk is full")
    );
    let info = s.block_on(s.stop(&id)).unwrap();
    assert_eq!(info.recording.unwrap().status, RecordStatus::DiskFull);
    assert_eq!(info.counters.dropped, 0);

    // the file cannot even be created
    let mut r = req("inv", steady(100));
    r.record = Some(RecordTarget {
        path: "/nonexistent-dir/x/cap.jsonl".into(),
        opener: Box::new(|_: &Path| {
            Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied))
        }),
    });
    let id = s.start(r).unwrap().id;
    let info = wait_until(&s, &id, 5, "failed", |i| {
        i.state == CaptureState::Running
            && i.recording
                .as_ref()
                .is_some_and(|r| r.status == RecordStatus::Failed)
    });
    assert_eq!(info.state, CaptureState::Running);
    s.block_on(s.stop(&id)).unwrap();
}

struct SlowDisk;
impl Write for SlowDisk {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        // about 1 MB/s, slower than 5000 lines/s
        std::thread::sleep(Duration::from_millis(b.len() as u64 / 1000 + 1));
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        std::thread::sleep(Duration::from_millis(30));
        Ok(())
    }
}

#[test]
fn stop_with_a_slow_recorder_and_no_ui_reader_is_bounded() {
    let s = sup();
    let mut r = req("inv", steady(5000));
    r.record = Some(RecordTarget {
        path: "slow.jsonl".into(),
        opener: Box::new(|_: &Path| Ok(Box::new(SlowDisk) as Box<dyn Write + Send>)),
    });
    let id = s.start(r).unwrap().id;
    // nobody polls (the UI is not reading); the recorder falls behind
    let info = wait_until(&s, &id, 10, "recorder behind", |i| {
        i.recording.as_ref().is_some_and(|r| r.dropped > 0)
    });
    assert_eq!(
        info.counters.dropped, 0,
        "live capture is not slowed by the recorder"
    );
    let t = Instant::now();
    let info = s.block_on(s.stop(&id)).unwrap();
    assert!(
        t.elapsed() < Duration::from_secs(6),
        "stop took {:?}",
        t.elapsed()
    );
    assert!(info.state.is_final());
    assert!(info.recording.unwrap().dropped > 0);
}

#[test]
fn backpressure_drops_are_counted_and_shown_as_a_gap() {
    let s = Supervisor::new(Limits {
        channel: 1,
        ..Limits::default()
    })
    .unwrap();
    let spec = SourceSpec::Synthetic(SyntheticSpec {
        profile: Profile::Faults,
        rate_per_sec: 1000,
        lines_before_exit: Some(10),
    });
    let id = s.start(req("inv", spec)).unwrap().id;
    let info = wait_until(&s, &id, 10, "drops", |i| {
        i.counters.dropped > 0 && i.generation >= 2
    });
    let info2 = s.block_on(s.stop(&id)).unwrap();
    let c = &info2.counters;
    assert!(info.counters.dropped > 0);
    assert_eq!(
        c.received,
        c.accepted + c.dropped + c.stale,
        "every framed line is accounted for: {c:?}"
    );
    assert!(
        all_items(&s, &id)
            .iter()
            .any(|i| i.kind == ItemKind::Gap && i.text.contains("dropped"))
    );
}

// ---- stage 09: file tail, service, configured fields --------------------------------

use super::source::{ServiceSpec, TailSpec};

fn tail_spec(path: &Path, from_start: bool) -> SourceSpec {
    SourceSpec::Tail(TailSpec {
        name: "api.jsonl".into(),
        path: path.to_owned(),
        from_start,
        poll: Duration::from_millis(30),
    })
}

fn texts(s: &Supervisor, id: &str) -> Vec<String> {
    all_items(s, id).into_iter().map(|i| i.text).collect()
}

fn append(path: &Path, bytes: &[u8]) {
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .unwrap();
    f.write_all(bytes).unwrap();
    f.flush().unwrap();
}

#[test]
fn tail_waits_for_unfinished_lines_and_says_truncate_and_rotate() {
    let dir = tmpdir("tail");
    let log = dir.join("api.jsonl");
    append(&log, b"{\"old\":1}\n");
    let s = sup();
    let id = s.start(req("inv", tail_spec(&log, false))).unwrap().id;
    wait_until(&s, &id, 5, "following", |i| i.last_seq >= 2);
    assert!(
        texts(&s, &id)
            .iter()
            .any(|t| t == "Following api.jsonl from its end (10 bytes already there are skipped)")
    );

    // a line written in two pieces is shown once, complete
    append(&log, br#"{"request_id":"req_1","msg":"GET /tx","pass"#);
    std::thread::sleep(Duration::from_millis(150));
    assert!(
        !texts(&s, &id).iter().any(|t| t.contains("req_1")),
        "unfinished line not shown yet"
    );
    append(&log, b"word\":\"x\"}\n{\"request_id\":\"req_2\"}\n");
    let i = wait_until(&s, &id, 5, "two lines", |i| i.counters.accepted == 2);
    assert_eq!((i.counters.partial, i.counters.dropped), (0, 0));
    let items = all_items(&s, &id);
    let first = items
        .iter()
        .find(|i| i.request_id.as_deref() == Some("req_1"))
        .unwrap();
    assert!(
        first.text.contains("\"password\":\"[REDACTED]\""),
        "{}",
        first.text
    );
    assert!(
        !texts(&s, &id).iter().any(|t| t.contains("old")),
        "existing content skipped"
    );

    // truncate (copytruncate-style), then new lines
    std::fs::OpenOptions::new()
        .write(true)
        .open(&log)
        .unwrap()
        .set_len(0)
        .unwrap();
    std::thread::sleep(Duration::from_millis(100));
    append(&log, b"{\"request_id\":\"req_3\"}\n");
    wait_until(&s, &id, 5, "after truncate", |i| i.counters.accepted == 3);
    assert!(
        all_items(&s, &id)
            .iter()
            .any(|i| i.kind == ItemKind::Gap && i.text.starts_with("api.jsonl was truncated"))
    );

    // rotate: rename, the writer finishes the old file, a new file appears
    std::fs::rename(&log, dir.join("api.jsonl.1")).unwrap();
    append(&dir.join("api.jsonl.1"), b"{\"request_id\":\"req_4\"}\n");
    std::thread::sleep(Duration::from_millis(100));
    append(&log, b"{\"request_id\":\"req_5\"}\n");
    wait_until(&s, &id, 5, "after rotate", |i| i.counters.accepted == 5);
    let items = all_items(&s, &id);
    let ids: Vec<&str> = items
        .iter()
        .filter_map(|i| i.request_id.as_deref())
        .collect();
    assert_eq!(
        ids,
        ["req_1", "req_2", "req_3", "req_4", "req_5"],
        "in order, none lost or repeated"
    );
    assert!(
        items
            .iter()
            .any(|i| i.text == "api.jsonl was rotated; reading the new file from the start")
    );
    let info = s.block_on(s.stop(&id)).unwrap();
    assert_eq!((info.source_kind.as_str(), info.generation), ("file", 1));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn tail_waits_for_a_missing_file_and_reads_it_from_the_start() {
    let dir = tmpdir("tail-missing");
    let log = dir.join("later.jsonl");
    let s = sup();
    let id = s.start(req("inv", tail_spec(&log, false))).unwrap().id;
    wait_until(&s, &id, 5, "waiting", |i| i.last_seq >= 1);
    append(&log, b"{\"n\":1}\n{\"n\":2}\n");
    wait_until(&s, &id, 5, "lines", |i| i.counters.accepted == 2);
    let t = texts(&s, &id);
    assert_eq!(t[0], "Source started (generation 1)");
    assert_eq!(t[1], "api.jsonl does not exist yet; waiting for it");
    assert_eq!(t[2], "api.jsonl appeared; reading it from the start");
    s.block_on(s.stop(&id)).unwrap();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_service_runs_in_its_folder_shows_stderr_and_is_not_restarted() {
    let dir = tmpdir("svc");
    let spec = SourceSpec::Service(ServiceSpec {
        name: "api".into(),
        executable: "/bin/sh".into(),
        args: vec![
            "-c".into(),
            r#"echo "cwd=$(pwd -P)"; echo '{"request_id":"req_9","token":"abc"}'; echo 'warn: retry password=hunter2' >&2; exit 3"#.into(),
        ],
        cwd: Some(dir.clone()),
    });
    let s = sup();
    let id = s.start(req("inv", spec)).unwrap().id;
    let info = wait_until(&s, &id, 10, "exit", |i| i.state.is_final());
    assert_eq!(
        info.state,
        CaptureState::Stopped {
            reason: "the service exited (exit code 3)".into()
        }
    );
    assert_eq!((info.generation, info.source_kind.as_str()), (1, "service"));
    let items = all_items(&s, &id);
    let real = std::fs::canonicalize(&dir).unwrap();
    assert!(
        items
            .iter()
            .any(|i| i.text == format!("cwd={}", real.display())),
        "{items:?}"
    );
    let err = items
        .iter()
        .find(|i| i.stream.as_deref() == Some("stderr"))
        .unwrap();
    assert_eq!(err.text, "warn: retry password=[REDACTED]");
    let json = items
        .iter()
        .find(|i| i.request_id.as_deref() == Some("req_9"))
        .unwrap();
    assert!(json.text.contains("\"token\":\"[REDACTED]\"") && json.stream.is_none());
    assert!(
        items
            .iter()
            .any(|i| i.kind == ItemKind::Gap && i.text.contains("does not run it again"))
    );

    // a folder that does not exist: refused, not run
    let spec = SourceSpec::Service(ServiceSpec {
        name: "api".into(),
        executable: "/bin/echo".into(),
        args: vec!["hi".into()],
        cwd: Some(dir.join("nope")),
    });
    let id = s.start(req("inv", spec)).unwrap().id;
    let info = wait_until(&s, &id, 5, "failed", |i| i.state.is_final());
    assert!(
        matches!(&info.state, CaptureState::Failed { message } if message.contains("does not exist")),
        "{info:?}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn configured_fields_are_hidden_in_new_captures() {
    let s = sup();
    s.set_redact_fields(vec![" SSN ".into(), "".into(), "card_number".into()]);
    let id = s
        .start(req("inv", sh(r#"echo '{"user":{"ssn":"123-45","name":"ann"},"card_number":"4111"}'; echo 'plain ssn=123-45 ok'; sleep 5"#)))
        .unwrap()
        .id;
    wait_until(&s, &id, 5, "lines", |i| i.counters.accepted == 2);
    let t = texts(&s, &id).join("\n");
    assert!(!t.contains("123-45") && !t.contains("4111"), "{t}");
    assert!(
        t.contains("\"name\":\"ann\"") && t.contains("plain ssn=[REDACTED] ok"),
        "{t}"
    );
    s.block_on(s.stop(&id)).unwrap();
}

#[test]
fn a_recording_folder_without_write_permission_stops_recording_only() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("branchdesk-rec-ro-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    let mut rec = recorder::Recorder::start(dir.join("run.jsonl"), 1 << 20, file_opener());
    let item = LiveItem {
        seq: 1,
        generation: 1,
        at_ms: 0,
        kind: ItemKind::Line,
        text: "x".into(),
        operation: None,
        step: None,
        request_id: None,
        invalid_utf8: false,
        truncated: false,
        partial: false,
        log: None,
        stream: None,
    };
    for _ in 0..10 {
        rec.offer(&item);
    }
    rec.finish(Duration::from_secs(2));
    let snap = rec.snapshot();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(snap.status, RecordStatus::Failed);
    let msg = snap.message.unwrap_or_default();
    assert!(msg.contains("could not write the recording"), "{msg}");
    assert!(!msg.contains("/"), "no path in the message: {msg}");
    assert_eq!(snap.lines, 0);
}
