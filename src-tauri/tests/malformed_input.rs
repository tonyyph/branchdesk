//! Stage 15: malformed input. Every parser that reads bytes from outside
//! (run files, live lines, adb, simctl, git, log lines to redact) gets
//! mutated copies of real inputs plus hand-made nasty cases, from a fixed
//! seed (same inputs on every run). None may panic, hang or keep a secret.

use std::io::Cursor;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::{Duration, Instant};

use branchdesk_lib::capture::framer::Framer;
use branchdesk_lib::domain::sanitize::{redact, redact_line};
use branchdesk_lib::sources::jsonl::{ParseLimits, parse_jsonl};
use branchdesk_lib::sources::{adb, git, simctl};

const ROUNDS: usize = 3000;

/// xorshift64*: deterministic, no dependency.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

const NASTY: &[&[u8]] = &[
    b"",
    b"\n\n\n",
    b"\r\n\r\n",
    b"\0\0\0\0",
    b"{",
    b"}",
    b"[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[",
    b"{\"v\":1e999999}",
    b"{\"schema_version\":\"1\",\"seq\":-1}",
    b"{\"seq\":18446744073709551616}",
    b"\xff\xfe\xfd invalid utf-8 \xc3\x28",
    b"\xe2\x80\xae right-to-left override \xef\xbb\xbf bom",
    b"Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.sig",
    b"12-08 09:00:00.000  1234  1234 I",
    b"12-08 09:00:00.000 99999999999 1 Z tag: msg",
    b"List of devices attached\n\t\t\tdevice\nemulator-5554\n",
    b"{\"devices\":{\"com.apple.CoreSimulator.SimRuntime.iOS-26-4\":[{\"udid\":null}]}}",
    b"\x00\x01 M\x00path\x00R\x00",
    b"-\t-\tbinary\x00\n1\t2\t\n",
];

fn seeds() -> Vec<Vec<u8>> {
    let mut v: Vec<Vec<u8>> = NASTY.iter().map(|b| b.to_vec()).collect();
    let runs = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../fixtures/foreground-duplicate-tx/v1/runs"
    );
    for e in std::fs::read_dir(runs).unwrap() {
        let p = e.unwrap().path();
        if p.is_file() {
            v.push(std::fs::read(p).unwrap());
        }
    }
    v
}

fn mutate(r: &mut Rng, seed: &[u8]) -> Vec<u8> {
    let mut b = seed.to_vec();
    for _ in 0..1 + r.below(8) {
        match r.below(8) {
            0 if !b.is_empty() => {
                let i = r.below(b.len());
                b[i] ^= 1 << r.below(8);
            }
            1 if !b.is_empty() => {
                let i = r.below(b.len());
                b.truncate(i);
            }
            2 => {
                let i = r.below(b.len() + 1);
                let junk: Vec<u8> = (0..r.below(64)).map(|_| r.next() as u8).collect();
                b.splice(i..i, junk);
            }
            3 => {
                let n = NASTY[r.below(NASTY.len())];
                let i = r.below(b.len() + 1);
                b.splice(i..i, n.iter().copied());
            }
            4 if b.len() > 2 => {
                // duplicate a slice (long lines, repeated keys)
                let i = r.below(b.len());
                let j = (i + r.below(4096)).min(b.len());
                let dup = b[i..j].to_vec();
                for _ in 0..r.below(20) {
                    b.extend_from_slice(&dup);
                }
            }
            5 => b.extend(std::iter::repeat_n(b'a', r.below(300_000))),
            6 if !b.is_empty() => {
                let i = r.below(b.len());
                b[i] = b'\n';
            }
            _ => b.push(r.next() as u8),
        }
    }
    b
}

