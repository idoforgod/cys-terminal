#[path = "../scripts/schedule_ownership.rs"]
mod ownership;
// One private pack throughout startup, report, fix and the next report.
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn copy_tree(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let kind = entry.file_type().unwrap();
        let out = dst.join(entry.file_name());
        if kind.is_dir() {
            copy_tree(&entry.path(), &out);
        } else if kind.is_file() {
            fs::copy(entry.path(), out).unwrap();
        }
    }
}

struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        if let Err(err) = fs::remove_dir_all(&self.0) {
            eprintln!("private C16 test cleanup: {err}");
        }
    }
}

#[test]
fn department_seed_and_c16_agree_on_one_schedule() {
    let home = std::env::temp_dir().join(format!("c16-{}", std::process::id()));
    fs::create_dir(&home).unwrap();
    let _fixture = Fixture(home.clone());
    let dept = home.join(".cys/pack-dept-dept-5");
    let base = home.join(".cys/pack");
    let pack = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("cysjavis-pack");
    copy_tree(&pack, &dept);
    fs::create_dir(&base).unwrap();
    let schedule = dept.join("schedule.json");
    let gate = "owner-progress-gate-5min";
    let local = "cycle-verifier-watchdog";
    fs::write(
        &schedule,
        format!(r#"{{"jobs":[{{"id":"{gate}"}},{{"id":"{local}"}}]}}"#),
    )
    .unwrap();
    let python = |name: &str, root: &Path| {
        let mut cmd = Command::new(if cfg!(windows) { "python" } else { "python3" });
        cmd.args(["-E", "-s", "-B"])
            .arg(dept.join("bin").join(name))
            .current_dir(&home)
            .env("HOME", &home)
            .env("USERPROFILE", &home)
            .env("CYS_PACK_DIR", root)
            .env("CYS_STATE_DIR", home.join("state"))
            .env("CYS_SOCKET", home.join("no.sock"))
            .env("CYS_NO_AUTOSTART", "1")
            .env("CYS_NO_OFFICE_BRIDGE", "1");
        cmd
    };
    let seed = python("javis_dept_schedule.py", &dept)
        .arg(&schedule)
        .output()
        .unwrap();
    assert!(seed.status.success(), "{seed:?}");
    let before = fs::read_to_string(&schedule).unwrap();
    assert!(before.contains(local) && !before.contains(gate));
    let check = |root: &Path, fix: bool| {
        let mut cmd = python("javis_preflight.py", root);
        cmd.args(["--only", "C16.report-schedule", "--json"]);
        if fix {
            cmd.arg("--fix");
        }
        let out = cmd.output().unwrap();
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(
            text.contains("C16.report-schedule"),
            "{text} {:?}",
            out.stderr
        );
        let status = text
            .split("\"status\": \"")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap();
        eprintln!("{} fix={fix}: {status}", root.display());
        assert_eq!(out.status.success(), status != "FAIL");
        status.to_owned()
    };
    let report = check(&dept, false);
    let fix = check(&dept, true);
    let after = fs::read_to_string(&schedule).unwrap();
    let again = check(&dept, false);
    fs::write(base.join("schedule.json"), &before).unwrap();
    assert_eq!(check(&base, false), "FAIL");
    assert_eq!(check(&base, true), "FIXED");
    assert_eq!(check(&base, false), "PASS");
    let fixed = fs::read_to_string(base.join("schedule.json")).unwrap();
    assert!(fixed.contains(local) && fixed.matches(gate).count() == 1);
    assert_eq!(after, before, "C16 changed the seeded department schedule");
    assert_eq!([report, fix, again], ["PASS", "PASS", "PASS"]);
    assert_eq!(
        fs::read_to_string(pack.join("bin/schedule_ownership.json")).unwrap(),
        ownership::table()
    );
}
