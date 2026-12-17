//! Android Debug Bridge adapter.
//!
//! - Finding adb: `BRANCHDESK_ADB`, the path the user chose, `$ANDROID_HOME`
//!   / `$ANDROID_SDK_ROOT`, `~/Library/Android/sdk`, `PATH`, Homebrew. An app
//!   started from Finder gets a short `PATH`, hence the list and the picker.
//! - Only the commands below can run, always as argv (no shell on the Mac),
//!   always with `-s <serial>` once a device is involved, with a timeout and an
//!   output cap. Serials and package names are checked before they reach
//!   argv, because `adb shell` hands its arguments to the device's shell.
//! - Nothing here changes the device: no install, no `am`, no `pm clear`.
//!   (`adb` itself starts its shared server if none runs; that daemon is not
//!   ours and is left alone.)

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Serialize;
use tokio::process::Command;

pub const TIMEOUT: Duration = Duration::from_secs(10);
const OUTPUT_LIMIT: usize = 1024 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub enum AdbError {
    NotFound { tried: Vec<String> },
    NotAdb { path: String, why: String },
    Invalid(String),
    Timeout(String),
    Failed { what: String, message: String },
}

impl AdbError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotFound { .. } => "adb_not_found",
            Self::NotAdb { .. } => "adb_invalid",
            Self::Invalid(_) => "invalid",
            Self::Timeout(_) => "adb_timeout",
            Self::Failed { .. } => "adb_failed",
        }
    }
}

impl std::fmt::Display for AdbError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound { tried } => write!(
                f,
                "adb was not found (looked in {}). Install Android platform-tools or choose the adb binary.",
                tried.join(", ")
            ),
            Self::NotAdb { path, why } => write!(f, "{path} is not a working adb: {why}"),
            Self::Invalid(m) => write!(f, "{m}"),
            Self::Timeout(what) => write!(
                f,
                "adb {what} did not answer within {} s",
                TIMEOUT.as_secs()
            ),
            Self::Failed { what, message } => write!(f, "adb {what} failed: {message}"),
        }
    }
}

// ---- finding adb ------------------------------------------------------------------

