//! A4578 S6/B3: where a command goes that names no target. ONE decision, before anything is sent (HEAD-RULING-S6-B3-697.md + ADD1).
//! A nonempty CYS_SOCKET is a target (Q1) and never comes here.
use super::lane_fallback::{ancestry, bounded, kern_parent, names_its_program, parent_of, walk_entry};

/// Who called. `Seat`: a department's or the base's live daemon stands above the caller, proven (lane_fallback).
#[derive(Debug, Clone, PartialEq)]
pub(super) enum CallOrigin {
    Terminal,
    ToolService,
    Detached,
    /// The app, or a script of our pack's hooks folder: the base as ever, without a line.
    Quiet,
    /// The parents could not be read, or a cysd stands there that was not proven: never the base, never "no department".
    Unread,
    /// The parents were not read in time: as Unread.
    Late,
    Seat { socket: String },
}
#[derive(Debug, Clone, PartialEq)]
pub(super) enum RouteVerdict {
    To(String),
    Refuse(String),
    Unknown { exit: i32 },
}
/// The refusal and the "unknown" of this rule; 69 stays "not running".
pub(super) use cys::EXIT_NO_LANE;
/// What a command does: changes something, only reads, or asks no daemon for a target (it stays as it was).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Class {
    Changes,
    Reads,
    Local,
}

pub(super) fn route_verdict(origin: &CallOrigin, explicit: Option<&str>, changes: bool, base: &str) -> RouteVerdict {
    match (explicit, origin) {
        (Some(target), _) => RouteVerdict::To(target.into()),
        (None, CallOrigin::Seat { socket }) => RouteVerdict::To(socket.clone()),
        (None, CallOrigin::ToolService) if changes => RouteVerdict::Refuse(format!(
            "cys: nothing was done: this shell gives no department (no CYS_* name, no cysd of ours above it). Name the target: --socket <path>; \
             the departments' paths are in ~/.cys/depts.json, the head office is {base}")),
        (None, CallOrigin::ToolService) => RouteVerdict::Unknown { exit: EXIT_NO_LANE },
        (None, CallOrigin::Unread | CallOrigin::Late) => {
            let again = if *origin == CallOrigin::Late { "try again, or " } else { "" }; // what is unreadable now is so at the next try too
            RouteVerdict::Refuse(format!("cys: nothing was done: cys could not find out which department this window belongs to; {again}name it: --socket <path> \
                 (the head office is {base}, the departments' paths are in ~/.cys/depts.json)"))
        }
        _ => RouteVerdict::To(base.into()),
    }
}

/// Q4: the socket is gone but another name of a seat is there: our scripts take it away on purpose and mean the BASE.
pub(super) fn socket_taken_away() -> bool {
    [cys::pack::ENV_PACK_DIR, cys::ENV_SURFACE_ID, cys::ENV_SURFACE_REF, cys::ENV_ROLE].iter().any(|n| cys::env_compat(n).is_some_and(|v| !v.is_empty()))
}

/// No daemon was proven above the caller: the nearest parent that says something decides. The walk has 5 s of its own: a loaded Mac must
/// not stop the app's calls or a person's command.
pub(super) fn origin_without_seat() -> CallOrigin {
    bounded(std::time::Duration::from_secs(5), |deadline| {
        let mut sys = sysinfo::System::new();
        let chain: Vec<Parent> = ancestry(std::process::id(), deadline)?.into_iter().map(|pid| {
            let id = sysinfo::Pid::from_u32(pid);
            let what = sysinfo::ProcessRefreshKind::nothing().with_exe(sysinfo::UpdateKind::Always).with_cmd(sysinfo::UpdateKind::Always);
            sys.refresh_processes_specifics(sysinfo::ProcessesToUpdate::Some(&[id]), true, what);
            let up = if sys.process(id).is_some() { parent_of(&mut sys, pid) } else { None };
            let read = sys.process(id).map(|p| {
                let exe = p.exe().map(|e| e.to_string_lossy().replace('\\', "/")).unwrap_or_default();
                let cmd: Vec<String> = p.cmd().iter().take(3).map(|a| a.to_string_lossy().replace('\\', "/")).collect();
                (exe, cmd, up)
            });
            let kern = if read.as_ref().is_some_and(|r| r.2.is_some() && names_its_program(r)) { None } else { kern_parent(pid) };
            walk_entry(read, kern)
        }).collect();
        Ok(origin_of(&chain, has_terminal()))
    })
    .unwrap_or(CallOrigin::Late)
}

