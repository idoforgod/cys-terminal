//! R3: what the launch types. On scratch packs, no daemon.
use super::*;
use cys::living_rules::{activation, give};

/// the launch texts of `role` on a pack with the shipped rules, switched on or off
fn texts(name: &str, role: &str, on: bool) -> (String, String) {
    let _env = tests::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let td = std::env::temp_dir().join(format!("cys-r3give-{name}-{}", std::process::id()));
    for (rel, text) in cys::pack::PACK_ALL {
        let p = td.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    std::fs::create_dir_all(td.join("memory")).unwrap();
    std::fs::write(td.join("memory/MEMORY.md"), "- MEMORY-MARK\n").unwrap();
    std::fs::write(td.join(".living-rules"), if on { "on" } else { "off" }).unwrap();
    std::fs::write(td.join(".pack-version"), env!("CARGO_PKG_VERSION")).unwrap();
    activation::after_install(&td, env!("CARGO_PKG_VERSION"));
    let saved = std::env::var(cys::pack::ENV_PACK_DIR).ok();
    std::env::set_var(cys::pack::ENV_PACK_DIR, &td);
    let both = (compose_directive(role), boot_directive_for(role, true, None));
    assert_eq!(rules_give::running_seats_keep_theirs(), on, "an update types into running seats only while the living rules are off");
    match saved {
        Some(v) => std::env::set_var(cys::pack::ENV_PACK_DIR, v),
        None => std::env::remove_var(cys::pack::ENV_PACK_DIR),
    }
    (both.0.expect("a launch text"), both.1.expect("a resume text"))
}

/// A seat without our hooks gets the whole set with the launch: every part once, then what is no rule. With the hooks' word the rules fall
/// out of that text and the rest stays.
#[test]
fn r3_the_launch_text_holds_the_living_set_once() {
    for role in ["worker-2", "master", "reviewer-codex", "overseer"] {
        let (fresh, resumed) = texts(&format!("on-{role}"), role, true);
        for text in [&fresh, &resumed] {
            assert_eq!(text.matches(give::END).count(), 1, "{role}: the end of the rules");
            assert!(text.contains(&format!(" · {role} · ")), "{role}: the parts name the seat");
            let rest = give::without(text);
            assert!(!rest.contains("■ RULES ") && !rest.contains(give::END), "{role}: {rest}");
        }
        assert!(give::without(&fresh).contains("MEMORY-MARK") && !fresh.contains("■ soul.md"), "{role}");
        assert!(give::without(&resumed).starts_with("[RESUME]"), "{role}");
        assert!(resumed.chars().count() < fresh.chars().count(), "{role}");
    }
}

/// Guard: switched off, the launch types what it typed before.
#[test]
fn r3_switched_off_the_launch_text_is_the_old_one() {
    let (fresh, resumed) = texts("off", "worker", false);
    assert!(fresh.contains("■ soul.md") && fresh.contains("MEMORY-MARK") && !fresh.contains("■ RULES 1/"));
    assert!(resumed.starts_with("[RESUME]") && !resumed.contains("■ RULES 1/"));
    assert_eq!(give::without(&fresh), fresh, "a text without living rules stays as it is");
}
