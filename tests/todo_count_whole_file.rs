//! 0156-SAVECHECK, FINDS 2.10: `javis_report.py` counts the whole to-do file. Before, it counted the first 65,536 characters and did not
//! say so: a file of 300,000 characters showed 71 of 86 where 500 of 706 stood. The daemon's half has its test in `governance.rs`.
#![cfg(unix)]
use std::path::PathBuf;
use std::process::Command;
use std::{fs, io};

struct Rig(PathBuf);

impl Drop for Rig {
    fn drop(&mut self) {
        if let Err(e) = fs::remove_dir_all(&self.0) {
            eprintln!("private folder of the to-do count test: {e}");
        }
    }
}

/// What the report says of a WORKER_TODO.md with this many ended and open lines, each about 60 characters long.
fn report(name: &str, done: usize, open: usize) -> io::Result<String> {
    let rig = Rig(std::env::temp_dir().join(format!("tc-{name}-{}", std::process::id())));
    let round = rig.0.join("pack/round");
    fs::create_dir_all(&round)?;
    let mut text = String::from("<!-- javis:todo v1 owner=worker scope=pack lane=t status=active since=2026-12-23 -->\n# TODO\n");
    for (n, mark) in [(done, 'x'), (open, ' ')] {
        for i in 0..n {
            text += &format!("- [{mark}] step {i:06}, a line of the usual length in a to-do file\n");
        }
    }
    fs::write(round.join("WORKER_TODO.md"), text)?;
    let python = std::env::split_paths(&std::env::var_os("PATH").unwrap()).map(|d| d.join("python3")).find(|p| p.is_file()).expect("python3");
    let out = Command::new(python)
        .arg("-B")
        .arg(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("cysjavis-pack/bin/javis_report.py"))
        .arg("--json")
        .current_dir(&rig.0)
        .env_clear()
        .envs([("PATH", "/usr/bin:/bin"), ("CYS_NO_AUTOSTART", "1"), ("LC_ALL", "en_US.UTF-8")]) // no `cys` there: no live seat is asked
        .envs([("HOME", &rig.0), ("CYS_PACK_DIR", &rig.0.join("pack"))])
        .output()?;
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn figure(said: &str, done: usize, total: usize) -> bool {
    let flat: String = said.chars().filter(|c| !c.is_whitespace()).collect();
    flat.contains(&format!("\"done\":{done},\"total\":{total},"))
}

#[test]
fn a_long_to_do_file_is_counted_to_its_end() {
    let said = report("long", 3000, 2000).unwrap(); // about 330,000 characters
    assert!(figure(&said, 3000, 5000), "3000 of 5000 stand in the file: {said}");
}

#[test]
fn control_a_short_to_do_file_is_counted_as_before() {
    let said = report("short", 3, 2).unwrap();
    assert!(figure(&said, 3, 5), "3 of 5 stand in the file: {said}");
}
