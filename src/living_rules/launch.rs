//! R3: the living rules of a pack for one seat, as the program and the daemon start it. None everywhere = the old start text.
use super::{delivers, for_delivery, give, Files};
use crate::{overrides, pack as packs};
use std::path::Path;

pub fn lane(pack: &Path) -> &'static str {
    if packs::dept_scope_of(pack).is_some() { "department" } else { "base" }
}
/// The set that is on. None = off, not switched on yet, or no whole set anywhere: the start stays the old one.
pub fn set(pack: &Path) -> Option<Files> {
    if !delivers(pack) {
        return None;
    }
    // a publication in between changes the version: the second reading sees the new one whole
    for_delivery(pack).or_else(|_| for_delivery(pack)).map_err(|e| eprintln!("[rules] the old start text stays: {e}")).ok()
}
/// The user's own file beside the rules, read as the launch has always read it; the safety core keeps the last word.
pub fn own(role: &str) -> String {
    let Some(rule) = packs::role_directive_path(role) else { return String::new() };
    let name = format!("{}.local.md", rule.file_stem().and_then(|s| s.to_str()).unwrap_or(""));
    let Ok(raw) = std::fs::read_to_string(packs::local_dir().join("directives").join(name)) else { return String::new() };
    let (clean, warnings) = overrides::sanitize_local_directive(&raw);
    warnings.iter().for_each(|w| eprintln!("[directive] ⚠ {w}"));
    if clean.trim().is_empty() { String::new() } else { format!("{}\n{}", clean.trim_end(), overrides::SAFETY_CORE_REASSERT) }
}
/// The whole set as one text, for the launch of a seat that no hook of ours has served. None = the old launch text.
pub fn launch_text(role: &str, pack: &Path) -> Option<String> {
    let files = set(pack)?;
    give::whole(&files, role, lane(pack), &own(role)).map_err(|e| eprintln!("[rules] the old launch text stays: {e}")).ok()
}
/// The same for a login folder that carries our part hooks: they bring the set, the text only says so.
pub fn launch_text_for(role: &str, pack: &Path, login: &Path) -> Option<String> {
    let text = launch_text(role, pack)?;
    let rows = std::fs::read_to_string(login.join("settings.json")).unwrap_or_default();
    let all = (1..=give::HOOKS).all(|n| rows.contains(&format!("rules-{n}.sh")));
    Some(if all { give::HOOKS_BRING.into() } else { text })
}

#[cfg(test)]
mod tests {
    use super::*;
    use give::END;

    /// A login folder with our four part hooks gets one line instead of the set; one without them gets the set.
    #[test]
    fn l1_a_login_with_our_hooks_gets_the_set_once() {
        let dir = std::env::temp_dir().join(format!("launch-l1-{}", std::process::id()));
        let pack = dir.join("pack");
        let _one = crate::pack::PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _env = crate::pack::EnvGuard::set("CYS_PACK_DIR", &pack);
        for (rel, text) in crate::pack::PACK_ALL.iter().filter(|(p, _)| crate::living_rules::is_rule(p)) {
            let p = pack.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        std::fs::write(pack.join(".living-rules"), "on").unwrap();
        std::fs::write(pack.join(".pack-version"), "0.15.6").unwrap();
        crate::living_rules::activation::after_install(&pack, "0.15.6");
        let rows = |n: usize| (1..=n).map(|i| format!("sh rules-{i}.sh ")).collect::<String>();
        std::fs::write(dir.join("settings.json"), rows(3)).unwrap();
        let text = launch_text_for("worker", &pack, &dir).unwrap();
        assert!(text.starts_with("■ RULES 1/") && text.trim_end().ends_with(END), "three of four hooks bring only a part");
        std::fs::write(dir.join("settings.json"), rows(4)).unwrap();
        let text = launch_text_for("worker", &pack, &dir).unwrap();
        assert!(text.len() < 200 && text.contains("■ RULES"), "{text}");
        std::fs::write(pack.join(".living-rules"), "off").unwrap();
        assert_eq!(launch_text_for("worker", &pack, &dir), None, "off: the old text");
    }
}
