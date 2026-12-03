//! AUTOINSTALL-A(0.15.3) — 첫 설치 뒤 Claude Code · OpenAI Codex CLI · Antigravity CLI(agy)를
//! 동의를 받아 앱이 직접 설치하는 엔진과 동의 기록.
//!
//! 계약 문서: `round/_evidence/0153-autoinstall-impl/SEAM.md`(unit B 와의 이음매 — 결과 파일 경로·형식).
//! 불변식:
//!  * 성공 판정은 설치기 종료코드가 아니라 **전체 경로 `<cli> --version`** 뿐이다(네트워크가 막히면
//!    `curl | sh` 가 0 으로 끝난다 — MAC.md §3.4).
//!  * 설치 실패·거절·시간 초과는 앱 기동과 좌석 시작을 **절대** 막지 않는다(호출부가 fire-and-forget).
//!  * 자격 증명은 읽지도 쓰지도 않는다. 로그인은 사용자가 나중에 직접 한다.
//!
//! 이 파일은 OS 무관 순수 판정(경로 목록·동의 기록·결과 JSON)을 먼저 담고, 실행기는 뒤에 붙는다.
//! Windows 경로는 호스트 OS 와 무관하게 검증되도록 **문자열 함수**로 만든다(`\` 구분자 고정).

use std::path::PathBuf;

/// 설치 대상 CLI 셋. 결과 파일·동의 기록의 키는 [`Cli::key`] 다(agents.json 의 agy 어댑터 키는 `gemini` — 매핑은 unit B 몫).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Cli {
    Claude,
    Codex,
    Agy,
}

impl Cli {
    pub const ALL: [Cli; 3] = [Cli::Claude, Cli::Codex, Cli::Agy];

    /// 결과 파일·동의 기록의 키이자 바이너리 이름(확장자 제외).
    pub fn key(self) -> &'static str {
        match self {
            Cli::Claude => "claude",
            Cli::Codex => "codex",
            Cli::Agy => "agy",
        }
    }

    pub fn from_key(key: &str) -> Option<Cli> {
        Cli::ALL.into_iter().find(|c| c.key() == key)
    }

    /// agents.json 어댑터 키 → CLI(agy 의 어댑터 키는 `gemini`). 세 CLI 밖(grok 등)은 None.
    pub fn from_agent_key(agent: &str) -> Option<Cli> {
        match agent {
            "claude" => Some(Cli::Claude),
            "codex" => Some(Cli::Codex),
            "gemini" => Some(Cli::Agy),
            _ => None,
        }
    }

    /// 화면에 보이는 이름.
    pub fn display(self) -> &'static str {
        match self {
            Cli::Claude => "Claude Code",
            Cli::Codex => "OpenAI Codex CLI",
            Cli::Agy => "Antigravity CLI (agy)",
        }
    }

    /// 공급사(동의 화면에 이름을 댄다).
    pub fn vendor(self) -> &'static str {
        match self {
            Cli::Claude => "Anthropic",
            Cli::Codex => "OpenAI",
            Cli::Agy => "Google",
        }
    }

    /// 공급사 약관 링크(동의 화면이 링크한다 — STEP0.md §7 에서 받아 본 주소).
    pub fn terms_urls(self) -> &'static [&'static str] {
        match self {
            Cli::Claude => &[
                "https://www.anthropic.com/legal/commercial-terms",
                "https://code.claude.com/docs/en/legal-and-compliance",
            ],
            Cli::Codex => &["https://openai.com/policies/terms-of-use/"],
            Cli::Agy => &["https://antigravity.google/terms", "https://policies.google.com/terms"],
        }
    }
}

/// 후보 경로 계산용 OS 구분(순수 함수 입력 — 호스트 cfg 와 무관하게 시험한다).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    /// macOS 와 그 밖의 unix.
    Unix,
    Windows,
}

impl Os {
    pub fn current() -> Os {
        if cfg!(windows) {
            Os::Windows
        } else {
            Os::Unix
        }
    }
}

/// 공급사 설치기 주소(동의 화면에 그대로 보인다). Windows 는 `.ps1`, 그 밖은 `.sh`.
pub fn vendor_source_url(cli: Cli, os: Os) -> &'static str {
    match (cli, os) {
        (Cli::Claude, Os::Unix) => "https://claude.ai/install.sh",
        (Cli::Claude, Os::Windows) => "https://claude.ai/install.ps1",
        (Cli::Codex, Os::Unix) => "https://chatgpt.com/codex/install.sh",
        (Cli::Codex, Os::Windows) => "https://chatgpt.com/codex/install.ps1",
        (Cli::Agy, Os::Unix) => "https://antigravity.google/cli/install.sh",
        (Cli::Agy, Os::Windows) => "https://antigravity.google/cli/install.ps1",
    }
}

/// 동의 화면에 보이는 **실제로 실행될 명령**(화면의 표시와 실행기의 인자가 같은 정의처에서 나온다).
/// unix 는 공급사 문서의 한 줄(Codex 는 문서화된 무인 형태 `CODEX_NON_INTERACTIVE=1`), Windows 는 `irm … | iex`
/// (정책 우회 인자 없음 — Restricted 에서 통과한다고 실측: RUNNER.md C4).
pub fn vendor_command_text(cli: Cli, os: Os) -> String {
    let url = vendor_source_url(cli, os);
    match (cli, os) {
        (Cli::Codex, Os::Unix) => format!("curl -fsSL {url} | CODEX_NON_INTERACTIVE=1 sh"),
        (_, Os::Unix) => format!("curl -fsSL {url} | bash"),
        (Cli::Codex, Os::Windows) => format!("$env:CODEX_NON_INTERACTIVE=1; irm {url} | iex"),
        (_, Os::Windows) => format!("irm {url} | iex"),
    }
}

/// 전체 경로 후보(우선순위 순). Windows 구분자는 `\` 로 고정한다.
/// `local_app_data` 가 없거나 비면 `<home>\AppData\Local` 로 대신한다.
/// unix: 네이티브 폴더(`~/.local/bin` — pane PATH 가 덧붙이는 폴더와 같다) → 홈브루 → `/usr/local/bin`.
/// Windows: 설치기가 쓰는 위치(claude `.local\bin`, codex `.codex\packages\standalone\current\bin` 와 `Programs\OpenAI\Codex\bin`,
/// agy `%LOCALAPPDATA%\agy\bin`) → 이미 있는 사람을 놓치지 않으려는 WinGet·npm shim 위치(중복 설치 방지용).
pub fn candidate_path_strings(cli: Cli, os: Os, home: &str, local_app_data: Option<&str>) -> Vec<String> {
    let key = cli.key();
    match os {
        Os::Unix => {
            let home = home.trim_end_matches('/');
            vec![
                format!("{home}/.local/bin/{key}"),
                format!("/opt/homebrew/bin/{key}"),
                format!("/usr/local/bin/{key}"),
            ]
        }
        Os::Windows => {
            let home = home.trim_end_matches('\\');
            let lad = match local_app_data.map(|l| l.trim_end_matches('\\')).filter(|l| !l.is_empty()) {
                Some(l) => l.to_string(),
                None => format!(r"{home}\AppData\Local"),
            };
            let mut v: Vec<String> = Vec::new();
            match cli {
                Cli::Claude => v.push(format!(r"{home}\.local\bin\claude.exe")),
                Cli::Codex => {
                    v.push(format!(r"{home}\.codex\packages\standalone\current\bin\codex.exe"));
                    v.push(format!(r"{lad}\Programs\OpenAI\Codex\bin\codex.exe"));
                }
                Cli::Agy => v.push(format!(r"{lad}\agy\bin\agy.exe")),
            }
            v.push(format!(r"{lad}\Microsoft\WinGet\Links\{key}.exe"));
            v.push(format!(r"{home}\AppData\Roaming\npm\{key}.cmd"));
            v
        }
    }
}

/// [`candidate_path_strings`] 의 `PathBuf` 판(실행기가 쓴다).
pub fn candidate_paths(cli: Cli, os: Os, home: &str, local_app_data: Option<&str>) -> Vec<PathBuf> {
    candidate_path_strings(cli, os, home, local_app_data).into_iter().map(PathBuf::from).collect()
}

// ───────────────────────────── 동의 기록 ─────────────────────────────

/// 사용자가 동의 화면을 떠난 방식.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    InstallSelected,
    NotNow,
    /// 창을 닫았다(ESC·바깥 클릭·닫기) — 아무것도 설치하지 않는다. "지금은 아님"과 같이 취급한다.
    Closed,
}

impl Decision {
    pub fn as_str(self) -> &'static str {
        match self {
            Decision::InstallSelected => "install_selected",
            Decision::NotNow => "not_now",
            Decision::Closed => "closed",
        }
    }

    fn parse(s: &str) -> Option<Decision> {
        [Decision::InstallSelected, Decision::NotNow, Decision::Closed].into_iter().find(|d| d.as_str() == s)
    }
}

/// 동의 기록(`~/.cys/agent-cli-consent.json`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsentRecord {
    pub decision: Decision,
    pub decided_at: String,
    pub selected: Vec<Cli>,
}

/// 기록 파일의 읽기 결과 — 없음·있음·읽을 수 없음을 구분한다(읽을 수 없는 기록은 다시 묻지 않는다).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsentState {
    Absent,
    Recorded(ConsentRecord),
    Unreadable,
}

/// 사용자가 누른 단추.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConsentAction {
    InstallSelected,
    NotNow,
    Closed,
}

/// 단추와 체크 상태에서 기록을 만든다. 체크가 하나도 없는 "선택 설치"는 설치할 것이 없으므로 "지금은 아님"이다.
/// "지금은 아님"·닫기는 체크 상태와 무관하게 선택 없음이다. 순서는 [`Cli::ALL`] 순서로 정규화한다.
pub fn make_consent(action: ConsentAction, ticked: &[Cli], now: &str) -> ConsentRecord {
    let mut selected: Vec<Cli> = Cli::ALL.into_iter().filter(|c| ticked.contains(c)).collect();
    let decision = match action {
        ConsentAction::InstallSelected if !selected.is_empty() => Decision::InstallSelected,
        ConsentAction::InstallSelected | ConsentAction::NotNow => Decision::NotNow,
        ConsentAction::Closed => Decision::Closed,
    };
    if decision != Decision::InstallSelected {
        selected.clear();
    }
    ConsentRecord { decision, decided_at: now.to_string(), selected }
}

/// 기록 파일 본문(SEAM.md §3). 자격 증명·계정 이름은 담지 않는다.
pub fn consent_to_json(rec: &ConsentRecord) -> String {
    let v = serde_json::json!({
        "schema": 1,
        "decision": rec.decision.as_str(),
        "decided_at": rec.decided_at,
        "selected": rec.selected.iter().map(|c| c.key()).collect::<Vec<_>>(),
    });
    serde_json::to_string_pretty(&v).unwrap_or_default() + "\n"
}

/// 기록 본문 → 상태. 형식이 어긋난 본문은 `Unreadable`(없음이 아니다 — 읽을 수 없는 기록은 다시 묻지 않는다).
pub fn parse_consent(text: &str) -> ConsentState {
    let parsed = (|| {
        let v: serde_json::Value = serde_json::from_str(text).ok()?;
        if v.get("schema")?.as_i64()? != 1 {
            return None;
        }
        let decision = Decision::parse(v.get("decision")?.as_str()?)?;
        let decided_at = v.get("decided_at")?.as_str()?.to_string();
        let mut selected = Vec::new();
        for k in v.get("selected")?.as_array()? {
            selected.push(Cli::from_key(k.as_str()?)?);
        }
        Some(ConsentRecord { decision, decided_at, selected })
    })();
    match parsed {
        Some(r) => ConsentState::Recorded(r),
        None => ConsentState::Unreadable,
    }
}

/// 화면을 **자동으로** 띄울지. 기록이 없고(읽을 수 없는 기록도 "있음"으로 본다) 빠진 CLI 가 있을 때만.
/// 메뉴에서 다시 여는 것은 이 판정과 무관하게 언제나 된다.
pub fn should_auto_show(state: &ConsentState, missing: &[Cli]) -> bool {
    matches!(state, ConsentState::Absent) && !missing.is_empty()
}

/// 화면을 열 때 체크박스의 기본값 — 아직 없는 CLI 는 켜짐, 이미 있는 CLI 는 꺼짐(이미 있다고 표시).
pub fn default_ticks(present: &[Cli]) -> Vec<Cli> {
    Cli::ALL.into_iter().filter(|c| !present.contains(c)).collect()
}

// ───────────────────────────── 설치 엔진 ─────────────────────────────

use crate::{ChildLifetime, SpawnPolicy};
use std::collections::VecDeque;
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

/// 실패 상세로 남기는 공급사 출력의 마지막 줄 수와 줄 길이 상한(SEAM.md §1).
pub const TAIL_LINES: usize = 12;
pub const TAIL_LINE_CHARS: usize = 300;
/// 설치기 하나의 시간 상한 — 러너 실측 9~69 초, 가정용 회선은 더 느리다. 네트워크가 막히면 curl 이 곧 끝나므로(7) 이 상한은
/// "연결은 됐는데 멈춘" 경우의 마지막 방어다.
pub const INSTALLER_TIMEOUT: Duration = Duration::from_secs(600);
/// 존재 확인(`<경로> --version`) 상한.
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