/// One process of the walk as read: its program, its first three words, its own parent. None = it could not be read.
pub(super) type Parent = Option<(String, Vec<String>, Option<u32>)>;

/// The walk from this process (first) up: the nearest parent that says something decides.
/// codex S6 r1 M3 (F4): only a walk read WHOLE decides: every process read, and the last one's parent is launchd (Windows keeps the number
/// of a parent that ended: there a last one that is gone is the end). Else, or with a cysd anywhere above (not proven), Unread.
/// 0156-WIN5 S1a: a process that was not read above a terminal, the desktop or our app says nothing about this shell and is passed over:
/// Windows lets no user read the programs of the system. One below them stays Unread: it may be the daemon.
fn origin_of(chain: &[Parent], terminal: bool) -> CallOrigin {
    origin_on(chain, terminal, cfg!(windows))
}

fn origin_on(chain: &[Parent], terminal: bool, windows: bool) -> CallOrigin {
    let end = |p: &Parent| p.as_ref().map_or(windows, |(_, _, up)| up.map_or(windows, |u| u <= 1));
    let Some((last, inner)) = chain.split_last() else { return CallOrigin::Unread };
    let outside = |p: &Parent| p.as_ref().is_some_and(|(exe, _, _)| {
        let file = exe.rsplit('/').next().unwrap_or("").to_ascii_lowercase(); // Windows names the desktop "Explorer.EXE" as well
        ["windowsterminal.exe", "explorer.exe", "cys-app.exe"].contains(&file.as_str())
    });
    if inner.iter().take_while(|p| !outside(p)).any(Option::is_none) || !end(last) {
        return CallOrigin::Unread;
    }
    let said: Vec<CallOrigin> = chain.iter().skip(1).flatten().filter_map(|(exe, cmd, _)| speaks(exe, cmd)).collect();
    if said.contains(&CallOrigin::Unread) {
        return CallOrigin::Unread;
    }
    said.into_iter().next().unwrap_or(if terminal { CallOrigin::Terminal } else { CallOrigin::Detached })
}

/// What one parent says, by its program and its first three words.
fn speaks(exe: &str, cmd: &[String]) -> Option<CallOrigin> {
    let name = |p: &str| p.rsplit('/').next().unwrap_or("").trim_end_matches(".exe").to_string();
    let words: Vec<String> = std::iter::once(exe.to_string()).chain(cmd.iter().cloned()).collect();
    if words[..words.len().min(2)].iter().any(|w| name(w) == "cysd") {
        return Some(CallOrigin::Unread); // a daemon stands there and was not proven
    }
    if name(exe) == "cys-app" || cmd.iter().any(|w| our_hook(w)) {
        return Some(CallOrigin::Quiet);
    }
    let tool = |w: &String| ["codex", "claude", "agy", "gemini"].contains(&name(w).as_str()) || w.contains("/claude/versions/") || w.contains("/@openai/codex/");
    words.iter().any(tool).then_some(CallOrigin::ToolService) // codex S6 r1 m2 (F8): the program and all three words, each on its own
}

