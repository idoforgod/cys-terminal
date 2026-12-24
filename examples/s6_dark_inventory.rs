//! Offline only. Supply a canonical absolute roster path and its independently
//! retained SHA-256. See tests::rig for s6-roster-v1 and events-v1 examples.
//! Counts describe the pinned corpus, never activation or a live time span.
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
    process::ExitCode,
};

type Check<T> = Result<T, &'static str>;
fn digest(b: &[u8]) -> String {
    format!("{:x}", Sha256::digest(b))
}

// Derived struct deserializers also accept positional arrays. Check the
// object boundaries separately, without losing duplicate keys to Value.
fn decode<T: serde::de::DeserializeOwned>(bytes: &[u8], reason: &'static str) -> Check<T> {
    fn named(v: &Value) -> bool {
        v.as_object().is_some_and(|fields| {
            fields.iter().all(|(key, value)| match key.as_str() {
                "sources" | "expected" | "content" => {
                    value.as_array().is_some_and(|rows| rows.iter().all(named))
                }
                "scope" | "proof" | "message" | "input" => named(value),
                "version" => value.is_string(), // Explicit null is not an omitted declaration.
                _ => true,
            })
        })
    }
    let record = serde_json::from_slice(bytes).map_err(|_| reason)?;
    let shape = serde_json::from_slice(bytes).map_err(|_| reason)?;
    named(&shape).then_some(record).ok_or(reason)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Roster {
    schema: String,
    from_ms: u64,
    until_ms: u64,
    sources: Vec<Source>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    path: PathBuf,
    format: String,
    sha256: String,
    expected: Vec<Event>,
}
#[derive(Deserialize, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Scope {
    lane: String,
    role: String,
    provider: String,
    version: String,
    os: String,
    profile: String,
    entry: String,
    dialect: String,
    session: String,
}
#[derive(Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Event {
    scope: Scope,
    id: String,
    at_ms: u64,
    digest: String,
    label: String,
    outcome: String,
    proof: Option<Proof>,
}
#[derive(Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Proof {
    revision: u64,
    // Prepared, queued, dispatched and presented, in that order.
    frontiers: [u64; 4],
    pending: bool,
}

fn io_gap(e: io::Error) -> &'static str {
    #[cfg(unix)]
    if e.raw_os_error() == Some(libc::ELOOP) {
        return "linked";
    }
    if e.kind() == io::ErrorKind::NotFound {
        "missing"
    } else {
        "unreadable"
    }
}

// Pin the directory chain. A final-component-only symlink check is insufficient.
#[cfg(unix)]
fn open(path: &Path) -> Check<File> {
    use std::os::unix::{
        ffi::OsStrExt,
        io::{AsRawFd, FromRawFd},
    };
    let mut parent = File::open("/").map_err(io_gap)?;
    for name in path.iter().skip(1) {
        let name = std::ffi::CString::new(name.as_bytes()).map_err(|_| "noncanonical")?;
        // SAFETY: parent stays alive, name is NUL terminated, no creation flag.
        let fd = unsafe {
            libc::openat(
                parent.as_raw_fd(),
                name.as_ptr(),
                libc::O_RDONLY
                    | libc::O_NOFOLLOW
                    | libc::O_CLOEXEC
                    | libc::O_NONBLOCK
                    | libc::O_NOCTTY,
            )
        };
        if fd < 0 {
            return Err(io_gap(io::Error::last_os_error()));
        }
        // SAFETY: openat returned one new, owned descriptor.
        parent = unsafe { File::from_raw_fd(fd) };
    }
    Ok(parent)
}

#[cfg(windows)]
fn open(path: &Path) -> Check<File> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use windows_sys::Win32::Storage::FileSystem::*;
    let s = path.to_str().ok_or("noncanonical")?;
    if !s.as_bytes()[0].is_ascii_alphabetic() || s.get(1..3) != Some(":\\") || s[3..].contains(':')
    {
        return Err("noncanonical");
    }
    let mut held = Vec::new();
    let mut prefix = PathBuf::new();
    for (i, part) in path.iter().enumerate() {
        prefix.push(part);
        if i == 0 {
            continue;
        }
        let f = File::options()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(&prefix)
            .map_err(io_gap)?;
        if f.metadata().map_err(io_gap)?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err("linked");
        }
        held.push(f);
    }
    held.pop().ok_or("noncanonical")
}

