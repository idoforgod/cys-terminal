//! The ONE platform switch of the repair feature (C12 O-C12-1 · RULINGS B9). Every track calls
//! these four functions and never `cfg!(windows)` directly. Compile-time values plus one constant —
//! no environment variable is read (no agent can flip the switch).

/// How a live pack file is replaced (C2 / C12 12.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApplyForm {
    /// macOS: atomic exchange (rule one).
    Exchange,
    /// Windows: deposit the live file into the vault first, then place without replace.
    DepositFirst,
    /// Any other target (interpretation in O-C12-1).
    Unsupported,
}

/// Whether boot-critical / protection-related repairs (the final-approval channel) are available.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BootCriticalGate {
    Enabled,
    /// Not available; the reason is told to the user (C12 12.2).
    Pending(&'static str),
}

/// What the hourly unapproved-change sweep (M10) does with a failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum M10Mode {
    Revert,
    ReportOnly,
}

/// RULINGS B9: macOS `boot_critical_enabled()` = Enabled because design §8-6 item 1 was measured
/// PASS on every daemon launch path (impl/measure/Ma-helper-auth-prompt.md). Items 2–4 and the
/// Developer-ID-signed helper are measured again at the release gate; if that fails this constant is
/// changed to `false` by a code change (→ `Pending`) and the fallback order of design §4-7 applies.
pub const MAC_HELPER_RELEASE_GATE_PASSED: bool = true;

const PENDING_MAC_RELEASE_GATE: &str =
    "맥 사용자 확인 도우미가 릴리스 관문 검증을 통과하지 못해 기동 필수 파일 수리는 보류됩니다";
const PENDING_WINDOWS: &str = WINDOWS_REPAIR_TRUTH_KO;
const PENDING_OTHER: &str = "이 운영체제에서는 기동 필수 파일 수리를 지원하지 않습니다";

/// A5795 (CEO A5795, head 712): THE one Windows sentence of the 'fix it' path - the three facts (ordinary
/// repairs work; a protected repair is prepared and reviewed but not yet approved on Windows; nothing is
/// lost) and the way back that exists (`cys pack-heal`, shipped files). A macro so a `const` in the
/// binaries can `concat!` it; every Windows text of the repair feature carries it.
#[macro_export]
macro_rules! windows_repair_truth_ko {
    () => {
        concat!($crate::windows_repair_truth_facts_ko!(), " 출시본 파일을 출시 때의 글로 되돌리려면: cys pack-heal <파일>")
    };
}

/// The three facts alone - for the texts whose way back is not `cys pack-heal`.
#[macro_export]
macro_rules! windows_repair_truth_facts_ko {
    () => {
        "윈도우에서는 일반 수리는 그대로 됩니다. 기동 필수·보호장치 파일의 수리는 준비하고 검토까지 할 수 있지만, 최종 승인은 아직 윈도우에서 받을 수 없습니다. 잃는 것은 없습니다 — 지금 파일은 바뀌지 않고, 준비한 후보는 수리 기록에 남습니다."
    };
}

/// [`windows_repair_truth_ko!`] as a value.
pub const WINDOWS_REPAIR_TRUTH_KO: &str = crate::windows_repair_truth_ko!();

/// [`windows_repair_truth_facts_ko!`] as a value.
pub const WINDOWS_REPAIR_TRUTH_FACTS_KO: &str = crate::windows_repair_truth_facts_ko!();

/// A5795: is the host Windows? (the text form of the repair feature; same switch as [`table`]).
pub fn on_windows() -> bool {
    HOST == HostOs::Windows
}

