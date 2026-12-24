//! A7135 C (CEO A7147; head ruling on codex round 1): the own conversation of an Antigravity (agy) seat. agy names it in its status line; the
//! daemon keeps it on the seat's record. ONE rule: a start takes a conversation up only when it is PROVEN the seat's own - its record names it,
//! its file is there, no other record of any lane names it, no other start is taking it up. In every other case the seat starts new and says why:
//! `--continue` takes the last conversation of whichever seat, and nothing here repairs a doubtful case.
use serde_json::{json, Value};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The conversation a status line names: `conversation_id`, a full id (agy's page: "empty before the first one starts").
pub fn reported(payload: &Value) -> Option<&str> {
    payload["conversation_id"].as_str().filter(|s| is_full_id(s))
}

fn is_full_id(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| if matches!(i, 8 | 13 | 18 | 23) { b == b'-' } else { matches!(b, b'0'..=b'9' | b'a'..=b'f') })
}

/// A full id whose conversation file is there.
pub fn is_there(home: &Path, id: &str) -> bool {
    is_full_id(id) && home.join(".gemini/antigravity-cli/conversations").join(format!("{id}.db")).is_file()
}

/// Does this record name the conversation (its `older` one counts)?
pub fn names(row: &Value, id: &str) -> bool {
    row["session_id"] == id || row["older"]["session_id"] == id
}

/// The first half of the proof: the file of the conversation is there, and this start alone takes it up, over all lanes of this user. The claim is a
/// lock on one file per conversation: held as long as the returned file is open, gone with its process. Err = why not.
pub fn claim(home: &Path, session: Option<&str>) -> Result<(String, File), String> {
    let id = session.map(str::trim).filter(|s| !s.is_empty()).ok_or("no conversation of its own is on record")?;
    if !is_there(home, id) {
        return Err(format!("its conversation {id} is not there"));
    }
    let dir = home.join(".cys/agy-claims");
    let open = std::fs::create_dir_all(&dir).and_then(|_| File::options().create(true).append(true).open(dir.join(id)));
    let file = open.map_err(|e| format!("its conversation {id} cannot be claimed ({e})"))?;
    file.try_lock().map_err(|_| format!("another start is taking its conversation {id} up"))?;
    Ok((id.to_string(), file))
}

/// The second half: exactly one record of the own lane names it, this seat's own, and none of another lane. Records are compared, not roles: two
/// windows of one role are two records. `topo` = `system.topology`, `others` = `other_records`. `seat` = the window that is being started (0 = none
/// yet): no other one may run with this role or on this conversation, it may not have reported yet. A window whose agent has ended keeps the role
/// and does not count. None = the records alone.
pub fn proven(role: &str, id: &str, seat: Option<u64>, topo: &Value, others: Result<Vec<PathBuf>, String>) -> Result<(), String> {
    let rows = |k: &str| topo[k].as_array().into_iter().flatten();
    let runs = |e: &&Value| e["surface_id"] != json!(seat) && e["agent"].is_string() && e["agent_ended"] != true && (e["role"] == role || e["session_id"] == id);
    if let Some(e) = seat.and_then(|_| rows("live").find(runs)) {
        return Err(format!("{} runs with this role or on its conversation {id}", e["surface_ref"].as_str().unwrap_or("another window")));
    }
    let named: Vec<&Value> = rows("saved").filter(|e| names(e, id)).collect();
    match named[..] {
        [e] if e["role"] == role && e["session_id"] == id => elsewhere(id, others)?.map_or(Ok(()), Err),
        [] => Err(format!("no record of this seat names the conversation {id}")),
        _ => Err(format!("the conversation {id} is on another record too")),
    }
}