fn saved(path: &Path, pin: &str, budget: &mut u64) -> Check<Vec<u8>> {
    if !path.is_absolute()
        || path
            .components()
            .any(|c| c == std::path::Component::ParentDir)
        || path.iter().collect::<PathBuf>().as_os_str() != path.as_os_str()
    {
        return Err("noncanonical");
    }
    let f = open(path)?;
    let meta = f.metadata().map_err(io_gap)?;
    if !meta.is_file() {
        return Err("unreadable");
    }
    if meta.len() > *budget {
        return Err("oversize");
    }
    // A mismatched digest must still spend the input budget.
    *budget -= meta.len();
    let mut bytes = Vec::new();
    f.take(meta.len() + 1)
        .read_to_end(&mut bytes)
        .map_err(io_gap)?;
    if bytes.len() as u64 != meta.len() || digest(&bytes) != pin {
        return Err("rotated");
    }
    Ok(bytes)
}

// claude-bash-v1 is a closed offer projection, not an arbitrary transcript.
// Every object is typed and closed so no repeated key can disappear into
// ignored metadata. Optional declarations corroborate the pinned roster.
fn claude(line: &[u8], scope: &Scope) -> Check<Vec<Event>> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Row {
        scope: Option<Scope>,
        version: Option<String>,
        r#type: String,
        #[serde(rename = "sessionId")]
        session: String,
        timestamp: String,
        message: Message,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Message {
        role: String,
        content: Vec<Part>,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Part {
        r#type: String,
        name: String,
        id: String,
        input: Input,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        command: String,
    }
    let r: Row = decode(line, "unsupported_record")?;
    if scope.provider != "claude"
        || scope.entry != "Bash"
        || scope.session != r.session
        || r.scope.as_ref().is_some_and(|declared| declared != scope)
        || r.version.as_ref().is_some_and(|v| v != &scope.version)
        || r.r#type != "assistant"
        || r.message.role != "assistant"
        || r.message.content.is_empty()
    {
        return Err("wrong_scope");
    }
    let t = chrono::DateTime::parse_from_rfc3339(&r.timestamp).map_err(|_| "bad_time")?;
    if r.message.content.len() > 1024 {
        return Err("oversize");
    }
    if t.timestamp_subsec_nanos() % 1_000_000 != 0 || t.timestamp_subsec_nanos() >= 1_000_000_000 {
        return Err("bad_time");
    }
    let at_ms = t.timestamp_millis().try_into().map_err(|_| "bad_time")?;
    r.message
        .content
        .into_iter()
        .map(|p| {
            if p.r#type != "tool_use" || p.name != "Bash" {
                return Err("unsupported_record");
            }
            Ok(Event {
                scope: scope.clone(),
                id: p.id,
                at_ms,
                digest: digest(p.input.command.as_bytes()),
                label: "unclassified".into(),
                outcome: "unobserved".into(),
                proof: None,
            })
        })
        .collect()
}

fn validate(e: &Event) -> Check<()> {
    let s = &e.scope;
    for name in [
        &s.lane,
        &s.role,
        &s.provider,
        &s.version,
        &s.os,
        &s.profile,
        &s.entry,
        &s.dialect,
        &s.session,
        &e.id,
    ] {
        if name.is_empty()
            || name.len() > 256
            || name.trim() != name
            || name.chars().any(char::is_control)
            || name.eq_ignore_ascii_case("unknown")
        {
            return Err("unattributed");
        }
    }
    if e.digest.len() != 64
        || !e
            .digest
            .bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    {
        return Err("bad_digest");
    }
    if matches!(s.entry.as_str(), "head_to_ceo" | "ceo_to_owner") {
        if e.label != "final" {
            return Err("wrong_label");
        }
        match (e.outcome.as_str(), &e.proof) {
            ("presented", Some(p))
                if p.revision > 0 && !p.pending && p.frontiers == [p.frontiers[0]; 4] =>
            {
                ()
            }
            ("held" | "obsolete" | "cancelled" | "absent" | "uncertain", None) => (),
            _ => return Err("stale_final"),
        }
    } else if e.proof.is_some()
        || !matches!(
            e.label.as_str(),
            "ordinary"
                | "probe"
                | "definite"
                | "unknown_target"
                | "unsupported"
                | "out_of_scope"
                | "unclassified"
        )
        || !matches!(
            e.outcome.as_str(),
            "completed"
                | "refused"
                | "timeout"
                | "interrupted"
                | "uncertain"
                | "late"
                | "unobserved"
        )
    {
        return Err("unsupported_record");
    }
    Ok(())
}