/// Where to look, in order, with why each place is on the list.
pub fn candidates(configured: Option<&Path>) -> Vec<(PathBuf, &'static str)> {
    let mut out: Vec<(PathBuf, &'static str)> = Vec::new();
    if let Some(p) = crate::harness::var_os("BRANCHDESK_ADB") {
        out.push((PathBuf::from(p), "BRANCHDESK_ADB"));
    }
    if let Some(p) = configured {
        out.push((p.to_owned(), "chosen in Branch Desk"));
    }
    for (var, why) in [
        ("ANDROID_HOME", "$ANDROID_HOME"),
        ("ANDROID_SDK_ROOT", "$ANDROID_SDK_ROOT"),
    ] {
        if let Some(home) = std::env::var_os(var).filter(|v| !v.is_empty()) {
            out.push((PathBuf::from(home).join("platform-tools/adb"), why));
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        out.push((
            PathBuf::from(home).join("Library/Android/sdk/platform-tools/adb"),
            "Android Studio default SDK",
        ));
    }
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            out.push((dir.join("adb"), "PATH"));
        }
    }
    out.push(("/opt/homebrew/bin/adb".into(), "Homebrew"));
    out.push(("/usr/local/bin/adb".into(), "Homebrew (Intel)"));
    let mut seen = std::collections::HashSet::new();
    out.retain(|(p, _)| seen.insert(p.clone()));
    out
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AdbInfo {
    pub path: String,
    pub found_by: String,
    /// e.g. "1.0.41 (36.0.0-13206524)"
    pub version: String,
}

#[derive(Debug, Clone)]
pub struct Adb {
    pub path: PathBuf,
    pub timeout: Duration,
}

/// First candidate that is a file and answers `adb version`.
pub async fn discover(configured: Option<&Path>) -> Result<(Adb, AdbInfo), AdbError> {
    let mut tried = Vec::new();
    let mut configured_error = None;
    for (path, why) in candidates(configured) {
        if !path.is_file() {
            tried.push(path.display().to_string());
            continue;
        }
        match check(&path).await {
            Ok(version) => {
                let info = AdbInfo {
                    path: path.display().to_string(),
                    found_by: why.to_owned(),
                    version,
                };
                return Ok((
                    Adb {
                        path,
                        timeout: TIMEOUT,
                    },
                    info,
                ));
            }
            Err(e) => {
                if Some(path.as_path()) == configured {
                    configured_error = Some(e);
                }
                tried.push(path.display().to_string());
            }
        }
    }
    Err(configured_error.unwrap_or(AdbError::NotFound { tried }))
}

/// Runs `adb version` on a path the user picked.
pub async fn check(path: &Path) -> Result<String, AdbError> {
    let adb = Adb {
        path: path.to_owned(),
        timeout: TIMEOUT,
    };
    let not_adb = |why: String| AdbError::NotAdb {
        path: path.display().to_string(),
        why,
    };
    let out = adb
        .run_raw(&["version".into()], "version")
        .await
        .map_err(|e| not_adb(e.to_string()))?;
    parse_version(&out.stdout).ok_or_else(|| not_adb("it did not answer like adb".into()))
}

pub fn parse_version(text: &str) -> Option<String> {
    let mut lines = text.lines();
    let first = lines.next()?.trim();
    let v = first.strip_prefix("Android Debug Bridge version ")?;
    let build = lines
        .find_map(|l| l.trim().strip_prefix("Version "))
        .map(str::trim);
    Some(match build {
        Some(b) => format!("{v} ({b})"),
        None => v.to_owned(),
    })
}

// ---- checked inputs -----------------------------------------------------------------

/// `emulator-5554`, `R58M123ABC`, `192.168.1.20:5555`, `adb-XYZ._adb-tls-connect._tcp`.
pub fn check_serial(s: &str) -> Result<(), AdbError> {
    let ok = !s.is_empty()
        && s.len() <= 128
        && !s.starts_with('-')
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "._:-".contains(c));
    if ok {
        Ok(())
    } else {
        Err(AdbError::Invalid(format!("{s:?} is not a device serial")))
    }
}

/// `com.example.app`, optionally with a process suffix `:sync`.
pub fn check_package(p: &str) -> Result<(), AdbError> {
    let (pkg, proc_) = match p.split_once(':') {
        Some((a, b)) => (a, Some(b)),
        None => (p, None),
    };
    let segment = |s: &str| {
        s.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
            && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    };
    let ok = p.len() <= 200
        && pkg.split('.').count() >= 2
        && pkg.split('.').all(segment)
        && proc_.is_none_or(|x| {
            !x.is_empty()
                && x.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
        });
    if ok {
        Ok(())
    } else {
        Err(AdbError::Invalid(format!(
            "{p:?} is not an Android package name"
        )))
    }
}

/// Log tags are free text on Android; allow the usual characters only.
pub fn check_tag(t: &str) -> Result<(), AdbError> {
    let ok = !t.is_empty()
        && t.len() <= 64
        && t.chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-/$".contains(c));
    if ok {
        Ok(())
    } else {
        Err(AdbError::Invalid(format!(
            "{t:?} is not a log tag Branch Desk can filter on"
        )))
    }
}

// ---- running commands ---------------------------------------------------------------

/// What may run on the device through `adb shell`. Arguments come from here
/// only, after `check_*`.
#[derive(Debug, Clone, Copy)]
pub enum ShellCmd<'a> {
    Pidof(&'a str),
    ThirdPartyPackages,
    Processes,
    Epoch,
}