/// `proven` for a start that holds the claim. `look` = `system.topology`, asked now; `at_prompt` = the shell of that window stands at its prompt now;
/// `others` as in `proven`, asked last. A window of this role that never named a conversation and has no program in it may be dead before the daemon
/// saw its agent - or one that comes up now: `seat` is the daemon's last look. It counts as ended only when it still is so after two more looks
/// (`seat_looks`; the second one began after the first answer was read, so with the claim held) and its shell is back at its prompt. Else it runs.
pub fn proven_now(role: &str, id: &str, seat: Option<u64>, mut look: impl FnMut() -> Result<Value, String>, at_prompt: impl Fn(&Value) -> bool,
                  limit: Duration, others: impl FnOnce() -> Result<Vec<PathBuf>, String>) -> Result<(), String> {
    let quiet = |e: &Value| {
        e["role"] == role && e["surface_id"] != json!(seat) && e["agent"].is_string() && e["agent_ended"] != true && e["seat"] == "empty" && e["session_id"].is_null()
    };
    let mut topo = look()?;
    let first: Vec<Value> = topo["live"].as_array().into_iter().flatten().filter(|e| seat.is_some() && quiet(e)).map(|e| e["surface_id"].clone()).collect();
    if !first.is_empty() {
        let (from, start) = (topo["seat_looks"].as_u64(), Instant::now());
        let anew = |t: &Value| from.zip(t["seat_looks"].as_u64()).is_some_and(|(a, b)| b >= a + 2);
        while !anew(&topo) && start.elapsed() < limit {
            std::thread::sleep(Duration::from_millis(500));
            topo = look()?;
        }
        let known = anew(&topo);
        for e in topo["live"].as_array_mut().into_iter().flatten() {
            if known && first.contains(&e["surface_id"]) && quiet(e) && at_prompt(e) {
                e["agent_ended"] = json!(true);
            }
        }
    }
    proven(role, id, seat, &topo, others())
}

/// Ok(None) = every record of the other lanes was read and none names it; Ok(Some) = this one does; Err = nobody can say now.
pub fn elsewhere(id: &str, others: Result<Vec<PathBuf>, String>) -> Result<Option<String>, String> {
    let unknown = |why: String| format!("nobody can say whether another seat has the conversation {id} ({why})");
    for file in others.map_err(unknown)? {
        let doc = document(&file).map_err(unknown)?;
        let rows = doc["entries"].as_array().filter(|r| r.iter().all(Value::is_object)).ok_or_else(|| unknown(odd(&file)))?;
        if rows.iter().any(|e| names(e, id)) {
            return Ok(Some(format!("the conversation {id} is on record in another lane too ({})", file.display())));
        }
    }
    Ok(None)
}

fn odd(file: &Path) -> String {
    format!("{} is missing, unreadable or of another shape", file.display())
}

fn document(file: &Path) -> Result<Value, String> {
    let crate::pack::StartRead::Bytes(b) = crate::pack::read_start_live(file) else { return Err(odd(file)) };
    serde_json::from_slice(&b).map_err(|_| odd(file))
}

/// The record files of all other lanes of this user: the base's and every one of the list of lanes. No list and no department's folder = a base
/// alone, as most users have it. Err = nobody can say which lanes there are.
pub fn other_records(own_socket: &Path) -> Result<Vec<PathBuf>, String> {
    let base = crate::default_socket_path();
    // where the daemon's `state_dir` puts a department's folder
    let states = match std::env::var_os("LOCALAPPDATA").filter(|_| cfg!(windows)) {
        Some(d) => Path::new(&d).join("cys"),
        None => base.ancestors().nth(2).unwrap_or(&base).to_path_buf(),
    };
    lanes(cfg!(windows), &crate::lane::registry_path(), &base, own_socket, [&states, &crate::home_dir().join(".cys")])
}

