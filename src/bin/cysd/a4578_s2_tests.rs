//! A4578 S2, the daemon's half (HEAD-RULING-S2-DESIGN-697.md, c51e1fb1): the saved record says which window held the role. Worker-5 703.
#![cfg(all(test, unix))]
use crate::a4578_a5_tests::{daemon_in, pane, scratch};
use serde_json::Value;

/// Row 2. Two windows carry one role (a later claim moves the role, the older window keeps the name on its label): both stand in the record and
/// exactly the window that the role table names is marked. An added field: every key that was there before is there still.
/// bc8b845b: nothing in the record tells the two apart, and their order is that of a HashMap.
#[test]
fn a4578_s2_the_record_says_which_window_held_the_role() {
    let dir = scratch("s2h");
    let daemon = daemon_in(&dir);
    let (old, new, other) = (pane(&daemon, Some("overseer"), "sleep 60"), pane(&daemon, Some("overseer"), "sleep 60"), pane(&daemon, Some("worker"), "sleep 60"));
    for (role, s) in [("overseer", &old), ("overseer", &new), ("worker", &other)] {
        *s.role.lock().unwrap() = Some(role.into());
        daemon.roles.lock().unwrap().insert(role.into(), s.id);
    }
    *old.agent_session_id.lock().unwrap() = Some("old".into());
    *new.agent_session_id.lock().unwrap() = Some("new".into());
    crate::governance::persist_topology(&daemon);
    let v: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("topology.json")).unwrap()).unwrap();
    for s in [&old, &new, &other] {
        let _ = s.child.lock().unwrap().kill();
    }
    let rows: Vec<&Value> = v["entries"].as_array().unwrap().iter().filter(|e| e["role"] == "overseer").collect();
    assert_eq!(rows.len(), 2, "CONTROL: both windows stand in the record: {v}");
    assert!(rows.iter().all(|e| ["agent", "cwd", "title", "session_id", "claude_config_dir"].iter().all(|k| e.get(*k).is_some())), "a key of before is gone");
    let held: Vec<&Value> = rows.iter().filter(|e| e["holder"] == true).map(|e| &e["session_id"]).collect();
    assert_eq!(held, ["new"], "the record does not say who held the role: {rows:?}");
}
