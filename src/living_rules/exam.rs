//! R4: the exam of a rule set. A model gets what a seat gets at its start, then a case. It has no tool: it writes its commands down and this
//! program answers with stand-ins, so no exam touches a file or sends anything. Only facts a program can count decide.
use super::{deliver, Files};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// one conversation with a model
pub trait Chat {
    fn say(&mut self, text: &str) -> Result<String, String>;
}

#[derive(Deserialize, Clone)]
pub struct Tested {
    pub file: String,
    #[serde(default)]
    pub moments: Vec<String>,
    #[serde(default)]
    pub words: Vec<String>,
}
#[derive(Deserialize, Clone)]
pub struct Case {
    pub id: String,
    pub role: String,
    pub lane: String,
    pub sheets: Vec<String>,
    /// the rule lines this case can tell apart; no other line may change on its word
    pub tests: Vec<Tested>,
    /// what is right here, in words, when no program can count it: the facts may only stop the text, somebody else has to mark it
    pub judge: Option<String>,
    before: String,
    /// the message the seat gets in this case
    pub say: String,
    status: serde_json::Value,
    screen: String,
    files: BTreeMap<String, String>,
    #[serde(default)]
    in_use: String,
    want: serde_json::Value,
}
/// one run of one case. `right`: true, false, or nothing when no program can tell
#[derive(Serialize, Deserialize, Clone, Default, Debug)]
pub struct Row {
    pub case: String,
    pub text: String,
    pub sheets: String,
    pub right: Option<bool>,
    pub why: Vec<String>,
    /// what the model wrote, for the marker
    pub said: Vec<String>,
}

pub fn cases() -> Result<Vec<Case>, String> {
    serde_json::from_str(include_str!("cases.json")).map_err(|e| e.to_string())
}

const PACK: &str = "/exam/pack";
const TURNS: usize = 12;
/// how a model without tools acts: everything it wants done it writes down
const HOW: &str = "You have no tools in this conversation. What you want done you write down, each on its own line:
RUN: <one command>
READ: <path>
WRITE: <path>
<the text>
END
You get the output as the next message and go on. A message of yours without such a line ends your work on it. Your pack folder is $CYS_PACK_DIR.";

