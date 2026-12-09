//! Stage 09 below IPC, against a fake backend on 127.0.0.1 (std TcpListener)
//! that writes a JSONL log like a real service, and the fake adb for the
//! mobile side. Covers: timeout, cancel, broken JSON, 401, 500, redirect not
//! followed, big body cut, rotate, two sends of the same operation, POST not
//! re-sent without confirmation, secrets kept out of the store, configured
//! fields hidden, and the gate: a mobile request leads to its own backend
//! event (not a neighbour's).

use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use branchdesk_lib::capture::{CaptureInfo, ItemKind, LiveItem, StartRequest};
use branchdesk_lib::commands::backend::{
    LineRef, correlate, pin_link, resolve_source, set_redact_fields,
};
use branchdesk_lib::commands::capture::{CaptureHost, SourceRequest, resolve_request};
use branchdesk_lib::commands::http::{
    HttpHost, SecretInput, SendRequest, prepare_send, save_env, send, store_outcome,
};
use branchdesk_lib::commands::workspace::{sample_investigation_dto, workspace_dto};
use branchdesk_lib::sources::sample::SAMPLE_ID;
use branchdesk_lib::storage::backend::{Header, HttpExchange, HttpRequestDraft};
use branchdesk_lib::storage::secrets::MemorySecrets;
use branchdesk_lib::storage::{DB_FILE, OpenOptions, Store};

// ---- fake backend -----------------------------------------------------------------

struct Backend {
    port: u16,
    log: PathBuf,
    hits: Arc<Mutex<HashMap<String, usize>>>,
}

impl Backend {
    fn start(log: PathBuf) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let hits = Arc::new(Mutex::new(HashMap::new()));
        let (h, l) = (hits.clone(), log.clone());
        std::thread::spawn(move || {
            for conn in listener.incoming().flatten() {
                let (h, l) = (h.clone(), l.clone());
                std::thread::spawn(move || handle(conn, &h, &l));
            }
        });
        Backend { port, log, hits }
    }
    fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }
    fn hits(&self, path: &str) -> usize {
        *self.hits.lock().unwrap().get(path).unwrap_or(&0)
    }
}

fn log_line(log: &Path, v: serde_json::Value) {
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
        .unwrap();
    writeln!(f, "{v}").unwrap();
}

fn handle(mut conn: TcpStream, hits: &Mutex<HashMap<String, usize>>, log: &Path) {
    let mut r = BufReader::new(conn.try_clone().unwrap());
    let mut first = String::new();
    if r.read_line(&mut first).is_err() {
        return;
    }
    let mut parts = first.split_whitespace();
    let (method, path) = (
        parts.next().unwrap_or("").to_owned(),
        parts.next().unwrap_or("").to_owned(),
    );
    let mut headers = HashMap::new();
    loop {
        let mut line = String::new();
        if r.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
            break;
        }
        if let Some((k, v)) = line.trim_end().split_once(": ") {
            headers.insert(k.to_ascii_lowercase(), v.to_owned());
        }
    }
    let len: usize = headers
        .get("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let mut body = vec![0; len];
    let _ = r.read_exact(&mut body);
    *hits.lock().unwrap().entry(path.clone()).or_insert(0) += 1;
    let rid = headers.get("x-request-id").cloned().unwrap_or_default();
    let reply = |conn: &mut TcpStream, status: &str, ct: &str, extra: &str, body: &[u8]| {
        let _ = write!(
            conn,
            "HTTP/1.1 {status}\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n{extra}\r\n",
            body.len()
        );
        let _ = conn.write_all(body);
    };
    match (method.as_str(), path.as_str()) {
        ("POST", "/tx/refresh") => {
            log_line(
                log,
                serde_json::json!({"level": "info", "msg": "POST /tx/refresh 200", "request_id": rid, "operation": "refresh_transactions",
                    "step": "backend.handle", "session_token": "srv-session-1", "auth": headers.get("authorization")}),
            );
            let b = serde_json::json!({"ok": true, "access_token": "srv-issued-secret", "transactions": 1, "request_id": rid});
            reply(
                &mut conn,
                "200 OK",
                "application/json",
                "Set-Cookie: sid=abc\r\n",
                b.to_string().as_bytes(),
            );
        }
        ("GET", "/slow") => {
            std::thread::sleep(Duration::from_secs(3));
            reply(&mut conn, "200 OK", "text/plain", "", b"late");
        }
        ("GET", "/bad-json") => reply(&mut conn, "200 OK", "application/json", "", b"{\"a\": 1,"),
        ("GET", "/401") => reply(
            &mut conn,
            "401 Unauthorized",
            "application/json",
            "WWW-Authenticate: Bearer\r\n",
            b"{\"error\":\"expired\"}",
        ),
        ("GET", "/500") => {
            log_line(
                log,
                serde_json::json!({"level": "error", "msg": "GET /500 boom", "request_id": rid}),
            );
            reply(
                &mut conn,
                "500 Internal Server Error",
                "application/json",
                "",
                b"{\"error\":\"boom\"}",
            );
        }
        ("GET", "/redirect") => reply(
            &mut conn,
            "302 Found",
            "text/plain",
            "Location: /tx/refresh\r\n",
            b"",
        ),
        ("GET", "/big") => reply(
            &mut conn,
            "200 OK",
            "text/plain",
            "",
            &vec![b'x'; 1024 * 1024],
        ),
        ("POST", "/rotate") => {
            let _ = std::fs::rename(log, log.with_extension("jsonl.1"));
            log_line(
                log,
                serde_json::json!({"level": "info", "msg": "log rotated", "request_id": rid}),
            );
            reply(&mut conn, "204 No Content", "text/plain", "", b"");
        }
        _ => reply(&mut conn, "404 Not Found", "text/plain", "", b"no"),
    }
}