impl ShellCmd<'_> {
    fn argv(&self) -> Result<Vec<String>, AdbError> {
        Ok(match self {
            Self::Pidof(p) => {
                check_package(p)?;
                vec!["pidof".into(), (*p).into()]
            }
            Self::ThirdPartyPackages => ["pm", "list", "packages", "-3"].map(String::from).to_vec(),
            Self::Processes => ["ps", "-A", "-o", "USER,PID,NAME"]
                .map(String::from)
                .to_vec(),
            Self::Epoch => vec!["echo".into(), "$EPOCHREALTIME".into()],
        })
    }
}

#[derive(Debug)]
pub struct Output {
    pub stdout: String,
    pub status: Option<i32>,
    pub stderr: String,
}

const ALLOWED: &[&str] = &["version", "devices", "get-state", "shell", "logcat", "emu"];

impl Adb {
    async fn run_raw(&self, args: &[String], what: &str) -> Result<Output, AdbError> {
        // `-s <serial>` comes first; the command after it must be allowlisted
        let at = if args.first().map(String::as_str) == Some("-s") {
            2
        } else {
            0
        };
        let cmd = args.get(at).map(String::as_str).unwrap_or("");
        let rest: Vec<&str> = args.iter().skip(at + 1).map(String::as_str).collect();
        let allowed = ALLOWED.contains(&cmd) && (cmd != "emu" || rest == ["avd", "name"]);
        if !allowed {
            return Err(AdbError::Invalid(format!("adb {cmd} is not allowed")));
        }
        let child = Command::new(&self.path)
            .args(args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| AdbError::Failed {
                what: what.into(),
                message: e.to_string(),
            })?;
        let out = tokio::time::timeout(self.timeout, child.wait_with_output())
            .await
            .map_err(|_| AdbError::Timeout(what.into()))?
            .map_err(|e| AdbError::Failed {
                what: what.into(),
                message: e.to_string(),
            })?;
        let cap = |b: &[u8]| {
            String::from_utf8_lossy(&b[..b.len().min(OUTPUT_LIMIT)]).replace("\r\n", "\n")
        };
        Ok(Output {
            stdout: cap(&out.stdout),
            stderr: cap(&out.stderr).trim().chars().take(400).collect(),
            status: out.status.code(),
        })
    }

    async fn run_ok(&self, args: &[String], what: &str) -> Result<String, AdbError> {
        let out = self.run_raw(args, what).await?;
        if out.status != Some(0) {
            return Err(AdbError::Failed {
                what: what.into(),
                message: if out.stderr.is_empty() {
                    format!("exit {:?}", out.status)
                } else {
                    out.stderr
                },
            });
        }
        Ok(out.stdout)
    }

    fn on(serial: &str, rest: &[&str]) -> Result<Vec<String>, AdbError> {
        check_serial(serial)?;
        let mut v = vec!["-s".to_owned(), serial.to_owned()];
        v.extend(rest.iter().map(|s| (*s).to_owned()));
        Ok(v)
    }

    pub async fn shell(&self, serial: &str, cmd: ShellCmd<'_>) -> Result<Output, AdbError> {
        let mut args = Self::on(serial, &["shell"])?;
        args.extend(cmd.argv()?);
        self.run_raw(&args, "shell").await
    }

    /// Every attached device, with AVD names for emulators that answer.
    pub async fn devices(&self) -> Result<Vec<Device>, AdbError> {
        let text = self
            .run_ok(&["devices".into(), "-l".into()], "devices")
            .await?;
        let mut list = parse_devices(&text);
        for d in &mut list {
            if d.emulator && d.state == DeviceState::Device {
                if let Ok(args) = Self::on(&d.serial, &["emu", "avd", "name"]) {
                    if let Ok(out) = self.run_ok(&args, "emu avd name").await {
                        d.avd = parse_avd_name(&out);
                    }
                }
            }
        }
        Ok(list)
    }