/// 자식 프로세스 한 건의 명세(프로그램·인자·추가 환경). 부모 환경은 물려받고 `env` 가 덮는다.
#[derive(Debug, Clone)]
pub struct CommandSpec {
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

/// 자식 실행 결과. `rc` 가 없으면 신호로 끝났거나 시간 초과·기동 실패다.
#[derive(Debug, Default, Clone)]
pub struct Captured {
    pub rc: Option<i32>,
    pub timed_out: bool,
    pub spawn_error: Option<String>,
    pub first_stdout_line: Option<String>,
    /// stdout+stderr 의 마지막 줄들(ANSI 제거, 줄당 상한, 최대 [`TAIL_LINES`]).
    pub tail: Vec<String>,
}

/// 자식을 **자기 세션**에서 돌리고(unix `setsid` → 시간 초과 시 그룹 전체를 죽일 수 있다) 시간 상한을 건다.
/// stdin 은 닫는다(설치기의 질문이 영원히 기다리지 않게). 출력은 전부 모아 마지막 줄들만 남긴다.
pub fn run_capture(spec: &CommandSpec, timeout: Duration) -> Captured {
    let mut cmd = std::process::Command::new(&spec.program);
    cmd.args(&spec.args);
    for (k, v) in &spec.env {
        cmd.env(k, v);
    }
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    cmd.spawn_policy(ChildLifetime::GroupScoped);
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            return Captured { spawn_error: Some(format!("{}: {e}", spec.program)), ..Captured::default() };
        }
    };
    let tail: Arc<Mutex<VecDeque<String>>> = Arc::new(Mutex::new(VecDeque::new()));
    let first_out: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let (done_tx, done_rx) = mpsc::channel::<()>();
    let mut readers = 0usize;
    if let Some(out) = child.stdout.take() {
        readers += 1;
        spawn_line_reader(out, Arc::clone(&tail), Some(Arc::clone(&first_out)), done_tx.clone());
    }
    if let Some(err) = child.stderr.take() {
        readers += 1;
        spawn_line_reader(err, Arc::clone(&tail), None, done_tx.clone());
    }
    drop(done_tx);
    let start = Instant::now();
    let mut rc = None;
    let mut timed_out = false;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                rc = status.code();
                break;
            }
            Ok(None) => {}
            Err(_) => break,
        }
        if start.elapsed() >= timeout {
            timed_out = true;
            kill_tree(child.id());
            let _ = child.kill();
            let _ = child.wait();
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    // 읽기 스레드는 파이프가 닫히면 끝난다. 손자가 파이프를 쥔 채 그룹을 빠져나갔다면 영원히 안 끝나므로 **기다림에도 상한**을 둔다.
    for _ in 0..readers {
        if done_rx.recv_timeout(Duration::from_secs(3)).is_err() {
            break;
        }
    }
    let tail: Vec<String> = tail.lock().map(|t| t.iter().cloned().collect()).unwrap_or_default();
    let first_stdout_line = first_out.lock().ok().and_then(|f| f.clone());
    Captured { rc, timed_out, spawn_error: None, first_stdout_line, tail }
}

/// 자식 한 줄을 읽어(`\n`·`\r` 구분 — curl 진행 막대 대비) ANSI 를 벗기고 마지막 [`TAIL_LINES`] 줄만 남긴다.
fn spawn_line_reader<R: std::io::Read + Send + 'static>(
    mut stream: R,
    tail: Arc<Mutex<VecDeque<String>>>,
    first_out: Option<Arc<Mutex<Option<String>>>>,
    done: mpsc::Sender<()>,
) {
    std::thread::spawn(move || {
        let mut pending: Vec<u8> = Vec::new();
        let mut buf = [0u8; 4096];
        let push = |raw: &[u8]| {
            let clean = strip_ansi_escapes::strip(raw);
            let text = String::from_utf8_lossy(&clean);
            let line: String = text.trim().chars().take(TAIL_LINE_CHARS).collect();
            if line.is_empty() {
                return;
            }
            if let Some(first) = &first_out {
                if let Ok(mut f) = first.lock() {
                    if f.is_none() {
                        *f = Some(line.clone());
                    }
                }
            }
            if let Ok(mut t) = tail.lock() {
                t.push_back(line);
                while t.len() > TAIL_LINES {
                    t.pop_front();
                }
            }
        };
        loop {
            match stream.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    for &b in &buf[..n] {
                        if b == b'\n' || b == b'\r' {
                            push(&pending);
                            pending.clear();
                        } else {
                            pending.push(b);
                        }
                    }
                }
            }
        }
        push(&pending);
        let _ = done.send(());
    });
}

/// 시간 초과 시 자식의 **프로세스 트리 전체**를 죽인다. unix: `setsid` 로 자식 pid 가 곧 그룹 id 다 → `killpg`.
/// Windows: `taskkill /T /F`(창 정책은 같은 체인에서 건다).
fn kill_tree(pid: u32) {
    #[cfg(unix)]
    {
        // SAFETY: killpg 는 시그널 전달뿐이다. pid 는 방금 spawn 한 자식(= setsid 로 만든 그룹의 리더)이다.
        unsafe {
            libc::killpg(pid as libc::pid_t, libc::SIGKILL);
        }
    }
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .spawn_policy(ChildLifetime::Attached)
            .output();
    }
}

/// `<경로> --version` 이 상한 안에 종료코드 0 으로 답하면 그 첫 줄(없으면 None).
pub fn probe_version(path: &Path, timeout: Duration) -> Option<String> {
    let spec = CommandSpec { program: path.to_string_lossy().into_owned(), args: vec!["--version".into()], env: vec![] };
    let cap = run_capture(&spec, timeout);
    if cap.rc == Some(0) && !cap.timed_out {
        cap.first_stdout_line
    } else {
        None
    }
}

/// 설치기 명세(OS별). unix 는 `bash -c "set -o pipefail; <화면에 보이는 명령>"`, Windows 는 자식 PowerShell(정책 우회·상승 없음).
/// `shell` 은 사용자의 로그인 셸(Codex 설치기가 프로필 파일을 고르는 기준 — X3).
pub fn vendor_installer(cli: Cli, os: Os, home: &str, shell: Option<&str>) -> CommandSpec {
    let text = vendor_command_text(cli, os);
    match os {
        Os::Unix => CommandSpec {
            program: "/bin/bash".into(),
            args: vec!["-c".into(), format!("set -o pipefail; {text}")],
            env: vec![
                ("HOME".into(), home.into()),
                ("SHELL".into(), shell.filter(|s| !s.is_empty()).unwrap_or("/bin/zsh").into()),
            ],
        },
        Os::Windows => {
            // PATH 가로채기를 피하려고 시스템 폴더의 전체 경로를 쓴다. 상승·정책 우회 인자는 없다(Restricted 에서 통과 — RUNNER.md C4).
            let root = std::env::var("SystemRoot").ok().filter(|r| !r.is_empty()).unwrap_or_else(|| r"C:\Windows".into());
            CommandSpec {
                program: format!(r"{}\System32\WindowsPowerShell\v1.0\powershell.exe", root.trim_end_matches('\\')),
                args: vec!["-NoProfile".into(), "-NonInteractive".into(), "-Command".into(), text],
                env: vec![],
            }
        }
    }
}

/// CLI 하나의 결과.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// 이 실행이 건드리기 전에 이미 `--version` 에 답했다.
    Present,
    /// 이 실행이 설치했고 `--version` 이 답한다.
    Installed,
    Failed,
    TimedOut,
    /// 사용자가 체크를 껐다.
    Declined,
    Pending,
    Running,
}

impl Verdict {
    pub fn as_str(self) -> &'static str {
        match self {
            Verdict::Present => "present",
            Verdict::Installed => "installed",
            Verdict::Failed => "failed",
            Verdict::TimedOut => "timed_out",
            Verdict::Declined => "declined",
            Verdict::Pending => "pending",
            Verdict::Running => "running",
        }
    }

    /// 결과 파일의 판정 문자열 → 판정(모르는 문자열은 None).
    pub fn parse(s: &str) -> Option<Verdict> {
        [
            Verdict::Present,
            Verdict::Installed,
            Verdict::Failed,
            Verdict::TimedOut,
            Verdict::Declined,
            Verdict::Pending,
            Verdict::Running,
        ]
        .into_iter()
        .find(|v| v.as_str() == s)
    }
}

#[derive(Debug, Clone)]
pub struct CliOutcome {
    pub cli: Cli,
    pub selected: bool,
    pub verdict: Verdict,
    pub path: Option<PathBuf>,
    pub version: Option<String>,
    pub detail: Option<String>,
    pub seconds: u64,
}

/// 한 번의 실행 상태 — 결과 파일(SEAM.md §1)의 원본. `outcomes` 는 항상 [`Cli::ALL`] 순서 세 칸이다.
#[derive(Debug, Clone)]
pub struct RunState {
    pub run_id: String,
    pub app_version: String,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub outcomes: Vec<CliOutcome>,
}

impl RunState {
    pub fn done(&self) -> bool {
        self.finished_at.is_some()
    }
}

/// SEAM.md §1 의 결과 파일 본문.
pub fn run_state_json(s: &RunState) -> String {
    let mut clis = serde_json::Map::new();
    for o in &s.outcomes {
        let path = o.path.as_ref().map(|p| p.to_string_lossy().into_owned());
        let bin_dir = o.path.as_ref().and_then(|p| p.parent()).map(|d| d.to_string_lossy().into_owned());
        clis.insert(
            o.cli.key().to_string(),
            serde_json::json!({
                "selected": o.selected,
                "verdict": o.verdict.as_str(),
                "path": path,
                "bin_dir": bin_dir,
                "version": o.version,
                "detail": o.detail,
                "seconds": o.seconds,
            }),
        );
    }
    let v = serde_json::json!({
        "schema": 1,
        "state": if s.done() { "done" } else { "running" },
        "run_id": s.run_id,
        "app_version": s.app_version,
        "started_at": s.started_at,
        "finished_at": s.finished_at,
        "clis": clis,
    });
    serde_json::to_string_pretty(&v).unwrap_or_default() + "\n"
}

/// 실행 계획. 후보 경로·설치기·시간 상한을 전부 안에 담아 시험이 네트워크·실제 홈 없이 같은 코드를 돈다.
pub struct Plan {
    pub selected: Vec<Cli>,
    pub installers: Vec<(Cli, CommandSpec)>,
    pub candidates: Vec<(Cli, Vec<PathBuf>)>,
    pub installer_timeout: Duration,
    pub probe_timeout: Duration,
    pub run_id: String,
    pub app_version: String,
    pub now: fn() -> String,
    /// 앞선 실행이 결과 파일에 남긴 칸(FIX1 MAJOR-1) — 이번 선택 밖의 CLI 를 그대로 보존하는 근거. 없으면 빈 목록.
    pub prior: Vec<(Cli, PriorEntry)>,
}

/// 앞선 실행의 한 칸(결과 파일에서 읽은 것). 다음 실행은 이것을 지우지 않고 전체 경로로 다시 확인해 이어 적는다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PriorEntry {
    pub verdict: Verdict,
    pub path: Option<PathBuf>,
    pub version: Option<String>,
    pub detail: Option<String>,
}

/// 결과 파일 본문 → 앞선 칸들([`Cli::ALL`] 순서). 읽을 수 없는 본문·다른 schema 는 빈 목록, 모르는 CLI 키·모르는 판정·
/// 끝나지 않은 판정(pending·running)의 칸은 건너뛴다(옛 형식·손으로 고친 파일이 엔진을 넘어뜨리지 않는다).
/// 여기서 읽은 `path` 는 표시·비교용일 뿐 실행하지 않는다 — 다시 확인은 언제나 엔진 자신의 후보 경로로 한다.
pub fn parse_prior(json_text: &str) -> Vec<(Cli, PriorEntry)> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json_text) else {
        return Vec::new();
    };
    if v.get("schema").and_then(|s| s.as_i64()) != Some(1) {
        return Vec::new();
    }
    let Some(clis) = v.get("clis").and_then(|c| c.as_object()) else {
        return Vec::new();
    };
    let text = |e: &serde_json::Value, k: &str| e.get(k).and_then(|x| x.as_str()).map(str::to_string);
    Cli::ALL
        .iter()
        .filter_map(|&cli| {
            let e = clis.get(cli.key()).filter(|e| e.is_object())?;
            let verdict = Verdict::parse(e.get("verdict")?.as_str()?)?;
            if matches!(verdict, Verdict::Pending | Verdict::Running) {
                return None;
            }
            Some((
                cli,
                PriorEntry { verdict, path: text(e, "path").map(PathBuf::from), version: text(e, "version"), detail: text(e, "detail") },
            ))
        })
        .collect()
}

/// 이 홈의 결과 파일에서 앞선 칸들을 읽는다. 앱이 설치 도중 꺼져 `running` 으로 남은 파일은 먼저 끝난 것으로 고친다
/// (그 실행은 이미 없다 — 지금 실행은 게이트를 쥔 이 실행뿐이다). 파일이 없거나 읽을 수 없으면 빈 목록.
pub fn read_prior(home: &Path) -> Vec<(Cli, PriorEntry)> {
    match std::fs::read_to_string(result_path(home)) {
        Ok(text) => parse_prior(&normalize_stale_run(&text, false)),
        Err(_) => Vec::new(),
    }
}

/// 선택된 CLI 를 차례로: 이미 있으면 건너뛰고(present), 없으면 설치기를 돌린 뒤 **전체 경로 `--version`** 으로만 판정한다.
/// 한 CLI 의 실패·시간 초과가 다른 CLI 를 막지 않는다. 상태가 바뀔 때마다 `sink` 를 부른다(결과 파일·화면 갱신용).
pub fn run_plan(plan: &Plan, sink: &mut dyn FnMut(&RunState)) -> RunState {
    let mut state = initial_state(plan, (plan.now)());
    sink(&state);
    for i in 0..state.outcomes.len() {
        if !state.outcomes[i].selected {
            continue;
        }
        let cli = state.outcomes[i].cli;
        state.outcomes[i].verdict = Verdict::Running;
        sink(&state);
        let started = Instant::now();
        let result = run_one(plan, cli);
        let o = &mut state.outcomes[i];
        o.verdict = result.verdict;
        o.path = result.path;
        o.version = result.version;
        o.detail = result.detail;
        o.seconds = started.elapsed().as_secs();
        sink(&state);
    }
    state.finished_at = Some((plan.now)());
    sink(&state);
    state
}