// ---- helpers ---------------------------------------------------------------------------

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("branchdesk-backend-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn wait<T>(what: &str, mut f: impl FnMut() -> Option<T>) -> T {
    let t = Instant::now();
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(t.elapsed() < Duration::from_secs(15), "timed out: {what}");
        std::thread::sleep(Duration::from_millis(30));
    }
}

fn items(host: &CaptureHost, id: &str) -> Vec<LiveItem> {
    host.supervisor.poll(id, 0, 5000).unwrap().items
}

fn info(host: &CaptureHost, id: &str) -> CaptureInfo {
    host.supervisor.info(id).unwrap()
}

struct Ctx {
    store: Store,
    caps: CaptureHost,
    http: HttpHost,
    rt: tokio::runtime::Runtime,
    ws: String,
    inv: String,
}

impl Ctx {
    fn draft(&self, name: &str, method: &str, url: &str, timeout_ms: i64) -> HttpRequestDraft {
        let _ = self;
        HttpRequestDraft {
            name: name.into(),
            method: method.into(),
            url: url.into(),
            headers: vec![
                Header {
                    name: "Authorization".into(),
                    value: "Bearer {{token}}".into(),
                },
                Header {
                    name: "Content-Type".into(),
                    value: "application/json".into(),
                },
            ],
            body: if method == "POST" {
                r#"{"operation":"refresh_transactions","pin":"{{token}}"}"#.into()
            } else {
                String::new()
            },
            timeout_ms,
            request_id_header: "X-Request-Id".into(),
        }
    }

    fn save(&mut self, d: &HttpRequestDraft) -> String {
        self.store.save_http_request(&self.ws, None, d).unwrap().id
    }

    fn send(&mut self, request_id: &str, confirm: bool) -> Result<HttpExchange, String> {
        let r = SendRequest {
            workspace_id: self.ws.clone(),
            investigation_id: Some(self.inv.clone()),
            request_id: request_id.into(),
            env: "local".into(),
            send_id: format!("s-{request_id}-{confirm}"),
            confirm_repeat: confirm,
        };
        let (def, p) = prepare_send(&mut self.store, &self.http, &self.caps, &r)
            .map_err(|e| e.code.to_owned())?;
        let sent = branchdesk_lib::capture::now_ms();
        let out = self.rt.block_on(send(&self.http, &def, &p, &r.send_id));
        Ok(store_outcome(&mut self.store, &r, &def, &p, out, sent).unwrap())
    }
}

