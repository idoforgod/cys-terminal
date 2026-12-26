//! A6682: what the app tells the user about the init-pack of an update. The program says it in its own output; the app
//! keeps the whole output of the last run in one log file and shows the sentences meant for the user.
use std::path::{Path, PathBuf};
use std::process::Command;

/// The longest sentence taken over, in characters.
const LONGEST: usize = 300;

/// Output and verdict of init-pack -> the text for the user. None = nothing to add to what the app says anyway.
/// Failed: the program's own last `error: ` sentence. Ended well: how many missing rule files were put back, and with it
/// how many of the user's own stayed; the second alone is no news, it would come at every update.
pub(crate) fn words(output: &str, ok: bool) -> Option<String> {
    if !ok {
        let clean = |l: &str| l.chars().filter(|c| !c.is_control()).collect::<String>().trim().to_string();
        let line = output.lines().rev().filter_map(|l| l.strip_prefix("error: ")).map(clean).find(|l| !l.is_empty())?;
        return Some(match line.char_indices().nth(LONGEST) {
            Some((end, _)) => format!("{}…", &line[..end]),
            None => line,
        });
    }
    let line = |head: &str, tail: &str| {
        output.lines().map(str::trim).find(|l| {
            l.strip_prefix(head)
                .and_then(|l| l.strip_suffix(tail))
                .is_some_and(|n| (1..=4).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()))
        })
    };
    let filled = line("자비스 규칙 파일 ", "개가 없어서 채워 넣었습니다.")?;
    Some(match line("직접 고치신 규칙 파일 ", "개는 그대로 두었습니다.") {
        Some(kept) => format!("{filled}\n{kept}"),
        None => filled.to_string(),
    })
}

/// A9421 (0.15.10): the files that had been changed, by the user or by a repair, and that this update replaced by its own
/// (`vendor-first` in the pack's pending list): which one, and where the copy lies. Said at the update alone: with the stamp of this version it was said before.
pub(crate) fn set_aside(pending: &serde_json::Map<String, serde_json::Value>, pack: &Path, stamp: Option<&str>, current: &str) -> Option<String> {
    let line = |(rel, e): (&String, &serde_json::Value)| {
        let copy = e["overlap_slot"].as_str().or(e["side"].as_str())?;
        let now = e["kind"] == "vendor-first" && e["version"] == current;
        now.then(|| format!("{rel}\n보관한 사본: {}", pack.join(copy).components().collect::<PathBuf>().display()))
    };
    let files: Vec<String> = pending.iter().filter(|_| stamp != Some(current)).filter_map(line).collect();
    (!files.is_empty()).then(|| format!("내용이 바뀌어 있던 파일 대신 새 버전의 파일을 쓰고 있습니다. 바뀌어 있던 파일은 지우지 않고 사본으로 보관했습니다.\n{}", files.join("\n")))
}

/// The output file of one run. It is made new, under a name of its own, and takes its place in the folder at the end.
pub(crate) struct Log {
    file: std::fs::File,
    made: PathBuf,
    place: PathBuf,
}

