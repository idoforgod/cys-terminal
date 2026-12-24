// One basename policy for the normal and fallback hook readers. It is embedded
// at release time, so guarding a file does not require a live daemon.
pub const ABSOLUTE_RULE_NAME: &str = "^absolute_rules[^/]*[.]md[. ]*(:.*)?$";

pub fn assignment() -> String {
    format!("export GUARD_ABSOLUTE_RULE_NAME='{ABSOLUTE_RULE_NAME}'")
}

#[cfg(not(test))]
fn main() {
    println!("{}", assignment());
}
