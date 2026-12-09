//! Databases below IPC with the SQLite fixture (PostgreSQL: sql_postgres.rs
//! and the native smoke): profile from a picked file, password only in the
//! secret store, saved query with a request id taken from the sample run,
//! one DB record for the payment the UI listed twice, pin of chosen rows and
//! columns with the query template, values, time and environment.

use std::path::PathBuf;

use branchdesk_lib::commands::capture::CaptureHost;
use branchdesk_lib::commands::databases::{
    DbHost, ProfileDto, ProfileInput, add_sqlite_profile, pin_rows, recent_request_ids, run,
    save_profile,
};
use branchdesk_lib::commands::workspace::{sample_investigation_dto, workspace_dto};
use branchdesk_lib::sources::sample::SAMPLE_ID;
use branchdesk_lib::sources::sql::{DbConfig, Param, ParamType};
use branchdesk_lib::storage::databases::QueryDraft;
use branchdesk_lib::storage::secrets::MemorySecrets;
use branchdesk_lib::storage::{DB_FILE, OpenOptions, Store};

#[allow(clippy::too_many_arguments)]
fn save(
    store: &mut Store,
    host: &DbHost,
    ws: &str,
    id: Option<&str>,
    name: &str,
    env: &str,
    config: &DbConfig,
    password: Option<&str>,
) -> Result<ProfileDto, branchdesk_lib::commands::dto::CommandError> {
    let input = ProfileInput {
        id: id.map(str::to_owned),
        name: name.into(),
        env: env.into(),
        config: config.clone(),
        password: password.map(str::to_owned),
    };
    save_profile(store, host, ws, &input)
}

