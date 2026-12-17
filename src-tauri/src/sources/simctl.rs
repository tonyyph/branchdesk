//! iOS Simulator adapter (`xcrun simctl`), independent of adb.
//!
//! - Needs full Xcode (the Command Line Tools have no simctl). If it is
//!   missing, the problem says how to fix it; nothing else in the app depends
//!   on it.
//! - Only these run, always as argv, with a device UDID where one is needed:
//!   `simctl help`, `simctl list devices --json`, `simctl spawn <udid>
//!   launchctl list`, `simctl appinfo <udid> <bundle id>`, and the capture's
//!   `simctl spawn <udid> log stream --style ndjson --level debug
//!   [--predicate …]` (format verified with `log help stream` on Xcode 26.4).
//!   Nothing boots, shuts down, installs or launches anything.
//! - Platform details (unified-log message types, subsystem, category, image
//!   paths) stay here: the capture gets generic lines (time, pid, level
//!   letter, tag, message).

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Serialize;
use serde_json::Value;
use tokio::process::Command;

pub const TIMEOUT: Duration = Duration::from_secs(15);
const OUTPUT_LIMIT: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub enum SimError {
    NoXcode(String),
    Invalid(String),
    Timeout(String),
    Failed { what: String, message: String },
}

impl SimError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NoXcode(_) => "xcode_missing",
            Self::Invalid(_) => "invalid",
            Self::Timeout(_) => "simctl_timeout",
            Self::Failed { .. } => "simctl_failed",
        }
    }
}

impl std::fmt::Display for SimError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoXcode(m) | Self::Invalid(m) => write!(f, "{m}"),
            Self::Timeout(w) => write!(
                f,
                "simctl {w} did not answer within {} s",
                TIMEOUT.as_secs()
            ),
            Self::Failed { what, message } => write!(f, "simctl {what} failed: {message}"),
        }
    }
}

pub const FIX_XCODE: &str = "Install Xcode from the App Store, open it once to finish installing components, then select it with \
`sudo xcode-select -s /Applications/Xcode.app/Contents/Developer`. Android, backend and the rest of Branch Desk work without it.";