/// A5795: the Windows sentence, naming `file` in its way back when one is known. `cys pack-heal` takes
/// system-owned files only; a user-owned one (`agents.json`) goes back through the shipped text that waits beside it.
pub fn windows_repair_truth(file: Option<&str>) -> String {
    match file {
        Some(f) if crate::pack::ownership_name(f) != "system" => {
            format!("{WINDOWS_REPAIR_TRUTH_FACTS_KO} 새 출시본이 {f}.new 로 와 있으면 그것으로 바꾸는 길: cys pack-merge --file {f} --take-new")
        }
        Some(f) => WINDOWS_REPAIR_TRUTH_KO.replace("<파일>", f),
        None => WINDOWS_REPAIR_TRUTH_KO.to_string(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HostOs {
    MacOs,
    Windows,
    Other,
}

const HOST: HostOs = if cfg!(target_os = "macos") {
    HostOs::MacOs
} else if cfg!(windows) {
    HostOs::Windows
} else {
    HostOs::Other
};

/// The B9 table, one row per OS (pure; the four public functions read the host's row).
fn table(os: HostOs) -> (ApplyForm, bool, BootCriticalGate, M10Mode) {
    match os {
        HostOs::MacOs => (
            ApplyForm::Exchange,
            true,
            if MAC_HELPER_RELEASE_GATE_PASSED {
                BootCriticalGate::Enabled
            } else {
                BootCriticalGate::Pending(PENDING_MAC_RELEASE_GATE)
            },
            M10Mode::Revert,
        ),
        HostOs::Windows => (
            ApplyForm::DepositFirst,
            false,
            BootCriticalGate::Pending(PENDING_WINDOWS),
            M10Mode::ReportOnly,
        ),
        HostOs::Other => (
            ApplyForm::Unsupported,
            false,
            BootCriticalGate::Pending(PENDING_OTHER),
            M10Mode::ReportOnly,
        ),
    }
}

pub fn apply_form() -> ApplyForm {
    table(HOST).0
}

pub fn auto_revert_enabled() -> bool {
    table(HOST).1
}

pub fn boot_critical_enabled() -> BootCriticalGate {
    table(HOST).2
}

/// 0.15.2 ADD-WINREPAIR W3 — is the boot-critical approval held where this daemon runs (`windows` =
/// its platform form)? Windows always: its owner check is not measured.
pub fn boot_critical_held(windows: bool) -> bool {
    windows || boot_critical_enabled() != BootCriticalGate::Enabled
}

pub fn m10_mode() -> M10Mode {
    table(HOST).3
}

/// A5795 (tests of the lib): what a Windows text of the 'fix it' path lacks - each missing fact, then
/// each internal label it shows. Empty = the text says what CEO A5795 asks.
#[cfg(test)]
pub(crate) fn a5795_gaps(text: &str) -> Vec<String> {
    let mut v: Vec<String> = A5795_FACTS
        .iter()
        .filter(|f| !text.contains(**f))
        .map(|f| format!("missing {f}"))
        .collect();
    v.extend(A5795_LABELS.iter().filter(|l| text.contains(**l)).map(|l| format!("internal label {l}")));
    v
}

/// A5795: the facts every Windows text says, in order (the test's expectation, not the product's).
#[cfg(test)]
pub(crate) const A5795_FACTS: &[&str] = &[
    "일반 수리는 그대로 됩니다",
    "준비하고 검토까지 할 수 있지만",
    "최종 승인은 아직 윈도우에서 받을 수 없습니다",
    "잃는 것은 없습니다",
    "cys pack-heal",
];
/// A5795: words a user cannot know (head 712: no P12, M10, "1차 출시").
#[cfg(test)]
pub(crate) const A5795_LABELS: &[&str] = &["P12", "M10", "1차 출시"];

/// A5795 (tests): asserts a Windows text has no gap, naming the site.
#[cfg(test)]
pub(crate) fn a5795_assert_says_the_facts(site: &str, text: &str) {
    if let Some(first) = a5795_gaps(text).first() {
        panic!("a5795 {site}: {first} - text: {text}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A5795 A1: the one Windows sentence says the three facts in order and ends with the way back, naming
    /// the file when one is known.
    #[test]
    fn a5795_a1_sentence_says_the_three_facts_and_the_way_back() {
        a5795_assert_says_the_facts("sentence", WINDOWS_REPAIR_TRUTH_KO);
        let at: Vec<usize> = A5795_FACTS.iter().filter_map(|f| WINDOWS_REPAIR_TRUTH_KO.find(f)).collect();
        assert!(at.len() == A5795_FACTS.len() && at.windows(2).all(|w| w[0] < w[1]), "the order of the facts: {at:?}");
        assert!(windows_repair_truth(None).ends_with("cys pack-heal <파일>"), "{}", windows_repair_truth(None));
        let named = windows_repair_truth(Some("hooks/guard.sh"));
        assert!(named.ends_with("cys pack-heal hooks/guard.sh") && !named.contains("<파일>"), "{named}");
    }

    /// A5795 A1b: `cys pack-heal` refuses a user-owned file (agents.json is on the boot-critical list): its way
    /// back is the waiting shipped text, never `pack-heal`.
    #[test]
    fn a5795_a1_user_owned_file_has_its_own_way_back() {
        assert_eq!(crate::pack::ownership_name("agents.json"), "user");
        let t = windows_repair_truth(Some("agents.json"));
        assert!(!t.contains("cys pack-heal agents.json"), "a5795 A1b: names cys pack-heal agents.json, which pack-heal refuses - text: {t}");
        assert!(a5795_gaps(&t).iter().all(|g| g == "missing cys pack-heal"), "{t}");
        assert!(t.contains("cys pack-merge --file agents.json --take-new"), "{t}");
    }

    /// A5795 A1: the Windows gate (the text `submit` shows) is that sentence; the other rows are unchanged.
    #[test]
    fn a5795_a1_windows_gate_is_the_sentence_mac_row_unchanged() {
        assert_eq!(table(HostOs::MacOs).2, BootCriticalGate::Enabled);
        assert_eq!(
            table(HostOs::Other).2,
            BootCriticalGate::Pending("이 운영체제에서는 기동 필수 파일 수리를 지원하지 않습니다")
        );
        assert!(
            table(HostOs::Windows).2 == BootCriticalGate::Pending(WINDOWS_REPAIR_TRUTH_KO),
            "a5795 A1: the Windows gate is not the sentence"
        );
    }

    /// B9 values per OS; the public functions return the host's row; no environment variable
    /// changes any value (behaviourally, and no env read exists in the production source).
    #[test]
    fn b9_values() {
        assert_eq!(
            table(HostOs::MacOs),
            (
                ApplyForm::Exchange,
                true,
                BootCriticalGate::Enabled,
                M10Mode::Revert
            )
        );
        let (form, revert, gate, m10) = table(HostOs::Windows);
        assert_eq!(
            (form, revert, m10),
            (ApplyForm::DepositFirst, false, M10Mode::ReportOnly)
        );
        assert!(matches!(gate, BootCriticalGate::Pending(r) if !r.is_empty()));
        let (form, revert, gate, m10) = table(HostOs::Other);
        assert_eq!(
            (form, revert, m10),
            (ApplyForm::Unsupported, false, M10Mode::ReportOnly)
        );
        assert!(matches!(gate, BootCriticalGate::Pending(r) if !r.is_empty()));

        let host = if cfg!(target_os = "macos") {
            HostOs::MacOs
        } else if cfg!(windows) {
            HostOs::Windows
        } else {
            HostOs::Other
        };
        let now = || {
            (
                apply_form(),
                auto_revert_enabled(),
                boot_critical_enabled(),
                m10_mode(),
            )
        };
        assert_eq!(now(), table(host));
        if cfg!(target_os = "macos") {
            assert_eq!(
                now(),
                (
                    ApplyForm::Exchange,
                    true,
                    BootCriticalGate::Enabled,
                    M10Mode::Revert
                )
            );
        }
        if cfg!(windows) {
            assert_eq!(
                (apply_form(), auto_revert_enabled(), m10_mode()),
                (ApplyForm::DepositFirst, false, M10Mode::ReportOnly)
            );
            assert!(matches!(
                boot_critical_enabled(),
                BootCriticalGate::Pending(_)
            ));
        }

        // Behaviour: plausible knob names change nothing.
        let before = now();
        {
            let _lock = crate::pack::PACK_ENV_LOCK
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let _g: Vec<crate::pack::EnvGuard> = [
                "CYS_REPAIR_PLATFORM",
                "CYS_REPAIR_APPLY_FORM",
                "CYS_REPAIR_AUTO_REVERT",
                "CYS_REPAIR_BOOT_CRITICAL",
                "CYS_REPAIR_M10_MODE",
                "CYS_REPAIR",
            ]
            .iter()
            .map(|k| crate::pack::EnvGuard::set(k, "windows"))
            .collect();
            assert_eq!(
                now(),
                before,
                "an environment variable changed the platform switch"
            );
        }
        // Structure: the production part of this file reads no environment at all.
        let src = include_str!("platform.rs");
        let prod = &src[..src.find("#[cfg(test)]").expect("test module boundary")];
        for needle in ["env::", "env_compat", "var_os", "option_env!", "env!("] {
            assert!(
                !prod.contains(needle),
                "platform.rs production code reads the environment ({needle})"
            );
        }
    }
}