#[test]
fn sqlite_fixture_gate_one_record_and_a_pin() {
    let root = std::env::temp_dir().join(format!("branchdesk-dbflow-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let data = root.join("app-data");
    std::fs::create_dir_all(&data).unwrap();
    let ledger = root.join("ledger.sqlite");
    let seed = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../fixtures/foreground-duplicate-tx/v1/db/seed.sqlite.sql"),
    )
    .unwrap();
    rusqlite::Connection::open(&ledger)
        .unwrap()
        .execute_batch(&seed)
        .unwrap();

    let mut store = Store::open_with(&data.join(DB_FILE), OpenOptions::default()).unwrap();
    let ws = workspace_dto(&mut store).unwrap().workspace.id;
    let inv = sample_investigation_dto(&mut store, &ws, SAMPLE_ID)
        .unwrap()
        .investigation
        .id;
    let host = DbHost::new(Box::new(MemorySecrets::default()), &data);
    let caps = CaptureHost::new(&data).unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();

    // profiles
    let lite = add_sqlite_profile(&mut store, &host, &ws, &ledger, "local").unwrap();
    assert_eq!(
        (lite.profile.name.as_str(), lite.has_password),
        ("ledger.sqlite", false)
    );
    assert_eq!(
        add_sqlite_profile(&mut store, &host, &ws, &data.join(DB_FILE), "local")
            .err()
            .unwrap()
            .code,
        "internal_db"
    );
    let fake_sqlite = DbConfig::Sqlite {
        path: "/etc/passwd".into(),
    };
    assert_eq!(
        save(
            &mut store,
            &host,
            &ws,
            None,
            "x",
            "local",
            &fake_sqlite,
            None
        )
        .err()
        .unwrap()
        .code,
        "invalid",
        "no path from the WebView"
    );
    // renaming keeps the picked path even if another path is sent
    let renamed = save(
        &mut store,
        &host,
        &ws,
        Some(&lite.profile.id),
        "Ledger file",
        "local",
        &fake_sqlite,
        None,
    )
    .unwrap();
    assert_eq!(
        renamed.profile.config,
        DbConfig::Sqlite {
            path: ledger.display().to_string()
        }
    );
    let pg = DbConfig::Postgres {
        host: "127.0.0.1".into(),
        port: 5432,
        database: "ledger".into(),
        user: "reader".into(),
        sslmode: "disable".into(),
    };
    let p = save(
        &mut store,
        &host,
        &ws,
        None,
        "Ledger (local pg)",
        "local",
        &pg,
        Some("pw-not-a-real-one"),
    )
    .unwrap();
    assert!(p.has_password);
    let p = save(
        &mut store,
        &host,
        &ws,
        Some(&p.profile.id),
        "Ledger (local pg)",
        "local",
        &pg,
        None,
    )
    .unwrap();
    assert!(p.has_password, "None keeps the Keychain value");

    // the request id comes from the sample's bad run
    let ids = recent_request_ids(&mut store, &caps, &inv).unwrap();
    assert!(ids.contains(&"req_6c2d1a88".to_owned()), "{ids:?}");
    let q = store
        .save_db_query(
            &ws,
            None,
            &QueryDraft {
                name: "Transaction of a request".into(),
                sql: "SELECT t.id, t.client_ref, t.status, t.amount, t.merchant, t.note, t.created_at, t.card_token \
                      FROM payment_requests r JOIN transactions t ON t.id = r.transaction_id WHERE r.request_id = :request_id"
                    .into(),
                params: vec![Param { name: "request_id".into(), ty: ParamType::Text }],
                row_cap: 100,
                timeout_ms: 5000,
            },
        )
        .unwrap();
    let rec = rt
        .block_on(run(
            &host,
            "run-1",
            renamed.profile.clone(),
            q.clone(),
            vec!["req_6c2d1a88".into()],
            &["merchant".into()],
        ))
        .unwrap();
    let r = &rec.result;
    assert_eq!(r.rows.len(), 1, "one transaction in the database");
    let names: Vec<&str> = r.columns.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "id",
            "client_ref",
            "status",
            "amount",
            "merchant",
            "note",
            "created_at",
            "card_token"
        ]
    );
    let cells: Vec<(&str, Option<&str>)> = r.rows[0]
        .iter()
        .map(|c| (c.kind, c.value.as_deref()))
        .collect();
    assert_eq!(
        cells,
        [
            ("text", Some("tx_1001")),
            ("text", Some("cr_55")),
            ("text", Some("posted")),
            ("decimal", Some("125000")),
            ("redacted", Some("[REDACTED]")),
            ("text", Some("")),
            ("timestamp", Some("2026-12-08T02:00:00.125Z")),
            ("redacted", Some("[REDACTED]")),
        ]
    );
    assert!(
        rt.block_on(run(
            &host,
            "run-2",
            renamed.profile.clone(),
            q.clone(),
            vec![],
            &[]
        ))
        .is_err(),
        "a value per parameter"
    );

    // pin chosen rows/columns of the kept result
    let pin = pin_rows(
        &mut store,
        &host,
        &inv,
        "run-1",
        &[0],
        &[0, 2, 3, 5],
        Some("DB has one tx_1001; the bad run's list showed two rows"),
    )
    .unwrap();
    let e = &pin.evidence;
    assert_eq!(e.kind, "db_rows");
    assert_eq!(
        e.title,
        "1 row × 4 columns from Transaction of a request (local)"
    );
    assert_eq!(e.snapshot["query"]["params"][0]["value"], "req_6c2d1a88");
    assert!(
        e.snapshot["query"]["template"]
            .as_str()
            .unwrap()
            .contains(":request_id")
    );
    assert_eq!(e.snapshot["database"]["file"], "ledger.sqlite");
    assert_eq!(e.snapshot["rows"][0][2]["value"], "125000");
    assert!(e.snapshot["executed_at"].as_i64().unwrap() > 0);
    assert_eq!(
        pin.note.unwrap().body,
        "DB has one tx_1001; the bad run's list showed two rows"
    );
    assert_eq!(
        pin_rows(&mut store, &host, &inv, "run-1", &[3], &[0], None)
            .err()
            .unwrap()
            .code,
        "invalid"
    );
    assert_eq!(
        pin_rows(&mut store, &host, &inv, "nope", &[0], &[0], None)
            .err()
            .unwrap()
            .code,
        "not_found"
    );

    drop(store);
    let db = String::from_utf8_lossy(&std::fs::read(data.join(DB_FILE)).unwrap()).into_owned();
    assert!(
        !db.contains("pw-not-a-real-one") && !db.contains("card_tok_fake"),
        "no password or secret column in the store"
    );
    let _ = std::fs::remove_dir_all(&root);
}