fn lanes(windows: bool, list: &Path, base: &Path, own: &Path, homes: [&Path; 2]) -> Result<Vec<PathBuf>, String> {
    // a link to a disk that is not there is not absent: nobody can say
    let absent = |p: &Path| std::fs::symlink_metadata(p).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
    let mut departments = serde_json::Map::new();
    if !absent(list) {
        departments = document(list)?["depts"].as_object().cloned().ok_or_else(|| odd(list))?;
    } else {
        for (home, prefix) in homes.into_iter().zip(["cys-dept-", "pack-dept-"]).filter(|(home, _)| !absent(home)) {
            for entry in std::fs::read_dir(home).map_err(|_| odd(home))? {
                if entry.map_err(|_| odd(home))?.file_name().to_string_lossy().starts_with(prefix) {
                    return Err(odd(list)); // a department stands there, and nobody lists it
                }
            }
        }
    }
    if windows {
        let alone = departments.is_empty() && own == base;
        return if alone { Ok(Vec::new()) } else { Err("on Windows the records of the departments cannot be read yet".into()) };
    }
    let folder = |s: &Path| s.parent().and_then(|d| std::fs::canonicalize(d).ok()).ok_or_else(|| odd(s));
    let (mine, mut dirs) = (folder(own)?, Vec::new());
    for socket in std::iter::once(base.to_str()).chain(departments.values().map(|lane| lane["socket"].as_str())) {
        let socket = socket.map(Path::new).filter(|s| s.is_absolute()).ok_or_else(|| odd(list))?;
        if !socket.parent().is_some_and(absent) { // absent = the lane never ran: no record
            dirs.push(folder(socket)?);
        }
    }
    dirs.sort();
    dirs.dedup();
    Ok(dirs.into_iter().filter(|d| *d != mine).map(|d| d.join("topology.json")).collect())
}

/// What `cys status` says of a seat that started new: why, and how a person opens an old conversation.
pub fn started_new(why: &str, session: Option<&str>) -> String {
    let id = session.map(str::trim).filter(|s| is_full_id(s)).unwrap_or("<id>");
    format!("{why} - started new; an old one is opened by hand: agy --conversation {id} (`agy conversations list` names them)")
}