fn must_not_panic(what: &str, input: &[u8], f: impl FnOnce()) {
    let t = Instant::now();
    if catch_unwind(AssertUnwindSafe(f)).is_err() {
        let path = std::env::temp_dir().join(format!("branchdesk-fuzz-{what}.bin"));
        std::fs::write(&path, input).unwrap();
        panic!("{what} panicked; input saved to {}", path.display());
    }
    assert!(
        t.elapsed() < Duration::from_secs(5),
        "{what} took {:?}",
        t.elapsed()
    );
}

#[test]
fn parsers_survive_malformed_input() {
    let seeds = seeds();
    let mut r = Rng(0x5EED_0015);
    let mut counted = [0usize; 3];
    for _ in 0..ROUNDS {
        let pick = r.below(seeds.len());
        let input = mutate(&mut r, &seeds[pick]);
        let text = String::from_utf8_lossy(&input).into_owned();

        must_not_panic("parse_jsonl", &input, || {
            let limits = ParseLimits {
                max_line_bytes: 64 * 1024,
                max_errors: 50,
                max_events: 10_000,
            };
            let out = parse_jsonl(Cursor::new(&input), limits, None).unwrap();
            counted[0] += out.events.len();
            counted[1] += out.errors.len() + out.errors_omitted;
            for e in &out.errors {
                // error messages never echo input bytes beyond a short excerpt
                assert!(e.message.len() < 400, "long error message");
            }
        });
        must_not_panic("framer", &input, || {
            let mut f = Framer::new(1024);
            let mut out = Vec::new();
            let mut rest: &[u8] = &input;
            while !rest.is_empty() {
                let n = 1 + (rest.len() % 977);
                f.push(&rest[..n.min(rest.len())], &mut out);
                rest = &rest[n.min(rest.len())..];
            }
            if let Some(last) = f.finish() {
                out.push(last);
            }
            for l in &out {
                assert!(l.bytes.len() <= 1024, "framer kept {} bytes", l.bytes.len());
            }
            counted[2] += out.len();
        });
        must_not_panic("adb", &input, || {
            for line in input.split(|&b| b == b'\n') {
                let _ = adb::parse_logcat(line);
            }
            let _ = adb::parse_devices(&text);
            let _ = adb::parse_ps(&text);
            let _ = adb::parse_packages(&text);
            let _ = adb::parse_version(&text);
            let _ = adb::parse_epoch_ms(&text);
        });
        must_not_panic("simctl", &input, || {
            for line in text.lines() {
                let _ = simctl::parse_stream_line(line);
                let _ = simctl::parse_timestamp(line);
            }
            let _ = simctl::parse_devices(&text);
            let _ = simctl::parse_launchctl(&text);
            let _ = simctl::parse_appinfo(&text);
        });
        must_not_panic("git", &input, || {
            let _ = git::parse_status(&input);
            let _ = git::parse_numstat(&input);
        });
        must_not_panic("redact", &input, || {
            for line in text.lines().take(200) {
                let _ = redact_line(line);
            }
            if let Ok(mut v) = serde_json::from_slice::<serde_json::Value>(&input) {
                redact(&mut v);
            }
        });
    }
    eprintln!(
        "{ROUNDS} inputs: {} events and {} parse errors from parse_jsonl, {} framed lines",
        counted[0], counted[1], counted[2]
    );
}

#[test]
fn secrets_hidden_in_malformed_lines() {
    let secrets = [
        "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.c2lnbmF0dXJl",
        "sk_live_51HfakeFAKEfake0000",
        "hunter2-smoke-password",
    ];
    let lines = [
        format!("Authorization: Bearer {}", secrets[0]),
        format!("{{\"password\":\"{}\", broken json", secrets[2]),
        format!("\u{0}\u{1}token={} trailing \u{fffd}", secrets[1]),
        format!(
            "{{\"headers\":{{\"authorization\":\"Bearer {}\"}}}}",
            secrets[0]
        ),
    ];
    for l in &lines {
        let (out, _) = redact_line(l);
        for s in &secrets {
            assert!(!out.contains(s), "secret kept in {out:?}");
        }
    }
}
