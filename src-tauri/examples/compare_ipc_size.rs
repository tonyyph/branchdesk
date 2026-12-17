//! Release gate B3: bytes sent over IPC when a Compare opens, on the fixed
//! 20 000-events-per-run workload (`SyntheticSpec::benchmark`, bug at op 1200).
//!
//!   cargo run --release --example compare_ipc_size --manifest-path src-tauri/Cargo.toml
//!
//! "before" = every row with both payloads inline (the only mode before B3,
//! still used for small runs); "after" = rows without payloads
//! (`payloads_key`), plus one `compare_row_events` reply for the first
//! difference (what the Inspector loads when Jump to first difference opens it).
use std::time::Instant;

use branchdesk_lib::commands::compare_cache::CompareCache;
use branchdesk_lib::commands::dto::{CompareInputs, CompareRunDto, compare_dto};
use branchdesk_lib::compare::synthetic::{self, SyntheticSpec};
use branchdesk_lib::compare::{CompareOptions, compare};

fn main() {
    let b = synthetic::run("good", SyntheticSpec::benchmark(11, None));
    let c = synthetic::run("bad", SyntheticSpec::benchmark(29, Some(1200)));
    println!(
        "machine: {} {}; events: {} + {}",
        std::env::consts::OS,
        std::env::consts::ARCH,
        b.len(),
        c.len()
    );
    let r = compare(&b, &c, &CompareOptions::default());
    let run = |id: &str, n: usize| CompareRunDto {
        run_id: id.into(),
        label: id.into(),
        event_count: n,
        parse_error_count: 0,
    };
    let inputs = |key: Option<String>| CompareInputs {
        sample_id: "recorded",
        baseline: run("good", b.len()),
        candidate: run("bad", c.len()),
        baseline_events: &b,
        candidate_events: &c,
        volatile_fields: vec![],
        warnings: vec![],
        payloads_key: key,
    };

    let t = Instant::now();
    let before = serde_json::to_vec(&compare_dto(inputs(None), &r)).unwrap();
    let before_ms = t.elapsed().as_secs_f64() * 1e3;

    let cache = CompareCache::default();
    let t = Instant::now();
    let dto = compare_dto(inputs(Some(cache.next_key())), &r);
    let after = serde_json::to_vec(&dto).unwrap();
    let after_ms = t.elapsed().as_secs_f64() * 1e3;
    let rows = r.rows.iter().map(|x| (x.baseline, x.candidate)).collect();
    cache.put(&dto, rows, b.clone(), c.clone());
    let first = dto
        .first_difference
        .as_ref()
        .and_then(|f| f.row)
        .expect("a first difference");
    let row = serde_json::to_vec(
        &cache
            .row_events(dto.payloads_key.as_ref().unwrap(), first)
            .unwrap(),
    )
    .unwrap();

    let opened = after.len() + row.len();
    println!("rows: {}", r.rows.len());
    println!(
        "before: compare DTO {} bytes (build+JSON {before_ms:.0} ms)",
        before.len()
    );
    println!(
        "after:  compare DTO {} bytes (build+JSON {after_ms:.0} ms) + first-difference payloads {} bytes = {opened} bytes",
        after.len(),
        row.len()
    );
    let cut = 100.0 * (1.0 - opened as f64 / before.len() as f64);
    println!("reduction on opening Compare: {cut:.1}% (gate: >= 80%)");
}
