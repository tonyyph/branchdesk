//! Process groups started by captures, written to `<data>/run/children.txt`
//! while they run. A Branch Desk that ends normally stops them itself; one
//! that is killed (crash, SIGKILL, power off) cannot, and a service's
//! grandchildren would keep running. On the next launch `init` ends the
//! groups still listed, but only when they are provably ours: the group
//! leader (if alive) must have the recorded start time, and no member may be
//! older than it (a reused process-group id belongs to a newer process).

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

static FILE: Mutex<Option<PathBuf>> = Mutex::new(None);

#[derive(Debug, Default, Clone, PartialEq)]
pub struct ReapReport {
    /// Groups listed by the previous run.
    pub listed: usize,
    /// Groups that still had processes and were ended.
    pub ended_groups: usize,
    pub ended_processes: usize,
    /// Listed groups whose id now belongs to someone else: left alone.
    pub skipped_reused: usize,
}

/// Start time of a process in µs since the epoch, `None` if it is gone.
pub fn start_time_us(pid: i32) -> Option<u64> {
    if pid <= 0 {
        return None;
    }
    // SAFETY: proc_pidinfo writes at most `size` bytes into `info`.
    unsafe {
        let mut info: libc::proc_bsdinfo = std::mem::zeroed();
        let size = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
        let n = libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTBSDINFO,
            0,
            &mut info as *mut _ as *mut libc::c_void,
            size,
        );
        if n != size {
            return None;
        }
        Some(info.pbi_start_tvsec * 1_000_000 + info.pbi_start_tvusec)
    }
}

/// (pid, start µs) of every process in group `pgid`.
fn members(pgid: i32) -> Vec<(i32, u64)> {
    // SAFETY: first call sizes the buffer, second fills at most its length.
    let pids: Vec<i32> = unsafe {
        let n = libc::proc_listallpids(std::ptr::null_mut(), 0);
        if n <= 0 {
            return Vec::new();
        }
        let mut buf = vec![0i32; n as usize + 64];
        let bytes = (buf.len() * std::mem::size_of::<i32>()) as i32;
        let got = libc::proc_listallpids(buf.as_mut_ptr() as *mut libc::c_void, bytes);
        buf.truncate(got.max(0) as usize);
        buf
    };
    pids.into_iter()
        .filter(|&p| p > 0 && unsafe { libc::getpgid(p) } == pgid)
        .filter_map(|p| start_time_us(p).map(|t| (p, t)))
        .collect()
}

fn read(path: &Path) -> Vec<(i32, u64)> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            Some((it.next()?.parse().ok()?, it.next()?.parse().ok()?))
        })
        .collect()
}

fn write(path: &Path, entries: &[(i32, u64)]) {
    let text: String = entries.iter().map(|(g, t)| format!("{g} {t}\n")).collect();
    let tmp = path.with_extension("tmp");
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

/// Ends what a killed earlier run left behind, then starts listing ours.
pub fn init(data_dir: &Path) -> ReapReport {
    let dir = data_dir.join("run");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("children.txt");
    let mut report = ReapReport::default();
    let listed = read(&path);
    report.listed = listed.len();
    for (pgid, started) in listed {
        let m = members(pgid);
        if m.is_empty() {
            continue;
        }
        let leader_ok = m
            .iter()
            .find(|(p, _)| *p == pgid)
            .is_none_or(|(_, t)| *t == started);
        let none_older = m.iter().all(|(_, t)| *t >= started);
        if !(leader_ok && none_older) {
            report.skipped_reused += 1;
            continue;
        }
        // SAFETY: plain syscalls on a group verified above.
        unsafe { libc::killpg(pgid, libc::SIGTERM) };
        std::thread::sleep(Duration::from_millis(300));
        unsafe { libc::killpg(pgid, libc::SIGKILL) };
        report.ended_groups += 1;
        report.ended_processes += m.len();
    }
    write(&path, &[]);
    if let Ok(mut f) = FILE.lock() {
        *f = Some(path);
    }
    report
}

pub fn add(pgid: i32) {
    let Some(started) = start_time_us(pgid) else {
        return;
    };
    if let Ok(f) = FILE.lock() {
        if let Some(path) = f.as_ref() {
            let mut e = read(path);
            e.retain(|(g, _)| *g != pgid);
            e.push((pgid, started));
            write(path, &e);
        }
    }
}

pub fn remove(pgid: i32) {
    if let Ok(f) = FILE.lock() {
        if let Some(path) = f.as_ref() {
            let mut e = read(path);
            let before = e.len();
            e.retain(|(g, _)| *g != pgid);
            if e.len() != before {
                write(path, &e);
            }
        }
    }
}
