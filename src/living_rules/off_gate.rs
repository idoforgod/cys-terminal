//! A7372-1, rulings D2 and D6: the owner alone switches the rules off. Below an agent it takes the line he typed (the daemon knows it); in
//! his own terminal it always works, also without the daemon. This keeps a seat from doing it on its own account; a program of the same
//! user that sets out to get round it can still write the file.
use std::sync::OnceLock;

/// What a seat is told, and through it he.
pub const HOW: &str = "규칙은 주인만 끌 수 있습니다. 끄려면 주인이 자비스에게 '규칙 끄기'라고 직접 쳐서 말하거나, 자비스 밖의 터미널에서 `cys rules off` 를 직접 실행해 주세요.";

/// The leave to write "off". Only [`pass`] makes one and the writer of the switch takes nothing else, so no road leads round the question.
/// One command asks once: the same leave stands for every pack that it brings back.
#[derive(Debug, Clone, Copy)]
pub(super) struct Pass(());

type Ask = fn() -> Result<(), String>;
static ASK: OnceLock<Ask> = OnceLock::new();

/// How this program asks the daemon for his line. One that never says so gets no leave below an agent.
pub fn ask_with(ask: Ask) {
    let _ = ASK.set(ask);
}

/// To be called last, when nothing else can refuse any more: his line is good for one time.
pub(super) fn pass() -> Result<Pass, String> {
    let in_unit_tests: Option<Ask> = if cfg!(test) { Some(|| Ok(())) } else { None };
    decide(std::process::id(), look, ASK.get().copied().or(in_unit_tests))
}

/// Does he do this himself, in a terminal outside Javis?
pub(super) fn in_his_terminal() -> bool {
    !below_an_agent(std::process::id(), look)
}

fn decide(pid: u32, look: impl Fn(u32) -> Option<(u32, String)>, ask: Option<Ask>) -> Result<Pass, String> {
    if below_an_agent(pid, look) {
        ask.ok_or(HOW)?()?;
    }
    Ok(Pass(()))
}

/// Is this program, or one above it, the daemon or an agent? The daemon itself counts: it acts for whoever asked it. What cannot be read
/// counts too. `look` = a process's parent and its names.
fn below_an_agent(mut pid: u32, look: impl Fn(u32) -> Option<(u32, String)>) -> bool {
    for _ in 0..64 {
        let Some((parent, names)) = look(pid) else { return true };
        let agent = |n: &str| ["cysd", "claude", "codex", "agy", "gemini", "grok"].contains(&n.trim_end_matches(".exe"));
        if names.to_lowercase().split(['/', '\\', '\n']).any(agent) {
            return true;
        }
        if parent <= 1 || parent == pid {
            return false;
        }
        pid = parent;
    }
    true
}

/// The short form is given for every process; the long one is refused for root's `login`, which stands above the shell of his terminal.
#[cfg(target_os = "macos")]
fn look(pid: u32) -> Option<(u32, String)> {
    const PROC_PIDT_SHORTBSDINFO: libc::c_int = 13;
    let pid = libc::c_int::try_from(pid).ok()?;
    let mut info = [0u8; 64]; // struct proc_bsdshortinfo: pid, parent, group, state (4 bytes each), then the name in 16
    let size = info.len() as libc::c_int;
    // SAFETY: the kernel writes at most `size` bytes into the buffer of that size.
    if unsafe { libc::proc_pidinfo(pid, PROC_PIDT_SHORTBSDINFO, 0, info.as_mut_ptr().cast(), size) } != size {
        return None;
    }
    let parent = u32::from_ne_bytes(info[4..8].try_into().ok()?);
    let name = info[16..32].split(|b| *b == 0).next().map(|n| String::from_utf8_lossy(n).into_owned())?;
    let mut path = vec![0u8; 4096];
    // SAFETY: as above. No path (the file was replaced while it runs) is no fault: the name stands.
    let n = unsafe { libc::proc_pidpath(pid, path.as_mut_ptr().cast(), path.len() as u32) };
    path.truncate(usize::try_from(n).unwrap_or(0));
    Some((parent, format!("{name}\n{}", String::from_utf8_lossy(&path))))
}

/// One step up in a table that says of a process its parent, its start second and its name: the parent (0 = none) and the name. Windows
/// keeps the number of a parent that ended and gives it to a new process: who has it now and started later than the child is a stranger,
/// the chain ends there. A start that was not read proves nothing and the walk goes on. The same rule as `own_parent` of cys/lane_fallback.rs.
#[cfg(any(test, not(target_os = "macos")))]
fn one_up(pid: u32, windows: bool, row: impl Fn(u32) -> Option<(Option<u32>, u64, String)>) -> (u32, String) {
    let Some((up, start, name)) = row(pid) else { return (0, String::new()) };
    let above = up.filter(|_| windows && start != 0).and_then(&row).map_or(0, |r| r.1);
    let stranger = above > start && above < 4_102_444_800; // the year 2100: beyond it Windows had refused the question
    (up.filter(|_| !stranger).unwrap_or(0), name)
}