/// codex S6 r2 F8: a word that IS <..>/.cys/<pack | pack-dept-NAME>/hooks/<file> by its path components (pack.rs lane_pack_for_socket), not an option.
fn our_hook(w: &str) -> bool {
    let c: Vec<&str> = w.split('/').collect();
    let n = c.len();
    !w.starts_with('-') && n >= 4 && !c[n - 1].is_empty() && c[n - 2] == "hooks" && c[n - 4] == ".cys"
        && (c[n - 3] == "pack" || c[n - 3].strip_prefix("pack-dept-").is_some_and(|s| !s.is_empty()))
}

fn has_terminal() -> bool {
    use std::io::IsTerminal;
    #[cfg(unix)]
    let own = std::fs::File::open("/dev/tty").is_ok();
    #[cfg(not(unix))]
    let own = false;
    own || std::io::stdin().is_terminal() || std::io::stderr().is_terminal()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Head 697, 2026-12-17: every script of our hooks folder is known by its place, not by a list that can be forgotten; somebody else's
    /// hook is not ours. The nearest parent speaks first, and a cysd that was not proven is never "no department".
    #[test]
    fn a4578_s6_every_script_of_our_hooks_folder_is_ours() {
        let said = |exe: &str, cmd: &[&str]| speaks(exe, &cmd.iter().map(|c| c.to_string()).collect::<Vec<_>>());
        let mut n = 0;
        for e in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/cysjavis-pack/hooks")).unwrap().flatten() {
            let f = e.file_name().to_string_lossy().to_string();
            for pack in ["/Users/x/.cys/pack", "/Users/x/.cys/pack-dept-dept-5", "C:/Users/x/.cys/pack"] {
                assert_eq!(said("/bin/bash", &["bash", &format!("{pack}/hooks/{f}")]), Some(CallOrigin::Quiet), "{pack} {f}");
            }
            n += 1;
        }
        assert!(n > 20, "CONTROL: the hooks folder was read: {n}");
        assert_eq!(said("/bin/bash", &["bash", "/Users/x/project/hooks/deploy.sh"]), None, "not ours");
        assert_eq!(said("/x/codex", &["codex"]), Some(CallOrigin::ToolService));
        assert_eq!(said("/Applications/cys.app/Contents/MacOS/cys-app", &[]), Some(CallOrigin::Quiet));
        assert_eq!(said("/Applications/cys.app/Contents/MacOS/cysd", &[]), Some(CallOrigin::Unread));
        let line = |o: CallOrigin| match route_verdict(&o, None, false, "/base") { RouteVerdict::Refuse(l) => l, v => format!("{v:?}") };
        assert!(line(CallOrigin::Late).contains("try again") && !line(CallOrigin::Late).contains("no department"));
        // 0156-WIN5 S1a: a process of the system stays unreadable at every try; what helps is the name of the target
        let unread = line(CallOrigin::Unread);
        assert!(!unread.contains("try again") && !unread.contains("no department") && unread.contains("--socket <path>") && unread.contains("/base"), "{unread}");
    }

    /// 0156-WIN5 S1a: on Windows no user reads the programs of the system (svchost, services, wininit). They stand above Windows Terminal's
    /// second tab, and above everything when the number of explorer.exe's ended parent is in use again. A terminal, the desktop or our app below
    /// them says that no daemon of ours started this shell.
    #[test]
    fn win5_an_unreadable_process_above_a_terminal_the_desktop_or_our_app_is_passed_over() {
        let p = |exe: &str, cmd: &[&str], up: u32| Some((exe.to_string(), cmd.iter().map(|c| c.to_string()).collect::<Vec<_>>(), Some(up)));
        let (me, sh, top) = (p("C:/p/cys.exe", &["cys"], 11), p("C:/Windows/System32/powershell.exe", &["powershell"], 12), p("System", &[], 0));
        let tab = p("C:/Program Files/WindowsApps/Microsoft.WindowsTerminal_1.21.3231.0_x64__8wekyb3d8bbwe/WindowsTerminal.exe", &[], 13);
        let (desktop, app) = (p("C:/WINDOWS/Explorer.EXE", &[], 14), p("C:/Users/x/AppData/Local/cys/cys-app.exe", &[], 15));
        let claude = p("C:/Users/x/.local/bin/claude.exe", &["claude"], 16);
        let mut wrong = Vec::new();
        for (case, below, want) in [
            ("a tab of Windows Terminal", vec![&me, &sh, &tab], CallOrigin::Terminal),
            ("a shell of the desktop", vec![&me, &sh, &desktop], CallOrigin::Terminal),
            ("our app", vec![&me, &app, &desktop], CallOrigin::Quiet),
            ("a tool in a terminal", vec![&me, &sh, &claude, &sh, &tab], CallOrigin::ToolService),
        ] {
            let chain: Vec<Parent> = below.into_iter().cloned().chain([None, None, top.clone()]).collect();
            let got = origin_of(&chain, true);
            if got != want { wrong.push(format!("{case}: {got:?}, not {want:?}")); }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// 0156-WIN5 S1a, the limits of it: everything else stays refused.
    #[test]
    fn win5_every_other_unreadable_process_stays_refused() {
        let p = |exe: &str, cmd: &[&str], up: u32| Some((exe.to_string(), cmd.iter().map(|c| c.to_string()).collect::<Vec<_>>(), Some(up)));
        let (me, sh, top) = (p("C:/p/cys.exe", &["cys"], 11), p("C:/Windows/System32/powershell.exe", &["powershell"], 12), p("System", &[], 0));
        let (tab, desktop) = (p("C:/x/WindowsTerminal.exe", &[], 13), p("C:/Windows/explorer.exe", &[], 14));
        let (app, cysd) = (p("C:/x/cys-app.exe", &[], 15), p("C:/x/cysd.exe", &[], 16));
        let named = p("C:/x/node.exe", &["node", "C:/Windows/explorer.exe"], 17);
        let words = Some((String::new(), vec!["explorer.exe".to_string()], Some(18)));
        let mut wrong = Vec::new();
        for (case, chain) in [
            ("a seat, unreadable above its cysd", vec![&me, &sh, &cysd, &None, &top]),
            ("a seat, unreadable between it and its cysd", vec![&me, &sh, &None, &cysd, &app, &desktop, &top]),
            ("a seat whose cysd is the unreadable one", vec![&me, &sh, &None, &app, &desktop, &top]),
            ("a cysd above a terminal", vec![&me, &sh, &tab, &None, &cysd, &top]),
            ("unreadable on both sides of a terminal", vec![&me, &None, &tab, &None, &top]),
            ("only a shell below", vec![&me, &sh, &None, &top]),
            ("the desktop only named in a word", vec![&me, &named, &None, &top]),
            ("the desktop only as a word, no program", vec![&me, &words, &None, &top]),
        ] {
            let got = origin_of(&chain.into_iter().cloned().collect::<Vec<Parent>>(), true);
            if got != CallOrigin::Unread { wrong.push(format!("{case}: {got:?}, not Unread")); }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// A Windows walk over (number, program, parent's number, start second), from process 100 up, with the walk and the end of `cys` itself: the
    /// numbers it meets (the proof of a seat asks them for a daemon) and what it says. A program "" = no user may read it.
    fn windows_walk(table: &[(u32, &str, u32, u64)], windows: bool) -> (Vec<u32>, CallOrigin) {
        use super::super::lane_fallback::{ancestry_with, own_parent};
        let row = |pid: u32| table.iter().find(|r| r.0 == pid);
        let up = |pid: u32| row(pid).and_then(|r| own_parent(Some(r.2), r.3, |p| row(p).map_or(0, |r| r.3), windows));
        let pids = ancestry_with(100, std::time::Instant::now() + std::time::Duration::from_secs(5), up).unwrap();
        let chain: Vec<Parent> = pids.iter().map(|&pid| row(pid).filter(|r| !r.1.is_empty()).map(|r| (r.1.to_string(), Vec::new(), up(pid)))).collect();
        (pids, origin_on(&chain, true, windows))
    }
    const CYS: (u32, &str, u32, u64) = (100, "C:/p/cys.exe", 90, 5000);
    const SHELL: (u32, &str, u32, u64) = (90, "C:/Windows/System32/powershell.exe", 80, 4000);
    const DESKTOP: (u32, &str, u32, u64) = (80, "C:/Windows/explorer.exe", 70, 1000);

    /// 0156-WIN5 S1a (head 731): Windows keeps the number of a parent that ended, and gives it to a new process. explorer.exe's parent always
    /// ends. The process that has its number now started later than explorer.exe: not its parent, the walk is over there.
    #[test]
    fn win5_a_parents_number_given_away_again_is_the_end_of_the_walk() {
        let mut wrong = Vec::new();
        for (case, stranger) in [
            ("a circle: the number went to a child of this shell", (70, "C:/Windows/System32/conhost.exe", 90, 4001)),
            ("a stranger that lives on", (70, "C:/x/editor.exe", 60, 1001)),
            ("a daemon that started later", (70, "C:/x/cysd.exe", 60, 3000)),
            ("a tool that started later", (70, "C:/x/claude.exe", 60, 3000)),
        ] {
            let got = windows_walk(&[CYS, SHELL, DESKTOP, stranger, (60, "C:/x/other.exe", 50, 500)], true);
            if got != (vec![100, 90, 80], CallOrigin::Terminal) { wrong.push(format!("{case}: {got:?}")); }
        }
        // five calls of our app name no daemon (start of the master, boot, skill, pack update): the app below explorer.exe speaks for them
        let app = (90, "C:/Users/x/AppData/Local/cys/cys-app.exe", 80, 4000);
        for (case, younger) in [
            ("our app, the number went to the daemon it started", (70, "C:/Users/x/AppData/Local/cys/cysd.exe", 90, 4001)),
            ("our app, a circle through another program it started", (70, "C:/Windows/System32/conhost.exe", 90, 4001)),
        ] {
            let got = windows_walk(&[CYS, app, DESKTOP, younger], true);
            if got != (vec![100, 90, 80], CallOrigin::Quiet) { wrong.push(format!("{case}: {got:?}")); }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// 0156-WIN5 S1a, the limits of it: only a start time that was read and is later proves it. Everything else is as before.
    #[test]
    fn win5_only_a_later_start_proves_a_number_given_away_again() {
        let daemon = |at: u64| (70, "C:/x/cysd.exe", 60, at);
        let mut wrong = Vec::new();
        for (case, desktop, above, windows) in [
            ("a daemon that started earlier", DESKTOP, daemon(999), true),
            ("a daemon of the same second", DESKTOP, daemon(1000), true),
            ("the daemon's start was not read", DESKTOP, daemon(0), true),
            ("Windows refused the question, sysinfo counts below zero", DESKTOP, daemon(0u64.wrapping_sub(11_644_473_600)), true),
            ("the child's start was not read", (80, "C:/Windows/explorer.exe", 70, 0), daemon(3000), true),
            ("not on a Mac: there an ended parent's number is not kept", DESKTOP, daemon(3000), false),
        ] {
            let got = windows_walk(&[CYS, SHELL, desktop, above], windows);
            if got != (vec![100, 90, 80, 70, 60], CallOrigin::Unread) { wrong.push(format!("{case}: {got:?}")); }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// Review 1, codex M3 = F4 (HEAD-RULING-S6-R1-CODEX-707): a walk that was not read whole never gives the base: a parent not read, 32 steps
    /// without reaching launchd, a last parent not read (unix); and a cysd above outranks a nearer hook. 9fdf17ba: Terminal, the base.
    #[test]
    fn a4578_s6_a_walk_not_read_whole_is_unread() {
        let p = |exe: &str, cmd: &[&str], up: u32| Some((exe.to_string(), cmd.iter().map(|c| c.to_string()).collect::<Vec<_>>(), Some(up)));
        let (me, sh, top) = (p("/x/cys", &["cys"], 11), p("/bin/sh", &["sh"], 12), p("/bin/zsh", &["-zsh"], 1));
        assert_eq!(origin_of(&[me.clone(), sh.clone(), top.clone()], true), CallOrigin::Terminal, "CONTROL: a whole walk");
        assert_eq!(origin_of(&[me.clone(), None, top.clone()], true), CallOrigin::Unread, "a parent in the middle was not read");
        let deep: Vec<Parent> = std::iter::once(me.clone()).chain((0..31).map(|i| p("/bin/sh", &["sh"], 100 + i))).collect();
        assert_eq!(origin_of(&deep, true), CallOrigin::Unread, "32 steps, launchd not reached");
        if cfg!(unix) {
            assert_eq!(origin_of(&[me.clone(), sh.clone(), None], true), CallOrigin::Unread, "the last parent was not read");
        }
        let hook = p("/bin/bash", &["bash", "/Users/x/.cys/pack/hooks/cys-hook.sh"], 13);
        let cysd = p("/Applications/cys.app/Contents/MacOS/cysd", &["cysd"], 1);
        assert_eq!(origin_of(&[me.clone(), hook.clone(), cysd], true), CallOrigin::Unread, "a hook below a cysd that was not proven");
        assert_eq!(origin_of(&[me, hook, top], false), CallOrigin::Quiet, "CONTROL: our hook outside cys");
    }

    /// HEAD 707 on F4: a person's Terminal runs below root's login (read by the kernel table, another user's: it says nothing) up to
    /// launchd: the walk is whole and routes as a Terminal. Our own process that could not be read keeps it Unread.
    #[test]
    fn a4578_s6_a_terminal_through_roots_login_is_a_terminal() {
        let p = |exe: &str, cmd: &[&str], up: u32| Some((exe.to_string(), cmd.iter().map(|c| c.to_string()).collect::<Vec<_>>(), Some(up)));
        let app = p("/System/Applications/Utilities/Terminal.app/Contents/MacOS/Terminal", &["Terminal"], 1);
        let (me, zsh) = (p("/x/cys", &["cys"], 11), p("/bin/zsh", &["-zsh"], 60));
        assert_eq!(origin_of(&[me.clone(), zsh.clone(), walk_entry(None, Some((70, true))), app.clone()], true), CallOrigin::Terminal);
        assert_eq!(origin_of(&[me, zsh, walk_entry(None, Some((70, false))), app], true), CallOrigin::Unread, "our own process, not read");
    }

    /// Review 1, codex m2 = F8: the program and all three words are looked at, each on its own. 9fdf17ba: the third word never is.
    #[test]
    fn a4578_s6_a_tool_named_only_in_the_third_word_is_seen() {
        let said = |exe: &str, cmd: &[&str]| speaks(exe, &cmd.iter().map(|c| c.to_string()).collect::<Vec<_>>());
        assert_eq!(said("/usr/bin/env", &["env", "FOO=1", "/opt/homebrew/bin/codex"]), Some(CallOrigin::ToolService), "a tool in the third word");
        assert_eq!(said("/usr/bin/env", &["env", "FOO=1", "/opt/homebrew/bin/node"]), None, "CONTROL: no tool");
    }

    /// Review 2, codex F4 (head 707, S6 r3): a parent sysinfo lists with neither a program nor a word is no evidence of what runs there: it
    /// counts as a record that was not read (the kernel table decides: another user's = read, our own = Unread). 84961c82: read, the base.
    #[test]
    fn a4578_s6_a_parent_with_no_program_and_no_words_is_unread() {
        let p = |exe: &str, cmd: &[&str], up: u32| Some((exe.to_string(), cmd.iter().map(|c| c.to_string()).collect::<Vec<_>>(), Some(up)));
        let (me, top) = (p("/x/cys", &["cys"], 11), p("/bin/zsh", &["-zsh"], 1));
        let bare = |words: Vec<String>, up: u32| Some((String::new(), words, Some(up)));
        let walk = |entry: Parent| origin_of(&[me.clone(), entry, top.clone()], true);
        assert_eq!(walk(walk_entry(None, Some((12, false)))), CallOrigin::Unread, "CONTROL: a missing record of our own");
        assert_eq!(walk(walk_entry(bare(vec![], 12), Some((12, true)))), CallOrigin::Terminal, "CONTROL: another user's, read by the table");
        assert_eq!(walk(walk_entry(bare(vec!["-zsh".into()], 12), None)), CallOrigin::Terminal, "CONTROL: words only");
        assert_eq!(walk(walk_entry(Some(("/bin/zsh".into(), vec![], Some(12))), None)), CallOrigin::Terminal, "CONTROL: a program only");
        let mut wrong = Vec::new();
        for (case, entry) in [("no program, no words, our own by the table", walk_entry(bare(vec![], 12), Some((12, false)))),
            ("no program, no words, the table not read", walk_entry(bare(vec![], 12), None)),
            ("no program, one empty word, our own by the table", walk_entry(bare(vec![String::new()], 12), Some((12, false))))] {
            let got = walk(entry);
            if got != CallOrigin::Unread { wrong.push(format!("{case}: {got:?}, not Unread")); }
        }
        if cfg!(unix) {
            let got = origin_of(&[me.clone(), p("/bin/sh", &["sh"], 12), walk_entry(bare(vec![], 1), Some((1, false)))], true);
            if got != CallOrigin::Unread { wrong.push(format!("the last parent, no program, no words, our own (codex's cysd): {got:?}, not Unread")); }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// Review 2, codex F8 (head 707, S6 r3): our hook is a word that IS <..>/.cys/<pack | pack-dept-NAME>/hooks/<file>, by its path components
    /// (pack.rs lane_pack_for_socket, dept_scope_of); a look-alike folder says nothing and the Codex service above it decides. 84961c82: any
    /// word holding "/.cys/pack" and "/hooks/" is ours.
    #[test]
    fn a4578_s6_a_hook_look_alike_is_not_ours() {
        let p = |exe: &str, cmd: &[&str], up: u32| Some((exe.to_string(), cmd.iter().map(|c| c.to_string()).collect::<Vec<_>>(), Some(up)));
        let (me, codex) = (p("/x/cys", &["cys"], 11), p("/opt/homebrew/bin/codex", &["codex"], 1));
        let below_codex = |w: &str| origin_of(&[me.clone(), p("/bin/bash", &["bash", w], 12), codex.clone()], false);
        assert_eq!(below_codex("/Users/x/.cys/pack-dept-dept-5/hooks/job.sh"), CallOrigin::Quiet, "CONTROL: our hook below codex");
        assert_eq!(origin_of(&[me.clone(), p("/bin/sh", &["sh"], 12), codex.clone()], false), CallOrigin::ToolService, "CONTROL: a tool chain");
        let mut wrong = Vec::new();
        for dir in ["/Users/x/.cys/pack-backup/hooks", "/Users/x/.cys/pack-dept-/hooks", "/Users/x/.cys/packs/hooks", "/Users/x/.cys/pack/sub/hooks"] {
            let script = format!("{dir}/job.sh");
            if let Some(o) = speaks("/bin/bash", &["bash".to_string(), script.clone()]) { wrong.push(format!("{script}: {o:?}, not None")); }
            let got = below_codex(&script);
            if got != CallOrigin::ToolService { wrong.push(format!("{script} below codex: {got:?}, not ToolService")); }
        }
        if let Some(o) = speaks("/bin/bash", &["bash".to_string(), "--rcfile=/Users/x/.cys/pack/hooks/job.sh".into()]) {
            wrong.push(format!("an option naming a hook path: {o:?}, not None"));
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}
