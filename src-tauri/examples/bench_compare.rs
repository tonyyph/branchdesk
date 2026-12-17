//! Compare benchmark on the fixed synthetic workload (compare::synthetic).
//!
//!   cargo run --release --example bench_compare --manifest-path src-tauri/Cargo.toml
//!
//! Prints machine info and median timings for parse, compare and DTO
//! serialization at several sizes, so growth can be checked for linearity.
//!
//! `-- --write-runs DIR` instead writes the largest pair as
//! `baseline.jsonl` / `candidate.jsonl` (synthetic, no real data), for the
//! WebView render timing in `pnpm load --compare-render`.

use std::io::Cursor;
use std::time::{Duration, Instant};

use branchdesk_lib::commands::dto::{CompareInputs, CompareRunDto, compare_dto};
use branchdesk_lib::compare::synthetic::{self, SyntheticSpec};
use branchdesk_lib::compare::{CompareOptions, compare};
use branchdesk_lib::sources::jsonl::{ParseLimits, parse_jsonl};

const REPEAT: usize = 5;

fn median(mut v: Vec<Duration>) -> Duration {
    v.sort();
    v[v.len() / 2]
}

fn sh(cmd: &str, args: &[&str]) -> String {
    std::process::Command::new(cmd)
        .args(args)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_else(|_| "?".into())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--write-runs") {
        let dir = std::path::PathBuf::from(args.get(i + 1).expect("--write-runs DIR"));
        std::fs::create_dir_all(&dir).unwrap();
        let ops = 2_500; // 8 events per op → 20,000 events per run
        let spec = |seed, bug| SyntheticSpec {
            ops,
            ..SyntheticSpec::benchmark(seed, bug)
        };
        for (name, ev) in [
            ("baseline", synthetic::run("baseline", spec(1, None))),
            (
                "candidate",
                synthetic::run("candidate", spec(2, Some(ops * 3 / 4 + 3))),
            ),
        ] {
            let text: String = ev
                .iter()
                .map(|e| serde_json::to_string(e).unwrap() + "\n")
                .collect();
            std::fs::write(dir.join(format!("{name}.jsonl")), text).unwrap();
            println!("{name}: {} events", ev.len());
        }
        return;
    }
    println!(
        "machine: {} | macOS {} | binary arch {} | translated(Rosetta)={}",
        sh("sysctl", &["-n", "machdep.cpu.brand_string"]),
        sh("sw_vers", &["-productVersion"]),
        std::env::consts::ARCH,
        sh("sysctl", &["-n", "sysctl.proc_translated"]),
    );
    println!(
        "app {} | profile release | repeat {REPEAT}, median",
        env!("CARGO_PKG_VERSION")
    );
    println!(
        "{:>8} {:>10} {:>10} {:>12} {:>10} {:>10}",
        "events", "parse×2", "compare", "dto+json", "total", "json MB"
    );
    for ops in [625, 1_250, 2_500, 5_000] {
        let spec = |seed, bug| SyntheticSpec {
            ops,
            ..SyntheticSpec::benchmark(seed, bug)
        };
        let b = synthetic::run("baseline", spec(1, None));
        let c = synthetic::run("candidate", spec(2, Some(ops * 3 / 4 + 3)));
        let to_jsonl = |ev: &[branchdesk_lib::domain::event::Event]| {
            ev.iter()
                .map(|e| serde_json::to_string(e).unwrap() + "\n")
                .collect::<String>()
        };
        let (bj, cj) = (to_jsonl(&b), to_jsonl(&c));
        let opts = CompareOptions::default();
        let (mut tp, mut tc, mut ts) = (vec![], vec![], vec![]);
        let mut bytes = 0;
        for _ in 0..REPEAT {
            let t = Instant::now();
            let pb = parse_jsonl(Cursor::new(bj.as_bytes()), ParseLimits::default(), None).unwrap();
            let pc = parse_jsonl(Cursor::new(cj.as_bytes()), ParseLimits::default(), None).unwrap();
            tp.push(t.elapsed());
            assert!(pb.errors.is_empty() && pc.errors.is_empty());

            let t = Instant::now();
            let res = compare(&pb.events, &pc.events, &opts);
            tc.push(t.elapsed());
            assert!(res.first_difference.is_some());

            let t = Instant::now();
            let run = |id: &str, n| CompareRunDto {
                run_id: id.into(),
                label: id.into(),
                event_count: n,
                parse_error_count: 0,
            };
            let dto = compare_dto(
                CompareInputs {
                    sample_id: "synthetic",
                    baseline: run("baseline", pb.events.len()),
                    candidate: run("candidate", pc.events.len()),
                    baseline_events: &pb.events,
                    candidate_events: &pc.events,
                    volatile_fields: vec![],
                    warnings: vec![],
                    payloads_key: None,
                },
                &res,
            );
            bytes = serde_json::to_vec(&dto).unwrap().len();
            ts.push(t.elapsed());
        }
        let (p, c2, s) = (median(tp), median(tc), median(ts));
        println!(
            "{:>8} {:>10.1?} {:>10.1?} {:>12.1?} {:>10.1?} {:>10.1}",
            b.len(),
            p,
            c2,
            s,
            p + c2 + s,
            bytes as f64 / 1e6
        );
    }
}