/// How to run `simctl`: through `xcrun`, or a stand-in (tests, smoke) that
/// takes the simctl arguments directly.
#[derive(Debug, Clone, PartialEq)]
pub struct Simctl {
    pub program: PathBuf,
    /// Arguments before the simctl subcommand (`["simctl"]` for xcrun).
    pub prefix: Vec<String>,
    pub timeout: Duration,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct XcodeInfo {
    pub developer_dir: String,
    pub found_by: String,
}

/// `BRANCHDESK_SIMCTL` (a stand-in, tests and smoke), else xcrun with the
/// selected developer dir, which must be a full Xcode.
pub async fn discover() -> Result<(Simctl, XcodeInfo), SimError> {
    if let Some(p) = crate::harness::var_os("BRANCHDESK_SIMCTL") {
        let s = Simctl {
            program: PathBuf::from(&p),
            prefix: vec![],
            timeout: TIMEOUT,
        };
        s.help().await?;
        return Ok((
            s,
            XcodeInfo {
                developer_dir: PathBuf::from(p).display().to_string(),
                found_by: "BRANCHDESK_SIMCTL".into(),
            },
        ));
    }
    let xcrun = PathBuf::from("/usr/bin/xcrun");
    let selected = std::env::var("DEVELOPER_DIR")
        .ok()
        .filter(|d| !d.is_empty());
    let dir = match selected {
        Some(d) => d,
        None => {
            let out = std::process::Command::new("/usr/bin/xcode-select")
                .arg("-p")
                .output()
                .map_err(|e| {
                    SimError::NoXcode(format!("xcode-select could not run ({e}). {FIX_XCODE}"))
                })?;
            if !out.status.success() {
                return Err(SimError::NoXcode(format!(
                    "No developer tools are selected. {FIX_XCODE}"
                )));
            }
            String::from_utf8_lossy(&out.stdout).trim().to_owned()
        }
    };
    check_developer_dir(Path::new(&dir))?;
    let s = Simctl {
        program: xcrun,
        prefix: vec!["simctl".into()],
        timeout: TIMEOUT,
    };
    s.help().await?;
    Ok((
        s,
        XcodeInfo {
            developer_dir: dir,
            found_by: "xcode-select".into(),
        },
    ))
}

/// A full Xcode has the iOS Simulator platform; the CLT do not.
pub fn check_developer_dir(dir: &Path) -> Result<(), SimError> {
    if dir.join("Platforms/iPhoneSimulator.platform").is_dir() {
        return Ok(());
    }
    if dir.starts_with("/Library/Developer/CommandLineTools") {
        return Err(SimError::NoXcode(format!(
            "Only the Command Line Tools are selected ({}); the iOS Simulator needs Xcode. {FIX_XCODE}",
            dir.display()
        )));
    }
    Err(SimError::NoXcode(format!(
        "{} has no iOS Simulator. {FIX_XCODE}",
        dir.display()
    )))
}

// ---- checked inputs ---------------------------------------------------------------

/// `EB89737D-F6EC-4D14-8CD5-57F70E2D299D`
pub fn check_udid(u: &str) -> Result<(), SimError> {
    let parts: Vec<&str> = u.split('-').collect();
    let lens = [8, 4, 4, 4, 12];
    let ok = parts.len() == 5
        && parts
            .iter()
            .zip(lens)
            .all(|(p, n)| p.len() == n && p.chars().all(|c| c.is_ascii_hexdigit()));
    if ok {
        Ok(())
    } else {
        Err(SimError::Invalid(format!("{u:?} is not a simulator UDID")))
    }
}

/// `com.example.ledger`
pub fn check_bundle_id(b: &str) -> Result<(), SimError> {
    let ok = b.len() <= 200
        && b.split('.').count() >= 2
        && b.split('.').all(|s| {
            !s.is_empty()
                && s.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        });
    if ok {
        Ok(())
    } else {
        Err(SimError::Invalid(format!("{b:?} is not a bundle id")))
    }
}

/// A process or subsystem name that goes into a log predicate: no quotes,
/// backslashes or operators, so it cannot change the predicate.
pub fn check_predicate_word(w: &str) -> Result<(), SimError> {
    let ok = !w.is_empty()
        && w.len() <= 128
        && w.chars()
            .all(|c| c.is_ascii_alphanumeric() || " ._-+".contains(c));
    if ok {
        Ok(())
    } else {
        Err(SimError::Invalid(format!(
            "{w:?} is not a process or subsystem name Branch Desk can filter on"
        )))
    }
}

/// `process == "Ledger"` and/or `subsystem == "com.example.ledger"`.
pub fn predicate(
    process: Option<&str>,
    subsystem: Option<&str>,
) -> Result<Option<String>, SimError> {
    let mut parts = Vec::new();
    if let Some(p) = process {
        check_predicate_word(p)?;
        parts.push(format!("process == \"{p}\""));
    }
    if let Some(s) = subsystem {
        check_predicate_word(s)?;
        parts.push(format!("subsystem == \"{s}\""));
    }
    Ok((!parts.is_empty()).then(|| parts.join(" AND ")))
}

// ---- running ---------------------------------------------------------------------

#[derive(Debug)]
pub struct Output {
    pub stdout: String,
    pub stderr: String,
    pub status: Option<i32>,
}

const ALLOWED: &[&str] = &["help", "list", "spawn", "appinfo"];

impl Simctl {
    fn argv(&self, args: &[String]) -> Vec<String> {
        let mut v = self.prefix.clone();
        v.extend(args.iter().cloned());
        v
    }

    async fn run(&self, args: &[String], what: &str) -> Result<Output, SimError> {
        let sub = args.first().map(String::as_str).unwrap_or("");
        let spawn_ok =
            sub != "spawn" || matches!(args.get(2).map(String::as_str), Some("launchctl" | "log"));
        if !ALLOWED.contains(&sub) || !spawn_ok {
            return Err(SimError::Invalid(format!("simctl {sub} is not allowed")));
        }
        let child = Command::new(&self.program)
            .args(self.argv(args))
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| SimError::Failed {
                what: what.into(),
                message: e.to_string(),
            })?;
        let out = tokio::time::timeout(self.timeout, child.wait_with_output())
            .await
            .map_err(|_| SimError::Timeout(what.into()))?
            .map_err(|e| SimError::Failed {
                what: what.into(),
                message: e.to_string(),
            })?;
        let text = |b: &[u8]| String::from_utf8_lossy(&b[..b.len().min(OUTPUT_LIMIT)]).into_owned();
        Ok(Output {
            stdout: text(&out.stdout),
            stderr: text(&out.stderr).trim().chars().take(600).collect(),
            status: out.status.code(),
        })
    }

