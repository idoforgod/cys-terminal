//! Runs a command as the user does in a terminal of his own: no daemon and no agent above it. Our own test runs stand below a seat, and
//! there `cys rules off` asks for his typed line (`living_rules::off_gate`). On a machine without seats it is a plain run.
use std::process::Command;

#[cfg(not(unix))]
pub fn run(cmd: &mut Command) -> (i32, String) {
    let out = cmd.stdin(std::process::Stdio::null()).output().expect("the command starts");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr))
}

#[cfg(unix)]
pub fn run(cmd: &mut Command) -> (i32, String) {
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::{Duration, Instant};
    static RUNS: AtomicU32 = AtomicU32::new(0);
    let name = format!("his-terminal-{}-{}", std::process::id(), RUNS.fetch_add(1, Ordering::Relaxed));
    let out = std::env::temp_dir().join(name);
    let rc = out.with_extension("rc");
    // the shell that is waited for ends at once; the one behind it starts the command when it has no parent of ours any more
    let go = r#"(while kill -0 $$; do sleep 0.02; done; "$0" "$@" >"$HIS_OUT" 2>&1; echo $? >"$HIS_OUT.part"; mv "$HIS_OUT.part" "$HIS_OUT.rc") </dev/null >/dev/null 2>&1 &"#;
    let mut sh = Command::new("/bin/sh");
    sh.arg("-c").arg(go).arg(cmd.get_program()).args(cmd.get_args()).env("HIS_OUT", &out);
    for (name, value) in cmd.get_envs() {
        match value {
            Some(value) => sh.env(name, value),
            None => sh.env_remove(name),
        };
    }
    if let Some(dir) = cmd.get_current_dir() {
        sh.current_dir(dir);
    }
    assert!(sh.status().expect("the shell starts").success());
    let end = Instant::now() + Duration::from_secs(120);
    while !rc.exists() {
        assert!(Instant::now() < end, "no end after two minutes: {cmd:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
    let code = std::fs::read_to_string(&rc).unwrap().trim().parse().unwrap();
    (code, String::from_utf8_lossy(&std::fs::read(&out).unwrap()).into_owned())
}
