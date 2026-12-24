// Regenerate from the repository root with this file's standalone Rust binary.
// A department is named like pack::dept_scope_of, including a nonempty suffix.
const REPORT: &str = "owner-progress-gate-5min";
const BASE_ONLY: &[&str] = &[
    REPORT,
    "fleet-adoption-cost-digest",
    "fleet-digest",
    "learn-ttl-audit",
    "content-channel-health-watch",
];

pub fn table() -> String {
    let exempt = if BASE_ONLY.contains(&REPORT) {
        "pack-dept-"
    } else {
        ""
    };
    format!("{{\n  \"owner_only\": {BASE_ONLY:?},\n  \"c16_exempt_prefix\": \"{exempt}\"\n}}\n")
}

#[cfg(not(test))]
fn main() -> std::io::Result<()> {
    std::fs::write("cysjavis-pack/bin/schedule_ownership.json", table())
}