    async fn run_ok(&self, args: &[String], what: &str) -> Result<String, SimError> {
        let out = self.run(args, what).await?;
        if out.status != Some(0) {
            return Err(SimError::Failed {
                what: what.into(),
                message: first_error_line(&out.stderr),
            });
        }
        Ok(out.stdout)
    }

    pub async fn help(&self) -> Result<(), SimError> {
        let out = self.run(&["help".into()], "help").await?;
        if out.stdout.contains("spawn") || out.stderr.contains("spawn") {
            Ok(())
        } else {
            Err(SimError::NoXcode(format!(
                "simctl did not answer as expected. {FIX_XCODE}"
            )))
        }
    }

    pub async fn devices(&self) -> Result<Vec<SimDevice>, SimError> {
        let text = self
            .run_ok(
                &["list".into(), "devices".into(), "--json".into()],
                "list devices",
            )
            .await?;
        parse_devices(&text)
    }

    pub async fn state(&self, udid: &str) -> Result<Option<SimDevice>, SimError> {
        check_udid(udid)?;
        Ok(self.devices().await?.into_iter().find(|d| d.udid == udid))
    }

    /// Apps running now (from launchd inside the simulator), with their
    /// executable names (what log predicates match on).
    pub async fn running_apps(&self, udid: &str) -> Result<Vec<SimApp>, SimError> {
        check_udid(udid)?;
        let text = self
            .run_ok(
                &[
                    "spawn".into(),
                    udid.into(),
                    "launchctl".into(),
                    "list".into(),
                ],
                "spawn launchctl list",
            )
            .await?;
        let mut apps = parse_launchctl(&text);
        for a in &mut apps {
            if check_bundle_id(&a.bundle_id).is_ok() {
                if let Ok(info) = self
                    .run_ok(
                        &["appinfo".into(), udid.into(), a.bundle_id.clone()],
                        "appinfo",
                    )
                    .await
                {
                    let (exe, name) = parse_appinfo(&info);
                    a.executable = exe;
                    a.display_name = name;
                }
            }
        }
        apps.sort_by(|a, b| {
            a.bundle_id
                .starts_with("com.apple.")
                .cmp(&b.bundle_id.starts_with("com.apple."))
                .then(a.bundle_id.cmp(&b.bundle_id))
        });
        Ok(apps)
    }

    /// argv of the capture (program first).
    pub fn stream_argv(
        &self,
        udid: &str,
        predicate: Option<&str>,
    ) -> Result<Vec<String>, SimError> {
        check_udid(udid)?;
        let mut args: Vec<String> = [
            "spawn", udid, "log", "stream", "--style", "ndjson", "--level", "debug",
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
        if let Some(p) = predicate {
            args.push("--predicate".into());
            args.push(p.to_owned());
        }
        let mut v = vec![self.program.display().to_string()];
        v.extend(self.argv(&args));
        Ok(v)
    }
}

fn first_error_line(stderr: &str) -> String {
    stderr
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with("getpwuid_r"))
        .unwrap_or("no message")
        .to_owned()
}

// ---- parsing -------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SimDevice {
    pub udid: String,
    pub name: String,
    /// e.g. "iOS 26.4"
    pub runtime: String,
    /// `Booted`, `Shutdown`, `Booting`, `Shutting Down`, …
    pub state: String,
    pub available: bool,
    /// What to do when it cannot be used now.
    pub problem: Option<String>,
}

impl SimDevice {
    /// Names repeat across runtimes; the UDID start tells them apart.
    pub fn display(&self) -> String {
        format!(
            "{} · {} ({})",
            self.name,
            self.runtime,
            &self.udid[..8.min(self.udid.len())]
        )
    }
}

/// `com.apple.CoreSimulator.SimRuntime.iOS-26-4` → `iOS 26.4`
pub fn runtime_name(key: &str) -> String {
    let last = key.rsplit('.').next().unwrap_or(key);
    match last.split_once('-') {
        Some((os, ver)) => format!("{os} {}", ver.replace('-', ".")),
        None => last.to_owned(),
    }
}