    /// `device`, `offline`, `unauthorized`… or `Missing` when adb does not see it.
    pub async fn state(&self, serial: &str) -> Result<DeviceState, AdbError> {
        let out = self
            .run_raw(&Self::on(serial, &["get-state"])?, "get-state")
            .await?;
        Ok(if out.status == Some(0) {
            DeviceState::parse(out.stdout.trim())
        } else if out.stderr.contains("unauthorized") {
            DeviceState::Unauthorized
        } else if out.stderr.contains("offline") {
            DeviceState::Offline
        } else {
            DeviceState::Missing
        })
    }

    pub async fn pids(&self, serial: &str, package: &str) -> Result<Vec<i32>, AdbError> {
        let out = self.shell(serial, ShellCmd::Pidof(package)).await?;
        // pidof exits 1 when nothing runs
        Ok(out
            .stdout
            .split_whitespace()
            .filter_map(|p| p.parse().ok())
            .collect())
    }

    /// Device clock as `seconds.micros`, for `logcat -T`.
    pub async fn epoch(&self, serial: &str) -> Result<String, AdbError> {
        let out = self.shell(serial, ShellCmd::Epoch).await?;
        let t = out.stdout.trim();
        if parse_epoch_ms(t).is_some() {
            Ok(t.to_owned())
        } else {
            Err(AdbError::Failed {
                what: "shell echo $EPOCHREALTIME".into(),
                message: "the device did not report its clock".into(),
            })
        }
    }

    /// Apps that run now (from `ps`, app users only) and installed
    /// third-party packages, merged by package name.
    pub async fn apps(&self, serial: &str) -> Result<Vec<App>, AdbError> {
        let ps = self.shell(serial, ShellCmd::Processes).await?;
        let pkgs = self.shell(serial, ShellCmd::ThirdPartyPackages).await?;
        Ok(merge_apps(
            &parse_ps(&ps.stdout),
            &parse_packages(&pkgs.stdout),
        ))
    }

    /// argv for the capture: one device, epoch timestamps, from `since`.
    pub fn logcat_argv(&self, serial: &str, since: &str) -> Result<Vec<String>, AdbError> {
        if parse_epoch_ms(since).is_none() {
            return Err(AdbError::Invalid(format!("{since:?} is not a device time")));
        }
        let mut v = vec![self.path.display().to_string()];
        v.extend(Self::on(
            serial,
            &[
                "logcat",
                "-v",
                "epoch",
                "-b",
                "main,system,crash",
                "-T",
                since,
            ],
        )?);
        Ok(v)
    }
}

// ---- parsing ------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceState {
    Device,
    Offline,
    Unauthorized,
    NoPermissions,
    /// recovery, sideload, bootloader, authorizing, connecting…
    Other(String),
    /// adb does not list it (unplugged, emulator closed).
    Missing,
}

impl DeviceState {
    pub fn parse(s: &str) -> Self {
        match s {
            "device" => Self::Device,
            "offline" => Self::Offline,
            "unauthorized" => Self::Unauthorized,
            "no" | "no permissions" => Self::NoPermissions,
            other => Self::Other(other.to_owned()),
        }
    }