/// Sends everything the command prints to a new file beside `place`. None = no file, the command runs as before. A file and
/// not a pipe: the exit code stays the only verdict, and an app that is closed does not stop the work. What stands at
/// `place` is not opened: it may be a link to a file of the user, or a pipe that nobody reads.
pub(crate) fn log_to(cmd: &mut Command, place: &Path) -> Option<Log> {
    let folder = place.parent()?;
    let _ = std::fs::create_dir_all(folder);
    if !std::fs::symlink_metadata(folder).is_ok_and(|m| m.is_dir()) {
        return None; // a link in the place of the folder leads somewhere else
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let made = folder.join(format!(".init-pack-{}-{now}.log", std::process::id()));
    let file = std::fs::OpenOptions::new().read(true).write(true).create_new(true).open(&made).ok()?;
    let log = Log { file, made, place: place.to_owned() };
    let (Ok(out), Ok(err)) = (log.file.try_clone(), log.file.try_clone()) else {
        let _ = std::fs::remove_file(&log.made);
        return None;
    };
    cmd.stdout(out).stderr(err);
    Some(log)
}

impl Log {
    /// The output, read through the file this run made. The file then becomes the log of the last run; where that is not
    /// possible it goes away again.
    pub(crate) fn keep(mut self) -> Vec<u8> {
        use std::io::{Read, Seek};
        let mut out = Vec::new();
        if self.file.rewind().is_ok() {
            let _ = self.file.read_to_end(&mut out);
        }
        if std::fs::rename(&self.made, &self.place).is_err() {
            let _ = std::fs::remove_file(&self.made);
        }
        out
    }
}

/// The program's sentence first, the app's own notice below it.
pub(crate) fn above(words: Option<String>, notice: &str) -> String {
    match words {
        Some(words) => format!("{words}\n\n{notice}"),
        None => notice.to_string(),
    }
}

/// The window that hears a notice while it listens: the app, or in a test a pretend one that listens or does not yet.
pub(crate) trait StartWindow {
    fn emit(&self, event: &str, payload: serde_json::Value) -> tauri::Result<()>;
}

impl StartWindow for tauri::AppHandle {
    fn emit(&self, event: &str, payload: serde_json::Value) -> tauri::Result<()> {
        tauri::Emitter::emit(self, event, payload)
    }
}

/// The kind of the kept notice under the window's title for a warning about an update: it could not be applied, or (A9421) it
/// was applied and replaced a file the user had changed.
pub(crate) const UPDATE_FAILED: &str = "update-failed";

/// The window has put this warning up: it leaves the list, and a reload does not show it again. A newer failure with
/// another text stays, and so do the other notices.
pub(crate) fn shown(list: &mut Vec<(&'static str, String)>, message: &str) {
    list.retain(|(kind, text)| *kind != UPDATE_FAILED || text != message);
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILLED: &str = "자비스 규칙 파일 4개가 없어서 채워 넣었습니다.";
    const KEPT: &str = "직접 고치신 규칙 파일 2개는 그대로 두었습니다.";

    #[test]
    fn a6682_failed_the_programs_last_sentence() {
        let out = "[init-pack] 업데이트 전 스냅샷: 이번 설치가 덮거나 지울 파일 3건\nerror: 앞의 줄\nerror: 없어진 파일 bin/x.py 을 되돌려 놓지 못해(os error 28) 팩을 바꾸기 전 상태로 되돌렸습니다\n\n";
        assert_eq!(words(out, false).as_deref(), Some("없어진 파일 bin/x.py 을 되돌려 놓지 못해(os error 28) 팩을 바꾸기 전 상태로 되돌렸습니다"));
        assert_eq!(words("error: cannot write /p/bin/x.py: No space left on device (os error 28)\n", false).as_deref(), Some("cannot write /p/bin/x.py: No space left on device (os error 28)"));
        assert_eq!(words(&format!("{FILLED}\n"), false), None, "a failed run does not say that files were put in");
    }

    #[test]
    fn a6682_put_back_one_text_with_the_kept_ones() {
        assert_eq!(words(&format!("[pack] a\n{FILLED}\n{KEPT}\nCYSJavis Pack installed at /p (4 written)\n"), true), Some(format!("{FILLED}\n{KEPT}")));
        assert_eq!(words(&format!("{FILLED}\r\n"), true).as_deref(), Some(FILLED));
    }

    #[test]
    fn a6682_nothing_to_say_is_nothing_shown() {
        for out in ["", "\n\n", KEPT, "[init-pack] 팩 검사: 되돌려 놓은 파일 0개\nCYSJavis Pack installed at /p (0 written, 515 preserved)\n"] {
            assert_eq!(words(out, true), None, "{out:?}");
        }
        for out in ["", "error: ", "error:  \u{7}\n", "warning: x\n"] {
            assert_eq!(words(out, false), None, "{out:?}");
        }
        assert_eq!(above(None, "notice"), "notice", "no sentence = the notice of today, word for word");
        assert_eq!(above(Some("sentence".into()), "notice"), "sentence\n\nnotice");
    }

    /// RED-A9421-P3 (0.15.10): the user hears once, at the update, which file of his was replaced and where his copy lies.
    #[test]
    fn a9421_a_replaced_file_of_the_user_is_told_once_with_the_place_of_his_copy() {
        let pack = Path::new("/h/.cys/pack");
        let list = |e: serde_json::Value| e.as_object().unwrap().clone();
        let hook = |kind: &str, version: &str| list(serde_json::json!({"hooks/session-start.sh": {"kind": kind, "side": "hooks/session-start.sh.user", "version": version}}));
        let copy = |name: &str| pack.join("hooks").join(name).components().collect::<PathBuf>().display().to_string();
        let said = set_aside(&hook("vendor-first", "0.15.10"), pack, Some("0.15.8"), "0.15.10").expect("the user is told");
        assert_eq!(said, format!("내용이 바뀌어 있던 파일 대신 새 버전의 파일을 쓰고 있습니다. 바뀌어 있던 파일은 지우지 않고 사본으로 보관했습니다.\nhooks/session-start.sh\n보관한 사본: {}", copy("session-start.sh.user")));
        assert_eq!(set_aside(&hook("vendor-first", "0.15.10"), pack, None, "0.15.10"), Some(said), "an installation without a stamp is an update too");
        assert_eq!(set_aside(&hook("vendor-first", "0.15.10"), pack, Some("0.15.10"), "0.15.10"), None, "a later start says nothing");
        assert_eq!(set_aside(&hook("vendor-first", "0.15.9"), pack, Some("0.15.9"), "0.15.10"), None, "an earlier update said it");
        for kind in ["merged", "kept-drift", "user-kept", "quarantined"] {
            assert_eq!(set_aside(&hook(kind, "0.15.10"), pack, Some("0.15.8"), "0.15.10"), None, "{kind}: his file was not replaced");
        }
        assert_eq!(set_aside(&list(serde_json::json!({})), pack, Some("0.15.8"), "0.15.10"), None, "nothing set aside");
        let slot = list(serde_json::json!({"hooks/a.sh": {"kind": "vendor-first", "side": "hooks/a.sh.user", "overlap_slot": "hooks/a.sh.user.prev-1", "version": "2"}, "hooks/b.sh": 7}));
        assert!(set_aside(&slot, pack, Some("1"), "2").expect("told").ends_with(&copy("a.sh.user.prev-1")), "the copy lies in the other place");
    }

    #[test]
    fn a6682_garbage_is_not_shown() {
        let bytes: Vec<u8> = (0..=255u8).cycle().take(4096).collect();
        let garbage = String::from_utf8_lossy(&bytes);
        for ok in [true, false] {
            assert_eq!(words(&garbage, ok), None);
        }
        for out in ["자비스 규칙 파일 개가 없어서 채워 넣었습니다.", "자비스 규칙 파일 <b>4</b>개가 없어서 채워 넣었습니다.", "자비스 규칙 파일 99999개가 없어서 채워 넣었습니다."] {
            assert_eq!(words(out, true), None, "{out}");
        }
        assert_eq!(words("error: a\u{1b}[31mb\u{0}c\n", false).as_deref(), Some("a[31mbc"), "no control characters");
    }

    #[test]
    fn a6682_very_long_output_and_very_long_sentence() {
        let long = "[pack] 줄\n".repeat(20_000);
        assert_eq!(words(&format!("{long}{FILLED}\n{long}"), true).as_deref(), Some(FILLED));
        let shown = words(&format!("{long}error: {}\n", "가".repeat(100_000)), false).expect("a sentence");
        assert_eq!((shown.chars().count(), shown.ends_with('…')), (301, true));
    }

    #[cfg(unix)]
    #[test]
    fn a6682_the_log_holds_the_whole_output_of_the_last_run() {
        let dir = std::env::temp_dir().join(format!("cys-a6682-words-{}", std::process::id()));
        let log = dir.join("state/init-pack.log");
        for (script, code) in [("echo old; echo old; echo old", 0), ("echo one; echo 'error: two' >&2; echo three; exit 7", 7)] {
            let mut cmd = Command::new("/bin/sh");
            cmd.args(["-c", script]);
            let run = log_to(&mut cmd, &log).expect("the log folder is made");
            assert_eq!(cmd.status().unwrap().code(), Some(code), "the exit code stays the verdict");
            assert_eq!(run.keep(), std::fs::read(&log).unwrap(), "the output of this run is the log of the last run");
        }
        let text = std::fs::read_to_string(&log).unwrap();
        assert_eq!(text, "one\nerror: two\nthree\n");
        assert_eq!(words(&text, false).as_deref(), Some("two"));
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", "echo four"]);
        let run = log_to(&mut cmd, &dir.join("state")).expect("a file of its own");
        assert!(cmd.status().unwrap().success(), "and the command runs all the same");
        assert_eq!(run.keep(), b"four\n", "a folder in the place of the log: the output is read all the same");
        assert_eq!(std::fs::read_to_string(&log).unwrap(), text, "the folder stays");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count() + std::fs::read_dir(dir.join("state")).unwrap().count(), 2, "nothing is left over");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Addition 15 E (codex round 1, finding 6): the log is no way to a file of the user and no reason to wait.
    #[cfg(unix)]
    #[test]
    fn a6682_the_log_never_writes_into_a_file_that_was_there_before() {
        let dir = std::env::temp_dir().join(format!("cys-a6682-linked-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (state, own) = (dir.join("state"), dir.join("my-notes.md"));
        std::fs::create_dir_all(&state).unwrap();
        let log = state.join("init-pack.log");
        for kind in ["symbolic link", "hard link", "link in the place of the folder"] {
            let _ = std::fs::remove_file(&log);
            std::fs::write(&own, "the user's own notes\n").unwrap();
            match kind {
                "symbolic link" => std::os::unix::fs::symlink(&own, &log).unwrap(),
                "hard link" => std::fs::hard_link(&own, &log).unwrap(),
                _ => {
                    std::fs::rename(&state, dir.join("elsewhere")).unwrap();
                    std::os::unix::fs::symlink(dir.join("elsewhere"), &state).unwrap();
                    std::fs::write(dir.join("elsewhere/init-pack.log"), "the user's own notes\n").unwrap();
                }
            }
            let mut cmd = Command::new("/bin/sh");
            cmd.args(["-c", "echo output"]);
            let run = log_to(&mut cmd, &log);
            assert!(cmd.status().unwrap().success(), "{kind}: the command runs all the same");
            assert_eq!(run.map(Log::keep), (!kind.ends_with("folder")).then(|| b"output\n".to_vec()), "{kind}");
            let kept = if kind.ends_with("folder") { dir.join("elsewhere/init-pack.log") } else { own.clone() };
            assert_eq!(std::fs::read_to_string(&kept).unwrap(), "the user's own notes\n", "{kind}: written into the user's file");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a6682_a_pipe_in_the_place_of_the_log_does_not_hold_the_update_up() {
        let dir = std::env::temp_dir().join(format!("cys-a6682-pipe-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("state")).unwrap();
        let log = dir.join("state/init-pack.log");
        assert!(Command::new("/usr/bin/mkfifo").arg(&log).status().unwrap().success(), "premise: a pipe nobody reads");
        let (done, wait) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut cmd = Command::new("/bin/sh");
            cmd.args(["-c", "echo output"]);
            let _ = log_to(&mut cmd, &log);
            let _ = done.send(cmd.status().unwrap().success());
        });
        let ran = wait.recv_timeout(std::time::Duration::from_secs(60));
        assert_eq!(ran, Ok(true), "the update waits for a reader of the pipe");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a6682_a_failed_update_goes_when_it_was_shown_the_others_stay() {
        let mut list = vec![("restored", "r".to_string()), (UPDATE_FAILED, "newer".to_string())];
        shown(&mut list, "older");
        shown(&mut list, "r");
        assert_eq!(list.len(), 2, "the newer failure was not shown yet");
        shown(&mut list, "newer");
        assert_eq!(list, [("restored", "r".to_string())]);
    }

    /// The program and the app hold the two sentences apart; the app starts, reads and shows in this order.
    #[test]
    fn a6682_the_sentences_and_the_places() {
        let program = include_str!("../../src/pack/whole.rs");
        for text in ["\"자비스 규칙 파일 {filled}개가 없어서 채워 넣었습니다.\"", "\"직접 고치신 규칙 파일 {kept}개는 그대로 두었습니다.\""] {
            assert!(program.contains(text), "the program says it in other words now: {text}");
        }
        let app = include_str!("main.rs");
        let f = &app[app.find("fn maybe_apply_pending_update(").unwrap()..];
        let f = &f[..f.find("\n}\n").unwrap()];
        let mut at = 0;
        for step in [
            "sealed_sidecar_cys(&[\"init-pack\", \"--no-install-hook\"])",
            "init_pack_words::log_to(&mut init_cmd, &init_log)",
            ".status()",
            "init_pack_words::words(",
            "if !pack_ok {",
            "tell_update_withheld(app, said);",
            "return;",
            "std::fs::write(&stamp_path, current)",
            "tell_update_done(app, said, init_pack_words::set_aside(&cys::pack::load_merge_pending(&pack), &pack, stamp.as_deref(), current))",
            "spawn_org_restore(app.clone())",
        ] {
            at += f[at..].find(step).unwrap_or_else(|| panic!("not in its place: {step}"));
        }
        let window = include_str!("../../ui/src/main.ts");
        assert!(window.contains("else if (kind === \"rules-filled\") stickyToast(\"onboard-rules\","), "the window shows the kind");
        let up = window.find("stickyToast(\"onboard-update-failed\",").expect("the window shows the failed update");
        assert!(window[up..].contains("invoke(\"onboard_notice_shown\", { message })"), "and says so afterwards");
    }
}