pub fn parse_devices(text: &str) -> Result<Vec<SimDevice>, SimError> {
    let v: Value = serde_json::from_str(text).map_err(|e| SimError::Failed {
        what: "list devices".into(),
        message: format!("unexpected output ({e})"),
    })?;
    let mut out = Vec::new();
    let Some(map) = v.get("devices").and_then(Value::as_object) else {
        return Err(SimError::Failed {
            what: "list devices".into(),
            message: "no devices in the output".into(),
        });
    };
    for (runtime, list) in map {
        for d in list.as_array().into_iter().flatten() {
            let s = |k: &str| d.get(k).and_then(Value::as_str).unwrap_or("").to_owned();
            let state = s("state");
            let available = d
                .get("isAvailable")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let udid = s("udid");
            let problem = if !available {
                Some("unavailable: its runtime is not installed in this Xcode.".to_owned())
            } else if state != "Booted" {
                Some(format!(
                    "{}: boot it in Simulator.app (File → Open Simulator) or run `xcrun simctl boot {udid}`.",
                    state.to_lowercase()
                ))
            } else {
                None
            };
            out.push(SimDevice {
                name: s("name"),
                runtime: runtime_name(runtime),
                state,
                available,
                problem,
                udid,
            });
        }
    }
    // booted first, then by runtime (newest first) and name
    out.sort_by(|a, b| {
        (a.state != "Booted")
            .cmp(&(b.state != "Booted"))
            .then(b.runtime.cmp(&a.runtime))
            .then(a.name.cmp(&b.name))
    });
    Ok(out)
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SimApp {
    pub bundle_id: String,
    pub pid: Option<i32>,
    /// CFBundleExecutable: the process name log predicates match.
    pub executable: Option<String>,
    pub display_name: Option<String>,
}

/// `56331<TAB>0<TAB>UIKitApplication:com.apple.Preferences[f3d1][rb-legacy]`
pub fn parse_launchctl(text: &str) -> Vec<SimApp> {
    let mut out: Vec<SimApp> = Vec::new();
    for line in text.lines() {
        let mut cols = line.split('\t');
        let (Some(pid), Some(_status), Some(label)) = (cols.next(), cols.next(), cols.next())
        else {
            continue;
        };
        let Some(rest) = label.trim().strip_prefix("UIKitApplication:") else {
            continue;
        };
        let bundle = rest.split('[').next().unwrap_or(rest).to_owned();
        if out.iter().any(|a| a.bundle_id == bundle) {
            continue;
        }
        out.push(SimApp {
            bundle_id: bundle,
            pid: pid.trim().parse().ok(),
            executable: None,
            display_name: None,
        });
    }
    out
}

/// Old-style plist text: `CFBundleExecutable = Preferences;`
pub fn parse_appinfo(text: &str) -> (Option<String>, Option<String>) {
    let get = |key: &str| {
        text.lines().find_map(|l| {
            let l = l.trim();
            let v = l
                .strip_prefix(key)?
                .trim_start()
                .strip_prefix('=')?
                .trim()
                .trim_end_matches(';')
                .trim();
            Some(v.trim_matches('"').to_owned()).filter(|v| !v.is_empty())
        })
    };
    (
        get("CFBundleExecutable"),
        get("CFBundleDisplayName").or_else(|| get("CFBundleName")),
    )
}

/// One unified-log event as the capture sees it.
#[derive(Debug, Clone, PartialEq)]
pub enum StreamEvent {
    /// A log message.
    Log(LogLine),
    /// The system dropped messages.
    Loss { count: Option<u64> },
    /// Valid JSON of a type that is not a log message (activity, signpost…).
    Other { event_type: String },
    /// `Filtering the log data using …` and other text lines.
    Notice(String),
    /// Not JSON, or JSON without the expected fields.
    Unknown,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LogLine {
    pub ms: Option<i64>,
    pub pid: i32,
    pub tid: i64,
    /// D (debug), I (info), N (default), E (error), F (fault)
    pub level: char,
    /// `subsystem:category`, or the process name.
    pub tag: String,
    pub process: String,
    pub message: String,
}

/// `2026-12-09 16:55:30.613897+0700` → ms since epoch.
pub fn parse_timestamp(t: &str) -> Option<i64> {
    let (date, rest) = t.split_once(' ')?;
    let mut d = date.split('-').map(|x| x.parse::<i64>().ok());
    let (y, mo, da) = (d.next()??, d.next()??, d.next()??);
    let sign_pos = rest.rfind(['+', '-'])?;
    let (time, off) = rest.split_at(sign_pos);
    let mut tp = time.split(':');
    let (h, mi) = (
        tp.next()?.parse::<i64>().ok()?,
        tp.next()?.parse::<i64>().ok()?,
    );
    let sec_part = tp.next()?;
    let (s, frac) = sec_part.split_once('.').unwrap_or((sec_part, "0"));
    let s: i64 = s.parse().ok()?;
    let ms: i64 = format!("{:0<3}", &frac[..frac.len().min(3)]).parse().ok()?;
    let sign = if off.starts_with('-') { -1 } else { 1 };
    let off = &off[1..];
    if off.len() != 4 {
        return None;
    }
    let off_min = sign * (off[..2].parse::<i64>().ok()? * 60 + off[2..].parse::<i64>().ok()?);
    // days from civil (Howard Hinnant)
    let (y2, m2) = if mo <= 2 {
        (y - 1, mo + 9)
    } else {
        (y, mo - 3)
    };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * m2 + 2) / 5 + da - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(((days * 86_400 + h * 3600 + mi * 60 + s) - off_min * 60) * 1000 + ms)
}

pub fn parse_stream_line(line: &str) -> StreamEvent {
    let t = line.trim();
    if !t.starts_with('{') {
        return if t.is_empty() {
            StreamEvent::Unknown
        } else {
            StreamEvent::Notice(t.to_owned())
        };
    }
    let Ok(v) = serde_json::from_str::<Value>(t) else {
        return StreamEvent::Unknown;
    };
    let s = |k: &str| v.get(k).and_then(Value::as_str);
    match s("eventType") {
        Some("logEvent") => {
            let Some(message) = s("eventMessage") else {
                return StreamEvent::Unknown;
            };
            let level = match s("messageType").unwrap_or("Default") {
                "Debug" => 'D',
                "Info" => 'I',
                "Error" => 'E',
                "Fault" => 'F',
                _ => 'N',
            };
            let process = s("processImagePath")
                .and_then(|p| p.rsplit('/').next())
                .unwrap_or("")
                .to_owned();
            let tag = match (
                s("subsystem").filter(|x| !x.is_empty()),
                s("category").filter(|x| !x.is_empty()),
            ) {
                (Some(sub), Some(cat)) => format!("{sub}:{cat}"),
                (Some(sub), None) => sub.to_owned(),
                _ => process.clone(),
            };
            // React Native's console.log arrives as
            // `2026-12-09 23:53:25.220 [info][tid:com.facebook.react.runtime.JavaScript] <message>`
            let (level, tag, message) = match strip_rn_prefix(message) {
                Some((rn_level, rest)) => {
                    (rn_level, format!("{process}:javascript"), rest.to_owned())
                }
                None => (level, tag, message.to_owned()),
            };
            StreamEvent::Log(LogLine {
                ms: s("timestamp").and_then(parse_timestamp),
                pid: v.get("processID").and_then(Value::as_i64).unwrap_or(0) as i32,
                tid: v.get("threadID").and_then(Value::as_i64).unwrap_or(0),
                level,
                tag,
                process,
                message,
            })
        }
        Some("lossEvent") => StreamEvent::Loss {
            count: v.get("count").and_then(Value::as_u64),
        },
        Some(other) => StreamEvent::Other {
            event_type: other.to_owned(),
        },
        None => StreamEvent::Unknown,
    }
}

/// `YYYY-MM-DD HH:MM:SS.mmm [level][tid:…] rest` (React Native's log
/// function) → (level letter, rest).
pub fn strip_rn_prefix(m: &str) -> Option<(char, &str)> {
    let b = m.as_bytes();
    let stamp_ok = b.len() > 25
        && b[4] == b'-'
        && b[7] == b'-'
        && b[10] == b' '
        && b[13] == b':'
        && b[16] == b':'
        && b[..4].iter().all(u8::is_ascii_digit);
    if !stamp_ok {
        return None;
    }
    let after = m.get(m.find(" [")? + 2..)?;
    let (lvl, rest) = after.split_once("][tid:")?;
    let (_, rest) = rest.split_once("] ")?;
    let level = match lvl {
        "error" => 'E',
        "warn" => 'W',
        "info" | "log" => 'I',
        "trace" | "debug" => 'D',
        _ => 'N',
    };
    Some((level, rest))
}

#[cfg(test)]
mod tests;