/// A parent that has ended is not in the table: the chain ends there.
#[cfg(not(target_os = "macos"))]
fn look(pid: u32) -> Option<(u32, String)> {
    let mut all = sysinfo::System::new();
    all.refresh_processes_specifics(sysinfo::ProcessesToUpdate::All, true, sysinfo::ProcessRefreshKind::nothing());
    if all.process(sysinfo::Pid::from_u32(std::process::id())).is_none() {
        return None; // the table cannot be read
    }
    Some(one_up(pid, cfg!(windows), |pid| {
        let p = all.process(sysinfo::Pid::from_u32(pid))?;
        Some((p.parent().map(|up| up.as_u32()), p.start_time(), p.name().to_string_lossy().into_owned()))
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const YES: Ask = || Ok(());
    const NO: Ask = || Err("no line of his".into());

    /// 9 = this program, then its parents.
    fn chain(names: &'static [&'static str]) -> impl Fn(u32) -> Option<(u32, String)> {
        move |pid| {
            let at = 9 - pid as usize;
            names.get(at).map(|n| (if at + 1 == names.len() { 1 } else { pid - 1 }, n.to_string()))
        }
    }

    #[test]
    fn r7_below_an_agent_it_takes_his_line() {
        let below: [&[&str]; 5] = [
            &["cys", "zsh", "claude", "zsh", "cysd"],
            &["cys", "zsh", "2.1.3\n/Users/x/.local/share/claude/versions/2.1.3", "login", "Terminal"],
            &["cys.exe", "codex.exe", "powershell.exe"],
            &["cys", "zsh", "cysd"],
            &["cysd"],
        ];
        for names in below {
            assert!(decide(9, chain(names), Some(YES)).is_ok(), "{names:?}");
            assert_eq!(decide(9, chain(names), Some(NO)).unwrap_err(), "no line of his", "{names:?}");
            assert!(decide(9, chain(names), None).unwrap_err().contains("규칙 끄기"), "{names:?}");
        }
    }

    #[test]
    fn r7_in_his_own_terminal_nobody_is_asked() {
        for names in [&["cys", "zsh", "login", "Terminal"][..], &["cys.exe", "powershell.exe"], &["cys", "cysjavis-shell", "claude-notes"]] {
            assert!(decide(9, chain(names), Some(NO)).is_ok(), "{names:?}");
        }
    }

    #[test]
    fn r7_parents_that_cannot_be_read_count_as_an_agent() {
        let torn = |pid: u32| (pid > 7).then(|| (pid - 1, "zsh".to_string()));
        assert!(decide(9, torn, Some(NO)).is_err());
        assert!(decide(9, |pid| Some((pid + 1, "zsh".to_string())), Some(NO)).is_err(), "a chain without an end");
    }

    /// May he switch off? `above` = what stands over cys.exe and its shell: number, parent's number, start second, name.
    fn off_below(above: &[(u32, u32, u64, &str)], windows: bool) -> bool {
        let rows = [&[(100, 90, 5000, "cys.exe"), (90, 80, 4000, "powershell.exe")][..], above].concat();
        let row = |pid: u32| rows.iter().find(|r| r.0 == pid).map(|r| (Some(r.1), r.2, r.3.to_string()));
        decide(100, |pid| Some(one_up(pid, windows, row)), Some(NO)).is_ok()
    }
    const DESKTOP: (u32, u32, u64, &str) = (80, 70, 1000, "explorer.exe");

    /// explorer.exe's parent always ends, and Windows gives its number (70) to a new process. (`cys rules off` was refused once at GitHub in a
    /// shell without any agent, 12-24, SW: that it came from this is inferred, nothing had printed the chain.)
    #[test]
    fn win_a_parents_number_given_away_again_does_not_take_the_switch_from_him() {
        for (case, above) in [
            ("nobody has the number", vec![DESKTOP]),
            ("a daemon has it", vec![DESKTOP, (70, 60, 3000, "cysd.exe")]),
            ("a child of a daemon has it", vec![DESKTOP, (70, 60, 3000, "python3.exe"), (60, 1, 2000, "cysd.exe")]),
            ("a program that he started has it: a circle", vec![DESKTOP, (70, 90, 4001, "conhost.exe")]),
            ("his own shell has it: a circle", vec![(80, 90, 1000, "explorer.exe")]),
            ("a stranger has it", vec![DESKTOP, (70, 1, 3000, "editor.exe")]),
        ] {
            assert!(off_below(&above, true), "{case}");
        }
    }

    /// Only a start that was read and is later proves it. Without that proof the walk goes on, and below an agent it stays closed.
    #[test]
    fn win_a_start_that_was_not_read_opens_nothing_for_a_seat() {
        let refused = 0u64.wrapping_sub(11_644_473_600); // sysinfo when Windows refuses the question
        for (case, above, windows) in [
            ("a seat", vec![(80, 70, 1000, "claude.exe")], true),
            ("a seat of the same second", vec![(80, 70, 4000, "claude.exe")], true),
            ("the agent's start was not read", vec![(80, 70, 0, "claude.exe")], true),
            ("Windows refused the agent's start", vec![(80, 70, refused, "claude.exe")], true),
            ("the start below the agent was not read", vec![(80, 70, 0, "node.exe"), (70, 60, 3000, "claude.exe")], true),
            ("a circle, and its start was not read", vec![DESKTOP, (70, 90, 0, "conhost.exe")], true),
            ("not Windows: there a parent's number is not kept", vec![DESKTOP, (70, 60, 3000, "cysd")], false),
        ] {
            assert!(!off_below(&above, windows), "{case}");
        }
    }

    /// An agent that ended while its child lives: (what became of its number, table, 0.15.6 before this rule, now). Where the number is free he was
    /// always let through; the number alone, given to a new process, no longer changes that. An agent that lives stays above its child.
    #[test]
    fn win_an_agent_that_ended_answers_the_same_whoever_has_its_number() {
        const SHELL: (u32, u32, u64, &str) = (80, 70, 1000, "bash.exe"); // 70 was claude.exe
        for (case, above, before, now) in [
            ("free", vec![SHELL], true, true),
            ("a stranger", vec![SHELL, (70, 60, 3000, "editor.exe"), (60, 1, 500, "explorer.exe")], true, true),
            ("a stranger below a daemon", vec![SHELL, (70, 60, 3000, "python3.exe"), (60, 1, 500, "cysd.exe")], false, true),
            ("a daemon", vec![SHELL, (70, 1, 3000, "cysd.exe")], false, true),
            ("another agent", vec![SHELL, (70, 1, 3000, "claude.exe")], false, true),
            ("a circle", vec![SHELL, (70, 90, 4001, "conhost.exe")], false, true),
            ("not ended: it lives", vec![SHELL, (70, 60, 900, "claude.exe"), (60, 1, 500, "cysd.exe")], false, false),
            ("not ended, begun in the same second", vec![SHELL, (70, 60, 1000, "claude.exe")], false, false),
            ("ended, but a daemon lives further up", vec![(80, 70, 1000, "bash.exe"), (70, 60, 900, "node.exe"), (60, 1, 500, "cysd.exe")], false, false),
        ] {
            assert_eq!((off_below(&above, false), off_below(&above, true)), (before, now), "{case}");
        }
    }

    /// The real table: this test's own chain has an end, whoever runs it.
    #[test]
    fn r7_the_chain_of_this_process_can_be_read_to_its_end() {
        let mut pid = std::process::id();
        for _ in 0..64 {
            let (parent, _) = look(pid).unwrap_or_else(|| panic!("process {pid} cannot be read"));
            if parent <= 1 {
                return;
            }
            pid = parent;
        }
        panic!("no end after 64 parents");
    }

    /// Ruling D6: the switch has one writer, `activation::set_word`; that it takes a [`Pass`] for "off" the compiler sees to.
    #[test]
    fn r7_nobody_else_writes_the_switch() {
        fn walk(dir: &std::path::Path, out: &mut Vec<String>) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                let name = p.to_string_lossy().replace('\\', "/");
                if p.is_dir() {
                    walk(&p, out);
                } else if name.ends_with(".rs") && !name.contains("test") {
                    let text = std::fs::read_to_string(&p).unwrap();
                    let product = text.split("#[cfg(test)]\nmod ").next().unwrap();
                    if product.contains("\".living-rules\"") || product.contains("join(\"living-rules\")") {
                        out.push(name);
                    }
                }
            }
        }
        let (root, mut found) = (std::path::Path::new(env!("CARGO_MANIFEST_DIR")), Vec::new());
        walk(&root.join("src"), &mut found);
        walk(&root.join("src-tauri/src"), &mut found);
        found.retain(|f| !f.ends_with("src/living_rules/activation.rs"));
        assert!(found.is_empty(), "these files name the switch themselves: {found:?}");
    }
}
