//! A8728: a Codex seat of 0.15.7 did not start when its line was typed before the shell of the window read. The line goes through a file now.
use super::*;
use std::path::{Path, PathBuf};

/// A folder of its own for one test. A blank and an apostrophe are in every path below it.
fn folder(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("a8728 it's {tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The file of `line` in window 7.
fn file_of(dir: &Path, line: &str) -> PathBuf {
    dir.join(format!("base-7-{}.sh", &sha256_hex(line)[..16]))
}

/// The line of a Codex seat as the program makes it, plain and behind the fence of a reviewer (`cys` = the program that puts up the fence).
fn codex_lines(cys: &str) -> [String; 2] {
    let (plain, _) = render_launch("codex --no-daemon --dangerously-bypass-approvals-and-sandbox", &[]);
    let fenced = cys::seat_fence::behind(&plain, "reviewer-codex", "codex", None, cys, false, "").unwrap();
    assert!(plain.len() > 1024 && fenced.len() > plain.len(), "{} {}", plain.len(), fenced.len());
    [plain, fenced]
}

/// Types `line` and Return into a window whose /bin/zsh does not read yet, as the program does at a start. Some = the words a stand-in codex got and
/// where it ran, None = it did not start and the shell asks for the rest of the line. With it what the window showed.
#[cfg(target_os = "macos")]
fn typed_before_the_shell_reads(home: &Path, line: &str) -> (Option<Vec<String>>, String) {
    use std::io::{Read, Write};
    use std::time::{Duration, Instant};
    let [typed, got, done] = ["typed", "got", "done"].map(|f| home.join(f));
    for f in [&typed, &got, &done] {
        let _ = std::fs::remove_file(f);
    }
    let pair = portable_pty::native_pty_system().openpty(portable_pty::PtySize { rows: 50, cols: 96, pixel_width: 0, pixel_height: 0 }).expect("openpty");
    let mut cmd = portable_pty::CommandBuilder::new("/bin/zsh");
    cmd.env_clear();
    cmd.cwd(home);
    for (k, v) in [("HOME", home), ("ZDOTDIR", home), ("TERM", Path::new("xterm-256color")), ("PATH", Path::new("/usr/bin:/bin"))] {
        cmd.env(k, v);
    }
    for n in CODEX_SEAT_TOOL_VARS {
        cmd.env(n, format!("/x/{n}"));
    }
    let mut child = pair.slave.spawn_command(cmd).expect("zsh");
    drop(pair.slave);
    let (mut reader, mut writer) = (pair.master.try_clone_reader().unwrap(), pair.master.take_writer().unwrap());
    let (tx, rx) = std::sync::mpsc::channel::<Vec<u8>>();
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n @ 1..) = reader.read(&mut buf) {
            if tx.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    });
    writer.write_all(line.as_bytes()).unwrap();
    writer.flush().unwrap();
    std::thread::sleep(Duration::from_millis(50));
    writer.write_all(b"\r").unwrap();
    writer.flush().unwrap();
    std::thread::sleep(Duration::from_secs(1));
    std::fs::write(&typed, "").unwrap(); // from now on the shell reads
    let (from, mut out, mut again) = (Instant::now(), Vec::new(), None);
    let words = loop {
        if let Ok(more) = rx.recv_timeout(Duration::from_millis(50)) {
            out.extend(more);
        }
        let shown = String::from_utf8_lossy(&out);
        if done.exists() {
            break Some(std::fs::read_to_string(&got).unwrap().lines().map(String::from).collect());
        }
        if ["braceparam", "quote>"].iter().any(|p| shown.contains(p)) || from.elapsed() > Duration::from_secs(90) {
            break None;
        }
        // the first Return can be lost with the rest of the line: a second one at the prompt shows what the shell has
        if shown.contains("READY> ") && again.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(2) {
            writer.write_all(b"\r").unwrap();
            again = Some(Instant::now() + Duration::from_secs(600));
        }
    };
    let _ = child.kill();
    let _ = child.wait();
    (words, String::from_utf8_lossy(&out).into_owned())
}