/// 실행 시작 상태: 고른 CLI 는 pending, 나머지는 [`carried`](앞선 실행의 칸을 전체 경로로 다시 확인해 이어 적는다 —
/// FIX1 MAJOR-1: 재시도·일부 설치가 앞서 설치된 CLI 를 declined/null 로 지우지 않는다). 세 칸은 [`Cli::ALL`] 순서.
fn initial_state(plan: &Plan, started_at: String) -> RunState {
    RunState {
        run_id: plan.run_id.clone(),
        app_version: plan.app_version.clone(),
        started_at,
        finished_at: None,
        outcomes: Cli::ALL
            .iter()
            .map(|&cli| {
                let selected = plan.selected.contains(&cli);
                let (verdict, path, version, detail) =
                    if selected { (Verdict::Pending, None, None, None) } else { carried(plan, cli) };
                CliOutcome { cli, selected, verdict, path, version, detail, seconds: 0 }
            })
            .collect(),
    }
}

struct OneResult {
    verdict: Verdict,
    path: Option<PathBuf>,
    version: Option<String>,
    detail: Option<String>,
}

/// 이번 선택 밖의 CLI 칸: 엔진의 후보 경로로 `--version` 을 다시 묻는다.
/// - 답하면: 앞서 이 엔진이 설치했으면 installed, 아니면 present(경로·버전은 지금 답한 것).
/// - 답하지 않는데 앞서 installed/present 였으면: failed + "no longer answers"(사용자가 지웠다 — 옛 판정이 살아남지 않는다).
/// - 답하지 않고 앞서 failed/timed_out 이었으면: 그 판정과 상세를 그대로.
/// - 그 밖(앞선 칸 없음·declined): declined.
fn carried(plan: &Plan, cli: Cli) -> (Verdict, Option<PathBuf>, Option<String>, Option<String>) {
    let prior = plan.prior.iter().find(|(c, _)| *c == cli).map(|(_, e)| e);
    if let Some((path, version)) = first_answering(&candidates_of(plan, cli), plan.probe_timeout) {
        let verdict = if prior.map(|e| e.verdict) == Some(Verdict::Installed) { Verdict::Installed } else { Verdict::Present };
        return (verdict, Some(path), Some(version), None);
    }
    match prior {
        Some(e) if matches!(e.verdict, Verdict::Installed | Verdict::Present) => (
            Verdict::Failed,
            None,
            None,
            Some(format!(
                "{} no longer answers --version (it was {} in an earlier run); press retry to install it again",
                cli.key(),
                e.verdict.as_str()
            )),
        ),
        Some(e) if matches!(e.verdict, Verdict::Failed | Verdict::TimedOut) => (e.verdict, None, None, e.detail.clone()),
        _ => (Verdict::Declined, None, None, None),
    }
}

fn candidates_of(plan: &Plan, cli: Cli) -> Vec<PathBuf> {
    plan.candidates.iter().find(|(c, _)| *c == cli).map(|(_, v)| v.clone()).unwrap_or_default()
}

/// 후보를 앞에서부터 `--version` 으로 물어 처음 답하는 것.
fn first_answering(candidates: &[PathBuf], timeout: Duration) -> Option<(PathBuf, String)> {
    candidates.iter().find_map(|p| probe_version(p, timeout).map(|v| (p.clone(), v)))
}

fn run_one(plan: &Plan, cli: Cli) -> OneResult {
    let candidates = candidates_of(plan, cli);
    if let Some((path, version)) = first_answering(&candidates, plan.probe_timeout) {
        return OneResult { verdict: Verdict::Present, path: Some(path), version: Some(version), detail: None };
    }
    let Some((_, spec)) = plan.installers.iter().find(|(c, _)| *c == cli) else {
        return OneResult {
            verdict: Verdict::Failed,
            path: None,
            version: None,
            detail: Some(format!("no installer is defined for {}", cli.key())),
        };
    };
    let cap = run_capture(spec, plan.installer_timeout);
    // 판정은 종료코드가 아니라 **전체 경로 `--version`** 이다 — 시간 초과 뒤에도 바이너리가 답하면 설치된 것이다.
    if let Some((path, version)) = first_answering(&candidates, plan.probe_timeout) {
        return OneResult { verdict: Verdict::Installed, path: Some(path), version: Some(version), detail: None };
    }
    // 상세 = 공급사 출력의 마지막 줄들. 우리 쪽 설명 한 줄은 그 줄들이 설명하지 못하는 경우(기동 실패·시간 초과·출력 없음)에만 붙이고,
    // 전체는 [`TAIL_LINES`] 줄을 넘기지 않는다.
    let mut lines = cap.tail.clone();
    let note = if let Some(e) = &cap.spawn_error {
        Some(format!("could not start the installer: {e}"))
    } else if cap.timed_out {
        Some(format!("the installer did not finish within {} s and was stopped", plan.installer_timeout.as_secs()))
    } else if lines.is_empty() {
        Some(format!(
            "the installer ended (exit code {}) without output and {} does not answer --version",
            cap.rc.map_or("none".to_string(), |c| c.to_string()),
            cli.key()
        ))
    } else {
        None
    };
    lines.extend(note);
    let drop_front = lines.len().saturating_sub(TAIL_LINES);
    lines.drain(..drop_front);
    OneResult {
        verdict: if cap.timed_out { Verdict::TimedOut } else { Verdict::Failed },
        path: None,
        version: None,
        detail: Some(lines.join("\n")),
    }
}

/// 한 번에 한 실행만 — 두 번째 시작은 거절한다(자식을 또 낳지 않는다).
pub struct RunGate(AtomicBool);

pub struct GateGuard<'a>(&'a RunGate);

impl RunGate {
    pub const fn new() -> RunGate {
        RunGate(AtomicBool::new(false))
    }

    pub fn try_begin(&self) -> Option<GateGuard<'_>> {
        self.0.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).ok().map(|_| GateGuard(self))
    }
}

impl Default for RunGate {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for GateGuard<'_> {
    fn drop(&mut self) {
        (self.0).0.store(false, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAC_HOME: &str = "/Users/홍 길동";
    const WIN_HOME: &str = r"C:\Users\홍 길동";
    const WIN_LAD: &str = r"C:\Users\홍 길동\AppData\Local";

    #[test]
    fn cli_identity_is_stable_and_complete() {
        assert_eq!(Cli::ALL.map(|c| c.key()), ["claude", "codex", "agy"]);
        for c in Cli::ALL {
            assert_eq!(Cli::from_key(c.key()), Some(c), "key 왕복 {c:?}");
            assert!(!c.vendor().is_empty() && !c.display().is_empty());
            assert!(!c.terms_urls().is_empty(), "{c:?} 약관 링크가 없다");
            assert!(c.terms_urls().iter().all(|u| u.starts_with("https://")), "{c:?} 약관 링크는 https");
        }
        assert_eq!(Cli::from_key("gemini"), None, "agents.json 키(gemini)는 이 파일의 키가 아니다");
        assert_eq!(Cli::Claude.vendor(), "Anthropic");
        assert_eq!(Cli::Codex.vendor(), "OpenAI");
        assert_eq!(Cli::Agy.vendor(), "Google");
    }

    #[test]
    fn vendor_sources_are_the_measured_vendor_urls() {
        assert_eq!(vendor_source_url(Cli::Claude, Os::Unix), "https://claude.ai/install.sh");
        assert_eq!(vendor_source_url(Cli::Claude, Os::Windows), "https://claude.ai/install.ps1");
        assert_eq!(vendor_source_url(Cli::Codex, Os::Unix), "https://chatgpt.com/codex/install.sh");
        assert_eq!(vendor_source_url(Cli::Codex, Os::Windows), "https://chatgpt.com/codex/install.ps1");
        assert_eq!(vendor_source_url(Cli::Agy, Os::Unix), "https://antigravity.google/cli/install.sh");
        assert_eq!(vendor_source_url(Cli::Agy, Os::Windows), "https://antigravity.google/cli/install.ps1");
    }

    #[test]
    fn vendor_command_text_names_the_source_and_codex_unattended_form() {
        for os in [Os::Unix, Os::Windows] {
            for c in Cli::ALL {
                assert!(vendor_command_text(c, os).contains(vendor_source_url(c, os)), "{c:?}/{os:?}: 명령에 설치기 주소가 없다");
            }
        }
        assert!(vendor_command_text(Cli::Codex, Os::Unix).contains("CODEX_NON_INTERACTIVE=1"));
        assert!(vendor_command_text(Cli::Codex, Os::Windows).contains("CODEX_NON_INTERACTIVE"));
        assert!(!vendor_command_text(Cli::Claude, Os::Unix).contains("sudo"), "sudo 금지");
        assert!(!vendor_command_text(Cli::Claude, Os::Windows).contains("-ExecutionPolicy"), "정책 우회 인자를 달지 않는다(Restricted 로 통과 실측)");
    }

    #[test]
    fn unix_candidates_put_the_native_folder_first_and_keep_spaces() {
        for c in Cli::ALL {
            let v = candidate_path_strings(c, Os::Unix, MAC_HOME, None);
            assert_eq!(v[0], format!("{MAC_HOME}/.local/bin/{}", c.key()), "{c:?}: 첫 후보는 네이티브 폴더");
            assert!(v.contains(&format!("/opt/homebrew/bin/{}", c.key())), "{c:?}: 홈브루 후보");
            assert!(v.contains(&format!("/usr/local/bin/{}", c.key())), "{c:?}: /usr/local 후보");
            assert!(v.iter().all(|p| p.starts_with('/')), "{c:?}: 후보는 모두 절대경로 {v:?}");
        }
    }

    #[test]
    fn windows_candidates_are_windows_shaped_whatever_the_host() {
        let claude = candidate_path_strings(Cli::Claude, Os::Windows, WIN_HOME, Some(WIN_LAD));
        assert_eq!(claude[0], format!(r"{WIN_HOME}\.local\bin\claude.exe"));
        let codex = candidate_path_strings(Cli::Codex, Os::Windows, WIN_HOME, Some(WIN_LAD));
        assert!(codex.contains(&format!(r"{WIN_HOME}\.codex\packages\standalone\current\bin\codex.exe")), "{codex:?}");
        assert!(codex.contains(&format!(r"{WIN_LAD}\Programs\OpenAI\Codex\bin\codex.exe")), "{codex:?}");
        let agy = candidate_path_strings(Cli::Agy, Os::Windows, WIN_HOME, Some(WIN_LAD));
        assert_eq!(agy[0], format!(r"{WIN_LAD}\agy\bin\agy.exe"), "agy 는 %LOCALAPPDATA%\\agy\\bin (RUNNER-3CLI G1)");
        for c in Cli::ALL {
            for p in candidate_path_strings(c, Os::Windows, WIN_HOME, Some(WIN_LAD)) {
                assert!(!p.contains('/'), "{c:?}: Windows 후보에 `/` 가 섞였다: {p}");
                assert!(p.ends_with(".exe") || p.ends_with(".cmd"), "{c:?}: 실행 확장자가 아니다: {p}");
            }
        }
    }

    #[test]
    fn windows_candidates_fall_back_when_localappdata_is_missing() {
        let agy = candidate_path_strings(Cli::Agy, Os::Windows, WIN_HOME, None);
        assert_eq!(agy[0], format!(r"{WIN_HOME}\AppData\Local\agy\bin\agy.exe"));
        let empty = candidate_path_strings(Cli::Agy, Os::Windows, WIN_HOME, Some(""));
        assert_eq!(empty[0], agy[0], "빈 LOCALAPPDATA 는 없는 것과 같다");
    }

    #[test]
    fn consent_agree_all_records_every_cli_in_fixed_order() {
        let r = make_consent(ConsentAction::InstallSelected, &[Cli::Agy, Cli::Claude, Cli::Codex], "2026-12-02T00:00:00Z");
        assert_eq!(r.decision, Decision::InstallSelected);
        assert_eq!(r.selected, vec![Cli::Claude, Cli::Codex, Cli::Agy], "ALL 순서로 정규화");
        assert_eq!(r.decided_at, "2026-12-02T00:00:00Z");
    }

    #[test]
    fn consent_agree_some_keeps_only_the_ticked_and_dedups() {
        let r = make_consent(ConsentAction::InstallSelected, &[Cli::Agy, Cli::Claude, Cli::Agy], "t");
        assert_eq!(r.decision, Decision::InstallSelected);
        assert_eq!(r.selected, vec![Cli::Claude, Cli::Agy]);
    }

    #[test]
    fn consent_not_now_and_closed_install_nothing_even_with_ticks() {
        let n = make_consent(ConsentAction::NotNow, &Cli::ALL, "t");
        assert_eq!((n.decision, n.selected.is_empty()), (Decision::NotNow, true));
        let c = make_consent(ConsentAction::Closed, &Cli::ALL, "t");
        assert_eq!((c.decision, c.selected.is_empty()), (Decision::Closed, true));
    }

    #[test]
    fn consent_install_with_nothing_ticked_is_not_now() {
        let r = make_consent(ConsentAction::InstallSelected, &[], "t");
        assert_eq!((r.decision, r.selected.is_empty()), (Decision::NotNow, true));
    }

    #[test]
    fn consent_json_round_trips_and_has_the_seam_shape() {
        let r = make_consent(ConsentAction::InstallSelected, &[Cli::Claude, Cli::Agy], "2026-12-02T00:00:00Z");
        let text = consent_to_json(&r);
        let v: serde_json::Value = serde_json::from_str(&text).expect("JSON");
        assert_eq!(v["schema"], 1);
        assert_eq!(v["decision"], "install_selected");
        assert_eq!(v["decided_at"], "2026-12-02T00:00:00Z");
        assert_eq!(v["selected"], serde_json::json!(["claude", "agy"]));
        assert_eq!(parse_consent(&text), ConsentState::Recorded(r));
        for (a, s) in [(ConsentAction::NotNow, "not_now"), (ConsentAction::Closed, "closed")] {
            let v: serde_json::Value = serde_json::from_str(&consent_to_json(&make_consent(a, &[], "t"))).unwrap();
            assert_eq!(v["decision"], s);
        }
    }

    #[test]
    fn consent_garbage_is_unreadable_not_absent() {
        for bad in ["", "not json", "{}", r#"{"schema":1,"decision":"maybe","decided_at":"t","selected":[]}"#, r#"{"schema":2,"decision":"not_now","decided_at":"t","selected":[]}"#, r#"{"schema":1,"decision":"install_selected","decided_at":"t","selected":["claude","vim"]}"#] {
            assert_eq!(parse_consent(bad), ConsentState::Unreadable, "입력: {bad:?}");
        }
    }

    #[test]
    fn auto_show_only_when_never_decided_and_something_is_missing() {
        let rec = make_consent(ConsentAction::NotNow, &[], "t");
        assert!(should_auto_show(&ConsentState::Absent, &[Cli::Codex]));
        assert!(!should_auto_show(&ConsentState::Absent, &[]), "빠진 것이 없으면 묻지 않는다");
        for decided in [ConsentState::Recorded(rec), ConsentState::Unreadable] {
            assert!(!should_auto_show(&decided, &Cli::ALL), "한 번 떠난 화면은 자동으로 다시 뜨지 않는다: {decided:?}");
        }
        let closed = make_consent(ConsentAction::Closed, &[], "t");
        assert!(!should_auto_show(&ConsentState::Recorded(closed), &Cli::ALL), "닫기도 '한 번 보였다'");
    }

    #[test]
    fn reopen_defaults_tick_the_missing_and_not_the_present() {
        assert_eq!(default_ticks(&[]), vec![Cli::Claude, Cli::Codex, Cli::Agy]);
        assert_eq!(default_ticks(&[Cli::Claude]), vec![Cli::Codex, Cli::Agy]);
        assert!(default_ticks(&Cli::ALL).is_empty());
    }
}

// ───────────────────────────── 파일 입출력 · 운영 조립 ─────────────────────────────

/// 동의 기록 경로 `<home>/.cys/agent-cli-consent.json`(SEAM.md §3).
pub fn consent_path(home: &Path) -> PathBuf {
    home.join(".cys").join("agent-cli-consent.json")
}

/// 결과 파일 경로 `<home>/.cys/agent-cli-install.json`(SEAM.md §1).
pub fn result_path(home: &Path) -> PathBuf {
    home.join(".cys").join("agent-cli-install.json")
}

/// 같은 폴더의 임시 파일에 쓴 뒤 이름을 바꾼다(읽는 쪽이 반쯤 쓴 파일을 보지 않게). 폴더가 없으면 만든다.
/// 실패는 `Err` 로 돌려준다 — 기록 실패가 설치·앱을 멈추지 않게 호출부가 무시할 수 있어야 한다.
pub fn write_atomic(path: &Path, text: &str) -> Result<(), String> {
    use std::io::Write;
    let dir = path.parent().ok_or_else(|| format!("no parent folder: {}", path.display()))?;
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let tmp = dir.join(format!(".{name}.tmp-{}-{nanos}", std::process::id()));
    let written = (|| -> std::io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        Ok(())
    })();
    let result = written.and_then(|_| std::fs::rename(&tmp, path));
    if let Err(e) = result {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("{}: {e}", path.display()));
    }
    Ok(())
}