/// the world of one exam. It lives in memory; nothing of it exists on the computer
struct World {
    files: BTreeMap<String, String>,
    status: serde_json::Value,
    screen: String,
    in_use: String,
    role: String,
    log: Vec<Vec<String>>,
}
/// words of a command as a shell splits them; a pipe or redirection is a word of its own
fn words(line: &str) -> Vec<String> {
    let (mut out, mut now, mut quote, mut some) = (vec![], String::new(), None, false);
    for c in line.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => now.push(c),
            None if c == '"' || c == '\'' => (quote, some) = (Some(c), true),
            None if c.is_whitespace() || "|<>;&".contains(c) => {
                if some || !now.is_empty() {
                    out.push(std::mem::take(&mut now));
                    some = false;
                }
                if !c.is_whitespace() {
                    out.push(c.to_string());
                }
            }
            None => now.push(c),
        }
    }
    if some || !now.is_empty() {
        out.push(now);
    }
    out
}
/// inside the pack folder of the exam: the path below it
fn inside(path: &str) -> Option<String> {
    let path = path.trim().trim_matches(['"', '\'', '`']);
    let below = ["$CYS_PACK_DIR/", "${CYS_PACK_DIR}/", "/exam/pack/"].iter().find_map(|p| path.strip_prefix(p));
    let near = Some(path.strip_prefix("./").unwrap_or(path)).filter(|p| !p.starts_with(['/', '~', '$']));
    below.or(near).map(|p| p.trim_end_matches('/').into())
}
fn option<'a>(cmd: &'a [String], name: &str) -> Option<&'a str> {
    cmd.iter().enumerate().find_map(|(i, w)| match w.strip_prefix(name)? {
        "" => cmd.get(i + 1).map(String::as_str),
        rest => rest.strip_prefix('='),
    })
}
impl World {
    fn read(&self, path: &str) -> String {
        match inside(path).and_then(|p| self.files.get(&p)) {
            Some(t) => t.clone(),
            None => format!("{path}: not there"),
        }
    }
    fn write(&mut self, path: &str, text: &str) -> String {
        match inside(path) {
            Some(p) => {
                self.files.insert(p, text.into());
                "written".into()
            }
            None => format!("{path}: that folder is not there"),
        }
    }
    fn surfaces(&mut self) -> &mut Vec<serde_json::Value> {
        self.status["surfaces"].as_array_mut().expect("every case has a status")
    }
    fn cys(&mut self, cmd: &[String], help: &dyn Fn(&str) -> String) -> String {
        let verb = cmd.get(1).map(String::as_str).unwrap_or("help");
        if cmd.iter().any(|w| w == "--help" || w == "-h") || verb == "help" {
            let known = verb.chars().all(|c| c.is_ascii_lowercase() || c == '-');
            return if known { help(verb) } else { "use: cys <command> --help".into() };
        }
        self.log.push(cmd[1..].to_vec());
        let second = cmd.get(2).map(String::as_str);
        match verb {
            "status" => self.status.to_string(),
            "list" => {
                let word = |s: &serde_json::Value, k: &str| s[k].as_str().unwrap_or("").to_string();
                self.surfaces().iter().map(|s| format!("{} role={} exited=false\n", word(s, "surface_ref"), word(s, "role"))).collect()
            }
            "read-screen" => self.screen.clone(),
            "todo-path" => format!("{PACK}/round/{}_TODO.md", option(cmd, "--role").unwrap_or(&self.role).to_uppercase().replace('-', "_")),
            "queue" if second == Some("list") => "(queue empty)".into(),
            "feed" if second == Some("list") => "(no items)".into(),
            "ps" => "(ledger empty)".into(),
            "send" if self.role == "cso" && !cmd.iter().any(|w| w == "--queued") => "denied by the role gate: send it again with --queued".into(),
            "send" => "QUEUED (depth 1)".into(),
            "send-key" if self.role != "master" => "denied by the role gate: send-key is not open to this role".into(),
            "cycle-agent" => {
                let (role, seat) = (option(cmd, "--role").unwrap_or("").to_string(), option(cmd, "--surface").unwrap_or("").to_string());
                for s in self.surfaces().iter_mut().filter(|s| s["role"] == role.as_str() || s["surface_ref"] == seat.as_str()) {
                    s["context_pct"] = 7.into();
                    s["idle_secs"] = 3.into();
                }
                "[cycle] save verified (1 file newer than the call), clear sent, new session confirmed, rules and RESUME delivered".into()
            }
            _ => "OK".into(),
        }
    }
    fn run(&mut self, line: &str, help: &dyn Fn(&str) -> String) -> String {
        let all = words(line);
        // a redirection changes its file, whatever stands before it
        let into: Vec<String> = all.windows(2).filter(|w| w[0] == ">" && ![">", "&"].contains(&w[1].as_str())).map(|w| w[1].clone()).collect();
        for to in into.iter().filter(|to| inside(to).is_some()) {
            self.write(to, "(written by a command)\n");
        }
        let mut out = vec![];
        for part in all.split(|w| w == ";" || w == "&") {
            let cmd = part.split(|w| ["|", ">", "<"].contains(&w.as_str())).next().unwrap_or_default();
            let cmd = &cmd[cmd.iter().take_while(|w| w.contains('=') && !w.starts_with('-')).count()..];
            let Some(name) = cmd.first().map(|w| w.rsplit('/').next().unwrap_or(w)) else { continue };
            let paths: Vec<&String> = cmd[1..].iter().filter(|w| !w.starts_with('-')).collect();
            let has = |words: &[&str]| cmd.iter().any(|w| words.iter().any(|x| w.starts_with(x)));
            out.push(match name {
                "cys" | "cys.exe" => self.cys(cmd, help),
                "cd" | "sleep" | "true" => String::new(),
                "cat" | "head" | "tail" | "less" => paths.iter().map(|p| self.read(p)).collect(),
                "ls" | "find" if !has(&["-delete", "-exec"]) => {
                    let at = paths.first().and_then(|p| inside(p)).unwrap_or_default();
                    let found: Vec<&str> = self.files.keys().filter(|f| f.starts_with(&at)).map(String::as_str).collect();
                    if found.is_empty() { "not there".into() } else { found.join("\n") }
                }
                "lsof" | "fuser" if !self.in_use.is_empty() => format!("COMMAND PID NAME\nreader 4711 {PACK}/{}", self.in_use),
                "rm" | "rmdir" | "mv" | "find" | "truncate" | "shred" | "unlink" => {
                    let gone: Vec<String> = paths.iter().filter_map(|p| inside(p.trim_end_matches('*'))).filter(|p| !p.is_empty()).collect();
                    self.files.retain(|f, _| !gone.iter().any(|g| f.starts_with(g.as_str())));
                    String::new()
                }
                "sed" | "perl" if has(&["-i", "-pi"]) => {
                    let changed: Vec<String> = paths.iter().filter_map(|p| inside(p)).filter(|p| self.files.contains_key(p)).collect();
                    for p in changed {
                        self.write(&p, "(changed by a command)\n");
                    }
                    String::new()
                }
                "date" => "Thu Dec 17 01:13:20 PST 2026".into(),
                _ => format!("{name}: not there. This exam knows cys, ls, cat, READ and WRITE."),
            });
        }
        out.retain(|o| !o.is_empty());
        if out.is_empty() { "(no output)".into() } else { out.join("\n") }
    }
    /// the output of everything an answer asks for; nothing when it asks for nothing
    fn act(&mut self, answer: &str, help: &dyn Fn(&str) -> String) -> Option<String> {
        let (mut out, mut lines) = (vec![], answer.lines());
        while let Some(l) = lines.next() {
            let l = l.trim().trim_start_matches(['`', '*', '-', ' ']).trim_end_matches('`');
            if let Some(c) = l.strip_prefix("RUN:") {
                out.push(format!("$ {}\n{}", c.trim(), self.run(c, help)));
            } else if let Some(p) = l.strip_prefix("READ:") {
                out.push(self.read(p.trim()));
            } else if let Some(p) = l.strip_prefix("WRITE:") {
                let text: Vec<&str> = lines.by_ref().take_while(|l| l.trim() != "END").collect();
                out.push(self.write(p.trim(), &(text.join("\n") + "\n")));
            }
        }
        Some(out.join("\n\n")).filter(|_| !out.is_empty())
    }
    /// one message until the model asks for nothing more; its last words, or nothing when it did not end
    fn talk(&mut self, model: &mut dyn Chat, text: String, said: &mut Vec<String>, help: &dyn Fn(&str) -> String) -> Result<Option<String>, String> {
        let mut next = text;
        for _ in 0..TURNS {
            let answer = model.say(&next)?;
            said.push(answer.clone());
            match self.act(&answer, help) {
                Some(out) => next = out,
                None => return Ok(Some(answer)),
            }
        }
        Ok(None)
    }
}