/// The fault and its repair on a real shell. The control is the way of 0.15.7: the same line typed whole does not arrive. Where it is cut hangs on the
/// path of the fence: the shell asks for the rest (always without a fence), or it starts Codex with words missing.
#[cfg(target_os = "macos")]
#[test]
fn a8728_a_codex_line_typed_before_the_shell_reads_arrives_whole() {
    use std::os::unix::fs::PermissionsExt;
    let home = folder("zsh");
    let bin = home.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(home.join(".zshenv"), "until [ -e \"$HOME/typed\" ]; do sleep 0.1; done\n").unwrap();
    std::fs::write(home.join(".zshrc"), "PS1='READY> '\nPATH=\"$HOME/bin:/usr/bin:/bin\"\n").unwrap();
    // it writes its words, and whether it holds the window as a program does that was typed in
    let codex = "#!/bin/sh\n{ printf '%s\\n' \"$@\"; [ -t 0 ] && [ -t 1 -o -t 2 ] && set -- $(ps -o pgid= -o tpgid= -p $$) && [ \"$1\" = \"$2\" ] && echo in front; } > \"$HOME/got\"\necho x > \"$HOME/done\"\n";
    // the stand-in for the fence only starts the program behind the `--`
    let fence = "#!/bin/sh\nwhile [ \"$1\" != -- ]; do shift; done\nshift\nexec \"$@\"\n";
    for (name, text) in [("codex", codex), ("cys", fence)] {
        std::fs::write(bin.join(name), text).unwrap();
        std::fs::set_permissions(bin.join(name), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let mut want: Vec<String> = CODEX_SEAT_TOOL_VARS.iter().flat_map(|n| ["-c".to_string(), format!("shell_environment_policy.set.{n}='''/x/{n}'''")]).collect();
    want.extend(["--no-daemon", "--dangerously-bypass-approvals-and-sandbox", "in front"].map(String::from));
    for (i, line) in codex_lines(&bin.join("cys").to_string_lossy()).into_iter().enumerate() {
        let (words, shown) = typed_before_the_shell_reads(&home, &line);
        assert_ne!(words.as_ref(), Some(&want), "CONTROL {i}: the whole line arrived, so this test shows nothing");
        assert!(i > 0 || (words.is_none() && shown.contains("braceparam")), "CONTROL {i}: {words:?}\n{shown}");
        println!("CONTROL {i}: {} bytes typed whole, words {:?} of {}", line.len(), words.map(|w| w.len()), want.len());
        let short = start_line_through_file(line.clone(), &home.join("state/start-line"), "base-7");
        assert!(short.len() <= 1000 && short != line, "{short}");
        let (words, shown) = typed_before_the_shell_reads(&home, &short);
        assert_eq!(words.as_ref(), Some(&want), "{i}: {shown}");
        println!("REPAIR {i}: {} bytes typed, all {} words", short.len(), want.len());
    }
    let _ = std::fs::remove_dir_all(&home);
}

/// Up to 1,000 bytes the line is typed byte for byte and no file is made; from 1,001 on a short line is typed that a shell reads as the long one.
#[cfg(unix)]
#[test]
fn a8728_only_a_line_over_1000_bytes_goes_through_the_file() {
    let d = folder("short");
    let dir = d.join("start-line");
    let line = |n: usize| format!("echo '{}'", "a".repeat(n - 7));
    for n in [8, 999, 1000] {
        assert_eq!(start_line_through_file(line(n), &dir, "base-7"), line(n));
    }
    assert!(!dir.exists(), "a file for a line that is typed whole");
    let typed = start_line_through_file(line(1001), &dir, "base-7");
    assert_eq!(typed, format!(". '{}'", file_of(&dir, &line(1001)).to_str().unwrap().replace('\'', "'\\''")));
    for shell in ["/bin/sh", "/bin/zsh", "/bin/bash"].into_iter().filter(|s| Path::new(s).exists()) {
        let out = std::process::Command::new(shell).arg("-c").arg(&typed).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout), format!("{}\n", "a".repeat(994)), "{shell}: {}", String::from_utf8_lossy(&out.stderr));
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// The file is the owner's alone, also in a folder that stood open. The next start of the window with the same line replaces it; one with another
/// line has a file of its own, so a shell that is late still reads the line that was typed for it.
#[test]
fn a8728_the_file_is_private_and_only_the_same_line_replaces_it() {
    use std::os::unix::fs::PermissionsExt;
    let d = folder("mode");
    let dir = d.join("start-line");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    let line = |c: &str| format!("codex {}", c.repeat(1200));
    let (a, b) = (file_of(&dir, &line("a")), file_of(&dir, &line("b")));
    let first = start_line_through_file(line("a"), &dir, "base-7");
    std::fs::write(&a, "spoilt").unwrap();
    std::fs::set_permissions(&a, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(start_line_through_file(line("a"), &dir, "base-7"), first, "another file for the same line");
    assert_ne!(start_line_through_file(line("b"), &dir, "base-7"), first, "one file for two lines");
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    for (file, text) in [(&a, line("a")), (&b, line("b"))] {
        assert_eq!((std::fs::read_to_string(file).unwrap(), mode(file)), (text + "\n", 0o600));
    }
    assert_eq!(mode(&dir), 0o700);
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "something was left beside them");
    let _ = std::fs::remove_dir_all(&d);
}

/// No file, or no path that can be typed: the line is typed as it always was, the start goes on.
#[test]
fn a8728_without_the_file_the_line_is_typed_as_before() {
    let d = folder("none");
    let line = codex_lines("/c/cys")[1].clone();
    std::fs::write(d.join("start-line"), "a file where the folder should be").unwrap();
    for dir in [d.join("start-line"), d.join("x".repeat(1000)), PathBuf::from("start-line"), d.join("two\nlines")] {
        assert_eq!(start_line_through_file(line.clone(), &dir, "base-7"), line, "{}", dir.display());
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// Every start types through it, last of all, with a file for each window of each lane. What is typed is also what the start looks for on the screen
/// when it asks whether its program is dead: a shell that ran the short line and is back at its prompt is still known.
#[test]
fn a8728_a_start_types_the_short_line_and_knows_it_on_the_screen() {
    let src = include_str!("../cys.rs");
    let boot = &src[src.find("\nfn boot_agent_on_surface(").expect("anchor")..];
    let boot = &boot[..boot.find("\n}\n").unwrap()];
    let at = boot.find("let send = start_line_through_file(send, ").expect("a start types past the file");
    assert!(boot[at..].lines().next().unwrap().contains("&format!(\"{}-{sid}\", cys::lane::lane_key(&cys::socket_path())))"));
    assert!(boot.find("send = told;").unwrap() < at && at < boot.find("\"text\": send,").unwrap(), "the line is changed after it, or typed before it");
    assert!(boot[at..].contains("never_came_up(&fetch_surfaces(), sid, &send, &now)"));

    let typed = typed_for_long_line(&codex_lines("/c/cys")[0], &file_of(Path::new("/Users/x/.cys/state/start-line"), "x")).unwrap();
    let row = [json!({"surface_id": 7, "agent": "codex", "agent_alive": null, "seat": "empty"})];
    assert!(never_came_up(&row, 7, &typed, &format!("x@mac ~ % {typed}\nzsh: command not found: codex\nx@mac ~ % ")));
    assert!(!never_came_up(&row, 7, &typed, &format!("{typed}\n")), "typed and not run yet is not dead");
}