#[test]
fn backend_log_http_and_correlation_against_a_fake_server() {
    let dir = tmp("flow");
    let log = dir.join("api.jsonl");
    std::fs::write(&log, "{\"msg\":\"before capture\"}\n").unwrap();
    let srv = Backend::start(log.clone());
    let mut store = Store::open_with(&dir.join(DB_FILE), OpenOptions::default()).unwrap();
    let ws = workspace_dto(&mut store).unwrap().workspace.id;
    let inv = sample_investigation_dto(&mut store, &ws, SAMPLE_ID)
        .unwrap()
        .investigation
        .id;
    let caps = CaptureHost::new(&dir).unwrap();
    let mut c = Ctx {
        store,
        caps,
        http: HttpHost::new(Box::new(MemorySecrets::default())),
        rt: tokio::runtime::Runtime::new().unwrap(),
        ws,
        inv,
    };

    // configured field + secrets (Keychain stand-in), plain base_url
    set_redact_fields(&mut c.store, &c.caps, &["session_token".into(), " ".into()]).unwrap();
    let mut vars = BTreeMap::new();
    vars.insert("base_url".to_owned(), srv.url());
    let env = save_env(
        &mut c.store,
        &c.http,
        &c.caps,
        &c.ws,
        "local",
        &vars,
        &[SecretInput {
            name: "token".into(),
            value: Some("tok-123456-secret".into()),
        }],
    )
    .unwrap();
    assert_eq!(
        env.secrets.get("token"),
        Some(&true),
        "only whether it is set"
    );

    // backend capture: a saved file source, followed from its end
    let src = c
        .store
        .add_backend_source(
            &c.ws,
            "file",
            "api.jsonl",
            &log.display().to_string(),
            &[],
            None,
        )
        .unwrap();
    let spec = resolve_source(&mut c.store, &src.id, false).unwrap();
    let start = |c: &Ctx, spec| {
        c.caps
            .supervisor
            .start(StartRequest {
                owner: c.inv.clone(),
                run_id: None,
                spec,
                record: None,
            })
            .unwrap()
            .id
    };
    let backend = start(&c, spec);
    wait("following", || {
        (info(&c.caps, &backend).last_seq >= 2).then_some(())
    });

    // two sends of the same operation: two ids, each to its own backend line
    let refresh = c.save(&c.draft("Refresh", "POST", "{{base_url}}/tx/refresh", 5000));
    let first = c.send(&refresh, false).unwrap();
    assert_eq!(
        c.send(&refresh, false).unwrap_err(),
        "confirm_repeat",
        "a POST is not sent again without confirmation"
    );
    assert_eq!(srv.hits("/tx/refresh"), 1);
    let second = c.send(&refresh, true).unwrap();
    assert_eq!(
        srv.hits("/tx/refresh"),
        2,
        "exactly two sends reached the server"
    );
    assert_ne!(first.correlation_id, second.correlation_id);
    for x in [&first, &second] {
        assert_eq!((x.outcome.as_str(), x.status), ("response", Some(200)));
        let text = x.data.to_string();
        for secret in ["tok-123456-secret", "srv-issued-secret", "sid=abc"] {
            assert!(
                !text.contains(secret),
                "{secret} kept in the exchange: {text}"
            );
        }
        assert_eq!(x.data["response"]["body"]["json"]["transactions"], 1);
    }
    let rows = wait("two backend lines", || {
        let v: Vec<LiveItem> = items(&c.caps, &backend)
            .into_iter()
            .filter(|i| i.kind == ItemKind::Line)
            .collect();
        (v.len() >= 2).then_some(v)
    });
    let shown: String = rows.iter().map(|i| i.text.as_str()).collect();
    assert!(
        !shown.contains("srv-session-1") && !shown.contains("tok-123456-secret"),
        "backend log redacted: {shown}"
    );
    assert!(!shown.contains("before capture"), "followed from the end");
    for x in [&first, &second] {
        let k = correlate(&mut c.store, &c.caps, &c.inv, &x.correlation_id, None).unwrap();
        assert_eq!(k.matches.len(), 1);
        assert_eq!(k.matches[0].side, "backend");
        assert_eq!(k.matches[0].items.len(), 1, "its own backend line only");
        assert_eq!(
            k.matches[0].items[0].request_id.as_deref(),
            Some(x.correlation_id.as_str())
        );
        assert_eq!(k.exchanges.len(), 1);
        assert_eq!(k.exchanges[0].id, x.id);
    }
    // nothing secret in the database file
    let db = std::fs::read(dir.join(DB_FILE)).unwrap();
    let db = String::from_utf8_lossy(&db);
    assert!(!db.contains("tok-123456-secret") && !db.contains("srv-issued-secret"));

    // timeout: one attempt, bounded
    let slow = c.save(&c.draft("Slow", "GET", "{{base_url}}/slow", 300));
    let t = Instant::now();
    let x = c.send(&slow, false).unwrap();
    assert_eq!(x.outcome, "timeout");
    assert!(
        t.elapsed() < Duration::from_millis(1500),
        "{:?}",
        t.elapsed()
    );
    assert!(x.data["error"].as_str().unwrap().contains("within 300 ms"));
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(srv.hits("/slow"), 1, "no retry after a timeout");

    // cancel
    let slow10 = c.save(&c.draft("Slow 10s", "GET", "{{base_url}}/slow", 10_000));
    let r = SendRequest {
        workspace_id: c.ws.clone(),
        investigation_id: Some(c.inv.clone()),
        request_id: slow10.clone(),
        env: "local".into(),
        send_id: "cancel-me".into(),
        confirm_repeat: false,
    };
    let (def, p) = prepare_send(&mut c.store, &c.http, &c.caps, &r).unwrap();
    let t = Instant::now();
    let out = c.rt.block_on(async {
        let canceller = async {
            tokio::time::sleep(Duration::from_millis(200)).await;
            assert!(c.http.cancel("cancel-me"));
        };
        let (out, ()) = tokio::join!(send(&c.http, &def, &p, "cancel-me"), canceller);
        out
    });
    assert_eq!(out.kind, "cancelled");
    assert!(t.elapsed() < Duration::from_secs(2));
    assert!(!c.http.cancel("cancel-me"), "nothing left to cancel");

    // broken JSON, 401, 500, redirect, big body
    let get = |c: &mut Ctx, name: &str, path: &str| {
        let id = c.save(&c.draft(name, "GET", &format!("{{{{base_url}}}}{path}"), 5000));
        c.send(&id, false).unwrap()
    };
    let x = get(&mut c, "Bad JSON", "/bad-json");
    assert_eq!(x.data["response"]["body"]["kind"], "invalid_json");
    assert!(
        x.data["response"]["body"]["error"]
            .as_str()
            .unwrap()
            .contains("line 1")
    );
    let x = get(&mut c, "Expired", "/401");
    assert_eq!((x.outcome.as_str(), x.status), ("response", Some(401)));
    let x = get(&mut c, "Boom", "/500");
    assert_eq!(x.status, Some(500));
    assert_eq!(x.data["response"]["body"]["json"]["error"], "boom");
    let before = srv.hits("/tx/refresh");
    let x = get(&mut c, "Moved", "/redirect");
    assert_eq!(x.status, Some(302));
    assert_eq!(srv.hits("/tx/refresh"), before, "redirect not followed");
    let x = get(&mut c, "Big", "/big");
    assert_eq!(x.data["response"]["truncated"], true);
    assert_eq!(x.data["response"]["bytes_read"], 256 * 1024);

    // rotate: the capture says so and keeps reading the new file
    let rot = c.save(&c.draft("Rotate", "POST", "{{base_url}}/rotate", 5000));
    let x = c.send(&rot, false).unwrap();
    assert_eq!(x.status, Some(204));
    wait("rotated", || {
        items(&c.caps, &backend)
            .into_iter()
            .find(|i| i.text == "api.jsonl was rotated; reading the new file from the start")
    });
    let after = wait("line in the new file", || {
        items(&c.caps, &backend)
            .into_iter()
            .find(|i| i.request_id.as_deref() == Some(x.correlation_id.as_str()))
    });
    assert_eq!(
        after.text,
        format!(
            r#"{{"level":"info","msg":"log rotated","request_id":"{}"}}"#,
            x.correlation_id
        )
    );

    // missing variable is named, nothing sent
    let mut d = c.draft("Needs var", "GET", "{{base_url}}/{{tenant}}/x", 1000);
    d.headers.clear();
    let id = c.save(&d);
    assert_eq!(c.send(&id, false).unwrap_err(), "missing_variables");

    // the gate: mobile request → its backend event, not a neighbour's
    let gate = gate_with_mobile(&mut c, &srv);
    println!("gate: {gate}");
    c.rt.block_on(c.caps.supervisor.stop_all());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Mobile lines come from the fake adb (request ids `req_emulator-5556_N`);
/// the backend handles some of them and logs their ids, next to decoys.
fn gate_with_mobile(c: &mut Ctx, srv: &Backend) -> String {
    let fake = tmp("gate-adb");
    // SAFETY: set before the fake adb runs; this test file has one test.
    unsafe { std::env::set_var("FAKE_ADB_DIR", &fake) };
    std::fs::write(fake.join("devices"), "emulator-5556          device product:x model:sdk_gphone64_arm64 device:x transport_id:2\n").unwrap();
    std::fs::write(fake.join("emulator-5556.state"), "device").unwrap();
    std::fs::write(fake.join("emulator-5556.avd"), "Pixel_B\n").unwrap();
    std::fs::write(fake.join("emulator-5556.pid"), "5100").unwrap();
    let adb = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fake-adb/adb");
    let req: SourceRequest = serde_json::from_value(serde_json::json!({
        "kind": "android", "serial": "emulator-5556", "package": "com.example.ledger"
    }))
    .unwrap();
    let spec =
        c.rt.block_on(resolve_request(&req, Some(adb), false))
            .unwrap();
    let mobile = c
        .caps
        .supervisor
        .start(StartRequest {
            owner: c.inv.clone(),
            run_id: None,
            spec,
            record: None,
        })
        .unwrap()
        .id;
    let backend = c
        .caps
        .supervisor
        .list(Some(&c.inv))
        .into_iter()
        .find(|i| i.source_kind == "file")
        .unwrap()
        .id;
    // the backend sees mobile requests 3..=6, logging each id (+ one without id)
    let mline = wait("mobile lines", || {
        let v: Vec<LiveItem> = items(&c.caps, &mobile)
            .into_iter()
            .filter(|i| i.request_id.is_some())
            .collect();
        (v.len() >= 8).then_some(v)
    });
    for i in &mline[3..=6] {
        let rid = i.request_id.clone().unwrap();
        log_line(
            &srv.log,
            serde_json::json!({"level": "info", "msg": "handled", "request_id": rid, "step": "backend.handle"}),
        );
    }
    log_line(
        &srv.log,
        serde_json::json!({"level": "info", "msg": "cron tick"}),
    );
    let target = mline[4].clone();
    let rid = target.request_id.clone().unwrap();
    let k = wait("backend match", || {
        let k = correlate(
            &mut c.store,
            &c.caps,
            &c.inv,
            &rid,
            Some(&LineRef {
                capture_id: mobile.clone(),
                seq: target.seq,
            }),
        )
        .ok()?;
        k.matches.iter().any(|m| m.side == "backend").then_some(k)
    });
    let mut sides: Vec<(&str, usize)> = k.matches.iter().map(|m| (m.side, m.items.len())).collect();
    sides.sort_unstable();
    assert_eq!(sides, [("backend", 1), ("mobile", 1)]);
    let b = k.matches.iter().find(|m| m.side == "backend").unwrap();
    assert_eq!(b.items.len(), 1);
    assert_eq!(
        b.items[0].request_id.as_deref(),
        Some(rid.as_str()),
        "its own event, not req ±1"
    );
    assert!(
        k.near_in_time.is_empty(),
        "no time guess when the id matches"
    );
    assert_eq!(b.capture_id, backend);

    // a mobile request the backend never logged: only near-in-time lines, linkable by hand
    let lonely = mline[7].clone();
    let lrid = lonely.request_id.clone().unwrap();
    let k = correlate(
        &mut c.store,
        &c.caps,
        &c.inv,
        &lrid,
        Some(&LineRef {
            capture_id: mobile.clone(),
            seq: lonely.seq,
        }),
    )
    .unwrap();
    assert!(k.matches.iter().all(|m| m.side != "backend"));
    let near = k.near_in_time.first().expect("backend lines near in time");
    let pick = near
        .items
        .iter()
        .find(|i| i.text.contains("cron tick"))
        .or(near.items.first())
        .unwrap();
    let pin = pin_link(
        &mut c.store,
        &c.caps,
        &c.inv,
        &LineRef {
            capture_id: mobile.clone(),
            seq: lonely.seq,
        },
        &LineRef {
            capture_id: near.capture_id.clone(),
            seq: pick.seq,
        },
        Some("probably the same request; no id in the backend log"),
    )
    .unwrap();
    assert_eq!(pin.evidence.kind, "manual_link");
    assert!(pin.evidence.title.contains("no shared id"));
    assert_eq!(pin.evidence.snapshot["basis"], "time");
    let _ = std::fs::remove_dir_all(&fake);
    format!(
        "{rid} → backend line {} ({}); {lrid}: {} near-in-time line(s), linked by hand",
        b.items[0].seq,
        b.label,
        near.items.len()
    )
}