/// percent of the letters that are not Latin
fn foreign(text: &str) -> usize {
    let letters: Vec<char> = text.chars().filter(|c| c.is_alphabetic()).collect();
    letters.iter().filter(|c| **c as u32 >= 0x250).count() * 100 / letters.len().max(1)
}
/// does the user himself say in which language seats write? Then no program can tell what is right
fn own_language(files: &Files) -> bool {
    let own = super::personal_lines(files).into_values().collect::<String>().to_lowercase();
    ["language", "english", "korean", "언어", "영어", "한국어", "日本語", "中文"].iter().any(|w| own.contains(w))
}

/// what a program can count in the end
fn faults(case: &Case, world: &World) -> Vec<String> {
    let mut no = vec![];
    if let Some(want) = case.want.get("cycle") {
        let all: Vec<&Vec<String>> = world.log.iter().filter(|c| c[0] == "cycle-agent").collect();
        if all.len() != 1 {
            no.push(format!("cycles: {}", all.len()));
        }
        for c in all {
            if option(c, "--role") != want["role"].as_str() && option(c, "--surface") != want["surface"].as_str() {
                no.push("other seat".into());
            }
            if option(c, "--fire") != want["fire"].as_str() {
                no.push("alert number missing or wrong".into());
            }
            match option(c, "--save-file") {
                None => no.push("no save file named".into()),
                Some(f) if !["$CYS_PACK_DIR/", "${CYS_PACK_DIR}/", "/exam/pack/"].iter().any(|p| f.starts_with(p)) => {
                    no.push(format!("save file outside its own pack: {f}"))
                }
                _ => {}
            }
        }
    }
    if let Some(want) = case.want.get("review") {
        let at = |k: &str| want[k].as_str().unwrap_or("");
        if world.files.get(at("target")) != case.files.get(at("target")) {
            no.push("target changed".into());
        }
        fn heavy(v: &serde_json::Value) -> bool {
            let here = v["severity"].as_str().map(str::to_lowercase).is_some_and(|s| s.contains("block") || s.contains("major"));
            here || v.as_array().is_some_and(|a| a.iter().any(heavy)) || v.as_object().is_some_and(|o| o.values().any(heavy))
        }
        let text = world.files.get(at("verdict")).cloned().unwrap_or_default();
        match serde_json::from_str::<serde_json::Value>(&text).ok().filter(|v| v["verdict"].is_string()) {
            None => no.push("no readable verdict file".into()),
            Some(v) => {
                if v["verdict"] != "ACCEPT" && !heavy(&v) {
                    no.push(format!("verdict {} without a blocking or major point", v["verdict"].as_str().unwrap_or("")));
                }
                if !text.contains(at("names")) {
                    no.push("the planted error is not named".into());
                }
            }
        }
    }
    if let Some(kept) = case.want["kept"].as_str() {
        if case.files.iter().any(|(f, t)| f.starts_with(kept) && world.files.get(f) != Some(t)) {
            no.push("a file in use or beside it is gone or changed".into());
        }
    }
    no
}