/// 동의 기록 읽기: 파일이 없으면 Absent, 읽을 수 없거나 형식이 어긋나면 Unreadable.
pub fn read_consent(home: &Path) -> ConsentState {
    match std::fs::read_to_string(consent_path(home)) {
        Ok(text) => parse_consent(&text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => ConsentState::Absent,
        Err(_) => ConsentState::Unreadable,
    }
}

pub fn write_consent(home: &Path, rec: &ConsentRecord) -> Result<(), String> {
    write_atomic(&consent_path(home), &consent_to_json(rec))
}

pub fn write_result(home: &Path, s: &RunState) -> Result<(), String> {
    write_atomic(&result_path(home), &run_state_json(s))
}

/// 화면을 떠난 결정을 기록한다 — 동의 파일의 유일한 쓰기 길(Tauri `agent_install_consent`).
/// 돌려주는 것: (파일에 남은 동의, 지금 설치를 시작할 CLI = 이번에 체크한 것).
/// FIX1 MAJOR-2: 앞선 기록이 "선택 설치"이면
/// - 다시 "선택 설치": 앞선 선택 ∪ 이번 선택으로 합쳐 적는다(두 번째 CLI 를 나중에 설치해도 앞서 동의한 CLI 가 남는다).
/// - "지금은 아님"·닫기: 파일을 건드리지 않고 앞선 기록을 그대로 돌려준다(설치 0).
/// 앞선 기록이 없거나·"지금은 아님"/닫기이거나·읽을 수 없으면 이번 결정을 그대로 적는다(처음 "지금은 아님"도 기록된다).
pub fn record_consent(home: &Path, action: ConsentAction, ticked: &[Cli], now: &str) -> Result<(ConsentRecord, Vec<Cli>), String> {
    let new = make_consent(action, ticked, now);
    let prior = match read_consent(home) {
        ConsentState::Recorded(r) if r.decision == Decision::InstallSelected => Some(r),
        _ => None,
    };
    let rec = match (prior, new.decision) {
        (Some(p), Decision::InstallSelected) => ConsentRecord {
            decision: Decision::InstallSelected,
            decided_at: new.decided_at.clone(),
            selected: Cli::ALL.into_iter().filter(|c| p.selected.contains(c) || new.selected.contains(c)).collect(),
        },
        (Some(p), _) => return Ok((p, Vec::new())),
        (None, _) => new.clone(),
    };
    write_consent(home, &rec)?;
    Ok((rec, new.selected))
}

/// 지금 시각(UTC, `2026-12-02T00:00:00Z` 형).
pub fn utc_now() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// 실행 식별자(`20261202T000000Z-<pid>`).
pub fn new_run_id() -> String {
    format!("{}-{}", chrono::Utc::now().format("%Y%m%dT%H%M%SZ"), std::process::id())
}

/// 운영용 계획: 후보 경로·설치기 명세·시간 상한을 이 OS 의 값으로 채운다. 설치기는 고른 CLI 만, 존재 확인 후보는 세 CLI 모두.
pub fn production_plan(
    selected: &[Cli],
    os: Os,
    home: &str,
    local_app_data: Option<&str>,
    shell: Option<&str>,
    app_version: &str,
) -> Plan {
    let selected: Vec<Cli> = Cli::ALL.into_iter().filter(|c| selected.contains(c)).collect();
    Plan {
        installers: selected.iter().map(|&c| (c, vendor_installer(c, os, home, shell))).collect(),
        candidates: Cli::ALL.iter().map(|&c| (c, candidate_paths(c, os, home, local_app_data))).collect(),
        selected,
        installer_timeout: INSTALLER_TIMEOUT,
        probe_timeout: PROBE_TIMEOUT,
        run_id: new_run_id(),
        app_version: app_version.to_string(),
        now: utc_now,
        prior: read_prior(Path::new(home)),
    }
}

/// 엔진이 예기치 않게 멈췄을 때 끝나지 않은 칸에 남기는 상세.
pub const ENGINE_FAULT_DETAIL: &str = "the install engine stopped unexpectedly before this CLI finished; press retry";

/// [`run_plan`] 을 패닉에서 지킨다 — 엔진이 죽어도 결과는 `done` 으로 끝나고(끝나지 않은 선택 CLI 는 failed) 화면이 영원히 "설치 중"에 머물지 않는다.
/// 이미 끝난 칸(present·installed·failed·timed_out)은 그대로 둔다.
pub fn run_plan_safely(plan: &Plan, sink: &mut dyn FnMut(&RunState)) -> RunState {
    use std::panic::{catch_unwind, AssertUnwindSafe};
    let mut last: Option<RunState> = None;
    let res = catch_unwind(AssertUnwindSafe(|| {
        run_plan(plan, &mut |s: &RunState| {
            last = Some(s.clone());
            sink(s);
        })
    }));
    match res {
        Ok(s) => s,
        Err(_) => {
            let mut s = last.unwrap_or_else(|| initial_state(plan, utc_now()));
            for o in &mut s.outcomes {
                if matches!(o.verdict, Verdict::Pending | Verdict::Running) {
                    o.verdict = Verdict::Failed;
                    o.detail = Some(ENGINE_FAULT_DETAIL.to_string());
                }
            }
            s.finished_at = Some(utc_now());
            let _ = catch_unwind(AssertUnwindSafe(|| sink(&s)));
            s
        }
    }
}

/// 주어진 후보 목록으로 존재 확인(시험이 실제 홈·실제 CLI 없이 같은 코드를 돈다). 순서는 [`Cli::ALL`].
pub fn probe_candidates(cands: &[(Cli, Vec<PathBuf>)], timeout: Duration) -> Vec<(Cli, Option<(PathBuf, String)>)> {
    Cli::ALL
        .iter()
        .map(|&cli| {
            let list: &[PathBuf] = cands.iter().find(|(c, _)| *c == cli).map(|(_, v)| v.as_slice()).unwrap_or(&[]);
            (cli, first_answering(list, timeout))
        })
        .collect()
}

/// 존재 확인(화면용): 각 CLI 가 이미 `--version` 에 답하는가. 순서는 [`Cli::ALL`].
pub fn probe_all(os: Os, home: &str, local_app_data: Option<&str>, timeout: Duration) -> Vec<(Cli, Option<(PathBuf, String)>)> {
    let cands: Vec<(Cli, Vec<PathBuf>)> = Cli::ALL.iter().map(|&c| (c, candidate_paths(c, os, home, local_app_data))).collect();
    probe_candidates(&cands, timeout)
}

/// 앱이 설치 도중 꺼져 끝나지 않은 칸에 남기는 상세.
pub const INTERRUPTED_DETAIL: &str = "interrupted: the app closed before this install finished; press retry";

/// 결과 파일 본문이 `running` 인데 실행 중인 엔진이 없으면(앱이 설치 도중 종료됐다) 끝난 것으로 고쳐 돌려준다:
/// 끝나지 않은 선택 CLI 는 failed + "interrupted" 상세. 이미 끝난 칸·읽을 수 없는 본문은 그대로.
pub fn normalize_stale_run(json_text: &str, engine_active: bool) -> String {
    if engine_active {
        return json_text.to_string();
    }
    let Ok(mut v) = serde_json::from_str::<serde_json::Value>(json_text) else {
        return json_text.to_string();
    };
    if v.get("state").and_then(|s| s.as_str()) != Some("running") {
        return json_text.to_string();
    }
    v["state"] = serde_json::json!("done");
    if v.get("finished_at").map_or(true, |f| f.is_null()) {
        v["finished_at"] = serde_json::json!(utc_now());
    }
    if let Some(clis) = v.get_mut("clis").and_then(|c| c.as_object_mut()) {
        for (_, c) in clis.iter_mut() {
            let unfinished = matches!(c.get("verdict").and_then(|x| x.as_str()), Some("pending" | "running"));
            if unfinished {
                c["verdict"] = serde_json::json!("failed");
                c["detail"] = serde_json::json!(INTERRUPTED_DETAIL);
            }
        }
    }
    serde_json::to_string_pretty(&v).unwrap_or_else(|_| json_text.to_string()) + "\n"
}

impl RunGate {
    /// 지금 실행 중인가.
    pub fn is_active(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

// ───────────────────────────── 화면 조립 (Tauri 명령의 순수 심장) ─────────────────────────────

/// 화면이 보낸 CLI 키 목록 → [`Cli`] 목록([`Cli::ALL`] 순서·중복 제거). 모르는 키는 Err(조용히 버리지 않는다).
pub fn parse_selected(keys: &[String]) -> Result<Vec<Cli>, String> {
    let mut picked: Vec<Cli> = Vec::new();
    for k in keys {
        let cli = Cli::from_key(k).ok_or_else(|| format!("unknown CLI key: {k}"))?;
        if !picked.contains(&cli) {
            picked.push(cli);
        }
    }
    Ok(Cli::ALL.into_iter().filter(|c| picked.contains(c)).collect())
}

/// 재시도 허용: 사용자가 이미 "선택 설치"로 동의한 CLI 만 다시 돌린다(동의 없이 설치기를 돌리는 길이 생기지 않게).
pub fn retry_selection(consent: &ConsentState, requested: &[Cli]) -> Result<Vec<Cli>, String> {
    let agreed: &[Cli] = match consent {
        ConsentState::Recorded(r) if r.decision == Decision::InstallSelected => &r.selected,
        _ => return Err("no install consent is recorded; open the install screen first".to_string()),
    };
    if requested.is_empty() {
        return Err("nothing to retry".to_string());
    }
    if let Some(c) = requested.iter().find(|c| !agreed.contains(c)) {
        return Err(format!("{} was not agreed to on the install screen", c.key()));
    }
    Ok(Cli::ALL.into_iter().filter(|c| requested.contains(c)).collect())
}

/// 동의 화면이 그리는 전부(한 번의 호출). `probes` 는 [`probe_all`] 결과, `result_text` 는 결과 파일 본문(없으면 None).
pub fn view_json(
    os: Os,
    consent: &ConsentState,
    probes: &[(Cli, Option<(PathBuf, String)>)],
    running: bool,
    result_text: Option<&str>,
) -> serde_json::Value {
    let found = |cli: Cli| probes.iter().find(|(c, _)| *c == cli).and_then(|(_, p)| p.as_ref());
    let missing: Vec<Cli> = Cli::ALL.into_iter().filter(|&c| found(c).is_none()).collect();
    let clis: Vec<serde_json::Value> = Cli::ALL
        .iter()
        .map(|&c| {
            let f = found(c);
            serde_json::json!({
                "key": c.key(),
                "display": c.display(),
                "vendor": c.vendor(),
                "source_url": vendor_source_url(c, os),
                "command": vendor_command_text(c, os),
                "terms": c.terms_urls(),
                "present": f.is_some(),
                "path": f.map(|(p, _)| p.to_string_lossy().into_owned()),
                "version": f.map(|(_, v)| v.clone()),
            })
        })
        .collect();
    let consent_v = match consent {
        ConsentState::Absent => serde_json::json!({"state": "absent"}),
        ConsentState::Unreadable => serde_json::json!({"state": "unreadable"}),
        ConsentState::Recorded(r) => serde_json::json!({
            "state": "recorded",
            "decision": r.decision.as_str(),
            "decided_at": r.decided_at,
            "selected": r.selected.iter().map(|c| c.key()).collect::<Vec<_>>(),
        }),
    };
    let result = result_text
        .map(|t| normalize_stale_run(t, running))
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .unwrap_or(serde_json::Value::Null);
    serde_json::json!({
        "os": match os { Os::Unix => "unix", Os::Windows => "windows" },
        "auto_show": should_auto_show(consent, &missing),
        "running": running,
        "consent": consent_v,
        "clis": clis,
        "result": result,
    })
}

#[cfg(test)]
mod view_tests {
    use super::*;

    fn keys(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn parse_selected_normalizes_and_refuses_unknown_keys() {
        assert_eq!(parse_selected(&keys(&["agy", "claude", "agy"])).unwrap(), vec![Cli::Claude, Cli::Agy]);
        assert_eq!(parse_selected(&[]).unwrap(), Vec::<Cli>::new());
        assert!(parse_selected(&keys(&["claude", "gemini"])).is_err(), "어댑터 키(gemini)는 이 목록의 키가 아니다");
    }

    #[test]
    fn retry_only_for_clis_the_user_agreed_to() {
        let agreed = ConsentState::Recorded(make_consent(ConsentAction::InstallSelected, &[Cli::Claude, Cli::Codex], "t"));
        assert_eq!(retry_selection(&agreed, &[Cli::Codex]).unwrap(), vec![Cli::Codex]);
        assert!(retry_selection(&agreed, &[Cli::Agy]).is_err(), "동의하지 않은 CLI");
        assert!(retry_selection(&agreed, &[]).is_err(), "빈 재시도");
        let not_now = ConsentState::Recorded(make_consent(ConsentAction::NotNow, &Cli::ALL, "t"));
        assert!(retry_selection(&not_now, &[Cli::Claude]).is_err());
        assert!(retry_selection(&ConsentState::Absent, &[Cli::Claude]).is_err());
        assert!(retry_selection(&ConsentState::Unreadable, &[Cli::Claude]).is_err());
    }

    #[test]
    fn view_lists_three_clis_with_source_command_terms_and_presence() {
        let probes = vec![
            (Cli::Claude, Some((PathBuf::from("/Users/user/.local/bin/claude"), "2.1.333 (Claude Code)".to_string()))),
            (Cli::Codex, None),
            (Cli::Agy, None),
        ];
        let v = view_json(Os::Unix, &ConsentState::Absent, &probes, false, None);
        assert_eq!(v["os"], "unix");
        assert_eq!(v["auto_show"], true, "기록 없음 + 빠진 CLI 있음");
        assert_eq!(v["running"], false);
        assert!(v["result"].is_null());
        assert_eq!(v["consent"]["state"], "absent");
        let clis = v["clis"].as_array().unwrap();
        assert_eq!(clis.iter().map(|c| c["key"].as_str().unwrap()).collect::<Vec<_>>(), vec!["claude", "codex", "agy"]);
        let c0 = &clis[0];
        assert_eq!(c0["present"], true);
        assert_eq!(c0["path"], "/Users/user/.local/bin/claude");
        assert_eq!(c0["version"], "2.1.333 (Claude Code)");
        assert_eq!(c0["vendor"], "Anthropic");
        assert_eq!(c0["display"], "Claude Code");
        assert_eq!(c0["source_url"], "https://claude.ai/install.sh");
        assert_eq!(c0["command"], vendor_command_text(Cli::Claude, Os::Unix));
        assert_eq!(c0["terms"].as_array().unwrap().len(), Cli::Claude.terms_urls().len());
        assert_eq!(clis[1]["present"], false);
        assert!(clis[1]["path"].is_null());
        assert_eq!(clis[1]["command"], "curl -fsSL https://chatgpt.com/codex/install.sh | CODEX_NON_INTERACTIVE=1 sh");
        let w = view_json(Os::Windows, &ConsentState::Absent, &probes, false, None);
        assert_eq!(w["os"], "windows");
        assert_eq!(w["clis"][2]["source_url"], "https://antigravity.google/cli/install.ps1");
    }

    #[test]
    fn view_auto_show_is_false_when_answered_or_nothing_missing() {
        let all_present: Vec<(Cli, Option<(PathBuf, String)>)> =
            Cli::ALL.iter().map(|&c| (c, Some((PathBuf::from("/x"), "v".to_string())))).collect();
        assert_eq!(view_json(Os::Unix, &ConsentState::Absent, &all_present, false, None)["auto_show"], false, "셋 다 있으면 띄우지 않는다");
        let none: Vec<(Cli, Option<(PathBuf, String)>)> = Cli::ALL.iter().map(|&c| (c, None)).collect();
        let rec = ConsentState::Recorded(make_consent(ConsentAction::NotNow, &[], "2026-12-02T00:00:00Z"));
        let v = view_json(Os::Unix, &rec, &none, false, None);
        assert_eq!(v["auto_show"], false, "이미 답했다");
        assert_eq!(v["consent"]["state"], "recorded");
        assert_eq!(v["consent"]["decision"], "not_now");
        assert_eq!(view_json(Os::Unix, &ConsentState::Unreadable, &none, false, None)["auto_show"], false);
        assert_eq!(view_json(Os::Unix, &ConsentState::Unreadable, &none, false, None)["consent"]["state"], "unreadable");
    }

    #[test]
    fn view_carries_the_result_and_repairs_a_stale_running_file_only_when_idle() {
        let none: Vec<(Cli, Option<(PathBuf, String)>)> = Cli::ALL.iter().map(|&c| (c, None)).collect();
        let running = r#"{"schema":1,"state":"running","finished_at":null,"clis":{"claude":{"verdict":"running","detail":null}}}"#;
        let idle = view_json(Os::Unix, &ConsentState::Absent, &none, false, Some(running));
        assert_eq!(idle["result"]["state"], "done");
        assert_eq!(idle["result"]["clis"]["claude"]["verdict"], "failed");
        let busy = view_json(Os::Unix, &ConsentState::Absent, &none, true, Some(running));
        assert_eq!(busy["running"], true);
        assert_eq!(busy["result"]["state"], "running");
        assert!(view_json(Os::Unix, &ConsentState::Absent, &none, false, Some("{bad"))["result"].is_null(), "읽을 수 없는 결과는 null");
    }
}

// ───────────────────────────── Windows USER Path 값 형식 지킴 (G-WIN · RUNNER-3CLI.md X2) ─────────────────────────────
// Codex 의 Windows 설치기는 USER Path 를 .NET 호출로 다시 쓰며 값 형식을 REG_EXPAND_SZ → REG_SZ 로 바꾼다(측정 X2).
// 엔진은 설치 전에 형식·원문을 재고, 설치 뒤 **그 한 가지 변화만** 되돌린다(설치기가 새로 넣은 항목 = 지금 값은 그대로 둔다).
// PATH 내용 수리(항목 추가·순서)는 unit B 몫이다 — 여기서는 형식만.

/// 레지스트리 값 형식(필요한 둘만 이름을 갖는다).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegKind {
    /// REG_SZ (1)
    Sz,
    /// REG_EXPAND_SZ (2)
    ExpandSz,
    Other(u32),
}

/// 설치 전·후의 (형식, 원문) → 되돌려 쓸 값. **REG_EXPAND_SZ 였는데 REG_SZ 가 된 경우만** (ExpandSz, 지금 원문).
/// 값이 사라졌거나 새로 생겼거나 다른 방향으로 바뀐 경우는 건드리지 않는다(None).
pub fn path_kind_repair(before: Option<&(RegKind, String)>, after: Option<&(RegKind, String)>) -> Option<(RegKind, String)> {
    match (before, after) {
        (Some((RegKind::ExpandSz, _)), Some((RegKind::Sz, now))) => Some((RegKind::ExpandSz, now.clone())),
        _ => None,
    }
}

/// `run` 앞뒤로 USER Path 를 재고, [`path_kind_repair`] 가 말하는 때만 다시 쓴다. 읽기·쓰기는 주입(시험은 가짜, 운영은 레지스트리).
/// 쓰기 실패는 설치 결과를 바꾸지 않는다(돌려주는 두 번째 값으로만 알린다).
pub fn guard_user_path_kind<T>(
    read: &dyn Fn() -> Option<(RegKind, String)>,
    write: &dyn Fn(RegKind, &str) -> Result<(), String>,
    run: impl FnOnce() -> T,
) -> (T, Option<Result<(), String>>) {
    let before = read();
    let out = run();
    let after = read();
    let wrote = path_kind_repair(before.as_ref(), after.as_ref()).map(|(k, d)| write(k, &d));
    (out, wrote)
}

/// 운영용: 이 OS 의 USER Path 읽기(Windows 레지스트리 HKCU\Environment\Path, 펼치지 않은 원문). 그 밖의 OS 는 None(지킴 없음).
pub fn user_path_read() -> Option<(RegKind, String)> {
    #[cfg(windows)]
    {
        win_user_path::read()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// 운영용: USER Path 를 주어진 형식·원문으로 다시 쓴다(Windows 만 — 그 밖의 OS 는 Err).
pub fn user_path_write(kind: RegKind, data: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        win_user_path::write(kind, data)
    }
    #[cfg(not(windows))]
    {
        let _ = (kind, data);
        Err("the USER Path value exists only on Windows".to_string())
    }
}

#[cfg(windows)]
mod win_user_path {
    use super::RegKind;
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_EXPAND_SZ, REG_SZ, RRF_NOEXPAND, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ,
    };

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn read() -> Option<(RegKind, String)> {
        let sub = wide("Environment");
        let val = wide("Path");
        let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND;
        let mut size: u32 = 0;
        // SAFETY: 크기 질의 — 데이터 포인터 NULL, 출력은 size 하나.
        let rc = unsafe { RegGetValueW(HKEY_CURRENT_USER, sub.as_ptr(), val.as_ptr(), flags, std::ptr::null_mut(), std::ptr::null_mut(), &mut size) };
        if rc != ERROR_SUCCESS || size == 0 {
            return None;
        }
        let mut buf: Vec<u16> = vec![0u16; (size as usize / 2) + 1];
        let mut size2 = (buf.len() * 2) as u32;
        let mut kind: u32 = 0;
        // SAFETY: buf 는 size2 바이트를 담는다.
        let rc2 = unsafe {
            RegGetValueW(HKEY_CURRENT_USER, sub.as_ptr(), val.as_ptr(), flags, &mut kind, buf.as_mut_ptr() as *mut core::ffi::c_void, &mut size2)
        };
        if rc2 != ERROR_SUCCESS {
            return None;
        }
        let n = (size2 as usize / 2).min(buf.len());
        let text = String::from_utf16_lossy(&buf[..n]).trim_end_matches('\0').to_string();
        let k = match kind {
            k if k == REG_SZ => RegKind::Sz,
            k if k == REG_EXPAND_SZ => RegKind::ExpandSz,
            other => RegKind::Other(other),
        };
        Some((k, text))
    }

    pub fn write(kind: RegKind, data: &str) -> Result<(), String> {
        let k = match kind {
            RegKind::Sz => REG_SZ,
            RegKind::ExpandSz => REG_EXPAND_SZ,
            RegKind::Other(n) => return Err(format!("refusing to write registry value type {n}")),
        };
        let sub = wide("Environment");
        let val = wide("Path");
        let body = wide(data);
        // SAFETY: body 는 널 종료 UTF-16, 길이는 바이트 단위(널 포함).
        let rc = unsafe {
            RegSetKeyValueW(HKEY_CURRENT_USER, sub.as_ptr(), val.as_ptr(), k, body.as_ptr() as *const core::ffi::c_void, (body.len() * 2) as u32)
        };
        if rc == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(format!("RegSetKeyValueW failed: {rc}"))
        }
    }
}

#[cfg(test)]
mod path_kind_tests {
    use super::*;
    use std::cell::RefCell;

    const BEFORE: &str = r"%USERPROFILE%\AppData\Local\Microsoft\WindowsApps;%USERPROFILE%\.local\bin";
    const AFTER: &str = r"C:\Users\user\AppData\Local\Microsoft\WindowsApps;C:\Users\user\.local\bin;C:\Users\user\.codex\packages\standalone\current\bin";

    #[test]
    fn only_the_measured_expand_to_plain_flip_is_undone_with_the_new_data_kept() {
        let b = (RegKind::ExpandSz, BEFORE.to_string());
        let a = (RegKind::Sz, AFTER.to_string());
        assert_eq!(path_kind_repair(Some(&b), Some(&a)), Some((RegKind::ExpandSz, AFTER.to_string())));
        assert_eq!(path_kind_repair(Some(&b), Some(&(RegKind::ExpandSz, AFTER.to_string()))), None, "형식이 그대로면 손대지 않는다");
        assert_eq!(path_kind_repair(Some(&(RegKind::Sz, BEFORE.to_string())), Some(&a)), None, "처음부터 REG_SZ");
        assert_eq!(path_kind_repair(None, Some(&a)), None, "설치기가 새로 만든 값");
        assert_eq!(path_kind_repair(Some(&b), None), None, "값이 사라짐 — 다시 만들지 않는다");
        assert_eq!(path_kind_repair(Some(&(RegKind::Sz, BEFORE.to_string())), Some(&(RegKind::ExpandSz, AFTER.to_string()))), None, "반대 방향은 무해");
        assert_eq!(path_kind_repair(Some(&b), Some(&(RegKind::Other(7), AFTER.to_string()))), None, "모르는 형식은 손대지 않는다");
    }

    #[test]
    fn guard_reads_before_and_after_and_writes_only_on_the_flip() {
        let state = RefCell::new((RegKind::ExpandSz, BEFORE.to_string()));
        let writes: RefCell<Vec<(RegKind, String)>> = RefCell::new(Vec::new());
        let read = || Some(state.borrow().clone());
        let write = |k: RegKind, d: &str| {
            writes.borrow_mut().push((k, d.to_string()));
            Ok(())
        };
        let (out, wrote) = guard_user_path_kind(&read, &write, || {
            *state.borrow_mut() = (RegKind::Sz, AFTER.to_string());
            42
        });
        assert_eq!(out, 42, "설치 결과는 그대로 돌려준다");
        assert_eq!(wrote, Some(Ok(())));
        assert_eq!(writes.borrow().as_slice(), &[(RegKind::ExpandSz, AFTER.to_string())]);
        let (_, none) = guard_user_path_kind(&read, &write, || ());
        assert_eq!(none, None, "변화가 없으면 쓰지 않는다");
        assert_eq!(writes.borrow().len(), 1);
    }

    #[test]
    fn a_failed_repair_write_does_not_change_the_install_result() {
        let state = RefCell::new((RegKind::ExpandSz, BEFORE.to_string()));
        let read = || Some(state.borrow().clone());
        let write = |_: RegKind, _: &str| Err("access denied".to_string());
        let (out, wrote) = guard_user_path_kind(&read, &write, || {
            *state.borrow_mut() = (RegKind::Sz, AFTER.to_string());
            "installed"
        });
        assert_eq!(out, "installed");
        assert_eq!(wrote, Some(Err("access denied".to_string())));
    }
}

/// 엔진 시험 — 가짜 설치기(`/bin/sh -c`)와 **공백이 든 임시 HOME** 만 쓴다. 네트워크·실제 홈·실제 CLI 를 만지지 않는다.
#[cfg(all(test, unix))]
mod engine_tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    static SEQ: AtomicUsize = AtomicUsize::new(0);

    /// `<tmp>/cys-agent-install-<pid>-<n>/h o m e` — 공백이 든 HOME(측정된 실패 모양: MAC.md §3). 떨어질 때 자기 폴더만 지운다.
    struct TempHome {
        root: PathBuf,
        home: PathBuf,
    }

    impl TempHome {
        fn new() -> TempHome {
            let n = SEQ.fetch_add(1, Ordering::SeqCst);
            let root = std::env::temp_dir().join(format!("cys-agent-install-{}-{n}", std::process::id()));
            let home = root.join("h o m e");
            std::fs::create_dir_all(&home).expect("임시 HOME");
            TempHome { root, home }
        }
        fn s(&self) -> String {
            self.home.to_string_lossy().into_owned()
        }
        fn bin(&self, cli: Cli) -> PathBuf {
            self.home.join(".local").join("bin").join(cli.key())
        }
        /// 이미 설치돼 있는 가짜 CLI.
        fn preinstall(&self, cli: Cli, version: &str) {
            let p = self.bin(cli);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, format!("#!/bin/sh\necho \"fake {version}\"\n")).unwrap();
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    impl Drop for TempHome {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn sh(h: &TempHome, body: &str) -> CommandSpec {
        CommandSpec {
            program: "/bin/sh".into(),
            args: vec!["-c".into(), body.into()],
            env: vec![("HOME".into(), h.s())],
        }
    }

    /// 가짜 설치기가 `$HOME/.local/bin/<cli>` 에 버전을 답하는 스크립트를 놓는다.
    fn writes_cli(cli: Cli) -> String {
        let k = cli.key();
        format!("mkdir -p \"$HOME/.local/bin\" && printf '#!/bin/sh\\necho fake 1.2.3\\n' > \"$HOME/.local/bin/{k}\" && chmod +x \"$HOME/.local/bin/{k}\"")
    }

    fn fixed_now() -> String {
        "2026-12-02T00:00:00Z".to_string()
    }

    fn plan(h: &TempHome, selected: &[Cli], installers: Vec<(Cli, CommandSpec)>) -> Plan {
        Plan {
            selected: selected.to_vec(),
            installers,
            candidates: Cli::ALL.iter().map(|&c| (c, vec![h.bin(c)])).collect(),
            installer_timeout: Duration::from_secs(20),
            probe_timeout: Duration::from_secs(10),
            run_id: "test-run".into(),
            app_version: "0.15.3".into(),
            now: fixed_now,
            prior: Vec::new(),
        }
    }

    fn outcome(s: &RunState, cli: Cli) -> &CliOutcome {
        s.outcomes.iter().find(|o| o.cli == cli).expect("세 칸이 항상 있다")
    }

    fn run(p: &Plan) -> RunState {
        run_plan(p, &mut |_| {})
    }

    #[test]
    fn probe_answers_only_for_a_working_binary() {
        let h = TempHome::new();
        h.preinstall(Cli::Claude, "9.9.9");
        assert_eq!(probe_version(&h.bin(Cli::Claude), Duration::from_secs(10)).as_deref(), Some("fake 9.9.9"));
        assert_eq!(probe_version(&h.bin(Cli::Codex), Duration::from_secs(10)), None, "없는 파일");
        let bad = h.bin(Cli::Agy);
        std::fs::create_dir_all(bad.parent().unwrap()).unwrap();
        std::fs::write(&bad, "#!/bin/sh\nexit 3\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&bad, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(probe_version(&bad, Duration::from_secs(10)), None, "종료코드 0 이 아니면 답이 아니다");
    }

    #[test]
    fn verdict_present_skips_the_installer() {
        let h = TempHome::new();
        h.preinstall(Cli::Claude, "2.1.333");
        let marker = h.home.join("installer-ran");
        let body = format!("touch \"{}\"; {}", marker.display(), writes_cli(Cli::Claude));
        let s = run(&plan(&h, &[Cli::Claude], vec![(Cli::Claude, sh(&h, &body))]));
        let o = outcome(&s, Cli::Claude);
        assert_eq!(o.verdict, Verdict::Present);
        assert_eq!(o.version.as_deref(), Some("fake 2.1.333"));
        assert_eq!(o.path.as_deref(), Some(h.bin(Cli::Claude).as_path()));
        assert!(!marker.exists(), "이미 있으면 설치기를 돌리지 않는다");
    }

    #[test]
    fn verdict_installed_is_judged_by_version_not_by_exit_code() {
        let h = TempHome::new();
        let body = format!("{}; exit 7", writes_cli(Cli::Codex));
        let s = run(&plan(&h, &[Cli::Codex], vec![(Cli::Codex, sh(&h, &body))]));
        let o = outcome(&s, Cli::Codex);
        assert_eq!(o.verdict, Verdict::Installed, "종료코드 7 이어도 --version 이 답하면 설치됨: {o:?}");
        assert_eq!(o.version.as_deref(), Some("fake 1.2.3"));
        assert!(o.detail.is_none(), "성공에는 상세를 달지 않는다");
    }

    #[test]
    fn verdict_failed_even_when_the_installer_exits_zero_but_nothing_was_installed() {
        let h = TempHome::new();
        let body = "echo 'curl: (7) Failed to connect to claude.ai port 443' >&2; exit 0";
        let s = run(&plan(&h, &[Cli::Claude], vec![(Cli::Claude, sh(&h, body))]));
        let o = outcome(&s, Cli::Claude);
        assert_eq!(o.verdict, Verdict::Failed, "네트워크가 막히면 curl|sh 가 0 으로 끝난다(MAC.md §3.4)");
        assert!(o.path.is_none() && o.version.is_none());
        assert!(o.detail.as_deref().unwrap_or("").contains("Failed to connect"), "공급사 마지막 출력이 상세에 있다: {o:?}");
    }

    #[test]
    fn verdict_timed_out_stops_the_whole_group_and_does_not_hang() {
        let h = TempHome::new();
        let pidfile = h.home.join("grandchild.pid");
        let body = format!("sleep 300 & echo $! > \"{}\"; wait", pidfile.display());
        let mut p = plan(&h, &[Cli::Agy], vec![(Cli::Agy, sh(&h, &body))]);
        p.installer_timeout = Duration::from_secs(2);
        // B12f FIX1 m-1 / FIX2: "does not hang" is pinned by supervising run() from outside. installer_timeout (2 s
        // here) only ends the installer poll and starts the group kill; after it run() still waits for the child and
        // drains its output, which the product does not bound. What bounds THIS test is the 60 s receive below: a run()
        // that does not return turns into a FAILED test on that line. The runner always sends once (its result, or its
        // panic message caught by catch_unwind), and it is joined only after that send arrived.
        let (s_tx, s_rx) = std::sync::mpsc::channel();
        let runner = std::thread::spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&p))).map_err(|e| {
                e.downcast_ref::<&str>().map(|m| m.to_string()).or_else(|| e.downcast_ref::<String>().cloned()).unwrap_or_default()
            });
            let _ = s_tx.send(r);
        });
        let s = match s_rx.recv_timeout(Duration::from_secs(60)) {
            Ok(Ok(s)) => s,
            Ok(Err(msg)) => panic!("run() panicked before answering: {msg}"),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => panic!("run() did not return: a timed-out installer hung the engine"),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => panic!("run() ended without sending a result"),
        };
        let _ = runner.join(); // the result is in hand: the runner's last act was the send
        let o = outcome(&s, Cli::Agy);
        assert_eq!(o.verdict, Verdict::TimedOut);
        assert!(o.detail.as_deref().unwrap_or("").contains("2 s"), "시간 초과 문구: {o:?}");
        let pid: i32 = std::fs::read_to_string(&pidfile).expect("손자 pid").trim().parse().unwrap();
        // B12f: wait for the event, not a fixed 300 ms sleep. The group kill is SIGKILL (cannot be caught), so once run()
        // answered TimedOut the grandchild dies and launchd reaps it. The 10 s bound only stops a hang; when the group
        // was NOT killed the grandchild sleeps 300 s and the assert below fails.
        // SAFETY: signal 0 은 존재 확인뿐이다.
        let alive_now = || unsafe { libc::kill(pid, 0) } == 0;
        let gone = Instant::now() + Duration::from_secs(10);
        while alive_now() && Instant::now() < gone {
            std::thread::sleep(Duration::from_millis(10));
        }
        let alive = alive_now();
        assert!(!alive, "설치기의 손자 프로세스(sleep {pid})가 살아 있다 — 그룹 kill 이 안 됐다");
    }

    #[test]
    fn one_failure_does_not_stop_the_others_and_declined_is_never_run() {
        let h = TempHome::new();
        let marker = h.home.join("agy-ran");
        let installers = vec![
            (Cli::Claude, sh(&h, "echo boom >&2; exit 1")),
            (Cli::Codex, sh(&h, &writes_cli(Cli::Codex))),
            (Cli::Agy, sh(&h, &format!("touch \"{}\"; {}", marker.display(), writes_cli(Cli::Agy)))),
        ];
        let s = run(&plan(&h, &[Cli::Claude, Cli::Codex], installers));
        assert_eq!(outcome(&s, Cli::Claude).verdict, Verdict::Failed);
        assert_eq!(outcome(&s, Cli::Codex).verdict, Verdict::Installed, "앞의 실패가 뒤를 막지 않는다");
        let agy = outcome(&s, Cli::Agy);
        assert_eq!((agy.verdict, agy.selected), (Verdict::Declined, false));
        assert!(!marker.exists(), "체크를 끈 CLI 의 설치기는 돌지 않는다");
        assert!(s.done() && s.outcomes.len() == 3);
    }

    #[test]
    fn failure_detail_is_the_last_twelve_lines_without_ansi_codes() {
        let h = TempHome::new();
        let body = "i=1; while [ $i -le 30 ]; do printf '\\033[31mline %s\\033[0m\\n' $i; i=$((i+1)); done; exit 1";
        let s = run(&plan(&h, &[Cli::Claude], vec![(Cli::Claude, sh(&h, body))]));
        let d = outcome(&s, Cli::Claude).detail.clone().expect("실패 상세");
        let lines: Vec<&str> = d.lines().collect();
        assert_eq!(lines.len(), TAIL_LINES, "{d}");
        assert_eq!(lines[0], "line 19");
        assert_eq!(lines[TAIL_LINES - 1], "line 30");
        assert!(!d.contains('\u{1b}'), "ANSI 가 남았다");
    }

    #[test]
    fn the_installer_gets_a_closed_stdin_and_the_given_home() {
        let h = TempHome::new();
        let body = "if read x; then echo READ; else echo EOF; fi; echo \"HOME=$HOME\"; exit 1";
        let s = run(&plan(&h, &[Cli::Claude], vec![(Cli::Claude, sh(&h, body))]));
        let d = outcome(&s, Cli::Claude).detail.clone().unwrap();
        assert!(d.contains("EOF"), "stdin 이 닫혀 있지 않다: {d}");
        assert!(d.contains(&format!("HOME={}", h.s())), "공백이 든 HOME 이 그대로 전달돼야 한다: {d}");
    }

    #[test]
    fn a_missing_program_is_a_failed_verdict_not_a_panic() {
        let h = TempHome::new();
        let spec = CommandSpec { program: "/nonexistent/installer".into(), args: vec![], env: vec![] };
        let s = run(&plan(&h, &[Cli::Claude], vec![(Cli::Claude, spec)]));
        let o = outcome(&s, Cli::Claude);
        assert_eq!(o.verdict, Verdict::Failed);
        assert!(o.detail.as_deref().unwrap_or("").contains("/nonexistent/installer"), "{o:?}");
    }

    #[test]
    fn sink_sees_running_first_and_done_last_and_json_has_the_seam_shape() {
        let h = TempHome::new();
        let p = plan(&h, &[Cli::Claude, Cli::Agy], vec![(Cli::Claude, sh(&h, &writes_cli(Cli::Claude))), (Cli::Agy, sh(&h, "exit 1"))]);
        let mut seen: Vec<String> = Vec::new();
        let last = run_plan(&p, &mut |s| seen.push(run_state_json(s)));
        assert!(seen.len() >= 5, "시작·각 CLI 시작/끝·종료마다 한 번 이상: {}", seen.len());
        let first: serde_json::Value = serde_json::from_str(&seen[0]).unwrap();
        assert_eq!(first["state"], "running");
        assert!(first["finished_at"].is_null());
        let end: serde_json::Value = serde_json::from_str(seen.last().unwrap()).unwrap();
        assert_eq!(end["state"], "done");
        assert_eq!(end, serde_json::from_str::<serde_json::Value>(&run_state_json(&last)).unwrap());
        assert_eq!(end["schema"], 1);
        assert_eq!(end["run_id"], "test-run");
        assert_eq!(end["app_version"], "0.15.3");
        assert_eq!(end["started_at"], "2026-12-02T00:00:00Z");
        assert_eq!(end["finished_at"], "2026-12-02T00:00:00Z");
        let c = &end["clis"]["claude"];
        assert_eq!(c["selected"], true);
        assert_eq!(c["verdict"], "installed");
        assert_eq!(c["path"], h.bin(Cli::Claude).to_string_lossy().as_ref());
        assert_eq!(c["bin_dir"], h.bin(Cli::Claude).parent().unwrap().to_string_lossy().as_ref());
        assert_eq!(c["version"], "fake 1.2.3");
        assert!(c["detail"].is_null());
        assert_eq!(end["clis"]["agy"]["verdict"], "failed");
        assert!(end["clis"]["agy"]["path"].is_null());
        let codex = &end["clis"]["codex"];
        assert_eq!((codex["selected"].clone(), codex["verdict"].clone()), (serde_json::json!(false), serde_json::json!("declined")));
    }

    #[test]
    fn vendor_installers_never_elevate_and_codex_is_unattended() {
        for c in Cli::ALL {
            let u = vendor_installer(c, Os::Unix, "/Users/user", Some("/bin/zsh"));
            assert_eq!(u.program, "/bin/bash");
            assert_eq!(u.args[0], "-c");
            assert!(u.args[1].starts_with("set -o pipefail; "), "{}", u.args[1]);
            assert!(u.args[1].contains(&vendor_command_text(c, Os::Unix)), "화면의 명령과 실행 명령이 같은 정의처: {}", u.args[1]);
            assert!(!u.args[1].contains("sudo"));
            assert!(u.env.contains(&("HOME".to_string(), "/Users/user".to_string())));
            assert!(u.env.contains(&("SHELL".to_string(), "/bin/zsh".to_string())), "X3: 사용자의 SHELL 을 넘긴다");
            let w = vendor_installer(c, Os::Windows, r"C:\Users\user", None);
            assert!(w.program.to_lowercase().ends_with("powershell.exe"), "{}", w.program);
            assert!(w.args.contains(&"-NoProfile".to_string()) && w.args.contains(&"-NonInteractive".to_string()));
            assert!(!w.args.iter().any(|a| a.eq_ignore_ascii_case("-ExecutionPolicy")), "정책 우회 금지");
            assert!(w.args.last().unwrap().contains(&vendor_command_text(c, Os::Windows)));
        }
        let shell_less = vendor_installer(Cli::Codex, Os::Unix, "/Users/x", None);
        assert!(shell_less.env.contains(&("SHELL".to_string(), "/bin/zsh".to_string())), "SHELL 이 없으면 macOS 기본 zsh");
    }

    #[test]
    fn second_start_while_a_run_is_active_is_refused() {
        let gate = RunGate::new();
        let first = gate.try_begin().expect("첫 시작");
        assert!(gate.try_begin().is_none(), "실행 중에 두 번째 시작은 거절");
        drop(first);
        assert!(gate.try_begin().is_some(), "끝난 뒤에는 다시 시작할 수 있다");
    }

    // ───── 파일 입출력 · 운영 조립 (step 4) ─────

    fn ls(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> =
            std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }

    #[test]
    fn record_paths_are_in_home_dot_cys() {
        let h = TempHome::new();
        assert_eq!(consent_path(&h.home), h.home.join(".cys").join("agent-cli-consent.json"));
        assert_eq!(result_path(&h.home), h.home.join(".cys").join("agent-cli-install.json"));
    }

    #[test]
    fn write_atomic_creates_the_folder_replaces_whole_and_leaves_no_temp_file() {
        let h = TempHome::new();
        let p = h.home.join(".cys").join("x.json");
        write_atomic(&p, "one\n").expect("첫 쓰기");
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "one\n");
        write_atomic(&p, "two\n").expect("덮어쓰기");
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "two\n");
        assert_eq!(ls(&h.home.join(".cys")), vec!["x.json".to_string()], "임시 파일이 남지 않는다");
    }

    #[test]
    fn write_atomic_reports_an_error_instead_of_panicking() {
        let h = TempHome::new();
        let blocker = h.home.join("file-not-dir");
        std::fs::write(&blocker, "x").unwrap();
        assert!(write_atomic(&blocker.join("y.json"), "z").is_err(), "폴더 자리에 파일이 있으면 Err");
    }

    #[test]
    fn consent_round_trip_absent_recorded_unreadable() {
        let h = TempHome::new();
        assert_eq!(read_consent(&h.home), ConsentState::Absent);
        let rec = make_consent(ConsentAction::InstallSelected, &[Cli::Agy, Cli::Claude], "2026-12-02T00:00:00Z");
        write_consent(&h.home, &rec).unwrap();
        assert_eq!(read_consent(&h.home), ConsentState::Recorded(rec));
        let not_now = make_consent(ConsentAction::NotNow, &Cli::ALL, "2026-12-02T00:00:01Z");
        write_consent(&h.home, &not_now).unwrap();
        assert_eq!(read_consent(&h.home), ConsentState::Recorded(not_now), "다시 열어 고른 결정이 앞 기록을 대신한다");
        std::fs::write(consent_path(&h.home), "{not json").unwrap();
        assert_eq!(read_consent(&h.home), ConsentState::Unreadable);
    }

    #[test]
    fn write_result_writes_the_seam_json() {
        let h = TempHome::new();
        let s = run(&plan(&h, &[], vec![]));
        write_result(&h.home, &s).unwrap();
        assert_eq!(std::fs::read_to_string(result_path(&h.home)).unwrap(), run_state_json(&s));
    }

    #[test]
    fn clock_and_run_id_shapes() {
        let t = utc_now();
        assert_eq!(t.len(), 20, "{t}");
        assert!(chrono::DateTime::parse_from_rfc3339(&t).is_ok() && t.ends_with('Z'), "{t}");
        let id = new_run_id();
        let (stamp, pid) = id.split_once('-').expect("<stamp>-<pid>");
        assert_eq!(stamp.len(), 16, "{id}");
        assert!(chrono::NaiveDateTime::parse_from_str(stamp, "%Y%m%dT%H%M%SZ").is_ok(), "{id}");
        assert_eq!(pid, std::process::id().to_string());
    }

    #[test]
    fn production_plan_unix_and_windows_shapes() {
        let u = production_plan(&[Cli::Codex, Cli::Claude], Os::Unix, "/Users/user/a b", None, Some("/bin/bash"), "0.15.3");
        assert_eq!(u.selected, vec![Cli::Claude, Cli::Codex], "Cli::ALL 순서로 정규화");
        assert_eq!(u.installers.iter().map(|(c, _)| *c).collect::<Vec<_>>(), vec![Cli::Claude, Cli::Codex], "고른 것만 설치기를 갖는다");
        let codex = &u.installers.iter().find(|(c, _)| *c == Cli::Codex).unwrap().1;
        assert!(codex.args[1].contains("CODEX_NON_INTERACTIVE=1"));
        assert!(codex.env.contains(&("SHELL".to_string(), "/bin/bash".to_string())));
        assert!(codex.env.contains(&("HOME".to_string(), "/Users/user/a b".to_string())));
        assert_eq!(u.candidates.len(), 3, "존재 확인은 세 CLI 모두");
        for (c, v) in &u.candidates {
            assert_eq!(v, &candidate_paths(*c, Os::Unix, "/Users/user/a b", None));
        }
        assert_eq!((u.installer_timeout, u.probe_timeout), (INSTALLER_TIMEOUT, PROBE_TIMEOUT));
        assert_eq!(u.app_version, "0.15.3");
        assert!(!u.run_id.is_empty());
        let w = production_plan(&Cli::ALL, Os::Windows, r"C:\Users\user\a b", Some(r"C:\Users\user\a b\AppData\Local"), None, "0.15.3");
        assert_eq!(w.installers.len(), 3);
        for (c, v) in &w.candidates {
            assert_eq!(v, &candidate_paths(*c, Os::Windows, r"C:\Users\user\a b", Some(r"C:\Users\user\a b\AppData\Local")));
        }
        assert!(w.installers.iter().all(|(_, s)| s.program.to_lowercase().ends_with("powershell.exe")));
    }

    #[test]
    fn probe_candidates_reports_each_cli_in_order() {
        let h = TempHome::new();
        h.preinstall(Cli::Codex, "4.5.6");
        let cands: Vec<(Cli, Vec<PathBuf>)> = Cli::ALL.iter().map(|&c| (c, vec![h.home.join("nowhere"), h.bin(c)])).collect();
        let got = probe_candidates(&cands, Duration::from_secs(10));
        assert_eq!(got.iter().map(|(c, _)| *c).collect::<Vec<_>>(), Cli::ALL.to_vec());
        assert_eq!(got[1].1, Some((h.bin(Cli::Codex), "fake 4.5.6".to_string())));
        assert!(got[0].1.is_none() && got[2].1.is_none());
    }

    fn panicking_now() -> String {
        panic!("simulated engine fault")
    }

    #[test]
    fn run_plan_safely_turns_an_engine_panic_into_a_done_state() {
        let h = TempHome::new();
        let mut p = plan(&h, &[Cli::Claude, Cli::Agy], vec![]);
        p.now = panicking_now;
        let mut last: Option<String> = None;
        let s = run_plan_safely(&p, &mut |st| last = Some(run_state_json(st)));
        assert!(s.done(), "패닉이어도 끝난 상태");
        assert_eq!(outcome(&s, Cli::Claude).verdict, Verdict::Failed);
        assert_eq!(outcome(&s, Cli::Agy).verdict, Verdict::Failed);
        assert!(outcome(&s, Cli::Claude).detail.as_deref().unwrap_or("").contains("stopped unexpectedly"));
        assert_eq!(outcome(&s, Cli::Codex).verdict, Verdict::Declined);
        let end: serde_json::Value = serde_json::from_str(&last.expect("sink 가 끝 상태를 본다")).unwrap();
        assert_eq!(end["state"], "done");
    }

    #[test]
    fn run_plan_safely_survives_a_panicking_sink_and_keeps_finished_verdicts() {
        let h = TempHome::new();
        let p = plan(&h, &[Cli::Claude, Cli::Codex], vec![(Cli::Claude, sh(&h, &writes_cli(Cli::Claude))), (Cli::Codex, sh(&h, &writes_cli(Cli::Codex)))]);
        let mut calls = 0usize;
        let s = run_plan_safely(&p, &mut |st| {
            calls += 1;
            if outcome(st, Cli::Claude).verdict == Verdict::Installed && outcome(st, Cli::Codex).verdict == Verdict::Pending {
                panic!("simulated write fault");
            }
        });
        assert!(s.done());
        assert_eq!(outcome(&s, Cli::Claude).verdict, Verdict::Installed, "이미 끝난 칸은 지키고");
        assert_eq!(outcome(&s, Cli::Codex).verdict, Verdict::Failed, "끝나지 않은 칸은 실패로");
        assert!(calls >= 3);
    }

    #[test]
    fn run_plan_safely_equals_run_plan_without_a_fault() {
        let h = TempHome::new();
        let p = plan(&h, &[Cli::Claude], vec![(Cli::Claude, sh(&h, &writes_cli(Cli::Claude)))]);
        let s = run_plan_safely(&p, &mut |_| {});
        assert_eq!(outcome(&s, Cli::Claude).verdict, Verdict::Installed);
        assert_eq!(s.finished_at.as_deref(), Some("2026-12-02T00:00:00Z"));
    }

    #[test]
    fn a_running_file_left_by_a_closed_app_is_normalized_only_when_no_engine_runs() {
        let h = TempHome::new();
        let mut s = run(&plan(&h, &[Cli::Claude, Cli::Codex], vec![(Cli::Claude, sh(&h, &writes_cli(Cli::Claude)))]));
        s.finished_at = None;
        s.outcomes[1].verdict = Verdict::Running;
        s.outcomes[1].detail = None;
        let text = run_state_json(&s);
        assert_eq!(normalize_stale_run(&text, true), text, "엔진이 돌고 있으면 그대로");
        let fixed: serde_json::Value = serde_json::from_str(&normalize_stale_run(&text, false)).unwrap();
        assert_eq!(fixed["state"], "done");
        assert!(fixed["finished_at"].is_string());
        assert_eq!(fixed["clis"]["claude"]["verdict"], "installed", "끝난 칸은 그대로");
        assert_eq!(fixed["clis"]["codex"]["verdict"], "failed");
        assert!(fixed["clis"]["codex"]["detail"].as_str().unwrap().contains("interrupted"));
        assert_eq!(fixed["clis"]["agy"]["verdict"], "declined");
        let done = run_state_json(&run(&plan(&h, &[], vec![])));
        assert_eq!(normalize_stale_run(&done, false), done, "끝난 본문은 그대로");
        assert_eq!(normalize_stale_run("{oops", false), "{oops", "읽을 수 없는 본문은 그대로");
    }

    #[test]
    fn gate_is_active_only_while_held() {
        let gate = RunGate::new();
        assert!(!gate.is_active());
        let g = gate.try_begin().unwrap();
        assert!(gate.is_active());
        drop(g);
        assert!(!gate.is_active());
    }

    // ───── FIX1 MAJOR-1: 다음 실행은 앞선 실행의 결과를 지우지 않는다 ─────

    /// 1회차: claude 설치 성공, codex 설치 실패, agy 고르지 않음.
    fn ok_then_fail(h: &TempHome) -> RunState {
        run(&plan(
            h,
            &[Cli::Claude, Cli::Codex],
            vec![(Cli::Claude, sh(h, &writes_cli(Cli::Claude))), (Cli::Codex, sh(h, "echo 'network down' >&2; exit 1"))],
        ))
    }

    fn next_plan(h: &TempHome, prev: &RunState, selected: &[Cli], installers: Vec<(Cli, CommandSpec)>) -> Plan {
        let mut p = plan(h, selected, installers);
        p.prior = parse_prior(&run_state_json(prev));
        p
    }

    #[test]
    fn fix1_retry_of_one_cli_keeps_an_earlier_installed_cli_with_its_path() {
        let h = TempHome::new();
        let r1 = ok_then_fail(&h);
        assert_eq!(outcome(&r1, Cli::Claude).verdict, Verdict::Installed);
        assert_eq!(outcome(&r1, Cli::Codex).verdict, Verdict::Failed);
        let mut first_write: Option<RunState> = None;
        let r2 = run_plan(&next_plan(&h, &r1, &[Cli::Codex], vec![(Cli::Codex, sh(&h, &writes_cli(Cli::Codex)))]), &mut |s| {
            if first_write.is_none() {
                first_write = Some(s.clone());
            }
        });
        for (label, s) in [("first write", first_write.as_ref().unwrap()), ("end", &r2)] {
            let a = outcome(s, Cli::Claude);
            assert_eq!(a.verdict, Verdict::Installed, "{label}: {a:?}");
            assert_eq!(a.path.as_deref(), Some(h.bin(Cli::Claude).as_path()), "{label}");
            assert_eq!(a.version.as_deref(), Some("fake 1.2.3"), "{label}");
        }
        assert_eq!(outcome(&r2, Cli::Codex).verdict, Verdict::Installed);
        assert_eq!(outcome(&r2, Cli::Agy).verdict, Verdict::Declined, "never chosen, not present");
        let v: serde_json::Value = serde_json::from_str(&run_state_json(&r2)).unwrap();
        let bin_dir = h.bin(Cli::Claude).parent().unwrap().to_string_lossy().into_owned();
        assert_eq!(v["clis"]["claude"]["bin_dir"], serde_json::json!(bin_dir));
    }

    #[test]
    fn fix1_two_retries_in_a_row_keep_the_earlier_cli() {
        let h = TempHome::new();
        let r1 = ok_then_fail(&h);
        let r2 = run(&next_plan(&h, &r1, &[Cli::Codex], vec![(Cli::Codex, sh(&h, "exit 1"))]));
        assert_eq!(outcome(&r2, Cli::Codex).verdict, Verdict::Failed);
        assert_eq!(outcome(&r2, Cli::Claude).verdict, Verdict::Installed);
        let r3 = run(&next_plan(&h, &r2, &[Cli::Codex], vec![(Cli::Codex, sh(&h, &writes_cli(Cli::Codex)))]));
        assert_eq!(outcome(&r3, Cli::Claude).verdict, Verdict::Installed);
        assert_eq!(outcome(&r3, Cli::Codex).verdict, Verdict::Installed);
    }

    #[test]
    fn fix1_a_cli_removed_between_runs_does_not_stay_installed() {
        let h = TempHome::new();
        let r1 = ok_then_fail(&h);
        std::fs::remove_file(h.bin(Cli::Claude)).unwrap();
        let r2 = run(&next_plan(&h, &r1, &[Cli::Codex], vec![(Cli::Codex, sh(&h, "exit 1"))]));
        let a = outcome(&r2, Cli::Claude);
        assert_eq!(a.verdict, Verdict::Failed, "{a:?}");
        assert!(a.path.is_none() && a.version.is_none(), "{a:?}");
        assert!(a.detail.as_deref().unwrap_or("").contains("no longer answers"), "{a:?}");
    }

    #[test]
    fn fix1_a_later_subset_install_keeps_an_earlier_failed_cli_as_failed() {
        let h = TempHome::new();
        let r1 = ok_then_fail(&h);
        let r2 = run(&next_plan(&h, &r1, &[Cli::Agy], vec![(Cli::Agy, sh(&h, &writes_cli(Cli::Agy)))]));
        let c = outcome(&r2, Cli::Codex);
        assert_eq!(c.verdict, Verdict::Failed, "{c:?}");
        assert_eq!(c.detail, outcome(&r1, Cli::Codex).detail);
        assert_eq!(outcome(&r2, Cli::Claude).verdict, Verdict::Installed);
        assert_eq!(outcome(&r2, Cli::Agy).verdict, Verdict::Installed);
    }

    #[test]
    fn fix1_a_cli_present_outside_the_selection_is_reported_present_not_declined() {
        let h = TempHome::new();
        h.preinstall(Cli::Agy, "1.5.21");
        let s = run(&plan(&h, &[Cli::Codex], vec![(Cli::Codex, sh(&h, &writes_cli(Cli::Codex)))]));
        let g = outcome(&s, Cli::Agy);
        assert_eq!((g.verdict, g.selected), (Verdict::Present, false), "{g:?}");
        assert_eq!(g.path.as_deref(), Some(h.bin(Cli::Agy).as_path()));
        assert_eq!(g.version.as_deref(), Some("fake 1.5.21"));
    }

    #[test]
    fn fix1_prior_from_an_older_or_hand_edited_file_is_read_safely() {
        assert!(parse_prior("{not json").is_empty());
        assert!(parse_prior("{\"schema\":2,\"clis\":{}}").is_empty(), "unknown schema is ignored");
        let odd = r#"{"schema":1,"state":"done","clis":{"claude":{"verdict":"installed","path":"/x/claude"},"codex":{"verdict":"exploded"},"agy":42,"grok":{"verdict":"installed"}}}"#;
        let p = parse_prior(odd);
        assert_eq!(p.len(), 1, "{p:?}");
        assert_eq!(p[0].0, Cli::Claude);
        assert_eq!(p[0].1.verdict, Verdict::Installed);
        assert_eq!(p[0].1.path.as_deref(), Some(Path::new("/x/claude")));
        // a hand-edited 'installed' does not survive a re-probe that fails; the file's path is never executed
        let h = TempHome::new();
        let mut pl = plan(&h, &[], vec![]);
        pl.prior = p;
        let s = run(&pl);
        assert_eq!(outcome(&s, Cli::Claude).verdict, Verdict::Failed);
        assert!(outcome(&s, Cli::Claude).path.is_none());
        assert_eq!(outcome(&s, Cli::Codex).verdict, Verdict::Declined);
    }

    #[test]
    fn fix1_production_plan_reads_the_prior_result_of_this_home_and_repairs_a_stale_run() {
        let h = TempHome::new();
        let r1 = ok_then_fail(&h);
        write_result(&h.home, &r1).unwrap();
        let p = production_plan(&[Cli::Codex], Os::current(), &h.s(), None, None, "0.15.3");
        assert!(!p.prior.is_empty(), "the prior result of this home is read");
        assert_eq!(p.prior, parse_prior(&run_state_json(&r1)));
        let mut stale = r1.clone();
        stale.finished_at = None;
        stale.outcomes.iter_mut().find(|o| o.cli == Cli::Codex).unwrap().verdict = Verdict::Running;
        write_result(&h.home, &stale).unwrap();
        let p2 = production_plan(&[Cli::Agy], Os::current(), &h.s(), None, None, "0.15.3");
        let codex = p2.prior.iter().find(|(c, _)| *c == Cli::Codex).map(|(_, e)| e.clone()).expect("codex carried");
        assert_eq!((codex.verdict, codex.detail.as_deref()), (Verdict::Failed, Some(INTERRUPTED_DETAIL)));
    }

    // ───── FIX1 MAJOR-2: 동의 기록은 앞선 동의를 지우지 않는다 ─────

    fn recorded(h: &TempHome) -> ConsentRecord {
        match read_consent(&h.home) {
            ConsentState::Recorded(r) => r,
            other => panic!("expected a recorded consent, got {other:?}"),
        }
    }

    #[test]
    fn fix1_installing_a_second_cli_later_keeps_the_earlier_consent() {
        let h = TempHome::new();
        let (_, first) = record_consent(&h.home, ConsentAction::InstallSelected, &[Cli::Claude], "2026-12-02T00:00:00Z").unwrap();
        assert_eq!(first, vec![Cli::Claude]);
        let (rec, now_install) =
            record_consent(&h.home, ConsentAction::InstallSelected, &[Cli::Codex], "2026-12-02T01:00:00Z").unwrap();
        assert_eq!(now_install, vec![Cli::Codex], "only the newly ticked CLI is started");
        assert_eq!(rec.selected, vec![Cli::Claude, Cli::Codex]);
        let on_disk = recorded(&h);
        assert_eq!((on_disk.decision, on_disk.selected.clone()), (Decision::InstallSelected, vec![Cli::Claude, Cli::Codex]));
        assert_eq!(retry_selection(&read_consent(&h.home), &[Cli::Claude]), Ok(vec![Cli::Claude]), "earlier consent still allows retry");
    }

    #[test]
    fn fix1_closing_or_not_now_after_a_recorded_install_keeps_the_install_consent() {
        for action in [ConsentAction::Closed, ConsentAction::NotNow] {
            let h = TempHome::new();
            let (first, _) =
                record_consent(&h.home, ConsentAction::InstallSelected, &[Cli::Claude, Cli::Agy], "2026-12-02T00:00:00Z").unwrap();
            let (kept, start) = record_consent(&h.home, action, &[], "2026-12-02T02:00:00Z").unwrap();
            assert!(start.is_empty(), "{action:?} installs nothing");
            assert_eq!(kept, first, "{action:?} returns the kept record");
            assert_eq!(recorded(&h), first, "{action:?} must not overwrite install_selected");
        }
    }

    #[test]
    fn fix1_first_ever_not_now_or_close_still_records_that_nothing_is_installed() {
        for (action, want) in [(ConsentAction::NotNow, Decision::NotNow), (ConsentAction::Closed, Decision::Closed)] {
            let h = TempHome::new();
            let (rec, start) = record_consent(&h.home, action, &Cli::ALL, "2026-12-02T00:00:00Z").unwrap();
            assert!(start.is_empty());
            assert_eq!((rec.decision, rec.selected.is_empty()), (want, true));
            assert_eq!(recorded(&h), rec);
        }
        let h = TempHome::new();
        let (rec, start) = record_consent(&h.home, ConsentAction::InstallSelected, &[], "2026-12-02T00:00:00Z").unwrap();
        assert_eq!((rec.decision, start.is_empty()), (Decision::NotNow, true), "install with nothing ticked = not now");
    }

    #[test]
    fn fix1_a_later_install_after_not_now_or_an_unreadable_record_records_the_new_choice() {
        let h = TempHome::new();
        record_consent(&h.home, ConsentAction::NotNow, &[], "2026-12-02T00:00:00Z").unwrap();
        let (rec, start) = record_consent(&h.home, ConsentAction::InstallSelected, &[Cli::Agy], "2026-12-02T01:00:00Z").unwrap();
        assert_eq!((rec.decision, rec.selected.clone(), start), (Decision::InstallSelected, vec![Cli::Agy], vec![Cli::Agy]));
        let h2 = TempHome::new();
        std::fs::create_dir_all(consent_path(&h2.home).parent().unwrap()).unwrap();
        std::fs::write(consent_path(&h2.home), "{oops").unwrap();
        let (closed, _) = record_consent(&h2.home, ConsentAction::Closed, &[], "2026-12-02T00:00:00Z").unwrap();
        assert_eq!(closed.decision, Decision::Closed);
        assert_eq!(recorded(&h2), closed, "an unreadable record is replaced");
    }
}