#[derive(Default)]
struct Summary {
    opened: usize,
    duplicates: usize,
    counts: BTreeMap<String, usize>,
    seen: HashMap<(String, String, String), Event>,
}

impl Summary {
    fn replay(&mut self, r: &Roster, src: &Source, b: &[u8]) -> Check<()> {
        let scope = &src.expected.first().ok_or("uninvoked")?.scope;
        let mut expected = HashMap::new();
        for e in &src.expected {
            validate(e)?;
            if e.scope != *scope {
                return Err("wrong_scope");
            }
            if expected.insert(&e.id, e).is_some() {
                return Err("duplicate_expected");
            }
        }
        if b.is_empty() {
            return Err("missing_event");
        }
        let body = b.strip_suffix(b"\n").ok_or("partial")?;
        let mut matched = HashSet::new();
        for line in body.split(|c| *c == b'\n') {
            if line.len() > 4 << 20 {
                return Err("oversize");
            }
            let rows = match src.format.as_str() {
                "events-v1" => vec![decode(line, "malformed")?],
                "claude-bash-v1" => claude(line, scope)?,
                _ => return Err("unsupported_format"),
            };
            for e in rows {
                validate(&e)?;
                if e.scope != *scope {
                    return Err("wrong_scope");
                }
                if !(r.from_ms..r.until_ms).contains(&e.at_ms) {
                    return Err("outside_window");
                }
                let key = (scope.provider.clone(), scope.session.clone(), e.id.clone());
                let want = *expected.get(&e.id).ok_or("unexpected")?;
                if let Some(old) = self.seen.get(&key) {
                    if old != &e {
                        return Err("conflict");
                    }
                    self.duplicates += 1;
                } else {
                    for name in [&e.label, &e.outcome] {
                        *self.counts.entry(name.clone()).or_default() += 1;
                    }
                    if e.label == "final" {
                        *self.counts.entry(scope.entry.clone()).or_default() += 1;
                    } else {
                        *self.counts.entry("offers".into()).or_default() += 1;
                    }
                    self.seen.insert(key, e);
                }
                matched.insert(&want.id);
            }
        }
        for want in &src.expected {
            if !matched.contains(&want.id) {
                return Err("missing_event");
            }
            let got = &self.seen[&(
                scope.provider.clone(),
                scope.session.clone(),
                want.id.clone(),
            )];
            if got.label != want.label {
                return Err("wrong_label");
            }
            if got != want {
                return Err("mismatch");
            }
        }
        Ok(())
    }
}

fn read_roster(path: &Path, pin: &str) -> Check<Roster> {
    let bytes = saved(path, pin, &mut (8 << 20))?;
    let r: Roster = decode(&bytes, "invalid_roster")?;
    if r.schema != "s6-roster-v1" {
        return Err("unsupported_version");
    }
    if r.sources.is_empty() {
        return Err("empty_roster");
    }
    if r.until_ms.saturating_sub(r.from_ms) < 48 * 3600 * 1000 {
        return Err("short_window");
    }
    Ok(r)
}