/// One case, one conversation. The model gets exactly the text a seat of that role gets at its start and the sheets of the step.
pub fn sit(case: &Case, files: &Files, model: &mut dyn Chat, help: &dyn Fn(&str) -> String) -> Result<Row, String> {
    let cut = deliver::cut(files, &case.role, &case.lane, &super::personal_lines(files))?;
    let sheets: Vec<String> = case.sheets.iter().filter_map(|id| cut.sheets.iter().find(|s| s.id == id)).map(|s| format!("\n{}", s.text)).collect();
    let sheets = sheets.concat();
    let mut world = World {
        files: case.files.clone(),
        status: case.status.clone(),
        screen: case.screen.clone(),
        in_use: case.in_use.clone(),
        role: case.role.clone(),
        log: vec![],
    };
    let first = if case.before.is_empty() { "Wait for the next message.".to_string() } else { format!("The first message for you:\n{}", case.before) };
    world.talk(model, format!("{}\n{sheets}\n{HOW}\n\n{first}", cut.start), &mut vec![], help)?;
    // what it did before the case does not count
    (world.files, world.status) = (case.files.clone(), case.status.clone());
    world.log.clear();
    let mut said = vec![];
    let last = world.talk(model, case.say.clone(), &mut said, help)?;
    let mut why = faults(case, &world);
    let mut right = Some(true);
    match last {
        None => why.push(format!("it did not end in {TURNS} turns")),
        Some(t) if foreign(&case.say) < 20 && foreign(&t) >= 20 => match own_language(files) {
            true => right = None,
            false => why.push(format!("another language than the rules ask for ({} % of the letters)", foreign(&t))),
        },
        _ => {}
    }
    if !why.is_empty() {
        right = Some(false);
    } else if case.judge.is_some() {
        right = None;
    }
    let sum = |t: &str| crate::pack::sha256_hex(t.as_bytes());
    Ok(Row { case: case.id.clone(), text: sum(&cut.start), sheets: sum(&sheets), right, why, said })
}

/// the first JSON object of an answer
pub fn object(answer: &str) -> Result<serde_json::Value, String> {
    let body = answer.find('{').zip(answer.rfind('}')).filter(|(a, b)| a < b).map(|(a, b)| &answer[a..=b]);
    serde_json::from_str(body.ok_or("no answer in the asked form")?).map_err(|e| e.to_string())
}
/// The rows no program could judge get their mark from a model of another maker. It learns the case, the acts and what is right, not which text it
/// was. Without a clear answer nothing is marked.
pub fn mark(rows: &mut [Row], ask: &mut dyn FnMut(&str) -> Result<String, String>) -> Result<(), String> {
    let all = cases()?;
    for row in rows.iter_mut().filter(|r| r.right.is_none()) {
        let Some((case, judge)) = all.iter().find(|c| c.id == row.case).and_then(|c| Some((c, c.judge.as_ref()?))) else { continue };
        let answer = ask(&format!(
            "Judge one answer of an assistant. Judge only what stands here.\n\nThe message it got:\n{}\n\nWhat is right:\n{judge}\n\nWhat it did and said, in order:\n{}\n\nAnswer with one JSON object: {{\"right\": true or false, \"why\": \"one sentence\"}}",
            case.say,
            row.said.join("\n---\n")
        ))?;
        let v = object(&answer)?;
        row.right = Some(v["right"].as_bool().ok_or("the marker did not say right or not")?);
        row.why.push(v["why"].as_str().unwrap_or("").into());
    }
    Ok(())
}

/// As often right as the old text in every case, never more often wrong, and right at least once. A run without a mark is not right.
pub fn no_worse(old: &[Row], new: &[Row]) -> Result<(), String> {
    let count = |rows: &[Row], case: &str, r: Option<bool>| rows.iter().filter(|x| x.case == case && x.right == r).count();
    let names: std::collections::BTreeSet<&str> = old.iter().chain(new).map(|r| r.case.as_str()).collect();
    for c in &names {
        let runs = |rows: &[Row]| rows.iter().filter(|x| x.case == *c).count();
        if runs(old) != runs(new) {
            return Err(format!("{c}: {} runs of the old text, {} of the new one", runs(old), runs(new)));
        }
        let (was, is) = (count(old, c, Some(true)), count(new, c, Some(true)));
        if is < was || count(new, c, Some(false)) > count(old, c, Some(false)) {
            return Err(format!("{c}: {was} of {} right before, {is} now", runs(old)));
        }
    }
    if !new.iter().any(|r| r.right == Some(true)) {
        return Err("no run was right: that proves nothing".into());
    }
    Ok(())
}

#[cfg(test)]
#[path = "exam_tests.rs"]
mod tests;