/// The `cys status` line of an agy seat that has a conversation of its own but no window: nothing else was opened for it.
pub fn held_line(home: &Path, entry: &Value, socket: &Path) -> Option<String> {
    let (role, id) = (entry["role"].as_str()?, entry["session_id"].as_str()?);
    let waits = entry["agent"] == "gemini" && !entry["waiting_since"].is_null() && is_there(home, id);
    let quote: fn(&str) -> String = if cfg!(windows) { crate::claude_launch::ps_quote } else { crate::claude_launch::sh_quote };
    waits.then(|| format!("{role}: held - it is not running; its own conversation {id} is kept and no other is opened for it; bring it back: \
                           cys launch-agent --role {role} --agent gemini --socket {} (`--fresh` starts a new one)", quote(&socket.to_string_lossy())))
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "a7135e2e-1111-4111-8111-111111111111";

    #[test]
    fn a7135_c_only_a_full_id_is_a_report() {
        assert_eq!(reported(&json!({"conversation_id": A})), Some(A));
        for bad in [json!(""), json!("0000"), json!(A.to_uppercase()), json!(format!("{A}0")), json!(A.replace('-', "0")), json!(7), Value::Null] {
            assert_eq!(reported(&json!({"conversation_id": bad, "session_id": A})), None, "{bad}");
        }
    }

    fn rig(tag: &str) -> PathBuf {
        let home = std::env::temp_dir().join(format!("cys-agy-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(home.join(".gemini/antigravity-cli/conversations")).unwrap();
        std::fs::write(home.join(".gemini/antigravity-cli/conversations").join(format!("{A}.db")), "").unwrap();
        std::fs::canonicalize(home).unwrap()
    }

    /// Two starts at the same moment, eight times: exactly one gets the conversation. A claim that was let go does not count.
    #[test]
    fn a7135_c_two_starts_at_once_exactly_one_gets_the_conversation() {
        let home = rig("claim");
        for _ in 0..8 {
            let gate = std::sync::Barrier::new(2);
            let start = || {
                gate.wait();
                let got = claim(&home, Some(A));
                gate.wait(); // both have looked before either lets go
                got.map(|(id, _)| id)
            };
            let got = std::thread::scope(|s| {
                let two = [s.spawn(start), s.spawn(start)];
                two.map(|t| t.join().unwrap())
            });
            assert_eq!(got.iter().filter(|r| r.as_deref() == Ok(A)).count(), 1, "{got:?}");
            assert!(got.iter().any(|r| r.as_ref().is_err_and(|w| w.contains("another start"))), "{got:?}");
        }
        for none in [None, Some(" "), Some("a7135e2e"), Some("a7135e2e-2222-4222-8222-222222222222")] {
            assert!(claim(&home, none).is_err(), "{none:?}");
        }
        let _ = std::fs::remove_dir_all(&home);
    }

    /// Exactly one record names it, this seat's own; everything that could not be read is no proof.
    #[test]
    fn a7135_c_proven_needs_the_own_record_and_the_whole_inventory() {
        let home = rig("proof");
        let row = |role: &str, id: &str, older: &str| json!({"role": role, "session_id": id, "older": {"session_id": older}});
        let mine = row("r1", A, "");
        let saved = |rows: Value| json!({"saved": rows, "live": []});
        assert_eq!(proven("r1", A, Some(7), &saved(json!([mine, row("r2", "", "")])), Ok(vec![])), Ok(()));
        for rows in [json!([]), Value::Null, json!([row("r1", "", A)]), json!([row("r2", A, "")]), json!([mine, row("r2", A, "")]), json!([mine, row("r2", "", A)]), json!([mine, mine])] {
            assert!(proven("r1", A, Some(7), &saved(rows.clone()), Ok(vec![])).is_err(), "{rows}");
        }
        assert!(proven("r1", A, Some(7), &saved(json!([mine])), Err("x".into())).is_err_and(|w| w.contains(A)), "an incomplete list");
        // the windows: (number, role, conversation, agent, has it ended) -> may window 7 / a start without a window take it up?
        for (n, role, id, agent, ended, in_seven, by_hand) in [
            (7, "r1", "", "gemini", json!(false), true, false), (8, "r1", "", "gemini", json!(false), false, false), (8, "r1", A, "gemini", json!(true), true, true),
            (8, "r2", A, "gemini", json!(false), false, false), (8, "r2", "", "gemini", json!(false), true, true), (8, "r1", "", "", json!(false), true, true),
            (8, "r1", "", "gemini", Value::Null, false, false),
        ] {
            let window = json!({"surface_id": n, "role": role, "session_id": id, "agent": Some(agent).filter(|a| !a.is_empty()), "agent_ended": ended});
            let topo = json!({"saved": [mine], "live": [window]});
            let may = |seat| proven("r1", A, seat, &topo, Ok(vec![])).is_ok();
            assert_eq!((may(Some(7)), may(Some(0)), may(None)), (in_seven, by_hand, true), "{window}");
        }
        // a window of this role whose agent was not seen to end -> may window 7 take it up?
        for (seat, id, may) in [("empty", Value::Null, false), ("empty", json!(A), false), ("occupied", Value::Null, false), ("unknown", Value::Null, false)] {
            let window = json!({"surface_id": 8, "role": "r1", "session_id": id, "agent": "gemini", "agent_ended": false, "seat": seat});
            assert_eq!(proven("r1", A, Some(7), &json!({"saved": [mine], "live": [window]}), Ok(vec![])).is_ok(), may, "{window}");
        }
        // `seat` is the daemon's last look, not now: "empty" counts only when two more looks were finished with the claim held, and the shell is back
        let dead = |seat: &str| json!({"surface_id": 8, "role": "r1", "session_id": null, "agent": "gemini", "agent_ended": false, "seat": seat});
        for (looks, prompt, may) in [
            (vec![(5, "empty"), (6, "occupied"), (7, "occupied")], true, false), // it came up right after the look that was read first
            (vec![(5, "empty"), (6, "empty"), (7, "occupied")], true, false), // the look that ended first may have begun before the claim
            (vec![(5, "empty"), (6, "empty"), (7, "empty")], true, true), // dead before the daemon ever saw it
            (vec![(5, "empty"), (6, "empty"), (7, "empty")], false, false), // its start line may still wait for a slow shell
            (vec![(5, "empty"), (5, "empty")], true, false), // no new look in time
        ] {
            let mut turn = looks.iter().chain(std::iter::repeat(looks.last().unwrap()));
            let look = || turn.next().map(|(n, seat)| json!({"saved": [mine], "live": [dead(seat)], "seat_looks": n})).ok_or_else(String::new);
            let got = proven_now("r1", A, Some(7), look, |_| prompt, Duration::from_millis(1200), || Ok(vec![]));
            assert_eq!(got.is_ok(), may, "{looks:?}, at its prompt {prompt}: {got:?}");
        }
        // a start that meets no such window looks once and does not wait
        let mut asked = 0;
        let look = || { asked += 1; Ok(json!({"saved": [mine], "live": [], "seat_looks": 5})) };
        assert_eq!(proven_now("r1", A, Some(7), look, |_| true, Duration::from_secs(30), || Ok(vec![])), Ok(()));
        assert_eq!(asked, 1);
        // the list of lanes: 70 of them, the last one names it
        for d in ["base", "own"].map(String::from).into_iter().chain((0..70).map(|n| format!("l{n:02}"))) {
            std::fs::create_dir_all(home.join(&d)).unwrap();
            std::fs::write(home.join(&d).join("topology.json"), json!({"entries": []}).to_string()).unwrap();
        }
        let (list, socket) = (home.join("depts.json"), |d: &str| home.join(d).join("cys.sock"));
        let depts: serde_json::Map<String, Value> = (0..70).map(|n| (format!("l{n:02}"), json!({"socket": socket(&format!("l{n:02}"))}))).collect();
        std::fs::write(&list, json!({"depts": depts}).to_string()).unwrap();
        let (states, packs) = (home.join("states"), home.join("packs"));
        let on = |windows: bool, own: &str| lanes(windows, &list, &socket("base"), &socket(own), [&states, &packs]);
        let ask = || proven("r1", A, Some(7), &saved(json!([mine])), on(false, "own"));
        assert_eq!(on(false, "own").map(|f| f.len()), Ok(71));
        assert!(on(true, "base").is_err_and(|w| w.contains("Windows")), "Windows, with departments");
        assert_eq!(ask(), Ok(()));
        for bad in [json!({"entries": [row("r1", A, "")]}).to_string(), "{torn".into(), json!({"rows": []}).to_string(), json!({"entries": ["x"]}).to_string()] {
            std::fs::write(home.join("l69/topology.json"), &bad).unwrap();
            assert!(ask().is_err(), "{bad}");
        }
        std::fs::remove_file(home.join("l69/topology.json")).unwrap();
        assert!(ask().is_err(), "a lane without a record");
        std::fs::write(&list, json!({"depts": {"x": {"socket": socket("never ran")}}}).to_string()).unwrap();
        assert_eq!((on(false, "own").map(|f| f.len()), ask()), (Ok(1), Ok(())), "a lane whose folder is not there never ran");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(home.join("disk not there"), home.join("never ran")).unwrap();
            assert!(ask().is_err(), "a lane's folder on a disk that is not there");
            std::fs::remove_file(home.join("never ran")).unwrap();
        }
        for bad in [json!({"depts": {"x": {}}}), json!({"depts": {"x": {"socket": "l00/cys.sock"}}}), json!({"depts": []}), json!({})] {
            std::fs::write(&list, bad.to_string()).unwrap();
            assert!(ask().is_err(), "{bad}");
        }
        std::fs::remove_file(&list).unwrap();
        // no list: a base alone, whether the two folders are there or not; with a department's folder nobody can say
        for made in [false, true] {
            assert_eq!((ask(), on(true, "base"), on(true, "own").is_err()), (Ok(()), Ok(vec![]), true), "no list, folders there {made}");
            std::fs::create_dir_all(states.join("cys")).unwrap();
            std::fs::create_dir_all(packs.join("pack")).unwrap();
        }
        for department in [states.join("cys-dept-1"), packs.join("pack-dept-1")] {
            std::fs::create_dir(&department).unwrap();
            assert!(ask().is_err() && on(true, "base").is_err(), "{department:?}");
            std::fs::remove_dir(&department).unwrap();
        }
        assert_eq!(ask(), Ok(()));
        let _ = std::fs::remove_dir_all(&home);
    }
}