    /// What to tell the user, or None when the device is usable.
    pub fn problem(&self) -> Option<String> {
        match self {
            Self::Device => None,
            Self::Offline => Some(
                "offline: adb sees it but cannot talk to it. Reconnect the cable or restart adb."
                    .into(),
            ),
            Self::Unauthorized => {
                Some("unauthorized: unlock the device and accept the USB debugging prompt.".into())
            }
            Self::NoPermissions => Some("no permission to open the USB device.".into()),
            Self::Other(s) => Some(format!("{s}: not ready for logging.")),
            Self::Missing => Some("not connected.".into()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Device {
    pub serial: String,
    pub state: DeviceState,
    pub model: Option<String>,
    pub product: Option<String>,
    pub device: Option<String>,
    pub transport_id: Option<String>,
    pub emulator: bool,
    /// AVD name of an emulator; tells two emulators of the same model apart.
    pub avd: Option<String>,
    pub problem: Option<String>,
}

pub fn parse_devices(text: &str) -> Vec<Device> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim_end();
        if line.is_empty()
            || line.starts_with("List of devices")
            || line.starts_with('*')
            || line.starts_with("adb ")
        {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(serial) = parts.next() else { continue };
        let rest: Vec<&str> = parts.collect();
        // the state may be two words ("no permissions; see …")
        let mut state_words = Vec::new();
        let mut props = Vec::new();
        for w in &rest {
            if w.contains(':') && !state_words.is_empty() {
                props.push(*w);
            } else if props.is_empty() {
                state_words.push(*w);
            }
        }
        let state_text = state_words.join(" ");
        let state = if state_text.starts_with("no permissions") {
            DeviceState::NoPermissions
        } else {
            DeviceState::parse(state_words.first().copied().unwrap_or(""))
        };
        let prop = |k: &str| {
            props
                .iter()
                .find_map(|p| p.strip_prefix(k).and_then(|v| v.strip_prefix(':')))
                .map(str::to_owned)
        };
        let problem = state.problem();
        out.push(Device {
            serial: serial.to_owned(),
            emulator: serial.starts_with("emulator-"),
            model: prop("model"),
            product: prop("product"),
            device: prop("device"),
            transport_id: prop("transport_id"),
            avd: None,
            problem,
            state,
        });
    }
    out
}

/// `emu avd name` prints the name then `OK`.
pub fn parse_avd_name(text: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && *l != "OK")
        .map(str::to_owned)
}

pub fn parse_ps(text: &str) -> Vec<(String, i32, String)> {
    text.lines()
        .skip_while(|l| !l.trim_start().starts_with("USER"))
        .skip(1)
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            let user = it.next()?;
            let pid = it.next()?.parse().ok()?;
            let name = it.next()?;
            Some((user.to_owned(), pid, name.to_owned()))
        })
        .collect()
}

pub fn parse_packages(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| l.trim().strip_prefix("package:"))
        .map(str::to_owned)
        .collect()
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct App {
    pub package: String,
    pub pids: Vec<i32>,
    pub installed_by_user: bool,
}

/// Running app processes (users `u0_a…`, i.e. apps, not system daemons) and
/// third-party packages. Sub-processes (`pkg:remote`) count for `pkg`.
pub fn merge_apps(ps: &[(String, i32, String)], third_party: &[String]) -> Vec<App> {
    let mut map: std::collections::BTreeMap<String, App> = std::collections::BTreeMap::new();
    for p in third_party {
        if check_package(p).is_ok() {
            map.insert(
                p.clone(),
                App {
                    package: p.clone(),
                    pids: vec![],
                    installed_by_user: true,
                },
            );
        }
    }
    for (user, pid, name) in ps {
        let is_app = user.starts_with("u0_a") || user.starts_with("u10_a") || user == "system";
        let pkg = name.split(':').next().unwrap_or(name);
        if !is_app || check_package(pkg).is_err() {
            continue;
        }
        let e = map.entry(pkg.to_owned()).or_insert_with(|| App {
            package: pkg.to_owned(),
            pids: vec![],
            installed_by_user: false,
        });
        e.pids.push(*pid);
    }
    let mut v: Vec<App> = map.into_values().collect();
    // running user apps first, then other running apps, then installed only
    v.sort_by_key(|a| (a.pids.is_empty(), !a.installed_by_user, a.package.clone()));
    v
}

