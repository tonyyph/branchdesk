//! Stage 15: what a killed Branch Desk leaves running is ended on the next
//! launch, and only that (a group id reused by another program is left alone).

use std::os::unix::process::CommandExt;
use std::process::Command;
use std::time::{Duration, Instant};

use branchdesk_lib::capture::reaper;

fn alive(pid: i32) -> bool {
    // SAFETY: signal 0 only checks existence.
    unsafe { libc::kill(pid, 0) == 0 }
}

fn group_pids(pgid: i32) -> Vec<i32> {
    let out = Command::new("ps")
        .args(["-A", "-o", "pid=,pgid="])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            let p: i32 = it.next()?.parse().ok()?;
            let g: i32 = it.next()?.parse().ok()?;
            (g == pgid).then_some(p)
        })
        .collect()
}

struct Dir(std::path::PathBuf);
impl Dir {
    fn path(&self) -> &std::path::Path {
        &self.0
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn children_of_a_killed_run_are_ended_on_next_launch_and_nothing_else() {
    let dir = std::env::temp_dir().join(format!("branchdesk-orphans-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = Dir(dir);
    assert_eq!(reaper::init(dir.path()).listed, 0);

    // a service with a grandchild, in its own group, like a capture starts it
    let mut child = Command::new("/bin/sh")
        .args(["-c", "sleep 600 & sleep 600"])
        .process_group(0)
        .spawn()
        .unwrap();
    let pgid = child.id() as i32;
    reaper::add(pgid);
    let t = Instant::now();
    while group_pids(pgid).len() < 3 && t.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(50));
    }
    let members = group_pids(pgid);
    assert_eq!(members.len(), 3, "sh + 2 sleeps");

    // an unrelated long-lived process whose group is listed with a wrong
    // start time: stands for a group id now reused by another program
    let mut other = Command::new("/bin/sleep")
        .arg("600")
        .process_group(0)
        .spawn()
        .unwrap();
    let other_pgid = other.id() as i32;
    let text = std::fs::read_to_string(dir.path().join("run/children.txt")).unwrap();
    std::fs::write(
        dir.path().join("run/children.txt"),
        format!(
            "{text}{other_pgid} {}\n",
            reaper::start_time_us(other_pgid).unwrap() + 5_000_000
        ),
    )
    .unwrap();

    // "next launch" (the previous run never stopped its capture)
    let r = reaper::init(dir.path());
    assert_eq!(r.listed, 2);
    assert_eq!(r.ended_groups, 1);
    assert_eq!(r.ended_processes, 3);
    assert_eq!(r.skipped_reused, 1);
    let _ = child.wait();
    let t = Instant::now();
    while members.iter().any(|&p| alive(p)) && t.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(50));
    }
    for p in &members {
        assert!(!alive(*p), "pid {p} of the killed run's service still runs");
    }
    assert!(alive(other_pgid), "a process that is not ours was ended");
    other.kill().unwrap();
    other.wait().unwrap();

    // the list starts empty for this run
    assert_eq!(
        std::fs::read_to_string(dir.path().join("run/children.txt")).unwrap(),
        ""
    );
    // removing on a normal stop
    let mut c = Command::new("/bin/sleep")
        .arg("600")
        .process_group(0)
        .spawn()
        .unwrap();
    reaper::add(c.id() as i32);
    assert!(
        std::fs::read_to_string(dir.path().join("run/children.txt"))
            .unwrap()
            .contains(&c.id().to_string())
    );
    reaper::remove(c.id() as i32);
    assert_eq!(
        std::fs::read_to_string(dir.path().join("run/children.txt")).unwrap(),
        ""
    );
    c.kill().unwrap();
    c.wait().unwrap();
}
