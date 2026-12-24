//! Row 82, ticket 5: `cys rules usage` as a seat runs it and as the user runs it in his own terminal. Scratch homes, no daemon.
use std::path::{Path, PathBuf};
use std::process::Command;
#[path = "support/his_terminal.rs"]
mod his_terminal;

fn home(case: &str) -> PathBuf {
    let home = std::env::temp_dir().canonicalize().unwrap().join(format!("rules-usage-{case}-{}", std::process::id()));
    std::fs::create_dir_all(home.join(".cys/pack")).unwrap();
    home
}

/// `program` with this home, without a word of the seat that runs this test.
fn here(program: &Path, home: &Path) -> Command {
    let mut run = Command::new(program);
    for (name, _) in std::env::vars_os() {
        if ["CYS", "JAVIS", "AITERM"].iter().any(|p| name.to_string_lossy().starts_with(p)) {
            run.env_remove(name);
        }
    }
    run.env("HOME", home)
        .env("USERPROFILE", home)
        .env("LOCALAPPDATA", home.join("local"))
        .env("CYS_PACK_DIR", home.join(".cys/pack"))
        .env("CYS_SOCKET", home.join("no-daemon.sock"))
        .env("CYS_NO_AUTOSTART", "1");
    run
}

fn in_his_terminal(home: &Path, words: &[&str]) -> (i32, String) {
    his_terminal::run(here(Path::new(env!("CARGO_BIN_EXE_cys")), home).args(["rules", "usage"]).args(words))
}

/// The same below a program named `cysd`: a copy of this test, which runs `stands_for_the_daemon`.
fn as_a_seat(home: &Path, words: &[&str]) -> (i32, String) {
    let daemon = home.join(if cfg!(windows) { "cysd.exe" } else { "cysd" });
    if !daemon.exists() {
        std::fs::copy(std::env::current_exe().unwrap(), &daemon).unwrap();
    }
    let said = home.join("said");
    let done = here(&daemon, home)
        .args(["--exact", "stands_for_the_daemon"])
        .env("USAGE_WORDS", words.join(" "))
        .env("USAGE_SAID", &said)
        .output()
        .expect("the copy of this test starts");
    assert!(done.status.success(), "{done:?}");
    let said = std::fs::read_to_string(&said).unwrap();
    let (code, said) = said.split_once('\n').unwrap();
    (code.parse().unwrap(), said.to_string())
}

/// No test of its own: as `cysd` it runs the one command, which then stands below a daemon.
#[test]
fn stands_for_the_daemon() {
    let (Ok(words), Ok(said)) = (std::env::var("USAGE_WORDS"), std::env::var("USAGE_SAID")) else { return };
    let out = Command::new(env!("CARGO_BIN_EXE_cys")).args(["rules", "usage"]).args(words.split_whitespace()).output().unwrap();
    let text = format!("{}\n{}{}", out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    std::fs::write(said, text).unwrap();
}

#[test]
fn uc_red_the_command_takes_a_yes_from_him_alone() {
    let home = home("command");
    let (code, said) = as_a_seat(&home, &["yes"]);
    assert_ne!(code, 0, "a seat gave the yes: {said}");
    assert!(said.contains("규칙 다듬기 허락") && said.contains("마스터의 창"), "it does not say where he changes it: {said}");
    let (code, said) = as_a_seat(&home, &[]);
    assert!(code == 0 && said.contains("not answered; 0 of 60 calls"), "{code}: {said}");
    let (code, said) = in_his_terminal(&home, &["yes"]);
    assert!(code == 0 && said.contains("yes (by terminal)"), "{code}: {said}");
    let (code, said) = as_a_seat(&home, &["no"]);
    assert!(code == 0 && said.contains("no (by seat)"), "a seat may take it back: {code}: {said}");
}