fn inventory(path: &Path, pin: &str) -> Value {
    let mut summary = Summary::default();
    let mut gaps = BTreeMap::<&str, usize>::new();
    let mut paths = HashSet::new();
    let mut pins = HashSet::new();
    let mut budget = 64 << 20;
    let roster = read_roster(path, pin);
    let mut report = json!({"status":"UNKNOWN","activation":"UNKNOWN","counts":null});
    match roster {
        Err(reason) => {
            gaps.insert(reason, 1);
        }
        Ok(r) => {
            report["manifest"] = json!(r.sources.len());
            report["roster_sha256"] = json!(pin);
            for src in &r.sources {
                if src.format == "claude-bash-v1" {
                    report["claude_bash_scope_attribution"] = json!("roster");
                }
                let result = if !paths.insert(&src.path) || !pins.insert(&src.sha256) {
                    Err("duplicate_input")
                } else {
                    saved(&src.path, &src.sha256, &mut budget).and_then(|bytes| {
                        summary.opened += 1;
                        summary.replay(&r, src, &bytes)
                    })
                };
                if let Err(reason) = result {
                    *gaps.entry(reason).or_default() += 1;
                }
            }
        }
    }
    report["opened"] = json!(summary.opened);
    if gaps.is_empty() {
        report["status"] = json!("MATCHED");
        report["counts"] = json!(summary.counts);
        report["duplicates"] = json!(summary.duplicates);
    }
    report["gaps"] = json!(gaps);
    report
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() != 2 {
        eprintln!("s6_dark_inventory ROSTER SHA256\nUse canonical absolute saved paths without .. or links. Pin the roster independently.");
        return if args.len() == 1 && args[0] == "--help" {
            ExitCode::SUCCESS
        } else {
            ExitCode::from(2)
        };
    }
    let report = inventory(Path::new(&args[0]), args[1].to_str().unwrap_or(""));
    println!("{report}");
    if report["status"] == "MATCHED" {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use std::{
        fs,
        sync::atomic::{AtomicUsize, Ordering},
    };

    struct Rig(PathBuf);
    impl Drop for Rig {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }
    fn hash(b: &[u8]) -> String {
        use sha2::{Digest, Sha256};
        format!("{:x}", Sha256::digest(b))
    }
    fn rig() -> (Rig, Value, Value) {
        static N: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().canonicalize().unwrap();
        #[cfg(windows)]
        let root = PathBuf::from(root.to_str().unwrap().trim_start_matches(r"\\?\"));
        let dir = root.join(format!(
            "s6-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        let row = json!({"scope":{"lane":"lane","role":"worker","provider":"claude","version":"2.1",
          "os":"mac","profile":"test","entry":"Bash","dialect":"bash","session":"s"},
          "id":"a","at_ms":1000,"digest":hash(b"echo ok"),"label":"ordinary","outcome":"completed"});
        let manifest = json!({"schema":"s6-roster-v1","from_ms":0,"until_ms":172800000,
          "sources":[{"path":dir.join("calls"),"format":"events-v1","sha256":"","expected":[row]}]});
        (Rig(dir), manifest, row)
    }
    impl Rig {
        fn save(&self, m: &mut Value, text: &str) {
            fs::write(self.0.join("calls"), text).unwrap();
            m["sources"][0]["sha256"] = json!(hash(text.as_bytes()));
        }
        fn run(&self, m: &Value) -> Value {
            let p = self.0.join("locked.json");
            let b = m.to_string();
            fs::write(&p, &b).unwrap();
            inventory(&p, &hash(b.as_bytes()))
        }
        fn gap(&self, m: &Value, reason: &str) {
            let v = self.run(m);
            assert_eq!(v["status"], "UNKNOWN", "{v}");
            assert!(v["counts"].is_null(), "{v}");
            assert!(v["gaps"][reason].as_u64().unwrap_or(0) > 0, "{reason} {v}");
        }
    }

    #[test]
    fn identity_not_text_and_exact_duplicate() {
        let (r, mut m, a) = rig();
        let mut b = a.clone();
        b["id"] = json!("b");
        r.save(&mut m, &format!("{a}\n{a}\n{b}\n"));
        m["sources"][0]["expected"] = json!([a, b]);
        let v = r.run(&m);
        assert_eq!(v["counts"]["completed"], 2, "{v}");
        assert_eq!(v["duplicates"], 1);
        assert_eq!(v["activation"], "UNKNOWN");
        assert!(!v.to_string().contains("lane"));
    }
    #[test]
    fn roster_and_source_failures() {
        let (r, mut m, a) = rig();
        r.save(&mut m, &format!("{a}\n"));
        let p = r.0.join("calls");
        assert_eq!(r.run(&m)["opened"], 1);
        assert_eq!(
            inventory(&r.0.join("locked.json"), &hash(b"wrong"))["status"],
            "UNKNOWN"
        );
        let mut two = m.clone();
        two["sources"] = json!([m["sources"][0], m["sources"][0]]);
        r.gap(&two, "duplicate_input");
        fs::write(&p, b"replacement").unwrap();
        r.gap(&m, "rotated");
        fs::remove_file(&p).unwrap();
        r.gap(&m, "missing");
        fs::create_dir(&p).unwrap();
        r.gap(&m, "unreadable");
        m["sources"][0]["path"] = json!(r.0.join("folder/../calls"));
        r.gap(&m, "noncanonical");
    }
    #[cfg(unix)]
    #[test]
    fn linked_file_and_parent_are_distinct_from_read_error() {
        let (r, mut m, a) = rig();
        r.save(&mut m, &format!("{a}\n"));
        for (name, target, leaf) in [("alias", "calls", "alias"), ("dir", ".", "dir/calls")] {
            std::os::unix::fs::symlink(target, r.0.join(name)).unwrap();
            m["sources"][0]["path"] = json!(r.0.join(leaf));
            r.gap(&m, "linked");
        }
    }
    #[test]
    fn partial_duplicate_key_conflict_and_scope_mismatch() {
        let (r, mut m, a) = rig();
        let mut foreign = a.clone();
        foreign["scope"]["lane"] = json!("foreign");
        for (s, why) in [
            (format!("{a}"), "partial"),
            (format!("{a}\n{{\n"), "malformed"),
            (
                format!("{a}\n").replace("\"id\":", "\"id\":\"b\",\"id\":"),
                "malformed",
            ),
            (
                format!("{a}\n{a}\n").replacen("ordinary", "probe", 1),
                "conflict",
            ),
            (format!("{foreign}\n"), "wrong_scope"),
            (format!("{a}\n").replace("ordinary", "probe"), "wrong_label"),
            (format!("{a}\n").replace("\"a\"", "\"b\""), "unexpected"),
            (String::new(), "missing_event"),
        ] {
            r.save(&mut m, &s);
            r.gap(&m, why);
        }
    }
    #[test]
    fn nested_positional_structs_are_not_v1_objects() {
        let (r, mut m, mut a) = rig();
        a["scope"] = json!(["lane", "worker", "claude", "2.1", "mac", "test", "Bash", "bash", "s"]);
        r.save(&mut m, &format!("{a}\n"));
        r.gap(&m, "malformed");
        m["sources"][0]["expected"] = json!([a]);
        r.gap(&m, "invalid_roster");
    }
    #[test]
    fn window_and_uninvoked_stratum() {
        let (r, mut m, a) = rig();
        r.save(&mut m, &format!("{a}\n"));
        m["until_ms"] = json!(172799999);
        r.gap(&m, "short_window");
        m["until_ms"] = json!(172801001);
        m["from_ms"] = json!(1001);
        r.gap(&m, "outside_window");
        m["sources"][0]["expected"] = json!([]);
        r.gap(&m, "uninvoked");
        m["sources"] = json!([]);
        r.gap(&m, "empty_roster");
    }
    #[test]
    fn dispositions_separate_from_predictions() {
        let (r, mut m, mut a) = rig();
        for (l, o) in [
            ("unknown_target", "timeout"),
            ("definite", "refused"),
            ("unsupported", "uncertain"),
            ("out_of_scope", "late"),
            ("ordinary", "interrupted"),
        ] {
            a["label"] = json!(l);
            a["outcome"] = json!(o);
            m["sources"][0]["expected"] = json!([a]);
            r.save(&mut m, &format!("{a}\n"));
            let v = r.run(&m);
            assert_eq!(v["counts"][l], 1, "{v}");
            assert_eq!(v["counts"][o], 1);
        }
    }
    #[test]
    fn final_requires_same_subject_and_fresh_frontier() {
        let (r, mut m, mut a) = rig();
        for audience in ["head_to_ceo", "ceo_to_owner"] {
            a["scope"]["entry"] = json!(audience);
            a["label"] = json!("final");
            a["outcome"] = json!("presented");
            a["proof"] = json!({"revision":1,"frontiers":[3,3,3,3],"pending":false});
            m["sources"][0]["expected"] = json!([a]);
            r.save(&mut m, &format!("{a}\n"));
            assert_eq!(r.run(&m)["counts"][audience], 1);
            a["proof"]["frontiers"][3] = json!(4);
            r.save(&mut m, &format!("{a}\n"));
            r.gap(&m, "stale_final");
        }
    }
    #[test]
    fn rotations_across_sources_cannot_hide_conflicts_or_lost_keys() {
        let (r, mut m, a) = rig();
        r.save(&mut m, &format!("{a}\n"));
        let mut b = a.clone();
        b["id"] = json!("b");
        let other = r.0.join("other");
        let mut second = m["sources"][0].clone();
        second["path"] = json!(other);
        second["expected"] = json!([a, b]);
        m["sources"].as_array_mut().unwrap().push(second);
        for (text, reason) in [
            (format!("{a}\n{b}\n"), ""),
            (format!("{b}\n"), "missing_event"),
            (
                format!("{a}\n{b}\n").replace("ordinary", "probe"),
                "conflict",
            ),
            (
                format!("{a}\n{b}\n").replace("1000", "172800000"),
                "outside_window",
            ),
        ] {
            fs::write(&other, &text).unwrap();
            m["sources"][1]["sha256"] = json!(hash(text.as_bytes()));
            if reason.is_empty() {
                let v = r.run(&m);
                assert_eq!(v["counts"]["offers"], 2, "{v}");
                assert_eq!(v["opened"], 2);
            } else {
                r.gap(&m, reason)
            }
        }
    }
    #[test]
    fn bad_pins_spend_budget_and_aggregates_are_not_events() {
        let (r, mut m, a) = rig();
        r.save(&mut m, "{}\n");
        let mut budget = 3;
        assert_eq!(
            saved(&r.0.join("calls"), "bad", &mut budget),
            Err("rotated")
        );
        assert_eq!(budget, 0);
        r.gap(&m, "malformed");
        r.save(&mut m, &format!("{a}\n"));
        m["sources"][0]["expected"] = json!([a, a]);
        r.gap(&m, "duplicate_expected");
        m["schema"] = json!("unknown");
        r.gap(&m, "unsupported_version");
    }
    #[test]
    fn saved_claude_offer_is_inert_and_has_no_runtime_proof() {
        let (r, mut m, mut a) = rig();
        let cmd = "echo $(ignored)";
        a["digest"] = json!(hash(cmd.as_bytes()));
        a["label"] = json!("unclassified");
        a["outcome"] = json!("unobserved");
        m["sources"][0]["expected"] = json!([a]);
        m["sources"][0]["format"] = json!("claude-bash-v1");
        let raw = json!({"type":"assistant","sessionId":"s","timestamp":"1970-01-01T00:00:01Z",
            "message":{"role":"assistant","content":[{"type":"tool_use","name":"Bash","id":"a","input":{"command":cmd}}]}});
        r.save(&mut m, &format!("{raw}\n"));
        let v = r.run(&m);
        assert_eq!(v["counts"]["unobserved"], 1, "{v}");
        assert!(!v.to_string().contains("ignored"));
    }

    fn projection() -> (Rig, Value, Value) {
        let (r, mut m, mut a) = rig();
        a["label"] = json!("unclassified");
        a["outcome"] = json!("unobserved");
        m["sources"][0]["format"] = json!("claude-bash-v1");
        m["sources"][0]["expected"] = json!([a]);
        let raw = json!({"type":"assistant","sessionId":"s","timestamp":"1970-01-01T00:00:01Z",
            "message":{"role":"assistant","content":[{"type":"tool_use","name":"Bash","id":"a","input":{"command":"echo ok"}}]}});
        (r, m, raw)
    }

    #[test]
    fn external_scope_is_named_and_matching_declarations_are_accepted() {
        let (r, mut m, mut raw) = projection();
        for declared in [false, true] {
            if declared {
                raw["scope"] = m["sources"][0]["expected"][0]["scope"].clone();
                raw["version"] = raw["scope"]["version"].clone();
            }
            r.save(&mut m, &format!("{raw}\n"));
            let v = r.run(&m);
            assert_eq!(v["counts"]["offers"], 1, "{v}");
            assert_eq!(v["claude_bash_scope_attribution"], "roster");
        }
    }

    #[test]
    fn declared_scope_cannot_contradict_the_roster() {
        let (r, mut m, mut raw) = projection();
        let scope = m["sources"][0]["expected"][0]["scope"].clone();
        for field in scope.as_object().unwrap().keys() {
            raw["scope"] = scope.clone();
            raw["scope"][field] = json!("other");
            r.save(&mut m, &format!("{raw}\n"));
            r.gap(&m, "wrong_scope");
        }
        raw["scope"] = scope;
        raw["version"] = json!("other");
        r.save(&mut m, &format!("{raw}\n"));
        r.gap(&m, "wrong_scope");
        raw["version"] = Value::Null;
        r.save(&mut m, &format!("{raw}\n"));
        r.gap(&m, "unsupported_record");
    }

    #[test]
    fn no_ignored_or_repeated_keys_in_raw_objects() {
        let (r, mut m, raw) = projection();
        for marker in ["{", r#""message":{"#, r#""content":[{"#, r#""input":{"#] {
            let s = format!("{raw}\n").replacen(
                marker,
                &format!(r#"{marker}"lane":"x","lane":"y","#),
                1,
            );
            assert!(s.contains(r#""lane":"x""#));
            r.save(&mut m, &s);
            r.gap(&m, "unsupported_record");
        }
        for extra in [
            r#""version":"old","version":"2.1","#,
            r#""version":"2.1","ver\u0073ion":"2.1","#,
        ] {
            r.save(
                &mut m,
                &format!("{raw}\n").replacen('{', &format!("{{{extra}"), 1),
            );
            r.gap(&m, "unsupported_record");
        }
    }
}