/// `1796798032.734` → ms. Accepts 1–9 fraction digits.
pub fn parse_epoch_ms(s: &str) -> Option<i64> {
    let (secs, frac) = s.split_once('.').unwrap_or((s, ""));
    if secs.is_empty()
        || !secs.bytes().all(|b| b.is_ascii_digit())
        || !frac.bytes().all(|b| b.is_ascii_digit())
        || frac.len() > 9
    {
        return None;
    }
    let secs: i64 = secs.parse().ok()?;
    let mut ms = 0i64;
    for (i, b) in frac.bytes().take(3).enumerate() {
        ms += i64::from(b - b'0') * 10i64.pow(2 - i as u32);
    }
    Some(secs * 1000 + ms)
}

/// One `logcat -v epoch` line, split. The message stays bytes (may be any
/// encoding); the header is ASCII.
#[derive(Debug, Clone, PartialEq)]
pub struct LogLine<'a> {
    /// as printed, e.g. `1796798032.734`
    pub time: &'a str,
    pub ms: i64,
    pub pid: i32,
    pub tid: i32,
    pub level: char,
    pub tag: &'a str,
    pub message: &'a [u8],
}

/// `         1796798032.734   554   588 I ActivityManager: Start proc …`
/// Returns None for `--------- beginning of main` and anything else.
pub fn parse_logcat(line: &[u8]) -> Option<LogLine<'_>> {
    // the header is ASCII; the tag ends at the first ": "
    let sep = line.windows(2).position(|w| w == b": ")?;
    let head = std::str::from_utf8(&line[..sep]).ok()?;
    let mut it = head.split_whitespace();
    let time = it.next()?;
    let ms = parse_epoch_ms(time)?;
    let pid = it.next()?.parse().ok()?;
    let tid = it.next()?.parse().ok()?;
    let level = it.next()?;
    let level = match level.as_bytes() {
        [c] if b"VDIWEFA".contains(c) => *c as char,
        _ => return None,
    };
    // the tag may contain spaces; it is the rest of the header, trimmed
    let after_level = head.find(&format!(" {level} "))? + 3;
    let tag = head[after_level..].trim();
    let mut message = &line[sep + 2..];
    while message.last().is_some_and(|b| *b == b'\n' || *b == b'\r') {
        message = &message[..message.len() - 1];
    }
    Some(LogLine {
        time,
        ms,
        pid,
        tid,
        level,
        tag,
        message,
    })
}

/// What a system line says about an app process, if anything.
#[derive(Debug, Clone, PartialEq)]
pub enum ProcEvent {
    Started { pid: i32, process: String },
    Died { pid: i32 },
}

/// `ActivityManager: Start proc 19568:com.android.settings/1000 for …`,
/// `ActivityManager: Got obituary of 19458:com.android.settings`,
/// `Zygote: Process 19458 exited due to signal 9 (Killed)`.
pub fn proc_event(l: &LogLine<'_>) -> Option<ProcEvent> {
    let msg = std::str::from_utf8(l.message).ok()?;
    match l.tag {
        "ActivityManager" => {
            if let Some(rest) = msg.strip_prefix("Start proc ") {
                let (pid, rest) = rest.split_once(':')?;
                let process = rest.split('/').next()?.to_owned();
                return Some(ProcEvent::Started {
                    pid: pid.parse().ok()?,
                    process,
                });
            }
            if let Some(rest) = msg.strip_prefix("Got obituary of ") {
                let (pid, _) = rest.split_once(':')?;
                return Some(ProcEvent::Died {
                    pid: pid.parse().ok()?,
                });
            }
            None
        }
        "Zygote" => {
            let rest = msg.strip_prefix("Process ")?;
            let (pid, tail) = rest.split_once(' ')?;
            tail.starts_with("exited").then(|| ProcEvent::Died {
                pid: pid.parse().unwrap_or(-1),
            })
        }
        _ => None,
    }
}

/// Whether a process name belongs to a package (`pkg` or `pkg:sub`).
pub fn belongs(process: &str, package: &str) -> bool {
    process == package
        || process
            .strip_prefix(package)
            .is_some_and(|r| r.starts_with(':'))
}

#[cfg(test)]
mod tests;
