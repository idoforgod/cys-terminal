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

/// A parent that has ended is not in the table: the chain ends there.
#[cfg(not(target_os = "macos"))]
fn look(pid: u32) -> Option<(u32, String)> {
    let mut all = sysinfo::System::new();
    all.refresh_processes_specifics(sysinfo::ProcessesToUpdate::All, true, sysinfo::ProcessRefreshKind::nothing());
    if all.process(sysinfo::Pid::from_u32(std::process::id())).is_none() {
        return None; // the table cannot be read
    }
    Some(all.process(sysinfo::Pid::from_u32(pid)).map_or((0, String::new()), |p| {
        (p.parent().map_or(0, |up| up.as_u32()), p.name().to_string_lossy().into_owned())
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
