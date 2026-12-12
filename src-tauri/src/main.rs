//! cys UI shell — cysd 소켓의 얇은 클라이언트.
//! 코어/UI 분리: UI가 죽어도 세션(PTY)은 데몬에 살아있다. UI 재시작 = 재attach.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use base64::Engine;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_updater::UpdaterExt;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};

// ★S1 수정2: 걷어낸 기능이 사용자 홈에 남긴 폴더의 정리(그 폴더 하나 · 정확한 경로). 계약은 모듈 머리말.
mod retired_feedback;
mod p12rest;

type Stream = Box<dyn AsyncReadWrite>;
trait AsyncReadWrite: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> AsyncReadWrite for T {}

// 멀티마스터 F3: attach 핸들 키를 (소켓 slug, surface_id) 복합키로 — 서로 다른 데몬이 같은
// surface_id를 독립 발급하므로 단독 키는 부서 간 PTY 스트림이 충돌한다.
struct Attachments(Mutex<HashMap<(String, u64), tauri::async_runtime::JoinHandle<()>>>);

/// 소켓 경로 → 짧은 결정론 식별자(이벤트명·attach 키용). 백엔드 단일 진실 — UI는 attach 반환값/
/// daemon-event 페이로드로 이 값을 전달받아 그대로 쓴다(독립 재계산 금지, 검증 mustFix).
fn sock_slug(socket: &std::path::Path) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    socket.to_string_lossy().hash(&mut h);
    format!("{:016x}", h.finish())
}

/// 기본 소켓 — env(CYS_SOCKET) 누수 방지를 위해 명시적 기본 경로를 쓴다(멀티마스터 F3:
/// 앱이 CYS_SOCKET 걸린 셸에서 런칭돼도 단일 데몬 사용자 하위호환이 깨지지 않게).
fn default_socket() -> std::path::PathBuf {
    cys::socket_path()
}
/// UI workspace의 socket(Option) → 실제 경로. None = 기본 데몬(하위호환의 단일 결정요인).
fn resolve_socket(opt: &Option<String>) -> std::path::PathBuf {
    opt.as_ref()
        .map(std::path::PathBuf::from)
        .unwrap_or_else(default_socket)
}

#[cfg(unix)]
async fn connect_to(socket: &std::path::Path) -> Result<Stream, String> {
    tokio::net::UnixStream::connect(socket)
        .await
        .map(|s| Box::new(s) as Stream)
        .map_err(|e| format!("cannot connect to cysd at {}: {e}", socket.display()))
}

#[cfg(windows)]
async fn connect_to(socket: &std::path::Path) -> Result<Stream, String> {
    use tokio::net::windows::named_pipe::ClientOptions;
    // ERROR_PIPE_BUSY(os error 231, "모든 파이프 인스턴스가 사용 중") busy-retry — 231은 데몬
    // 생존·listening 인스턴스 순간 소진(정상 혼잡)이므로 짧게 재시도하면 열린다(tokio 문서
    // 표준 패턴). 재시도 없는 1회 open 은 앱 기동 fan-out(daemon_status + pane별 attach +
    // event forwarder 동시 연결)에서 상시 "startup failed … os error 231"이 됐다(2026-07-10
    // Windows 실사고 — 워크스페이스/pane 렌더 전체 불능). 그 외 오류(파이프 부재 = 데몬
    // 다운 등)는 즉시 반환한다. 정책(상수·jitter)은 CLI(cys)와 공용 단일 진실인
    // lib(cys::PIPE_BUSY_* · next_busy_delay). WaitNamedPipeW 커널 대기는 blocking이라
    // async 레인에선 쓰지 않는다(tokio named pipe 표준 = sleep 재시도) — 간격만 jitter 로
    // 분산해 fan-out 동시 재시도의 위상 충돌을 깬다.
    let name = socket.to_string_lossy().into_owned();
    let deadline = std::time::Instant::now() + cys::PIPE_BUSY_RETRY_DEADLINE;
    let mut delay = cys::PIPE_BUSY_RETRY_INTERVAL;
    loop {
        match ClientOptions::new().open(&name) {
            Ok(s) => return Ok(Box::new(s) as Stream),
            Err(e)
                if e.raw_os_error() == Some(cys::PIPE_BUSY_ERROR)
                    && std::time::Instant::now() < deadline =>
            {
                delay = cys::next_busy_delay(delay, cys::rand01_cheap());
                tokio::time::sleep(delay).await;
            }
            Err(e) => return Err(format!("cannot connect to cysd pipe: {e}")),
        }
    }
}

/// 기본 소켓 연결 (하위호환 wrapper).
async fn connect() -> Result<Stream, String> {
    connect_to(&default_socket()).await
}

/// 소켓별 영속 RPC 연결 풀 — 데몬(부서)마다 독립 연결 + 독립 락(데몬 간 직렬화 병목 제거).
type ConnCell = std::sync::Arc<tokio::sync::Mutex<Option<tokio::io::BufReader<Stream>>>>;
static RPC_POOL: std::sync::OnceLock<Mutex<HashMap<std::path::PathBuf, ConnCell>>> =
    std::sync::OnceLock::new();

/// 풀에서 소켓의 연결 셀을 얻는다 — 외부 std Mutex는 Arc 클론만 짧게 잡고 즉시 푼다(await 경계 안 넘김).
fn conn_cell(socket: &std::path::Path) -> ConnCell {
    let pool = RPC_POOL.get_or_init(|| Mutex::new(HashMap::new()));
    let mut g = pool.lock().unwrap();
    g.entry(socket.to_path_buf())
        .or_insert_with(|| std::sync::Arc::new(tokio::sync::Mutex::new(None)))
        .clone()
}

/// rpc_once 실패 단계: 전송 전(BeforeSend)은 데몬이 요청을 못 봤으므로 재시도 안전,
/// 전송 후(AfterSend)는 처리됐을 수 있어 비멱등 명령(create·send)의 맹목 재시도 금지.
enum RpcErr {
    BeforeSend(String),
    AfterSend(String),
}

/// ★MJR-4(델타 §2.2) — 전송 **가능성**의 두 부류. 이 분류가 **수신증의 진실성**을 가른다.
///
/// `Definite` = 「데몬은 이 요청을 **보지 못했다**」가 확정인 경우(바이트 미송신).
/// `Uncertain` = 「**이미 처리됐을 수 있다**」인 경우(flush 뒤 단절·응답 파싱 실패).
/// ⛔둘을 한 문자열로 합치면 화면이 Class 2 에서도 「지우지 않았습니다」라고 **거짓**을 말한다 —
/// 삭제는 최종적이고 복구 단계가 없으므로 그 거짓은 오너를 **두 번 누르게** 만든다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TransportClass {
    Definite,
    Uncertain,
}

/// Class 2 의 표식 — 이 접두가 붙은 오류만 화면이 「결과를 확인할 수 없습니다」로 읽는다.
/// ★화면 쪽 정의처는 `ui/src/trashconfirm.ts` 의 `TRASH_DELETE_UNCERTAIN_CODE` 이고,
/// 두 자리가 어긋나지 않도록 **시험이 양쪽 문자열을 대조한다**.
const TRASH_DELETE_UNCERTAIN_CODE: &str = "transport_uncertain";

async fn rpc_once(
    socket: &std::path::Path,
    conn: &mut Option<tokio::io::BufReader<Stream>>,
    line: &[u8],
) -> Result<String, RpcErr> {
    if conn.is_none() {
        *conn = Some(BufReader::new(
            connect_to(socket).await.map_err(RpcErr::BeforeSend)?,
        ));
    }
    let c = conn.as_mut().unwrap();
    c.get_mut()
        .write_all(line)
        .await
        .map_err(|e| RpcErr::BeforeSend(e.to_string()))?;
    c.get_mut()
        .flush()
        .await
        .map_err(|e| RpcErr::AfterSend(e.to_string()))?;
    let mut resp_line = String::new();
    let n = c
        .read_line(&mut resp_line)
        .await
        .map_err(|e| RpcErr::AfterSend(e.to_string()))?;
    if n == 0 {
        return Err(RpcErr::AfterSend("connection closed".into()));
    }
    Ok(resp_line)
}

/// 기본 소켓 RPC (하위호환 wrapper).
async fn rpc(method: &str, params: Value) -> Result<Value, String> {
    rpc_on(&default_socket(), method, params).await
}

/// 소켓 지정 RPC — 풀의 소켓별 연결을 잠가 직렬화(다른 데몬 RPC를 막지 않음).
async fn rpc_on(socket: &std::path::Path, method: &str, params: Value) -> Result<Value, String> {
    let resp = rpc_full(socket, method, params).await?;
    if resp["ok"].as_bool() == Some(true) {
        Ok(resp["result"].clone())
    } else {
        Err(resp["error"]["message"]
            .as_str()
            .unwrap_or("unknown error")
            .to_string())
    }
}

/// rpc_on의 전송·파싱 본체 — 데몬 응답 **전체**(ok/result/error.code)를 반환한다.
/// ★GUI 오퍼레이터 승인(오너 2026-07-15): feed_reply가 error.code(self_approval_denied 등)로
/// 재시도·UI 분류를 해야 하는데 rpc_on은 message만 올려 코드가 유실됐다 — 기존 호출부의 문자열
/// 계약(message만)은 rpc_on 래퍼로 그대로 보존하고, 코드가 필요한 곳만 이 함수를 직접 쓴다.
async fn rpc_full(socket: &std::path::Path, method: &str, params: Value) -> Result<Value, String> {
    rpc_full_classified(socket, method, params)
        .await
        .map_err(|(_, e)| e)
}

/// `rpc_full` 의 본체 — 실패를 **부류와 함께** 돌려준다(델타 §2.2).
/// ★`rpc_full` 은 이것의 얇은 포장이다: 기존 호출부 수십 곳의 문자열 계약을 **바꾸지 않기 위해**
/// 메시지만 떼어 준다. 부류가 필요한 자리(비멱등 명령 = 삭제)만 이 함수를 직접 쓴다.
async fn rpc_full_classified(
    socket: &std::path::Path,
    method: &str,
    params: Value,
) -> Result<Value, (TransportClass, String)> {
    let req = json!({"id": 1, "method": method, "params": params});
    let mut line = serde_json::to_vec(&req).map_err(|e| (TransportClass::Definite, e.to_string()))?;
    line.push(b'\n');
    let cell = conn_cell(socket);
    let mut conn = cell.lock().await;
    let resp_line = match rpc_once(socket, &mut conn, &line).await {
        Ok(r) => r,
        Err(RpcErr::BeforeSend(_)) => {
            // 풀링된 연결이 끊겨 전송 자체가 실패 — 데몬이 요청을 못 봤으니 재시도 안전
            *conn = None;
            match rpc_once(socket, &mut conn, &line).await {
                Ok(r) => r,
                // 두 번째 시도도 미송신이면 **확정적 비실행**이다.
                Err(RpcErr::BeforeSend(e)) => {
                    *conn = None;
                    return Err((TransportClass::Definite, e));
                }
                // 두 번째 시도에서 바이트가 나갔다면 결과는 **알 수 없다**.
                Err(RpcErr::AfterSend(e)) => {
                    *conn = None;
                    return Err((TransportClass::Uncertain, e));
                }
            }
        }
        Err(RpcErr::AfterSend(e)) => {
            // 데몬이 이미 처리했을 수 있음 — 중복 surface 생성·키 이중 주입을 막기 위해
            // 재전송하지 않고 에러를 그대로 올린다
            *conn = None;
            return Err((TransportClass::Uncertain, e));
        }
    };
    // ★응답 파싱 실패도 Class 2 다 — 바이트는 나갔고 데몬의 처리 여부를 알 수 없다.
    serde_json::from_str(resp_line.trim()).map_err(|e| (TransportClass::Uncertain, e.to_string()))
}

#[tauri::command]
async fn daemon_status(socket: Option<String>) -> Result<Value, String> {
    rpc_on(&resolve_socket(&socket), "system.identify", json!({"caller": "ui"})).await
}

/// GUI(cys-app) 자기 버전 — 데몬 버전(system.identify .version)과 비교해 rename-swap 후
/// lame-duck 스큐(구 데몬 + 새 앱)를 UI 배지로 알리는 용도(P2 · 비차단·강제 재시작 없음).
#[tauri::command]
fn app_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

#[tauri::command]
async fn list_surfaces(socket: Option<String>) -> Result<Value, String> {
    rpc_on(&resolve_socket(&socket), "surface.list", json!({})).await
}

/// ★F-01(0.14.52 · U · R3-4) 주기 목록 운반의 끝점 정규화 — **읽기 전용**. 로스터(워크스페이스 socket 값들, None = 기본)의 항목마다
/// 기존 `resolve_socket` 을 그대로 적용해 실제로 쓰일 명시 경로를 돌려준다. UI 는 이 결과를 그 로스터 판에 묶어 디스패치 인자로 쓰므로
/// 기본(None)과 같은 경로의 명시 소켓이 한 끝점이 된다(문자열 Set 은 물리 동일성의 증거가 아니다). 데몬 RPC·연결·포트 탐색·프로세스 0 —
/// 로스터가 바뀔 때 한 번 부르는 로컬 IPC 다. `default_socket` 은 환경을 읽으므로 이 결과는 로스터만의 함수가 아니다(그래서 판에 묶는다).
/// A path not representable as UTF-8 is None — the UI keeps that entry as its own endpoint and sends its socket value as before (it is never
/// lossily converted and attached elsewhere); it only loses alias merging. Nothing is reported to the user.
#[tauri::command]
fn resolve_list_endpoints(endpoints: Vec<Option<String>>) -> Vec<Option<String>> {
    endpoints
        .iter()
        .map(|e| resolve_socket(e).to_str().map(str::to_owned))
        .collect()
}

/// org.status 브리지 — 사이드바 라이브 신호(B3)·command palette(07) 공유 소스.
#[tauri::command]
async fn org_status(socket: Option<String>) -> Result<Value, String> {
    rpc_on(&resolve_socket(&socket), "org.status", json!({})).await
}

/// 풀 비경유 일회성 RPC — org_fleet fan-out 전용. timeout 취소가 발생해도 이 연결만 드롭(폐기)되어
/// 공유 풀(conn_cell)을 desync로 오염시키지 않는다(같은 부서로 가는 send_key/org_status 응답 귀속 보호).
/// 적대검증 R-1 교정: rpc_on을 timeout으로 감싸면 취소 시 풀 연결이 미수신 응답을 남겨 후속 RPC가
/// stale 응답을 잘못 읽는다 — 일회성 연결은 드롭이 곧 연결 종료라 공유 상태를 건드리지 않는다.
async fn rpc_oneshot(socket: &std::path::Path, method: &str, params: Value) -> Result<Value, String> {
    let req = json!({"id": 1, "method": method, "params": params});
    let mut line = serde_json::to_vec(&req).map_err(|e| e.to_string())?;
    line.push(b'\n');
    let mut stream = connect_to(socket).await?;
    stream.write_all(&line).await.map_err(|e| e.to_string())?;
    stream.flush().await.map_err(|e| e.to_string())?;
    let mut reader = BufReader::new(stream);
    let mut resp = String::new();
    let n = reader.read_line(&mut resp).await.map_err(|e| e.to_string())?;
    if n == 0 {
        return Err("connection closed".into());
    }
    let resp: Value = serde_json::from_str(resp.trim()).map_err(|e| e.to_string())?;
    if resp["ok"].as_bool() == Some(true) {
        Ok(resp["result"].clone())
    } else {
        Err(resp["error"]["message"]
            .as_str()
            .unwrap_or("unknown error")
            .to_string())
    }
}

/// Tasks Control Center — 모든 부서의 모든 노드를 한 콜로 집계한다("부서 다중소켓 보드").
/// depts.json을 읽어 본부(기본 소켓)+각 부서 소켓에 org.status를 순회 호출하고, 부서 라벨을
/// 호출자(여기)에서 주입한다(단일 데몬은 자기가 어느 부서인지 모름 — socket_slug 사상과 동일).
/// 데몬은 outbound 클라이언트가 없어 집계는 이 Tauri 층(기존 rpc_on)에서 한다. 도달 실패 부서는
/// 드롭하지 않고 error로 표기한다(오너이 "부서가 죽었다"를 봐야 함). 부서 수가 적어(4~6) 순차
/// 호출이며 부서별 2초 timeout으로 hung 부서가 전체 함대를 막지 않는다.
#[tauri::command]
async fn org_fleet() -> Result<Value, String> {
    use std::time::Duration;
    // (소켓, name, display_name) — 본부 먼저, 그다음 depts.json 등록순.
    let mut targets: Vec<(std::path::PathBuf, String, String)> =
        vec![(default_socket(), "_hq".to_string(), "본부 · CEO".to_string())];
    if let Ok(reg) = list_depts() {
        if let Some(depts) = reg.get("depts").and_then(|d| d.as_object()) {
            for (name, meta) in depts {
                let sock = meta
                    .get("socket")
                    .and_then(|s| s.as_str())
                    .map(std::path::PathBuf::from)
                    .unwrap_or_else(|| dept_socket_path(name));
                let disp = meta
                    .get("display_name")
                    .and_then(|s| s.as_str())
                    .unwrap_or(name)
                    .to_string();
                targets.push((sock, name.clone(), disp));
            }
        }
    }
    let mut departments: Vec<Value> = Vec::new();
    for (sock, name, display_name) in targets {
        let slug = sock_slug(&sock);
        let socket_str = sock.to_string_lossy().to_string();
        // R-1 교정: 공유 풀(rpc_on) 대신 일회성 연결(rpc_oneshot) — timeout 취소가 풀을 오염시키지 않게.
        let call =
            tokio::time::timeout(Duration::from_secs(2), rpc_oneshot(&sock, "org.status", json!({})))
                .await;
        let base = json!({"name": name, "display_name": display_name,
                          "socket": socket_str, "socket_slug": slug});
        let entry = match call {
            Ok(Ok(status)) => {
                let mut o = base;
                let m = o.as_object_mut().unwrap();
                m.insert(
                    "surfaces".into(),
                    status.get("surfaces").cloned().unwrap_or_else(|| json!([])),
                );
                m.insert(
                    "paused".into(),
                    status.get("paused").cloned().unwrap_or(json!(false)),
                );
                o
            }
            Ok(Err(e)) => {
                let mut o = base;
                let m = o.as_object_mut().unwrap();
                m.insert("error".into(), json!(e));
                m.insert("surfaces".into(), json!([]));
                o
            }
            Err(_) => {
                let mut o = base;
                let m = o.as_object_mut().unwrap();
                m.insert("error".into(), json!("timeout"));
                m.insert("surfaces".into(), json!([]));
                o
            }
        };
        departments.push(entry);
    }
    Ok(json!({ "departments": departments }))
}

/// Tasks Control Center 실시간성: depts.json의 모든 부서 소켓에 이벤트 forwarder를 보장한다
/// (멱등 — 이미 도는 forwarder는 no-op). 앱 시작 시엔 기본 소켓 forwarder만 떠 있어(setup),
/// 이미 가동 중인 부서 데몬의 task.changed/status.changed가 UI로 안 흐를 수 있다 — 작업 탭이
/// 열릴 때 1회 호출해 전 부서 실시간 push를 보장한다.
#[tauri::command]
fn ensure_dept_forwarders(app: AppHandle) {
    if let Ok(reg) = list_depts() {
        if let Some(depts) = reg.get("depts").and_then(|d| d.as_object()) {
            for (name, meta) in depts {
                let sock = meta
                    .get("socket")
                    .and_then(|s| s.as_str())
                    .map(std::path::PathBuf::from)
                    .unwrap_or_else(|| dept_socket_path(name));
                spawn_event_forwarder(app.clone(), sock);
            }
        }
    }
}

#[tauri::command]
async fn control_dashboard() -> Result<Value, String> {
    rpc("control.dashboard", json!({})).await
}

#[tauri::command]
async fn control_hw() -> Result<Value, String> {
    rpc("control.hw", json!({})).await
}

#[tauri::command]
async fn control_analytics(window: Option<String>) -> Result<Value, String> {
    rpc("control.analytics", json!({ "window": window })).await
}

#[tauri::command]
async fn control_skills(window: Option<String>) -> Result<Value, String> {
    rpc("control.skills", json!({ "window": window })).await
}

#[tauri::command]
async fn control_cost_baseline(window: Option<String>) -> Result<Value, String> {
    rpc("control.cost_baseline", json!({ "window": window })).await
}

#[tauri::command]
async fn control_alerts() -> Result<Value, String> {
    rpc("control.alerts", json!({})).await
}

#[tauri::command]
async fn control_weekly() -> Result<Value, String> {
    rpc("control.weekly", json!({})).await
}

#[tauri::command]
async fn control_sessions(window: Option<String>, redact: Option<bool>) -> Result<Value, String> {
    rpc("control.sessions", json!({ "window": window, "redact": redact })).await
}

#[tauri::command]
async fn control_session_detail(session_id: String) -> Result<Value, String> {
    rpc("control.session_detail", json!({ "session_id": session_id })).await
}

#[tauri::command]
async fn control_session_star(session_id: String, starred: bool, note: Option<String>) -> Result<Value, String> {
    rpc("control.session_star", json!({ "session_id": session_id, "starred": starred, "note": note })).await
}

#[tauri::command]
async fn learn_status() -> Result<Value, String> {
    rpc("learn.status", json!({})).await
}

#[tauri::command]
async fn create_surface(
    socket: Option<String>,
    cwd: Option<String>,
    title: Option<String>,
    rows: u16,
    cols: u16,
) -> Result<Value, String> {
    rpc_on(
        &resolve_socket(&socket),
        "surface.create",
        json!({"cwd": cwd, "title": title, "rows": rows, "cols": cols}),
    )
    .await
}

/// 한글 IME 계측(디버그 전용): UI가 localStorage.cysImeDebug==="1"일 때만 호출 —
/// 입력 이벤트 시퀀스를 /tmp/cys-ime.log에 append해 유실 경로를 결정론으로 확정한다
/// (WKWebView 콘솔 접근이 어려운 환경의 실측 채널 · 2026-06-13 한글 4자→2자 유실 조사).
#[tauri::command]
fn log_ime(line: String) {
    use std::io::Write;
    // RC-10: /tmp 하드코딩 → OS중립 temp_dir(Windows엔 /tmp 없어 디버그 로그 무음 유실이던 것 수정).
    let log_path = std::env::temp_dir().join("cys-ime.log");
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
    {
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let _ = writeln!(f, "{ts} {line}");
    }
}

/// IME 디버그 게이트(파일/환경변수): 릴리스 빌드엔 devtools가 없어 localStorage.cysImeDebug를
/// 최종 사용자가 켤 수 없다 → ~/.cys/ime-debug 파일 존재 또는 CYS_IME_DEBUG=1이면 계측 활성.
#[tauri::command]
fn ime_debug_enabled() -> bool {
    std::env::var("CYS_IME_DEBUG").map(|v| v == "1").unwrap_or(false)
        || cys::home_dir().join(".cys/ime-debug").exists()
}

/// 앱 마우스 킬스위치 게이트(파일/환경변수 — ime_debug_enabled 와 동형 · 2026-08-12 R3 확정):
/// USER-MANUAL 이 안내하던 localStorage.cysAllowAppMouse 는 릴리스 빌드에 devtools 가 없어
/// 최종 사용자가 설정할 수단 자체가 없었다('현장 롤백 채널' 불변식이 출고 산출물에서 허구).
/// → ~/.cys/allow-app-mouse 파일 존재 또는 CYS_ALLOW_APP_MOUSE=1 이면 트래킹 스트리핑·입력측
/// 마우스 필터를 모두 우회해 TUI 앱(vim mouse=a 등)이 마우스를 갖는다(새 pane 부터 적용).
#[tauri::command]
fn app_mouse_enabled() -> bool {
    std::env::var("CYS_ALLOW_APP_MOUSE").map(|v| v == "1").unwrap_or(false)
        || cys::home_dir().join(".cys/allow-app-mouse").exists()
}

/// Windows 휠 가드 롤백 게이트(파일/환경변수 — 위 두 게이트와 완전 동형 · C-4):
/// Windows 에서 alt 화면 TUI(Claude Code fullscreen 등)에 휠을 굴리면 xterm 이 노치당
/// 방향키를 합성해 쏘는 문제를 UI 측 술어(shouldSuppressWheelWin)로 억제하는데, 그 억제가
/// 누군가의 워크플로를 깨뜨렸을 때 되돌릴 탈출구가 필요하다. 릴리스 빌드엔 devtools 가 없어
/// localStorage 는 최종 사용자의 롤백 수단이 될 수 없다(ime_debug_enabled 주석과 같은 함정) →
/// ~/.cys/win-wheel-guard-off 파일 존재 또는 CYS_WIN_WHEEL_GUARD_OFF=1 이면 가드를 끈다.
/// ★기존 allow-app-mouse 킬스위치를 이 탈출구로 재사용하면 안 된다 — 그것은 입·출력 양측을
/// 열어 Windows ConPTY 결함 1호(마우스 보고가 리터럴로 타이핑되는 현상)를 되살린다.
/// 그래서 '출력측 휠 억제만' 끄는 전용 게이트를 따로 둔다.
///
/// ★두 수단의 **적용 시점이 다르다**(사용자 문서에 같은 내용이 명시돼 있다 — USER-MANUAL
/// §4.6b · env 표): 파일은 pane 을 만들 때마다 stat 하므로 **새 pane 부터 즉시** 반영되지만,
/// env 는 이 GUI 프로세스가 **기동 시 상속한 값**만 보므로 터미널에서 set/setx 해도 이미 떠
/// 있는 GUI 에는 반영되지 않는다(=GUI 재시작 필요). Windows 는 GUI 를 탐색기·바로가기로
/// 띄우는 것이 보통이라 실질 권장 수단은 **파일**이다. 그 파일을 PowerShell 에서 만드는
/// 정본 명령은 `New-Item -ItemType File -Force $HOME\.cys\win-wheel-guard-off` 다
/// (`touch` 는 PowerShell·cmd 에 존재하지 않는다 — 안내 문안에 쓰지 마라).
///
/// ★이름은 **술어형**이다(2026-08-17 개명 — 성찰3 설계렌즈 note): 종전 `win_wheel_guard_off`
/// 는 불리언 질의인데 명령형 동작("가드를 꺼라")으로 오독될 여지가 있었고, 형제 게이트 둘
/// (`app_mouse_enabled`·`ime_debug_enabled`)이 모두 술어형이라 doc 이 주장한 '완전 동형'이
/// 이름에서만 깨져 있었다. 커맨드는 이 바이너리에 UI 와 함께 묶여 나가므로(ui/dist 임베드)
/// 외부 호환 부담이 없다 — 호출부는 ui/src/main.ts 의 invoke 문자열 하나뿐이다.
/// 사용자 표면(env `CYS_WIN_WHEEL_GUARD_OFF` · 파일 `~/.cys/win-wheel-guard-off`)은 **불변**이다.
#[tauri::command]
fn win_wheel_guard_disabled() -> bool {
    std::env::var("CYS_WIN_WHEEL_GUARD_OFF").map(|v| v == "1").unwrap_or(false)
        || cys::home_dir().join(".cys/win-wheel-guard-off").exists()
}

#[tauri::command]
async fn send_input(
    socket: Option<String>,
    surface_id: u64,
    data: String,
    queued: Option<bool>,
    clear_first: Option<bool>,
    // ★R5: 이 문안을 **UI 코드가 조립했는가**(전출 지시·재기동 명령·경로 삽입 = true) —
    // 사용자가 자판으로 친 실키(sendRaw/붙여넣기)는 false(미지정)다. 아래 본문 주석 참조.
    machine_origin: Option<bool>,
) -> Result<Value, String> {
    // human=true: T3-13 타이핑 가드의 신호 — UI 키 입력을 '사람'으로 표시해
    // 원격 주입이 사람의 미완성 입력을 오염시키지 못하게 한다.
    // queued=true(전출 복원 주입 등 후속 지시)는 사람 타이핑이 아니므로 human=false —
    // human=true로 큐잉하면 last_human_input 갱신이 타이핑 가드를 3초 오염시킨다.
    // clear_first=true는 데몬 T3-13 권위 전달(Ctrl-U 정리→paste→지연 CR 원자 제출) —
    // raw "\r" 동봉은 Claude CLI가 paste로 삼켜 미제출된다(전출 e2e 실측). queued와 결합 불가.
    // 전출 지시도 사람의 클릭에서 발화하므로 human 유지(타이핑 가드 결정론 통과).
    //
    // ★R4(2026-08-02): `human`은 클라이언트 자기신고라 데몬이 그것만으로 **배달 원장 기록을
    // 억제하지 않는다**(원시 소켓 1줄로 임무 게이트가 열리던 N3 관통). 억제 근거는 데몬이
    // 발급·0600 보관하는 operator.token 뿐이다 — 이 pane 이 붙어 있는 **그 데몬의** 토큰을
    // 읽어 첨부한다(부서 데몬은 자기 state 디렉토리에 자기 토큰을 갖는다). 첨부 실패(구 데몬·
    // 권한)면 데몬이 fail-closed 로 **기록**한다: 오너 키 입력이 원장에 남아도 원장 단위는
    // 키 조각(term.onData)이고 훅은 프롬프트 전문을 해시하므로 매치되지 않는다(피해 경미).
    // 매 호출 신선 재독(캐시 금지) — 데몬 재기동마다 토큰이 재발급된다.
    //
    // ★★R5(2026-08-02): 토큰이 증명하는 것은 **'사람이 앉은 GUI 세션'**이지 **'사람이 친 문장'**이
    // 아니다. 이 커맨드는 두 종류를 함께 나른다 —
    //   ⓐ 사용자가 자판으로 친 실키(`sendRaw` ← `term.onData`·붙여넣기) → machine_origin 없음
    //   ⓑ UI 코드가 조립한 문안(전출 지시 전문·`launchCmd`·`restartNode`·`injectRawToPane`)
    //      → 호출부가 `machineOrigin: true` 를 넘긴다
    // R4 배선은 ⓑ 에도 토큰을 붙여 **배달 원장 기록을 억제**했고, 그래서 GUI 가 자동 주입한
    // 문안이 훅에게 **오너 임무**로 보였다(실측 rc=0·흔적 0 — 자율 착수 권한 오발급). 이제
    // 표식을 그대로 데몬에 전달하고, 데몬은 표식이 있으면 토큰이 유효해도 기록한다
    // (`handlers.rs::surface.send_text` · origin=`gui_auto`).
    // ⓐ 는 **반드시 무기록**이어야 한다 — 기록되면 오너 문장이 자기 해시와 매치돼 임무를 영영
    // 줄 수 없다(온보딩 사망). 두 경로를 여기서 섞지 말 것.
    let q = queued.unwrap_or(false);
    let cf = clear_first.unwrap_or(false);
    let mo = machine_origin.unwrap_or(false);
    let sock = resolve_socket(&socket);
    let mut params = json!({"surface_id": surface_id, "text": data, "quiet": true, "human": !q,
                            "queued": q, "clear_first": cf, "machine_origin": mo});
    let tok = read_operator_token_for(&sock);
    // ★★결함#6-b 잔여분(2026-08-22 · 오너 실사고 후속) — `owner_token` = **ACL 등급 전용** 키.
    //
    // 무엇이 남아 있었나: #6-b 1차 수리는 데몬 ACL 에 `owner` 등급을 신설해 오너 GUI 를 external
    // 과 구별했지만, 등급 판정 근거가 `operator_token` 이었다. 그 키는 아래 `!q && !mo` 분기에서만
    // 붙으므로 **UI 가 조립한 주입**(전출 지시 전문·`launchCmd`·`restartNode`·`injectRawToPane`·
    // queued 후속 지시)은 여전히 external 로 남아 **부서 워커 pane 에서만 차단**됐다. 오너 절대
    // 규칙("모든 노드의 프롬프트 창을 오너가 컨트롤")에 비추면 같은 결함의 잔여분이다.
    //
    // 왜 `operator_token` 을 그대로 넓히지 않았나(중요): 그 키에는 **면제**가 매달려 있다 —
    // 배달 원장 무기록(R4/R5)과 `feed.reply` §3.2 자기승인 우회. 첨부 범위를 넓히면 그 면제들이
    // 함께 넓어질 위험이 생긴다(= v0.14.22 가 고친 '통과하면 안 되는 승인' 부류의 재발 경로).
    // 데몬 전수 조사 결과 오늘은 `human_verified = human && !machine_origin && …` 의 `!machine_origin`
    // 곱 덕분에 실제 동작이 안 바뀌지만, 그건 **한 줄의 논리곱에 기댄 안전**이다. 키를 나누면
    // 그 의존이 사라진다 — 아래 두 블록은 **서로 다른 조건**을 갖고, 아래 블록은 종전 그대로다.
    //   · `owner_token`  : 모든 GUI pane 쓰기(실키·machine_origin·queued) — 소비자는 ACL 등급 하나.
    //   · `operator_token`: `!queued && !machine_origin` 일 때만 — 원장·승인 면제의 근거(불변).
    // 값이 같은 비밀인 이유는 별도 비밀의 발급·회전·배포 경로를 새로 만드는 것 자체가 새 실패
    // 모드이기 때문이다. 분리한 것은 비밀이 아니라 **면제 범위**다.
    if let Some(t) = &tok {
        params["owner_token"] = json!(t);
    }
    // 표식이 붙은 자동 주입에는 `operator_token` 을 아예 붙이지 않는다(데몬도 표식으로 무시하지만,
    // 첨부 자체를 하지 않는 편이 "이 키는 사람 실키 전용"이라는 계약을 코드 한 곳에서 더 분명히
    // 만든다). ★이 조건을 넓히지 마라 — 넓히면 원장 무기록·자기승인 면제가 함께 넓어진다.
    if !q && !mo {
        if let Some(t) = &tok {
            params["operator_token"] = json!(t);
        }
    }
    // ★(0.14.31 · 성찰 C1 · blocking) 데몬 응답을 **그대로** 돌려준다. 종전 `.map(|_| ())` 는 queued
    //   적재 응답의 `queue_entry_id`·`durable`(큐 WAL 치환 성공 여부)을 여기서 버렸다 — GUI 는 내구
    //   미확정(`durable:false` = 데몬이 죽으면 사라지는 항목) 인계 뒤에 원본을 닫아 인계를 복구 불가로
    //   잃을 수 있었다. 응답·중간 반환형·종료 조건은 한 변경 단위다(ui/src/transfer.ts
    //   `parseEnqueueReceipt` · `originCloseVerdict`). additive: 종전 호출부는 반환값을 쓰지 않는다.
    // ★(0.14.39 · 성찰2 major) 데몬 `error.code` 를 UI 까지 올린다 — `rpc_on` 은 message 만 승격해
    //   `restartInvokeFailureReason` 의 코드 기반 번역이 실기에서 한 번도 발화하지 못했다(vacuous).
    //   `feed_reply` 가 쓰는 `"{code}: {message}"` 와 **같은 형식**이다(형식 1지점). additive —
    //   기존 message 기반 호출부는 접미 매칭이라 그대로 통과한다.
    let resp = rpc_full(&sock, "surface.send_text", params).await?;
    if resp["ok"].as_bool() == Some(true) {
        Ok(resp["result"].clone())
    } else {
        Err(format!(
            "{}: {}",
            resp["error"]["code"].as_str().unwrap_or("error"),
            resp["error"]["message"].as_str().unwrap_or("unknown error")
        ))
    }
}

/// 0153-B (0.15.3): after the agent-CLI install, start Claude ONCE in the first plain terminal of the base daemon.
/// Thin `Host` over the daemon for `cys::autostart_run::run` (all decisions and tests live there). Runs on a blocking
/// thread (settings merge, profile syntax check); never fails the caller - every problem is a line in `lines`.
/// The line is typed DIRECTLY (`queued:false`) through `surface.send_text_to_idle_shell` (FIX1: shell-foreground proof at
/// write time; never on Windows): a queued line could be typed hours later. `human:false` keeps the daemon's
/// typing guard on, and the daemon's draft gate refuses when the input line already holds unsent bytes.
struct AutostartHost {
    sock: std::path::PathBuf,
}

impl cys::autostart_run::Host for AutostartHost {
    fn home(&self) -> std::path::PathBuf {
        cys::home_dir()
    }
    fn config_dir(&self) -> std::path::PathBuf {
        std::path::PathBuf::from(cys::resolve_claude_config_dir())
    }
    fn login_shell(&self) -> String {
        std::env::var("SHELL").unwrap_or_default()
    }
    fn pane_shell(&self) -> String {
        std::env::var("CYS_SHELL").unwrap_or_default()
    }
    fn is_windows(&self) -> bool {
        cfg!(windows)
    }
    fn now_stamp(&self) -> String {
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        format!("unix:{secs}")
    }
    fn surfaces(&self) -> Result<Vec<cys::autostart_run::SurfaceInfo>, String> {
        let r = tauri::async_runtime::block_on(rpc_on(&self.sock, "surface.list", json!({})))?;
        let list = r["surfaces"].as_array().cloned().unwrap_or_default();
        Ok(list
            .iter()
            .filter_map(|s| {
                Some(cys::autostart_run::SurfaceInfo {
                    surface_id: s["surface_id"].as_u64()?,
                    role: s["role"].as_str().map(str::to_string),
                    agent: s["agent"].as_str().map(str::to_string),
                    exited: s["exited"].as_bool().unwrap_or(true),
                    pending_input_bytes: s["pending_input_bytes"].as_u64().unwrap_or(u64::MAX),
                    pending_input_human_bytes: s["pending_input_human_bytes"].as_u64().unwrap_or(u64::MAX),
                    input_paste_open: s["input_paste_open"].as_bool().unwrap_or(true),
                    idle_secs: s["idle_secs"].as_u64().unwrap_or(0),
                })
            })
            .collect())
    }
    fn send_text(&self, surface_id: u64, text: &str) -> Result<(), String> {
        let mut params = json!({"surface_id": surface_id, "text": text, "quiet": true, "human": false,
                                "queued": false, "machine_origin": true});
        if let Some(t) = read_operator_token_for(&self.sock) {
            params["owner_token"] = json!(t);
        }
        // FIX1 bar 2: the daemon types only after proving the pane's shell itself is in the foreground, at write time.
        //   An older daemon does not know this method and types nothing ("unknown method") - it fails closed.
        let resp = tauri::async_runtime::block_on(rpc_full(&self.sock, "surface.send_text_to_idle_shell", params))?;
        cys::autostart_run::idle_shell_reply(&resp)
    }
    fn check_binary(&self, path: &str) -> Result<(), String> {
        cys::claude_launch::check_binary(std::path::Path::new(path))
    }
    /// FIX6: the app process PATH (a login shell may differ - stated as a limit; the notice is worded conditionally).
    fn env_path(&self) -> String {
        std::env::var("PATH").unwrap_or_default()
    }
}

#[tauri::command]
async fn claude_autostart() -> Result<Value, String> {
    let host = AutostartHost { sock: default_socket() };
    let r = tauri::async_runtime::spawn_blocking(move || cys::autostart_run::run(&host))
        .await
        .map_err(|e| format!("claude autostart task failed: {e}"))?;
    Ok(json!({"typed": r.typed, "failure_line_shown": r.failure_line_shown,
              "waiting_for_terminal": r.waiting_for_terminal, "lines": r.lines, "notice": r.notice,
              "path_notice": r.path_notice}))
}

/// 전출(F6-2) 핸드오프 폴백 경로용 홈 디렉토리 — cwd가 루트류(/·C:\)인 pane은
/// 프로젝트 상대 경로(_round/handoffs)가 성립하지 않아 ~/.cys/transfers 로 폴백한다.
#[tauri::command]
fn home_dir_path() -> String {
    cys::home_dir().to_string_lossy().into_owned()
}

/// 클립보드 이미지 붙여넣기(F): base64 이미지를 임시 파일로 저장하고 절대경로를 반환한다.
/// UI가 이 경로를 셸 인용해 PTY로 타이핑한다(iTerm2 동작 — 붙여넣기로 이미지 경로 주입).
#[tauri::command]
fn save_pasted_image(data_b64: String, ext: String) -> Result<String, String> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data_b64.as_bytes())
        .map_err(|e| e.to_string())?;
    // ext는 UI가 MIME에서 유도(png/jpg/gif/webp) — 경로 조작 방지로 영숫자만 통과, 아니면 png.
    let safe_ext = if !ext.is_empty() && ext.chars().all(|c| c.is_ascii_alphanumeric()) {
        ext.as_str()
    } else {
        "png"
    };
    let dir = std::env::temp_dir().join("cys-paste");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let path = dir.join(format!("paste-{ms}.{safe_ext}"));
    std::fs::write(&path, &bytes).map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().into_owned())
}

/// 파일 트리 패널용 디렉토리 나열 — dirs 먼저, 이름순.
#[tauri::command]
fn list_dir(path: String) -> Result<Value, String> {
    let mut entries: Vec<(String, bool)> = std::fs::read_dir(&path)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok())
        .map(|e| {
            let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
            (e.file_name().to_string_lossy().into_owned(), is_dir)
        })
        .collect();
    entries.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then(a.0.to_lowercase().cmp(&b.0.to_lowercase()))
    });
    Ok(json!(entries
        .into_iter()
        .map(|(name, is_dir)| json!({"name": name, "is_dir": is_dir}))
        .collect::<Vec<_>>()))
}

/// 파일을 시스템 기본 앱으로 연다 (macOS open / Windows start).
/// 실행형 파일(유닉스 실행비트·Windows 실행 확장자)은 open이 곧 실행일 수 있어
/// force 없이는 "executable_confirm" 에러로 거절한다 — UI가 확인 후 force로 재호출(fail-closed).
#[tauri::command]
fn open_path(path: String, force: Option<bool>) -> Result<(), String> {
    // 실재하는 로컬 경로만 허용 — URL 스킴·존재하지 않는 문자열이 OS 런처에 닿지 않게
    let meta = std::fs::metadata(&path).map_err(|e| format!("not a local path: {e}"))?;
    if !force.unwrap_or(false) && meta.is_file() {
        // 근본한계 명문화: '열기=실행'이 되는 타입의 완전 열거는 불가능하다(OS·설치 앱에 따라
        // 확장). 게이트 = 실행비트(unix) + 위험 확장자 목록(문서-실행형 포함) — 목록 밖 신종
        // 타입은 통과할 수 있으므로 신뢰 없는 파일은 Finder/탐색기에서 확인이 원칙이다.
        fn ext_of(path: &str) -> String {
            std::path::Path::new(path)
                .extension()
                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default()
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if meta.permissions().mode() & 0o111 != 0 {
                return Err("executable_confirm".into());
            }
        }
        // macOS 문서-실행형: 실행비트 없이도 open이 설치·명령 실행으로 이어지는 타입
        #[cfg(target_os = "macos")]
        if ["pkg", "mpkg", "command", "terminal", "tool"].contains(&ext_of(&path).as_str()) {
            return Err("executable_confirm".into());
        }
        // Windows: 실행비트가 없어 확장자 게이트 — 스크립트·핸들러 실행형 전반
        #[cfg(windows)]
        if [
            "exe", "bat", "cmd", "com", "scr", "ps1", "msi", "vbs", "vbe", "js", "jse",
            "wsf", "wsh", "hta", "lnk", "reg", "jar", "pif", "scf", "cpl", "msc",
        ]
        .contains(&ext_of(&path).as_str())
        {
            return Err("executable_confirm".into());
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        let _ = ext_of; // linux 등에서 미사용 경고 억제(실행비트 게이트만 적용)
    }
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("open").arg(&path).spawn();
    // explorer는 인자를 셸 파싱하지 않는다 — cmd /C start의 메타문자 주입 경로 제거
    #[cfg(target_os = "windows")]
    let r = std::process::Command::new("explorer").arg(&path).spawn();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let r = std::process::Command::new("xdg-open").arg(&path).spawn();
    r.map(|_| ()).map_err(|e| e.to_string())
}

/// 전출(F6-2) 핸드오프 내용 검증용 텍스트 헤드 읽기 — 파일 실존≠내용 유효이므로
/// UI가 5필드(HANDOFF_CONTRACT)를 확인한다. 실재 파일만, 기본 64KB 캡(대파일 프리즈 방지).
#[tauri::command]
fn read_text_head(path: String, max_bytes: Option<u64>) -> Result<String, String> {
    let meta = std::fs::metadata(&path).map_err(|e| format!("not a local path: {e}"))?;
    if !meta.is_file() {
        return Err("not a file".into());
    }
    let cap = max_bytes.unwrap_or(65536).min(1_048_576) as usize;
    let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
    let head = &bytes[..bytes.len().min(cap)];
    Ok(String::from_utf8_lossy(head).into_owned())
}

/// 파일 관리자에서 해당 항목을 선택해 보여준다 (macOS Finder reveal / Windows explorer select).
/// open_path와 동일한 실재 경로 게이트 — URL 스킴·비존재 문자열 차단.
#[tauri::command]
fn reveal_path(path: String) -> Result<(), String> {
    std::fs::metadata(&path).map_err(|e| format!("not a local path: {e}"))?;
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("open").arg("-R").arg(&path).spawn();
    #[cfg(target_os = "windows")]
    let r = std::process::Command::new("explorer")
        .arg(format!("/select,{path}"))
        .spawn();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let r = {
        // xdg에는 reveal 표준이 없다 — 부모 폴더 열기로 폴백
        let parent = std::path::Path::new(&path)
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.clone());
        std::process::Command::new("xdg-open").arg(parent).spawn()
    };
    r.map(|_| ()).map_err(|e| e.to_string())
}

/// HUD-2: 외부 URL HARD 화이트리스트 — https만·도메인 allowlist. 통과 시 Ok(spawn 없음·테스트 가능).
/// url crate 부재 → 수동 host 파싱(https:// strip → 첫 '/' 전 host, userinfo(@)·port(:) 제거 = 위장 host 차단).
/// 기본 목록은 코드 봉인, 사용자 도메인은 로컬 설정으로 확장(공개 배포에서 기관 도메인 하드코딩 제거):
/// ~/.cys/url-allow-hosts(줄당 1도메인 — GUI 경로) 또는 $CYS_URL_ALLOW_HOSTS(콤마 구분).
fn url_host_allowed(url: &str) -> Result<(), String> {
    let rest = url.strip_prefix("https://").ok_or_else(|| "https only".to_string())?;
    // authority는 첫 '/', '?'(query), '#'(fragment) 전까지(RFC 3986) — query/fragment 사칭 우회 차단.
    let authority = rest.split(|c: char| c == '/' || c == '?' || c == '#').next().unwrap_or("");
    let host = authority.rsplit('@').next().unwrap_or(authority); // userinfo(@) 제거 — 위장 host 차단
    let host = host.split(':').next().unwrap_or(host); // port 제거
    let extras = user_allow_hosts();
    if host_in_allowlist(host, &extras) {
        Ok(())
    } else {
        Err(format!("domain not allowed: {host}"))
    }
}

/// 순수 판정(테스트 핀) — 기본 allowlist + 사용자 확장 도메인, 정확일치 또는 서브도메인.
fn host_in_allowlist(host: &str, extras: &[String]) -> bool {
    const ALLOW: &[&str] = &["notebooklm.google.com", "github.com", "cysinsight.com"];
    ALLOW
        .iter()
        .map(|d| *d)
        .chain(extras.iter().map(|s| s.as_str()))
        .any(|d| !d.is_empty() && (host == d || host.ends_with(&format!(".{d}"))))
}

/// 사용자 확장 allowlist — 파일(~/.cys/url-allow-hosts, 줄당 1개) ∪ env(콤마 구분).
/// 로컬 사용자 자신의 동의 하에 자기 머신에서만 확장된다(원격 주입 경로 없음).
fn user_allow_hosts() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if let Ok(s) = std::fs::read_to_string(cys::home_dir().join(".cys/url-allow-hosts")) {
        out.extend(s.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty() && !l.starts_with('#')));
    }
    if let Ok(env) = std::env::var("CYS_URL_ALLOW_HOSTS") {
        out.extend(env.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()));
    }
    out
}

/// HUD-2: SOT 근거 URL을 시스템 브라우저로 연다 — 화이트리스트 통과 https만(비가역 외부개방의 최후 게이트).
#[tauri::command]
fn open_url(url: String) -> Result<(), String> {
    url_host_allowed(&url)?;
    system_open(&url)
}

/// 검사를 마친 https 주소를 시스템 브라우저로 연다(호출부가 허용 판정을 끝냈다 — `open_url` 의 allowlist,
/// `agent_install_open_terms` 의 고정 약관 목록).
fn system_open(url: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("open").arg(&url).spawn();
    #[cfg(target_os = "windows")]
    let r = std::process::Command::new("explorer").arg(&url).spawn();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let r = std::process::Command::new("xdg-open").arg(&url).spawn();
    r.map(|_| ()).map_err(|e| e.to_string())
}

/// D5: cys 사이드카 바이너리 해소 — exe 옆(production 번들) 우선, 없으면 PATH 폴백(ensure_daemon 패턴).
fn resolve_sidecar(name: &str) -> std::path::PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(name)))
        .filter(|p| p.exists())
        .unwrap_or_else(|| std::path::PathBuf::from(name))
}

// ── CLI PATH 설치(명시 메뉴) — 가드/스크립트 순수 헬퍼 ─────────────────
#[derive(PartialEq, Debug)]
enum BundleKind {
    Canonical,    // /Applications/cys.app 또는 ~/Applications/cys.app
    Translocated, // Gatekeeper AppTranslocation 휘발 경로
    Backup,       // cys.app.bak-*/*.prev*
    NonStandard,  // 그 외(Downloads 등) — 경고와 함께 진행
}

/// 셸 단일따옴표 이스케이프(경로의 공백·특수문자·따옴표 안전).
fn sh_squote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// AppleScript 문자열 리터럴 이스케이프(큰따옴표). `osascript`의 `do shell script`는
/// 작은따옴표가 아니라 **큰따옴표 리터럴**을 요구한다 — 백슬래시·큰따옴표만 이스케이프하면 되고,
/// 내부 셸 경로 인용은 sh_squote(작은따옴표)가 따로 담당한다.
fn applescript_str(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// `<bundle>/Contents/MacOS` 디렉토리를 분류한다.
fn classify_bundle_dir(macos_dir: &std::path::Path) -> BundleKind {
    let s = macos_dir.to_string_lossy();
    if s.contains("/AppTranslocation/") {
        return BundleKind::Translocated;
    }
    // macos_dir = <bundle>.app/Contents/MacOS → bundle = parent.parent
    let bundle = macos_dir.parent().and_then(|p| p.parent());
    if let Some(b) = bundle {
        let name = b
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if name.starts_with("cys.app.bak") || name.starts_with("cys.app.prev") {
            return BundleKind::Backup;
        }
        if name == "cys.app" {
            let parent = b
                .parent()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default();
            // ★/Volumes 가드: DMG·외장 마운트 안의 Applications 폴더/심링크(예: /Volumes/<dmg>/Applications/
            // cys.app)는 ends_with("/Applications")를 만족해도 Canonical 이 아니다 — 언마운트·이젝트 시
            // 죽은 경로가 되어 자기삭제·"손상됨" 결함이 재발한다(DMG 안 Applications 심링크 경유 실행 오판
            // 차단). 정규 /Applications·~/Applications 만 Canonical(둘 다 /Volumes 하위가 아니므로 불변).
            if !parent.starts_with("/Volumes/")
                && (parent == "/Applications" || parent.ends_with("/Applications"))
            {
                return BundleKind::Canonical;
            }
        }
    }
    BundleKind::NonStandard
}

/// launchd 자기등록 가드(순수): **Canonical(/Applications·~/Applications)만 허용**한다. 무음
/// autostart(GUI 시작 시 plist 무음 기록)는 명시 사용자설치(plan_cli_install: 사용자 액션+가시 경고)와
/// 위험 프로파일이 다르다 — NonStandard(~/Downloads·/Volumes/USB 등 휘발/이동 경로)가 plist
/// ProgramArguments 에 각인되면 언마운트·삭제 시 죽은 경로 데몬을 무한 스폰한다(Translocated·Backup 도
/// 동류). 예전에는 plan_cli_install 이 NonStandard 를 경고만 하고 허용해 의도적 divergence 가 있었으나,
/// **D5(2026-08-23)로 plan_cli_install 도 NonStandard 를 거부하면서 두 판정은 Canonical 만 허용으로 수렴했다**.
/// 게이트는 여전히 둘이다 — 가리는 행위가 다르기 때문이다(이쪽은 무음 plist 기록, 저쪽은 명시 심볼릭 생성).
/// 비-Canonical 은 자동등록만 skip 하고 ensure_daemon 런타임 폴백(휘발성 데몬)으로 안전하게 흐른다.
fn autoregister_allowed(kind: &BundleKind) -> bool {
    matches!(kind, BundleKind::Canonical)
}

/// T2 부트 안전모드 판정 결과. autoregister 만 가리던 `autoregister_allowed` 보다 상위의 **부트 전면
/// 게이트**로, 데몬 기동·launchd 등록·팩/hook 쓰기 등 자기경로 부수효과 전체를 조건화한다.
#[derive(PartialEq, Debug, Clone, Copy)]
enum BootPathVerdict {
    Canonical,    // 정규 설치(/Applications·~/Applications) — 기존 부트 그대로 진행
    Translocated, // Gatekeeper AppTranslocation 휘발 경로 — 안전모드
    NonCanonical, // /Volumes(DMG 직실행)·Downloads·백업·개발 target/ 등 비정규 — 안전모드
}

/// 부트 경로 판정(순수): 실행 파일 경로와 escape env 플래그만으로 안전모드 진입 여부를 결정한다.
///
/// - `env_escape`(CYS_ALLOW_NONCANONICAL=1)이면 **무조건 Canonical** — 개발 빌드·CI·e2e 는 target/
///   등 비정규 경로에서 실행되므로 이 탈출구가 없으면 테스트 하네스 자신이 안전모드에 갇힌다.
/// - 그 외에는 `classify_bundle_dir` 4분류를 3분류로 접는다: Canonical→Canonical,
///   Translocated→Translocated, Backup·NonStandard(=/Volumes·Downloads·개발 target/ 포함)→NonCanonical.
///   판정 로직을 `classify_bundle_dir` 에 위임해 autoregister 가드와 divergence 하지 않게 한다
///   (동일 경로 → 동일 안전성 판단·단일 SOT).
///
/// exe_path 는 `.../Contents/MacOS/cys-app`(current_exe) — 그 parent 가 classify_bundle_dir 입력이다.
/// parent 가 없는 비정상 입력은 보수적으로 NonCanonical(정규 설치 근거 없음).
fn boot_path_verdict(exe_path: &std::path::Path, env_escape: bool) -> BootPathVerdict {
    if env_escape {
        return BootPathVerdict::Canonical;
    }
    let macos_dir = match exe_path.parent() {
        Some(d) => d,
        None => return BootPathVerdict::NonCanonical,
    };
    match classify_bundle_dir(macos_dir) {
        BundleKind::Canonical => BootPathVerdict::Canonical,
        BundleKind::Translocated => BootPathVerdict::Translocated,
        BundleKind::Backup | BundleKind::NonStandard => BootPathVerdict::NonCanonical,
    }
}

/// 실행 중 프로세스의 부트 판정(비순수 래퍼) — current_exe + CYS_ALLOW_NONCANONICAL env 를 읽어
/// `boot_path_verdict` 에 넘긴다. current_exe() 실패는 **fail-open(Canonical)**: 판정 근거가 전무할
/// 때 정규 설치를 안전모드로 오무력화하지 않는다("오탐=앱 무력화" 회피). 이 fail-open 은
/// maybe_autoregister_launchd 의 autoregister_allowed 가드(launchd 경로 독립 재검)로 방어심층이 유지된다.
#[cfg(target_os = "macos")]
fn current_boot_verdict() -> BootPathVerdict {
    let env_escape = std::env::var("CYS_ALLOW_NONCANONICAL")
        .map(|v| v == "1")
        .unwrap_or(false);
    match std::env::current_exe() {
        Ok(p) => boot_path_verdict(&p, env_escape),
        Err(_) => BootPathVerdict::Canonical,
    }
}

/// 프론트 **pull 경로**(emit-before-listen 레이스 회피 · reviewer1 major). setup 의 안전모드
/// `translocation-blocked` emit 은 프론트 listen 등록 전에 발화할 수 있고 Tauri v2 는 미등록 리스너에
/// 버퍼링하지 않아 안내가 유실될 수 있다. start() 초기에 이 커맨드를 조회해 Some(안내문구)=안전모드면
/// 즉시 표시한다(emit 은 벨트앤서스펜더로 유지). 데몬 무관 순수 조회라 daemon-ready 이전에도 응답한다.
/// Canonical·비-macOS 는 None(정상 부트).
#[tauri::command]
fn boot_verdict() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let v = current_boot_verdict();
        if v != BootPathVerdict::Canonical {
            return Some(translocation_guidance(v));
        }
    }
    None
}

/// 안전모드 사용자 안내 문구(순수). 자동 이동(자기 복사)은 오탐 시 파괴 위험이라 이번 범위에서
/// 구현하지 않고, 복구 절차만 안내한다 — 설계 폴백 경로가 항상 성립. GUI 에서는
/// `translocation-blocked` 이벤트로 stickyToast 에 실리고, 비-GUI(CI 등)에서는 stderr 로그로 나간다.
#[cfg(target_os = "macos")]
fn translocation_guidance(verdict: BootPathVerdict) -> String {
    let cause = match verdict {
        BootPathVerdict::Translocated => {
            "Safari 등에서 내려받은 DMG 안의 앱을 곧바로 열어 macOS가 cys.app을 임시 위치에서 실행 중입니다."
        }
        _ => "cys.app이 정규 설치 위치(Applications) 밖에서 실행 중입니다.",
    };
    format!(
        "{cause} 이 상태로는 백그라운드 서비스를 안전하게 등록할 수 없어 안전모드로 멈췄습니다.\n\n\
         다음 순서로 설치해 주세요:\n\
         1) Finder에서 cys.app을 응용 프로그램(Applications) 폴더로 드래그해 복사합니다.\n\
         2) 이미 설치된 구버전 cys.app이 실행 중이면 먼저 종료한 뒤 새 버전으로 교체합니다.\n\
         3) 그래도 '손상됨'으로 열리지 않으면 터미널에서 아래를 한 번 실행하세요:\n\
         \u{2003}xattr -d com.apple.quarantine /Applications/cys.app\n\n\
         설치 후 응용 프로그램 폴더의 cys.app을 다시 열면 정상 부팅됩니다."
    )
}

// ── ATOMIC-1 짝: 설치본 자기 무결성(반쪽 번들) 기동 점검 ────────────────────────
//
// ★2026-08-01 실사고: `/Applications/cys.app/Contents/Info.plist` 가 사라진 **반쪽 번들**이
//   남았고, 사용자에게 보이는 얼굴은 "손상되었기 때문에 열 수 없습니다" 한 줄뿐이었다.
//   교체를 수행하는 주체가 우리 코드가 아닐 때(Finder 드래그의 '바꾸기' · tauri-plugin-updater)
//   교체 자체는 계약화할 수 없다 — 그래서 **설치 후/기동 시 검증**으로 덮는다.
//
// ★왜 안전모드처럼 부트를 멈추지 않고 '알리기만' 하는가(의도적 divergence):
//   translocation 게이트가 멈추는 이유는 부수효과가 **능동적으로 해롭기** 때문이다(휘발 경로가
//   launchd plist 에 각인되면 죽은 경로 데몬을 무한 스폰한다). 반쪽 번들은 그런 종류가 아니라
//   '기능이 빠진' 상태다. 여기서 부트를 멈추면 ⓐ 오탐 1건이 정상 사용자의 앱을 통째로 무력화하고
//   ⓑ 아직 동작하는 기능까지 뺏는다. 사고의 진짜 피해는 "고장을 아무도 말해주지 않은 것"이었으므로,
//   처방도 거기에 맞춘다 — **정확히 무엇이 빠졌는지 말하고 복구 절차를 준다.**
#[cfg(target_os = "macos")]
fn bundle_integrity_guidance() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    // 레이아웃 기반 탐지(cys::app_bundle) — Info.plist 실재를 번들 확증 조건으로 쓰지 않는다.
    // 그걸 조건으로 걸면 **사고 상태에서 정확히 탐지가 꺼진다**(가장 파괴적인 손상이 무판정).
    let bundle = cys::app_bundle::enclosing_bundle(&exe)?;
    let defects = cys::app_bundle::verify(&bundle, &cys::app_bundle::VerifySpec::installed());
    if defects.is_empty() {
        return None;
    }
    Some(cys::app_bundle::damaged_bundle_guidance(&bundle, &defects))
}

// ── SEAL-DIAG: 설치 후 코드서명 봉인 자가진단(macOS 전용 · ★advisory 전용) ──────────
//
// 위 `bundle_integrity_guidance` 가 **구조 결손**(반쪽 번들 = stat 몇 번)을 보는 데 반해,
// 이쪽은 **봉인 파손**(codesign)을 본다. 둘은 같은 사고(2026-08-01)의 다른 절반이고,
// 비용도 성질도 달라서 발화 방식이 다르다:
//   · 구조 결손 = 즉시(수 ms) → setup 안에서 그대로 판정.
//   · 봉인 파손 = `codesign --deep`(초 단위) → **별도 스레드**로 내보내 부트 경로에서 완전히 뗀다.
//
// ★절대 계약: 어떤 판정에서도 기동을 막거나 지연시키지 않는다. `std::thread::spawn` 은 즉시
//   반환하고, 이 스레드는 tauri 런타임과 무관하게 돈다 — setup 이 이 검사를 기다리는 지점이
//   한 곳도 없다(그게 곧 "부트 차단 없음"의 기계적 근거다).
//
// ★알림 채널은 기존 `bundle-damaged` 스티키 토스트를 **재사용**한다(새 이벤트를 만들지 않는다):
//   ⓐ 사용자에게 하는 말이 정확히 같다 — "설치본이 온전하지 않습니다 — 재설치 필요".
//   ⓑ 새 이벤트는 프론트(ui/src/main.ts + 빌드 산출물 ui/dist)까지 함께 고쳐야 발화하는데,
//      그 연쇄가 끊기면 **알림이 조용히 사라진다**(이 기능의 유일한 임무가 알리는 것인데).
//   두 판정이 동시에 참이면 나중 것이 토스트를 덮지만, 둘 다 결론이 "재설치"라 안내는 어긋나지 않는다.
//
// ★pull 백스톱(F3 격차1): emit(push)은 프론트가 listen 을 걸기 **전**이면 그대로 유실된다
//   (emit-before-listen 레이스 — 웹뷰 리로드·기동 타이밍이 대표 경로). 그래서 Broken 판정은
//   emit 과 별개로 전역 캐시(SEAL_BROKEN_CACHE)에 적재하고, 프론트 기동 pull(`bundle_integrity`)
//   이 구조 결손 안내와 **합산**해 회수한다 — push 가 유실된 기동에도 알림이 기계적으로 성립한다.

/// 스로틀 마커 경로 — `~/.cys/state/selfdiag-<version>`.
/// 버전을 파일명에 넣는 이유: 업데이트되면 **새 번들이므로 다시 봐야 한다**(마커 삭제 로직 불요).
#[cfg(target_os = "macos")]
fn seal_selfdiag_marker() -> std::path::PathBuf {
    cys::home_dir()
        .join(".cys/state")
        .join(format!("selfdiag-{}", env!("CARGO_PKG_VERSION")))
}

/// 마커 내용으로 "이번 기동에는 검사를 건너뛰어도 되는가"를 판정한다(순수 함수 = 회귀 핀 대상).
///
/// 마커에는 **직전 판정**을 적는다(존재 여부가 아니라). 그래야 요구 두 개를 동시에 만족한다:
/// ⓐ 평시(무결·판정불가)에는 버전당 한 번만 돌아 매 기동 `codesign --deep` 비용을 물지 않는다.
/// ⓑ **파손이 확인된 뒤에는 마커를 무시하고 매 기동 다시 보고 다시 알린다** — 고쳐질 때까지
///    침묵하면 안 되고, 재설치로 고쳐졌는지도 다시 봐야 알 수 있다.
/// 미지의 문자열은 "모른다 → 다시 본다"로 읽는다(fail-open toward checking).
#[cfg(target_os = "macos")]
fn seal_selfdiag_skips(marker: Option<&str>) -> bool {
    matches!(marker.map(str::trim), Some("intact") | Some("undetermined"))
}

/// SEAL-DIAG pull 캐시 — 봉인 자가진단의 **Broken 안내문만** 담는다(위 ★pull 백스톱 주석).
/// Intact/Undetermined 는 저장하지 않는다: 알릴 것이 없는 판정이 캐시에 남으면
/// 정상 기동·개발 빌드에서 "재설치" 오보가 pull 로 새어 나간다.
#[cfg(target_os = "macos")]
static SEAL_BROKEN_CACHE: std::sync::OnceLock<Mutex<Option<String>>> = std::sync::OnceLock::new();

#[cfg(target_os = "macos")]
fn seal_broken_cache() -> &'static Mutex<Option<String>> {
    SEAL_BROKEN_CACHE.get_or_init(|| Mutex::new(None))
}

/// 판정 → pull 캐시에 적재할 안내문(순수 함수 = 회귀 핀 대상).
///
/// 문구는 `app_bundle::seal_broken_notice` 산출물 **그대로**다(push 와 동문 — 이원화 금지):
/// push 가 유실된 기동에서 pull 이 다른 문구를 보이면 같은 고장이 두 얼굴을 갖게 된다.
/// Broken 외 판정은 None — 캐시에 아무것도 적재하지 않는다.
#[cfg(target_os = "macos")]
fn seal_cache_payload(
    bundle: &std::path::Path,
    verdict: &cys::app_bundle::SealVerdict,
) -> Option<String> {
    match verdict {
        cys::app_bundle::SealVerdict::Broken {
            culprits,
            self_inflicted,
        } => Some(cys::app_bundle::seal_broken_notice(
            bundle,
            culprits,
            *self_inflicted,
        )),
        _ => None,
    }
}

/// 봉인 자가진단을 **백그라운드 스레드로 내보낸다**(호출 즉시 반환 — 부트 무영향).
///
/// 판정별 처리:
///   · Intact        → 마커 `intact` 기록 · 알림 없음(정상은 말이 없어야 한다).
///   · Undetermined  → 마커 `undetermined` 기록 · **무음 skip** + stderr 디버그 한 줄.
///                     (미서명 개발 빌드·codesign 부재·중첩서명 불만 — 파손으로 오보하지 않는다.)
///   · Broken        → 마커 기록 **안 함**(다음 기동에 다시 본다) · 사용자 알림 발화.
#[cfg(target_os = "macos")]
fn spawn_seal_selfdiag(handle: tauri::AppHandle) {
    std::thread::spawn(move || {
        // 번들 미탐지(cargo run·비번들 설치) = 검사 대상 없음 → 완전 무음.
        let Some(bundle) = std::env::current_exe()
            .ok()
            .and_then(|exe| cys::app_bundle::enclosing_bundle(&exe))
        else {
            return;
        };
        let marker = seal_selfdiag_marker();
        if seal_selfdiag_skips(std::fs::read_to_string(&marker).ok().as_deref()) {
            return;
        }
        let verdict = cys::app_bundle::verify_seal_deep(&bundle);
        // 마커 쓰기는 best-effort — 실패해도 다음 기동에 한 번 더 도는 것뿐이라 무해하다.
        let record = |token: &str| {
            if let Some(dir) = marker.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(&marker, token);
        };
        match &verdict {
            cys::app_bundle::SealVerdict::Intact => record("intact"),
            cys::app_bundle::SealVerdict::Undetermined(why) => {
                eprintln!("[cys-app] 봉인 자가진단 판정 불가(무음 skip) — {why}");
                record("undetermined");
            }
            cys::app_bundle::SealVerdict::Broken { .. } => {
                let msg = seal_cache_payload(&bundle, &verdict)
                    .expect("Broken 판정은 항상 안내문을 산출한다(seal_cache_payload 계약)");
                // ★캐시 적재는 emit 보다 먼저다: emit 이 listen 전에 나가 유실돼도
                //   프론트 기동 pull(bundle_integrity)이 이 값을 회수한다(F3 격차1의 기계 보장).
                *seal_broken_cache().lock().unwrap() = Some(msg.clone());
                eprintln!("[cys-app] 코드서명 봉인 파손 감지 — 재설치가 필요합니다\n{msg}");
                let _ = handle.emit("bundle-damaged", msg);
            }
        }
    });
}

/// pull 응답 합산(순수 함수 = 회귀 핀 대상): 구조 결손 안내 ⊕ 캐시된 봉인 파손 안내.
///
/// 덮어쓰기 의미론 계약(위 SEAL-DIAG ★알림 채널 주석)을 pull 에도 그대로 보존한다 —
/// push 경로에서는 봉인 판정이 codesign(초 단위) 탓에 **나중에** 도착해 토스트를 덮으므로,
/// 둘 다 참이면 pull 도 봉인 쪽을 돌려준다. 어느 쪽이 이겨도 결론은 "재설치" 하나라
/// 안내가 어긋나지 않는다. 한쪽만 참이면 그것을, 둘 다 없으면 None(무음).
#[cfg(target_os = "macos")]
fn merge_integrity_pull(
    structural: Option<String>,
    seal_broken: Option<String>,
) -> Option<String> {
    seal_broken.or(structural)
}

// ── P4-2: Windows 설치본 runtime 결손 기동 검사(advisory 전용 · stat-only) ────────
//
// macOS '반쪽 번들' 검사의 Windows 짝이다 — 감시 대상은 동봉 runtime 4좌표(훅 런처 bash ·
// MSYS bash · python3 · node, SOT·근거는 `cys::BUNDLED_WINDOWS_RUNTIME_REL` 주석). 주 시나리오는
// AV **후발 격리**(설치는 성공했는데 나중에 백신이 exe 를 격리 — 설치기 게이트로는 영원히
// 못 잡는 계급)와 불완전 설치의 잔반이다. 증상은 "훅·자동화가 아무 말 없이 안 돈다"뿐이라,
// 매 기동 pull 재판정으로 침묵을 깬다.
//
// ★왜 부트를 멈추지 않고 '알리기만' 하는가(macOS :916-921 계약의 복제 — P4-2 완화 계약):
//   여기서 부트를 멈추면 ⓐ 오탐 1건이 정상 사용자의 앱을 통째로 무력화하고 ⓑ 아직 동작하는
//   기능까지 뺏는다. 사고의 진짜 피해는 "고장을 아무도 말해주지 않은 것"이므로 처방도 알림이다.
// ★형상 계약(R3-P04-2 ②): stat 수준(ms급)이므로 **pull 시 직접 계산**한다 — 캐시·emit·
//   setup 삽입 전무 = 기동 지연 0 · 레이스 0. 해시·실행 검사로 격상하려면 SEAL-DIAG 3종 셋
//   (별도 스레드 + OnceLock 캐시 선적재 + emit)을 미러해야 하며 이 함수에 넣지 않는다.
// ★패닉 봉인: current_exe 실패·parent 부재는 전부 None(무음)으로 접는다 — 가능-실패 코드만
//   쓰고 unwrap/expect 가 없다(pull 경로 패닉은 프론트 invoke 에러 = 알림 사망).
//
// ★병합(2026-08-26 · v0.14.26 레인 ↔ 부트 결정론 캠페인): 이 함수는 **최상위 `#[cfg(windows)]`
//   로 아이템을 지우던 형태**였는데, 다른 레인이 같은 파일에 BLOCK-B 회귀핀
//   (`blockb_no_new_file_level_cfg_gated_items`)을 들여왔다. 그 핀이 막는 병은 "아이템이 통째로
//   사라지는데 그 이름을 쓰는 코드는 살아남아 다른 플랫폼에서 E0425 로 즉사한다"이고, 처방은
//   **아이템은 모든 플랫폼에 두고 본문 안에서 갈라라**(`no_console` 형태)다. 두 레인의 목적이
//   모두 성립하도록 그 처방을 그대로 따랐다 — 어느 쪽도 버리지 않는다:
//   · BLOCK-B 의 목적(아이템 불소멸) → 최상위 cfg 제거. ALLOWED 예외 등재로 우회하지 않았다.
//     예외는 핀을 약화시키지만 아래 형태는 병 자체를 없앤다.
//   · P4-2 의 목적(Windows 전용 판정) → 그대로다. 분기가 본문으로 내려왔을 뿐 행동은 동일하다:
//     `cys::windows_runtime_missing_for` 가 `os != "windows"` 를 **자기 첫 줄에서** None 으로
//     접으므로(src/lib.rs) 비 Windows 에서 이 함수는 종전 cfg 제거 때와 똑같이 아무 말도 하지
//     않는다. 그 함수가 OS 를 인자로 받는 이유가 바로 이것(타 플랫폼에서도 분기를 밟게 하기)이다.
//   호출부(`bundle_integrity` 안의 들여쓴 `#[cfg(windows)]` 블록)는 **함수 안**이라 핀의 대상이
//   아니므로 그대로 둔다 — 그래서 비 Windows 빌드에서는 호출자가 없어져 dead_code 가 되고,
//   같은 파일의 macOS 전용 헬퍼들이 쓰는 관용구(`cfg_attr(not(...), allow(dead_code))`)를 맞춘다.
#[cfg_attr(not(windows), allow(dead_code))]
fn windows_runtime_integrity_guidance() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    let exe_dir = exe.parent()?;
    let missing = cys::windows_runtime_missing_for(exe_dir, std::env::consts::OS)?;
    cys::windows_runtime_damage_notice(&missing)
}

/// 프론트 pull 경로(`boot_verdict` 와 같은 이유 — emit-before-listen 레이스 회피).
/// macOS: 구조 결손(즉시 판정)과 **캐시된 봉인 파손**(백그라운드 자가진단이 적재 · F3 격차1)을
/// 합산해 돌려준다. Windows(P4-2): 동봉 runtime 4좌표 결손을 pull 시 직접 stat 판정한다
/// (프론트는 이 값을 무조건 이중 pull + push listen 으로 소비 중이라 UI 변경 0 으로 점등).
/// 정상 설치본·번들 밖 실행·그 외 OS 는 None.
#[tauri::command]
fn bundle_integrity() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let seal = seal_broken_cache().lock().unwrap().clone();
        return merge_integrity_pull(bundle_integrity_guidance(), seal);
    }
    #[cfg(windows)]
    {
        return windows_runtime_integrity_guidance();
    }
    #[allow(unreachable_code)]
    None
}

/// INST-1(P4-4): claude CLI 미설치 온보딩 카드의 pull 오라클.
///
/// 의무 CLI(claude)가 없으면 팀 부트가 통째로 서는데, 종전 신호(boot-warning 계열)는 실패
/// 사실만 말하고 "무엇을 어떻게 설치하는지"가 없었다. 이 커맨드는 기동 시 프론트가 pull 해
/// 미설치일 때만 설치 안내문을 돌려준다.
///
/// ★판정 계약 셋:
///   ① 오라클 단일(CS-1③): 판정은 `cys agent-detect --json` 의 typed `installed:false` 만
///      소비한다 — 여기서 which/where 를 재구현하거나 화면 문자열을 스니핑하지 않는다
///      (grok '미설치' 문자열 오탐 발화 전례 · P4-4 orchestration 계약).
///   ② 문구 SOT 단일: 안내문은 오라클 산출 `hint`(= cys `install_hint`, 플랫폼 분기 완비)를
///      **그대로** 전달한다 — 사본을 만들면 설치 명령이 두 정의처로 갈라진다.
///   ③ 미판정 ≠ 미설치: exit 3(판정 불가 — agents.json 미독)·스폰 실패·JSON 파싱 실패는 전부
///      None(무음)이다 — 판정 불가를 "설치하라"로 오보하지 않는다(run_agent_detect 의 0/3 규약).
///
/// 수명 규칙(카드 소멸)은 프론트 몫: 이벤트 소멸 신호 없음 — sticky TTL 자연 소멸 + 매 기동
/// 이 pull 재판정 + (카드 표시 중 한정) 재판정으로 설치 감지 시 즉시 제거.
#[tauri::command]
async fn claude_missing_hint() -> Option<String> {
    let out = tokio::task::spawn_blocking(|| {
        // ★W3(2026-08-29): 진단 프로브는 관측이다 — 봉인 조립점(sealed_sidecar_cys) 경유로,
        //   소켓이 죽은 창(설치기가 $INSTDIR 을 갈아끼우는 동안 포함)에 라이벌 cysd 를
        //   autostart 하지 않는다. 데몬이 없으면 카드 무음(None)이 정답이다(계약 ③과 정합).
        sealed_sidecar_cys(&["agent-detect", "--json"]).output()
    })
    .await
    .ok()?
    .ok()?;
    // exit 0 = 판정 산출(신뢰) · 그 외(3=판정 불가 등)는 무음 — 계약 ③.
    if !out.status.success() {
        return None;
    }
    let v: Value = serde_json::from_slice(&out.stdout).ok()?;
    let claude = v.get("agents")?.get("claude")?;
    if claude.get("installed")?.as_bool()? {
        return None;
    }
    claude.get("hint")?.as_str().map(str::to_string)
}

/// (BLOCK-1) 설치 시 백업 파일명에 박을 타임스탬프(순수). **셸에서 `date` 를 부르지 않는다** —
/// 승격 스크립트가 만드는 이름이 실행 환경(로케일·TZ·PATH 상의 date 구현)에 따라 달라지면
/// "무엇을 어디로 백업했는지"를 Rust 가 사용자에게 정확히 보고할 수 없다. Rust 가 이름을 먼저
/// 확정해 스크립트에 박아 넣어야 보고 문구와 실제 파일명이 **하나의 진실**이 된다.
/// 사람이 읽는 값이 아니라 충돌 회피용 접미사이므로 epoch 초로 충분하다(외부 크레이트 의존 없음).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn backup_stamp(now: std::time::SystemTime) -> String {
    let secs = now
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{secs}")
}

/// (BLOCK-1) 대상 경로 → 백업 경로(순수). 스크립트가 만드는 이름과 사용자에게 보고하는 이름이
/// 갈라지지 않도록 **생성처를 하나로** 둔다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn backup_path_for(target: &str, stamp: &str) -> String {
    format!("{target}.cys-backup-{stamp}")
}

/// (C1 · 4R 2026-08-25) **설치 ↔ 해제 파괴 대칭**: 한 경로를 설치가 백업해야 하는가(순수).
///
/// ★2R 은 '실체 파일'만 백업 대상으로 삼았다(`-e && ! -L`). 그런데 같은 대상을 해제 쪽은
/// "우리 번들을 가리키지 않는 심볼릭"도 남의 것이라며 지켰다(`SkipForeignTarget`) — 즉 **같은
/// 파일에 대해 해제는 지키고 설치는 말없이 갈아 끼우는** 비대칭이 심볼릭 축에 그대로 남아 있었다.
/// BLOCK-1 이 고친 병(설치만 정반대 가드)과 정확히 같은 병이다.
///
/// 그래서 판정을 **해제와 같은 순수 함수**(`decide_cli_uninstall`)로 통일한다 — 조건식을 하나 더
/// 쓰는 순간 다음 라운드에 또 갈라지기 때문이다. 네 결론의 뜻은 이렇게 대응한다:
/// - `SkipAbsent`(아무것도 없음)      → 옮길 것이 없다 → 백업 없음
/// - `Remove`(우리 번들 심볼릭)        → **백업하지 않는다**. 멱등 재설치가 백업을 쌓으면 안 된다.
/// - `SkipNotSymlink`(실체 파일)       → 남의 것 → 백업(BLOCK-1 이 고친 원래 케이스)
/// - `SkipForeignTarget`(남의 심볼릭)  → 남의 것 → 백업. 심볼릭을 `mv` 하면 **링크 자체가 통째로**
///   옮겨져 사용자가 원 대상 문자열을 잃지 않는다(파괴가 아니라 보존).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn install_backup_needed(p: &LinkProbe) -> bool {
    match decide_cli_uninstall(p) {
        UninstallAction::SkipAbsent | UninstallAction::Remove => false,
        UninstallAction::SkipNotSymlink | UninstallAction::SkipForeignTarget => true,
    }
}

/// (BLOCK-1 · C1) 설치 전 관측 → **백업이 발생할** (원본, 백업본) 경로 쌍(순수).
/// `build_install_script` 의 셸 조건과 **같은 판정**을 Rust 쪽에서 한 번 더 계산한다 — 사용자에게
/// "무엇을 어디로 옮겼는지" 보고하려면 스크립트가 무엇을 할지 미리 알아야 하기 때문이다.
/// 두 판정이 어긋나면 보고가 거짓이 되므로 조건을 바꿀 때는 반드시 함께 바꾼다(회귀핀:
/// `plan_install_backups_matches_shell_condition` · `adv3_*`).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn plan_install_backups(probes: &[LinkProbe], stamp: &str) -> Vec<(String, String)> {
    probes
        .iter()
        .filter(|p| install_backup_needed(p))
        .map(|p| (p.path.clone(), backup_path_for(&p.path, stamp)))
        .collect()
}

/// (MAJOR-N1) 계획된 백업 쌍 중 **파일시스템에 실제로 존재하는 것만** 남긴다(관측 — 판정 없음).
/// 계획을 그대로 읊으면 생기지도 않은 파일을 되돌리라고 안내하게 되므로 반드시 재관측한다.
///
/// ★MAJOR-C(2026-08-25 6R) **존재 술어를 집행 셸과 같은 뜻으로 통일한다.**
/// `Path::exists()` 는 심볼릭을 **추종**하므로 대상이 사라진 심볼릭(dangling)을 '없다'고 답한다.
/// 그런데 집행하는 셸 조건은 `[ -e X ] || [ -L X ]`(= 링크 자체를 본다)이고, 설치는 C1 이후
/// **남의 심볼릭도 백업**한다 — 그 심볼릭의 대상이 이미 없으면 백업본은 dangling 이 된다(정상 산출물).
/// 예전 코드는 그 백업본을 '생기지 않았다'고 보고 목록에서 지웠고, 사용자는 자기 파일이 어디로
/// 갔는지 안내받지 못했다. MAJOR-6 이 경로 정규화 축에서 닫은 '판정 ≠ 집행' 격차의 존재 술어판이다.
/// `symlink_metadata().is_ok()` 가 `[ -e ] || [ -L ]` 와 정확히 같은 뜻이다(`probe_link` 와 같은 규약).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn observe_existing_backups(planned: &[(String, String)]) -> Vec<(String, String)> {
    planned
        .iter()
        .filter(|(_, bak)| std::fs::symlink_metadata(bak).is_ok())
        .cloned()
        .collect()
}

/// `do shell script` 본문: target_dir 생성 + cys·cysd 심볼릭 생성.
///
/// ★BLOCK-1(2026-08-25) **파괴 금지 → 백업**: 예전 본문은 `ln -sf` 하나였다. `ln -sf` 는 대상이
/// **일반 파일이어도** unlink 후 심볼릭으로 갈아 끼운다 — 즉 Homebrew·수동 빌드가 깔아 둔 실체
/// `/usr/local/bin/cys` 를 아무 말 없이 파괴했다. 해제 경로는 정확히 같은 파일을 "남의 설치본
/// 파괴이고 되돌릴 수 없다"며 지켰는데(`decide_cli_uninstall` 의 SkipNotSymlink) 설치 경로만
/// 정반대 가드였다. 그래서 **지우지 않고 옮긴다**: 심볼릭이 아닌 무언가가 있으면
/// `<경로>.cys-backup-<stamp>` 로 mv 한 뒤에 링크를 만든다. 확인 모달을 두지 않는 근거가 바로
/// 이것이다 — **잃는 것이 없어야 1클릭이 정당하다**.
///
/// ★C1(2026-08-25 4R) 조건이 `[ -e X ] || [ -L X ]` 인 이유: 2R 의 `-e && ! -L` 은 **남의 심볼릭**을
/// 백업 없이 갈아 끼웠다(해제는 같은 대상을 SkipForeignTarget 으로 지켰다 = 파괴 비대칭). 이제
/// "무언가 있으면(dangling 링크 포함) 일단 후보"로 넓히되, **우리 번들을 가리키는 심볼릭은 제외**해
/// 멱등 재설치가 백업을 쌓지 않게 한다. 제외 판정은 해제 스크립트와 **같은 마커**
/// (`BUNDLE_LINK_PATTERN`)이고 Rust 쪽 대응물은 `install_backup_needed`(=`decide_cli_uninstall`)다 —
/// 셋 중 하나만 고치면 즉시 갈라진다.
///
/// mv 가 실패하면 `fi` 가 실패 상태를 물려주고 `&&` 가 끊겨 링크를 만들지 않는다 — 백업에 실패한 채
/// 원본을 덮는 일은 없다.
///
/// ★I5(2026-08-25 4R) 스크립트가 **자기가 한 일을 stdout 으로 보고**한다(`CYS-BACKED-UP:원본:백업본`).
/// 비특권 사전 관측은 승격 창(사용자가 비밀번호를 치는 시간 제한 없는 구간) 안의 상태 변화를 볼 수
/// 없으므로, 계획이 아니라 **사실**을 읽어야 한다. Rust 는 osascript 의 stdout/stderr 양쪽에서 이
/// 표식을 파싱하고(`parse_pair_markers`) 파일시스템 재관측과 합집합한다.
///
/// ★I4(2026-08-25 4R) `do shell script` 는 **부모 프로세스의 PATH 를 상속**한다(TN2065: "Use the full
/// path to the command"). 이 기계의 상속 PATH 에는 사용자 쓰기 가능 디렉터리가 `/usr/bin` 앞에 있어
/// root 권한으로 남의 `mv`·`ln` 이 실행될 수 있다. 그래서 **둘 다** 한다 — PATH 를 안전한 값으로
/// 덮고(`SCRIPT_PATH_PRELUDE`) 외부 명령은 전부 절대경로로 부른다. `echo`·`[`·`case` 는 셸 빌트인
/// 이라 PATH 조회가 없다.
///
/// `ln -sfn` 인 이유: BSD ln 에서 대상이 **디렉터리를 가리키는 심볼릭**이면 `-f` 만으로는 그 링크를
/// 갈아 끼우지 않고 그 디렉터리 **안에** 새 링크를 만든다. 그러면 root 권한 쓰기가 target_dir 밖으로
/// 새어 나간다(예: `/usr/local/bin/cys` 가 `/etc` 심볼릭이면 `/etc/cys` 가 생긴다).
/// `-n`(대상 심볼릭을 따라가지 않음)이 그 누출을 구조적으로 막는다.
///
/// ★MINOR-7(2026-08-25 10R) **백업 목적지 이름 충돌은 중단**이다 — 문서가 코드보다 안전했던
/// 비대칭을 닫는다. 9라운드까지 이 자리는 `/bin/mv {d} {b}` 직행이었다. 같은 epoch 초에 두 번
/// 설치되고 두 번 다 그 자리에 남의 파일이 있으면 `mv` 가 **첫 번째 백업본을 덮어써** 남의 원본
/// 하나가 영구 소멸한다(도달성은 낮지만 손실은 비가역이다). 같은 절차의 문서 정본
/// (`docs/INSTALL.md` §B "폴백 — 수동 sudo")은 같은 자리에서 이미
/// `if [ -e "$b" ] || [ -L "$b" ]; then echo 중단…; exit 1; fi` 로 막고 있었다.
///
/// ★**`mv -n` 은 오답이다**(8라운드 판정 3번이 함정으로 기록했고 이 라운드가 그대로 지킨다):
/// BSD `mv -n` 은 덮기를 **거부하고도 exit 0** 이라 `&&` 체인이 그대로 이어져 `ln -sfn` 이
/// **백업 없이** 원본을 갈아 끼운다 — 지금보다 나쁜 경로가 열린다. 그래서 문서와 **같은 형태**
/// (사전 존재 검사 → `exit 1`)로 한다. `exit` 는 `&&` 문맥과 무관하게 셸을 끝내므로 뒤따르는
/// `ln` 도, 그다음 `cysd` 링크도 실행되지 않는다(규약 ⑥ '앞은 실패' 상태 = 아무것도 만들지 않음).
/// 사유는 **stderr** 로 낸다 — `do shell script` 는 실패 시 stdout 을 버리고 stderr 만 오류
/// 문자열에 실으므로, 그래야 `install_cli_to_path` 의 "심볼릭 생성 실패: …" 로 사용자에게 닿는다.
/// 회귀핀: `install_script_aborts_when_backup_name_collides`.
///
/// ★남은 사각(정직 기록): 충돌로 중단하면 `observe_existing_backups` 는 **먼저 있던** 같은 이름의
/// 백업본을 보고 "백업됐다"고 읽는다(그 함수는 관측만 하고 판정하지 않는다). 이번 중단 메시지가
/// 그 자리 원본을 건드리지 않았다고 함께 말하지만, 두 문장이 한 화면에 같이 나온다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn build_install_script(
    cys: &std::path::Path,
    cysd: &std::path::Path,
    target_dir: &str,
    stamp: &str,
) -> String {
    let link = |src: &std::path::Path, name: &str| -> String {
        let dst = format!("{target_dir}/{name}");
        let bak = backup_path_for(&dst, stamp);
        let d = sh_squote(&dst);
        let b = sh_squote(&bak);
        let s = sh_squote(&src.to_string_lossy());
        let mark = sh_squote(&format!("{BACKUP_MARK}{dst}:{bak}"));
        // (MINOR-7) 충돌 중단 사유. 문서 정본 §B 의 문장과 같은 뜻으로 적는다.
        let collide = sh_squote(&format!(
            "{BACKUP_COLLIDE_MSG}{bak} (그 자리의 {dst} 는 그대로 두었습니다. 1초 뒤 다시 시도하세요)"
        ));
        format!(
            "if [ -e {d} ] || [ -L {d} ]; then _cys_bak=1; \
if [ -L {d} ]; then _cys_t=$(/usr/bin/readlink {d} | {SHELL_PATH_NORMALIZER}); \
case \"$_cys_t\" in {BUNDLE_LINK_PATTERN}) _cys_bak=0;; esac; fi; \
if [ \"$_cys_bak\" = 1 ]; then \
if [ -e {b} ] || [ -L {b} ]; then echo {collide} >&2; exit 1; fi; \
/bin/mv {d} {b} && echo {mark}; fi; fi && /bin/ln -sfn {s} {d}"
        )
    };
    format!(
        "{SCRIPT_PATH_PRELUDE}/bin/mkdir -p {td} && {c} && {d}",
        td = sh_squote(target_dir),
        c = link(cys, "cys"),
        d = link(cysd, "cysd"),
    )
}

/// (I4) 승격 스크립트 머리에 박는 PATH 고정. 절대경로 호출과 **둘 다** 쓴다 — 절대경로를 빠뜨린
/// 명령이 하나라도 생겨도 상속 PATH 로 새지 않게 하는 두 번째 방어선이다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const SCRIPT_PATH_PRELUDE: &str = "export PATH=/usr/bin:/bin:/usr/sbin:/sbin; ";

/// (C1·MAJOR-2) 셸 `case` 패턴으로 쓰는 **우리 번들 심볼릭** 마커. Rust 순수 판정
/// `links_into_cys_bundle` 과 같은 것을 본다 — 설치(백업 제외)·해제(rm 허용) **양쪽**이 이 하나를
/// 공유해야 파괴 대칭이 유지된다.
///
/// ★MAJOR-6(2026-08-25 5R) 이 패턴은 `*` + 접미사이므로 의미가 **접미사 정확 일치**다.
/// Rust 쪽은 `split_once`(첫 마커 기준)였기 때문에 마커가 두 번 나오는 경로
/// (`/a/cys.app/Contents/MacOS/cys.app/Contents/MacOS/cys`)에서 셸=지운다 / Rust=남긴다로 갈렸다.
/// 이제 Rust 도 `ends_with` 로 같은 뜻을 본다 — 두 접미사 상수를 여기서 함께 정의해 드리프트를 막고,
/// 회귀핀(`bundle_link_pattern_and_rust_suffixes_are_one_rule`)이 둘의 합성을 못박는다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const BUNDLE_LINK_SUFFIX_CYS: &str = "/cys.app/Contents/MacOS/cys";
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const BUNDLE_LINK_SUFFIX_CYSD: &str = "/cys.app/Contents/MacOS/cysd";
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const BUNDLE_LINK_PATTERN: &str = "*/cys.app/Contents/MacOS/cys|*/cys.app/Contents/MacOS/cysd";

/// ★MAJOR-6(2026-08-25 5R) **판정과 집행을 같은 정규화 위에 세운다**(셸 파이프 한 토막).
///
/// I1 은 `normalize_path_str` 을 Rust `links_into_cys_bundle` 에만 넣었다. 그런데 root 로 실제
/// 집행하는 것은 셸 `case` 이고 그쪽은 `readlink` 원문을 그대로 대조했다 — `…/MacOS//cys` 형태에서
/// **Rust=우리 것(백업 불필요) / 셸=남의 것(백업 실행)** 으로 갈렸다(판정과 집행의 분리).
/// 이제 셸도 같은 두 규칙으로 정규화한다:
///   ① `s|//*|/|g`      연속 슬래시 축약
///   ② `s|\(.\)/$|\1|`   후행 슬래시 제거(루트 `/` 는 보존 — 앞에 한 글자를 요구하므로)
/// 순서가 중요하다: ①이 먼저 돌아야 후행이 항상 슬래시 **하나**라서 ②의 한 번 치환으로 끝난다.
/// (I4 계약 유지 — sed 도 절대경로로 부른다.)
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const SHELL_PATH_NORMALIZER: &str = r"/usr/bin/sed -e 's|//*|/|g' -e 's|\(.\)/$|\1|'";

/// (I5) 설치 스크립트 자기보고 표식. `CYS-BACKED-UP:<원본>:<백업본>`.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const BACKUP_MARK: &str = "CYS-BACKED-UP:";
/// (MINOR-7 · 10R) 백업 목적지 이름이 이미 차 있을 때 승격 스크립트가 stderr 로 내는 중단 사유의
/// 머리말. 스크립트와 회귀핀이 같은 문자열 하나를 보게 해 둔다(문구를 고치면 핀이 같이 움직인다).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const BACKUP_COLLIDE_MSG: &str = "중단: 백업 이름이 이미 있습니다 — ";
/// (I3③) 해제 스크립트 자기보고 표식. `CYS-RESTORED:<백업본>:<원본>`.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const RESTORE_MARK: &str = "CYS-RESTORED:";

/// ★BLOCK-1(2026-08-25 5R) **osascript 반환값 전용 줄 분리기**(순수).
///
/// 실측(2026-08-25):
/// ```text
/// $ osascript -e 'do shell script "echo AAA; echo BBB; echo CCC"' | od -c
/// A A A \r B B B \r C C C \n
/// ```
/// `do shell script` 의 반환값은 **CR(0x0D) 구분**이고 마지막 줄만 LF 다(AppleScript 의 줄바꿈
/// 규약). Rust `str::lines()` 는 LF·CRLF 만 나누므로, 마커가 두 건 이상이면 **전부 한 줄**로 읽혀
/// 파싱이 0건이 됐다 — 정상 해제가 '⚠ 부분 완료'로 오보고되고, **방금 복원한 사용자 원본을
/// 지우라고 안내하는** 데까지 갔다(설치도 같은 병).
///
/// 그래서 osascript 의 stdout/stderr 를 문자열로 다루는 **모든** 지점이 이 하나를 쓴다(계열 수리).
/// `\r\n` 은 한 번의 줄바꿈으로 센다. `\r`·`\n` 은 ASCII 라 UTF-8 다중바이트 안에 나타날 수 없으므로
/// 바이트 인덱싱이 안전하다.
/// (I7) 비-macOS 빌드에서는 소비자가 전부 사라지므로 형제 항목들과 같은 attr 를 단다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn split_osascript_lines(s: &str) -> Vec<&str> {
    let b = s.as_bytes();
    let mut out: Vec<&str> = vec![];
    let (mut start, mut i) = (0usize, 0usize);
    while i < b.len() {
        match b[i] {
            b'\r' => {
                out.push(&s[start..i]);
                i += if i + 1 < b.len() && b[i + 1] == b'\n' { 2 } else { 1 };
                start = i;
            }
            b'\n' => {
                out.push(&s[start..i]);
                i += 1;
                start = i;
            }
            _ => i += 1,
        }
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

/// (BLOCK-1) osascript 반환값을 **사람이 읽는 문자열**로 실을 때의 정규화(순수). CR 구분을 LF 로
/// 바꾼다 — 안 하면 여러 줄짜리 오류가 토스트에서 한 줄로 뭉개지거나 앞줄을 덮어쓴다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn osascript_text_to_lf(s: &str) -> String {
    split_osascript_lines(s).join("\n")
}

/// (I5) 승격 스크립트가 stdout 에 찍은 **실제로 일어난 일**을 읽는다(순수 파싱).
///
/// 계획(plan)이 아니라 사실(fact)을 읽는 것이 요점이다 — 비특권 사전 관측과 root 집행 사이에는
/// 사용자가 비밀번호를 치는 시간 제한 없는 창이 있고, 그 창에서 상태가 바뀌면 계획은 거짓이 된다.
///
/// ★BLOCK-1(5R) 줄 분리는 `split_osascript_lines`(CR·CRLF·LF 전부)로 한다.
///
/// ★MAJOR-4(5R) 마커를 **줄 첫머리 전제로 찾지 않는다**. 실측(2026-08-25):
/// ```text
/// $ osascript -e 'do shell script "echo CYS-RESTORED:/c:/d; exit 3"'   # stderr, rc=1
/// 0:49: execution error: CYS-RESTORED:/c:/d (3)
/// ```
/// 셸이 실패하면 `do shell script` 는 stderr(비면 stdout)를 `0:NN: execution error: ` **접두 뒤에**
/// 붙이고, 끝에 셸 종료상태를 ` (3)` 처럼 덧붙인다. 그래서 ①접두 매칭이 아니라 **부분 문자열 스캔**
/// 이고 ②payload 는 **첫 공백에서 자른다**. '성공·실패 양쪽에서 읽는다'(I5)가 실패 경로에서도
/// 참이 되는 지점이 여기다.
///
/// 구분자로 마지막 `:` 를 쓴다(`rsplit_once`). 이 표식에 실리는 두 경로는 언제나 상수 target_dir
/// (`/usr/local/bin`) 아래의 리터럴 이름(`cys`·`cysd`(+`.cys-backup-<epoch>`))이라 **콜론도 공백도**
/// 들어갈 수 없다 — 경로를 자유 입력으로 받게 되면 이 가정 둘을 먼저 깨야 한다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn parse_pair_markers(out: &str, prefix: &str) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = vec![];
    for line in split_osascript_lines(out) {
        for (at, _) in line.match_indices(prefix) {
            // (MAJOR-4) 접두 뒤 첫 공백까지가 payload — 뒤에 붙는 ` (3)` 종료상태를 잘라 낸다.
            let payload = line[at + prefix.len()..]
                .split_whitespace()
                .next()
                .unwrap_or("");
            let Some((a, b)) = payload.rsplit_once(':') else {
                continue;
            };
            if a.is_empty() || b.is_empty() {
                continue;
            }
            let pair = (a.to_string(), b.to_string());
            // 같은 사실이 stdout·stderr 양쪽에 실려 와도 두 번 세지 않는다.
            if !found.contains(&pair) {
                found.push(pair);
            }
        }
    }
    found
}

/// (I5) 스크립트 자기보고 + 파일시스템 재관측의 **합집합**(순수). 어느 한쪽만 믿지 않는다 —
/// 자기보고는 승격 창 안의 사실을 알지만 실패 시 stdout 이 유실될 수 있고, 재관측은 늘 가능하지만
/// 계획 밖의 일은 모른다. 순서는 자기보고 우선(사실이 먼저), 중복은 접는다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn merge_backup_facts(
    reported: Vec<(String, String)>,
    observed: Vec<(String, String)>,
) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![];
    for pair in reported.into_iter().chain(observed.into_iter()) {
        if !out.contains(&pair) {
            out.push(pair);
        }
    }
    out
}

/// `which -a <이름>` 출력 → precedence 순 **절대경로** 리스트(순수).
///
/// ★MINOR-7(2026-08-25): 절대경로(`/` 로 시작)만 받는다. 예전에는 "빈 줄이 아니면 경로"였다.
/// `-lc` 로 로그인 셸을 태우면 rc 파일 배너·경고나 셸마다 다른 which 구현의 비-경로 출력이
/// stdout 에 섞인다(zsh: `cys: aliased to ...`, `cys: shell built-in command`, bash: `cys not found`).
///
/// ★C4(2026-08-25 4R) **시작 표식 ↔ 끝 표식 대칭**. 3R 은 끝 표식만 넣어 '완주 여부'는 잡았지만
/// **측정 출력의 격리**는 하지 못했다: 로그인 rc 가 stdout 에 찍는 절대경로 한 줄
/// (예: `/opt/corp/toolchain/env`)은 which 출력보다 **앞서** 나오므로 목록 1순위가 되어 정상
/// `installed` 를 `installed_shadowed` 로 뒤집고, 존재하지도 않는 "앞을 가리는 cys" 를 지우라고
/// 안내한다(adv7 실측 성립). 이제 **두 표식 사이의 줄만** 채택하고, 표식이 없거나 순서가 어긋나면
/// (끝 표식이 시작 표식보다 앞) **측정 실패**로 떨어뜨린다 — 헌장 "측정 불능은 통과가 아니다".
///
/// ★C4 추가 경화(adv1 가짜 그림자): **공백을 포함한 줄을 배제**한다. zsh 는 함수 래퍼를
/// `cys () {` / `\t/opt/foo/cys --wrap "$@"` / `}` 처럼 여러 줄로 뱉는데, 본문 줄을 trim 하면
/// `/` 로 시작해 경로로 격상된다. 실행 파일 경로에는 공백이 있을 수 있지만 그런 경로는 which 가
/// 인용 없이 뱉어 어차피 복원 불가능하므로, **모호한 줄은 채택하지 않는다**가 안전한 쪽이다.
/// (파일 실재 재관측은 관측 계층 `observe_probe_paths` 가 따로 맡는다 — 여기는 순수하게 유지.)
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn parse_which_a(stdout: &str, begin: &str, end: &str) -> Result<Vec<String>, String> {
    let mut begin_at: Option<usize> = None;
    let mut end_at: Option<usize> = None;
    for (i, l) in stdout.lines().enumerate() {
        let t = l.trim();
        if begin_at.is_none() {
            if t == begin {
                begin_at = Some(i);
            }
        } else if end_at.is_none() && t == end {
            end_at = Some(i);
        }
    }
    let (Some(b), Some(e)) = (begin_at, end_at) else {
        return Err(format!(
            "시작표식 {}, 끝표식 {}",
            if begin_at.is_some() { "있음" } else { "없음" },
            if end_at.is_some() { "있음" } else { "없음(또는 시작보다 앞)" },
        ));
    };
    Ok(stdout
        .lines()
        .skip(b + 1)
        .take(e.saturating_sub(b + 1))
        .map(|l| l.trim().to_string())
        .filter(|l| l.starts_with('/') && !l.chars().any(char::is_whitespace))
        .collect())
}

/// (MINOR-N2/N5) 검증 셸에 태울 명령. 끝에 **완료 표식**을 찍는 것이 요점이다 — `which` 는 못 찾으면
/// rc=1 로 끝나므로 셸의 종료 상태만으로는 '못 찾음'(정상 측정)과 '셸이 명령을 아예 못 돌림'(측정
/// 실패)을 구분할 수 없다. 표식 echo 를 뒤에 붙이면 명령 목록이 끝까지 돌았을 때 마지막 명령이
/// echo 라서 **rc=0** 이 되고, 표식이 stdout 에 남는다. 실측(2026-08-25 이 기계):
/// - `/bin/zsh -lc "which -a nosuchbinaryxyz; echo <표식>"` → rc=0 · stdout 에 표식 있음
/// - `/bin/tcsh -lc "…"` → rc=1 · stdout 빈 문자열(표식 없음) = 측정 실패
/// 표식 줄은 절대경로가 아니므로 `parse_which_a` 가 자동으로 걸러낸다(경로 목록을 오염시키지 않는다).
///
/// ★C4(4R) 끝 표식만으로는 부족하다 — 앞쪽 잡음이 목록 1순위를 차지한다. **시작 표식**을 짝으로
/// 넣어 두 표식 사이만 측정 구간으로 삼는다(표식 대칭).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const PROBE_BEGIN_MARK: &str = "__cys_probe_begin__";
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const PROBE_END_MARK: &str = "__cys_probe_end__";
/// ★C5(4R) **cys ↔ cysd 대칭**: cysd 구간의 표식. `_d__` 접미가 붙어 cys 표식과 **줄 전체 동일성**
/// 비교에서 절대 섞이지 않는다(`__cys_probe_begin_d__` != `__cys_probe_begin__`).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const PROBE_BEGIN_MARK_D: &str = "__cys_probe_begin_d__";
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const PROBE_END_MARK_D: &str = "__cys_probe_end_d__";

/// ★C5(2026-08-25 4R) 한 번의 셸 실행으로 **cys 와 cysd 를 둘 다** 잰다.
/// 3R 까지 프로브는 `cys` 만 쟀다 — 링크는 둘 다 만들어 놓고 `cysd` 가 다른 곳에서 가려져도
/// 사용자는 알 방법이 없었다(adv9). 셸을 두 번 띄우면 타임아웃 예산이 두 배가 되므로 한 명령에
/// 표식 두 쌍을 넣어 구간으로 가른다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn which_probe_command() -> String {
    format!(
        "echo {PROBE_BEGIN_MARK}; which -a cys; echo {PROBE_END_MARK}; \
echo {PROBE_BEGIN_MARK_D}; which -a cysd; echo {PROBE_END_MARK_D}"
    )
}

/// (MINOR-N2/N5) 검증 셸 실행 결과 → `WhichProbe`(순수). **성공 플래그를 버리지 않는다.**
///
/// 예전 코드는 `Ok((_, stdout))` 로 종료 상태를 통째로 폐기했다. 그래서 `-lc` 를 받지 못하는 셸
/// (실측: `/bin/tcsh`·`/bin/csh` — 둘 다 macOS 동봉이고 `/etc/shells` 에 등재돼 있어 `$SHELL` 로
/// 실제 존재한다)이 rc=1 + 빈 stdout 을 내면 그것을 `Completed(vec![])` 로 접었고, UI 는 "검증
/// 명령은 정상 실행됐지만 PATH에서 못 찾았다"는 **거짓말**과 함께 셸 설정에 PATH 를 추가하라는
/// 틀린 안내를 했다.
///
/// 통과 조건은 **둘 다**다: ① 셸이 정상 종료했고 ② 시작·끝 표식이 순서대로 stdout 에 있다.
/// 하나라도 없으면 측정 실패로 떨어뜨린다 — 헌장 "측정 불능은 어떤 게이트에서도 통과가 아니다".
/// (C4) 표식이 한 쌍이 아니면 `parse_which_a` 가 Err 를 돌려주고 그것이 곧 측정 실패다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn interpret_which_probe(
    shell_ok: bool,
    stdout: &str,
    shell_name: &str,
    begin: &str,
    end: &str,
) -> WhichProbe {
    match parse_which_a(stdout, begin, end) {
        Ok(paths) if shell_ok => WhichProbe::Completed(paths),
        Ok(_) => WhichProbe::Unmeasured(format!(
            "{shell_name}가 검증 명령을 비정상 종료했습니다(표식은 있으나 종료상태 비정상)"
        )),
        Err(why) => WhichProbe::Unmeasured(format!(
            "{shell_name}가 검증 명령을 끝까지 실행하지 못했습니다(종료상태 {}, {why})",
            if shell_ok { "정상" } else { "비정상" },
        )),
    }
}

/// ★C5(4R) 한 번의 셸 실행이 낳는 **두 관측**(cys·cysd). status 3값 계약은 cys 기준으로 유지하고
/// cysd 는 경고 계층으로만 흘린다 — 이유는 `cysd_shadow_warning` 주석 참조.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
struct WhichProbePair {
    cys: WhichProbe,
    cysd: WhichProbe,
}

/// ★C4 추가 경화(adv1): 채택한 경로가 **실제로 파일인지 재관측**한다(관측 계층 — 순수 판정 밖).
/// 셸이 뱉은 산문 한 줄을 그대로 신뢰하지 않는다는 원칙의 마지막 반 걸음이다. 문자열 규칙
/// (절대경로·공백 없음)을 통과한 잡음이 남아도 여기서 걸러진다. `is_file` 은 심볼릭을 따라가므로
/// 정상 설치(우리 링크)는 통과하고, dangling 링크·디렉터리·존재하지 않는 경로는 탈락한다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn observe_probe_paths(p: WhichProbe) -> WhichProbe {
    match p {
        WhichProbe::Completed(paths) => WhichProbe::Completed(
            paths
                .into_iter()
                .filter(|s| std::path::Path::new(s).is_file())
                .collect(),
        ),
        other => other,
    }
}

/// (MINOR-N5) `$SHELL` 이 `-lc` 계약을 지키지 못할 때 **한 번만** 갈아탈 대체 셸(순수 판정).
///
/// 실측(2026-08-25): `/bin/tcsh -lc …` → `Unknown option: '-lc'` + rc=1. csh 계열은 `-l` 을 단독
/// 플래그로만 받는다. 반대로 sh/bash/zsh/dash/ksh/fish 는 `-lc` 를 받으므로, 이들이 실패했다면
/// 원인은 셸 계약이 아니라 rc 지연·환경이고 **같은 셸로 재시도해도 같은 결과**다(게다가 5초
/// 타임아웃을 한 번 더 무는 순손해). 그래서 폴백은 '알려진 -lc 셸이 아닌 경우'에만 준다.
/// 대체했다는 사실은 셸 이름 문구에 반드시 밝힌다 — 잰 적 없는 것을 잰 척하지 않는다(MAJOR-4).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn probe_fallback_shell(login_shell: &str) -> Option<&'static str> {
    const LC_CAPABLE: [&str; 7] = ["sh", "bash", "zsh", "dash", "ksh", "mksh", "fish"];
    let name = std::path::Path::new(login_shell)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| login_shell.to_string());
    if LC_CAPABLE.contains(&name.as_str()) {
        None
    } else {
        Some("/bin/zsh")
    }
}

/// (MINOR-N2/N5 · C5) 한 셸로 검증 프로브를 1회 실행한다(실행부 — 판정은 `interpret_which_probe`).
/// 기한 5초(D6): 로그인 셸 rc 가 매달려도 버튼은 반드시 돌아온다.
/// 한 번의 실행에서 cys·cysd **두 구간**을 갈라 읽는다(C5). 실행 자체가 실패하면 둘 다 측정 실패다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn run_which_probe(shell: &str, command: &str, shell_name: &str) -> WhichProbePair {
    match run_capture_with_timeout(
        shell,
        &["-lc", command],
        std::time::Duration::from_secs(5),
    ) {
        Ok((shell_ok, stdout)) => WhichProbePair {
            cys: observe_probe_paths(interpret_which_probe(
                shell_ok,
                &stdout,
                shell_name,
                PROBE_BEGIN_MARK,
                PROBE_END_MARK,
            )),
            cysd: observe_probe_paths(interpret_which_probe(
                shell_ok,
                &stdout,
                shell_name,
                PROBE_BEGIN_MARK_D,
                PROBE_END_MARK_D,
            )),
        },
        Err(reason) => WhichProbePair {
            cys: WhichProbe::Unmeasured(reason.clone()),
            cysd: WhichProbe::Unmeasured(reason),
        },
    }
}

/// ★G4(2026-08-25 5R) 로그인 셸 결정 + `-lc` 폴백 + 두 축(별칭) 정규화까지 묶은 **하나의 관측**.
///
/// 4R 까지 이 40여 줄은 `install_cli_to_path` 안에만 있었다. 그래서 **상시 노출되는 상태 조회**
/// (`cli_install_status`)에는 PATH 축 관측이 아예 없었고, `cysd` 가 앞에서 가려지는 사실은 설치 직후
/// 토스트를 놓치면 다시는 볼 수 없었다(G4). 두 소비자가 **같은 관측**을 쓰도록 여기로 올린다 —
/// 복사해 두면 다음 라운드에 또 갈라진다(계열).
///
/// 비용 주의: 로그인 셸을 1회 띄운다(기한 5초 · D6). 그래서 상태 조회는 **잴 것이 있을 때만**
/// 부른다(우리 링크가 하나라도 있을 때) — 링크가 없으면 그림자를 잴 대상 자체가 없다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
struct ShadowProbe {
    /// 실제로 잰 셸 이름(폴백했으면 그 사실이 문구에 그대로 들어 있다 — MAJOR-4).
    shell_name: String,
    cys: WhichProbe,
    cysd: WhichProbe,
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn probe_path_shadows(target_cys: &str, target_cysd: &str) -> ShadowProbe {
    // (MAJOR-4) 사용자가 **실제로 쓰는** 셸로 잰다. macOS 10.15+ 기본 로그인 셸은 zsh 이므로
    // bash 로 재면 사용자의 PATH 가 아니라 '설치돼 있지도 않을 수 있는 다른 셸'의 PATH 를 재게
    // 되고, 그 결과로 나온 판정을 "PATH 1순위" 라고 부르는 것은 거짓이 된다.
    let login_shell = std::env::var("SHELL")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "/bin/bash".to_string());
    let shell_name = std::path::Path::new(&login_shell)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| login_shell.clone());
    // ★MINOR-N2/N5(2026-08-25) 종료 상태를 **버리지 않는다**. `which` 는 못 찾으면 rc=1 이므로
    // 종료 상태만으로는 '못 찾음'과 '셸이 명령을 못 돌림'을 못 가른다 — 그래서 명령 끝에 완료
    // 표식을 찍고 (rc 정상 && 표식 존재) 일 때만 측정 성공으로 친다(`interpret_which_probe`).
    let probe_cmd = which_probe_command();
    let mut probe_shell_name = shell_name.clone();
    let mut probe = run_which_probe(&login_shell, &probe_cmd, &shell_name);
    // (MINOR-N5) `$SHELL` 이 `-lc` 를 못 받는 셸(csh/tcsh 계열)이면 표준 셸로 **한 번만** 재시도.
    // 폴백 사실은 셸 이름 문구에 그대로 드러난다 — 잰 적 없는 셸을 잰 척하지 않는다.
    // (C5) 판정 기준은 여전히 cys 축이다 — 그쪽이 측정 실패면 셸 자체가 실패한 것이다.
    let first_failure = match &probe.cys {
        WhichProbe::Unmeasured(reason) => Some(reason.clone()),
        _ => None,
    };
    if let Some(first_failure) = first_failure {
        if let Some(candidate) = probe_fallback_shell(&login_shell) {
            let fb = if std::path::Path::new(candidate).exists() {
                candidate
            } else {
                "/bin/bash"
            };
            let fb_base = std::path::Path::new(fb)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| fb.to_string());
            let fb_name = format!("{fb_base}(기본 셸 {shell_name}가 -lc를 받지 못해 대체)");
            let retry = run_which_probe(fb, &probe_cmd, &fb_name);
            probe = match retry.cys {
                WhichProbe::Completed(paths) => {
                    probe_shell_name = fb_name;
                    WhichProbePair {
                        cys: WhichProbe::Completed(paths),
                        cysd: retry.cysd,
                    }
                }
                WhichProbe::Unmeasured(second) => WhichProbePair {
                    cys: WhichProbe::Unmeasured(format!(
                        "{first_failure} / 대체 셸 {fb} 재시도도 실패: {second}"
                    )),
                    cysd: probe.cysd,
                },
            };
        }
    }
    // (I1 이중 확인) 문자열 정규화로도 못 접는 별칭(펌링크·하드링크)을 (dev,ino) 로 접은 뒤
    // 순수 판정에 넘긴다 — 판정은 계속 문자열만 본다. **cys ↔ cysd 양축 모두**에 적용한다.
    ShadowProbe {
        shell_name: probe_shell_name,
        cys: canonicalize_probe_to_target(probe.cys, target_cys),
        cysd: canonicalize_probe_to_target(probe.cysd, target_cysd),
    }
}

/// (MAJOR-N1) 설치 스크립트가 **도중에** 실패했을 때의 에러 문구(순수). 부분 성공은 부분 성공으로
/// 보고한다.
///
/// 실사고: 승격 스크립트는 `cys` 백업+링크까지 끝내고 `cysd` 의 mv 에서 거부돼 전체 rc=1 이 됐는데,
/// 실패 반환이 백업 보고 루프보다 **앞**에 있어 사용자는 "심볼릭 생성 실패: mv: …" 만 봤다. 남의
/// 실체 바이너리가 추측 불가능한 이름(`.cys-backup-<epoch초>`)으로 옮겨졌는데 그 사실이 어디에도
/// 남지 않는다 = 사용자는 자기 파일을 되찾을 방법이 없다.
///
/// `found` 는 **실제로 존재함을 재관측한** (원본, 백업본) 쌍만 담는다 — 계획을 그대로 읊으면
/// 존재하지도 않는 파일을 되돌리라고 안내하게 된다.
///
/// ★G2(2026-08-25 5R) **복구 명령 산문을 백엔드에서 뺀다.** 예전에는 여기서 `sudo mv …` 문장을
/// 만들었는데, 같은 사실을 `cli_install_status.backups`(상시 노출 기계 필드)를 읽은 UI 가 자기
/// 문장으로 또 냈다 — 백업이 일어난 1클릭이 **문장이 다른 sticky 토스트 두 개**로 같은 말을 했다.
/// 백엔드는 사실(어느 원본이 어느 백업본으로 갔는가)만 싣고, 되돌리는 방법의 문장은 UI 가 조립한다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn install_failure_message(base: &str, found: &[(String, String)]) -> String {
    if found.is_empty() {
        return base.to_string();
    }
    let mut msg = String::from(base);
    msg.push_str("\n\n※ 실패 전에 이미 옮겨진 파일이 있습니다 — 그대로 두면 안 됩니다:");
    for (orig, bak) in found {
        msg.push_str(&format!("\n  · {orig} → {bak}"));
    }
    msg
}

/// (MINOR-N8) APFS **펌링크(firmlink) 별칭** 정규화(순수). macOS 10.15+ 는 시스템 볼륨과 데이터
/// 볼륨을 분리하고 `/Applications`·`/Users` 를 데이터 볼륨의 같은 실체에 펌링크로 붙인다 —
/// 실측(2026-08-25 `ls -di`): `/Applications` 와 `/System/Volumes/Data/Applications` 의 inode 가
/// **21011 로 동일**하다. 그런데 `std::env::current_exe()` 는 `_NSGetExecutablePath` 가 준 문자열을
/// 정규화 없이 돌려주므로 데이터 볼륨 경유로 exec 된 세션에서는 번들 조부모가
/// `/System/Volumes/Data/Applications` 로 잡히고, 문자열 완전일치 판정이 **정상 설치를 거부**한다.
///
/// `std::fs::canonicalize` 로는 풀리지 않는다 — 실측(2026-08-25): `realpath` 는
/// `/System/Volumes/Data/Applications` 를 **그대로** 돌려준다(펌링크는 심볼릭이 아니라 두 경로가
/// 모두 '진짜'다). 그래서 선행 접두 제거라는 문자열 정규화가 유일하게 성립하는 수단이고, 순수
/// 함수이므로 **존재하지 않는 경로에서도 안전**하다(설치 가드는 exec 경로를 문자열로만 본다).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn strip_data_volume_prefix(p: &std::path::Path) -> std::path::PathBuf {
    const DATA_VOLUME: &str = "/System/Volumes/Data";
    let s = p.to_string_lossy();
    match s.strip_prefix(DATA_VOLUME) {
        // 데이터 볼륨 루트 그 자체 → `/`.
        Some(rest) if rest.is_empty() => std::path::PathBuf::from("/"),
        // 접두 **바로 뒤가 `/`** 일 때만 벗긴다 — `/System/Volumes/DataX/...` 같은 남의 경로를
        // 잘못 승격시키면 가드에 구멍이 난다.
        Some(rest) if rest.starts_with('/') => std::path::PathBuf::from(rest),
        _ => p.to_path_buf(),
    }
}

/// ★I1(2026-08-25 4R) 경로 문자열 정규화(순수): **연속 슬래시 축약 + 후행 슬래시 제거**.
///
/// 실사고 형태(adv2): PATH 항목에 후행 슬래시가 있으면(`export PATH=/usr/local/bin/:$PATH`)
/// `which -a cys` 는 `/usr/local/bin//cys` 를 찍는다. `classify_install_status` 의 비교는 문자열
/// 완전일치였으므로 **정상 설치가 `installed_shadowed` 로 뒤집히고**, 경고문이 "앞을 가리는 다른
/// cys 를 지우세요" 라며 **방금 만든 자기 링크를 지우라고** 안내했다. 사용자가 그대로 따르면
/// 설치가 스스로를 파괴한다.
///
/// `strip_data_volume_prefix` 와 **같은 층**(문자열 정규화)에 두고 설치·해제·상태 조회 **세 경로
/// 모두**에 적용한다 — 한쪽만 적용하면 다음 라운드에 또 갈라진다(계열!). 순수 함수이므로 존재하지
/// 않는 경로에서도 안전하고, 루트(`/`)는 빈 문자열로 접히지 않게 지킨다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn normalize_path_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_slash = false;
    for ch in s.chars() {
        if ch == '/' {
            if !prev_slash {
                out.push(ch);
            }
            prev_slash = true;
        } else {
            out.push(ch);
            prev_slash = false;
        }
    }
    while out.len() > 1 && out.ends_with('/') {
        out.pop();
    }
    out
}

/// (I1) 두 경로 문자열이 **같은 경로를 가리키는가**(순수 · 문자열 정규화 기준).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn paths_equivalent(a: &str, b: &str) -> bool {
    normalize_path_str(a) == normalize_path_str(b)
}

/// (I1 이중 확인) 문자열 정규화로도 갈라지지 않는 **별칭**(APFS 펌링크·바인드마운트·하드링크)을
/// `(dev, ino)` 동일성으로 한 번 더 접는다. 파일시스템 관측이므로 순수 판정 밖에 둔다 —
/// 존재하지 않는 경로·권한 부족은 전부 `false`(= 문자열 판정을 그대로 존중)로 떨어진다.
///
/// ★BLOCK-B(2026-08-25 6R) **아이템을 cfg 로 지우지 않는다 — 본문 안에서 가른다.**
/// 예전에는 이 함수에 `#[cfg(unix)]` 가 붙어 있었다. 그러면 Windows 에서 아이템 자체가 사라지는데
/// 호출부(`canonicalize_probe_to_target` ← `probe_path_shadows`)는 `cfg_attr(…allow(dead_code))`
/// 뿐이라 **살아남는다** — `allow(dead_code)` 는 경고만 끄지 코드를 제거하지 않기 때문이다.
/// 결과는 Windows 컴파일 즉사(`error[E0425]: cannot find function` + `found an item that was
/// configured out`). 최소재현으로 확인했다. 계약: **플랫폼별 API 를 쓰는 함수는 모든 플랫폼에서
/// 존재하고, 갈라짐은 반드시 본문 안에 둔다**(같은 파일의 `no_console` 가 원래 이 형태다).
/// 회귀핀: `blockb_no_new_file_level_cfg_gated_items`.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn same_file_ident(a: &str, b: &str) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        return match (std::fs::metadata(a), std::fs::metadata(b)) {
            (Ok(x), Ok(y)) => x.dev() == y.dev() && x.ino() == y.ino(),
            _ => false,
        };
    }
    #[cfg(not(unix))]
    {
        // 유닉스 밖에는 (dev, ino) 동일성이 없다 → 별칭을 접지 않고 **문자열 판정을 그대로 존중**한다.
        // 관측 실패를 false 로 접는 유닉스 쪽 규약(경로 부재·권한 부족)과 같은 뜻이다.
        let _ = (a, b);
        return false;
    }
}

/// (I1) 프로브가 돌려준 경로 중 **target 과 같은 실체 파일**인 것을 target 문자열로 접는다(관측).
/// 순수 판정(`classify_install_status`) **앞**에 두어, 판정은 계속 문자열만 보게 한다.
///
/// ★BLOCK-B(2026-08-25 6R) 여기에도 `#[cfg(unix)]` 가 붙어 있었다(같은 즉사 원인). 이 함수 본문에는
/// 플랫폼별 API 가 하나도 없다 — 갈라짐은 전부 `same_file_ident` 안에 있으므로 여기서 또 가르면
/// 같은 규칙이 두 곳에 생긴다. 유닉스 밖에서는 `same_file_ident` 가 항상 false 라 이 함수가
/// **항등 사상**이 되고, 그것이 정확히 원하는 동작이다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn canonicalize_probe_to_target(p: WhichProbe, target: &str) -> WhichProbe {
    match p {
        WhichProbe::Completed(paths) => WhichProbe::Completed(
            paths
                .into_iter()
                .map(|s| {
                    if !paths_equivalent(&s, target) && same_file_ident(&s, target) {
                        target.to_string()
                    } else {
                        s
                    }
                })
                .collect(),
        ),
        other => other,
    }
}

/// (MINOR-6) `plan_cli_install` **전용** 엄격 판정(순수): 번들이 정확히 `/Applications/cys.app`
/// 또는 `<홈>/Applications/cys.app` 인가.
///
/// `classify_bundle_dir` 은 `parent.ends_with("/Applications")` 로 판정한다 — 그래서
/// `/tmp/Applications/cys.app` · `~/Downloads/Applications/cys.app` 처럼 **사용자가 아무 때나 만들 수
/// 있는** 디렉터리도 Canonical 로 통과시킨다. 그 상태로 설치하면 root 소유
/// `/usr/local/bin/cys` 가 사용자 쓰기 가능한 경로를 가리키게 되어, D5 가 막으려던 바로 그 구멍
/// (파일을 바꿔 끼우면 다음 `sudo cys` 가 남의 코드를 돌린다)이 그대로 열린다.
///
/// ★그런데 `classify_bundle_dir` 자체는 건드리지 않는다 — `autoregister_allowed`·`boot_path_verdict`
/// 가 같은 함수를 쓰므로 고치면 부트 전면 게이트까지 함께 좁아지는 산탄총 수술이 된다.
/// 비가역·root 권한이 걸린 **설치만** 이 엄격 판정을 추가로 통과해야 한다.
///
/// ★MINOR-N8(2026-08-25) 비교 전에 **펌링크 별칭을 벗긴다** — `strip_data_volume_prefix` 참조.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn strict_install_bundle_ok(macos_dir: &std::path::Path, home: &std::path::Path) -> bool {
    // (MINOR-N8) 양쪽을 모두 정규화한다. 번들 경로만 벗기면 홈이
    // `/System/Volumes/Data/Users/<u>` 로 들어오는 경우(같은 펌링크의 반대편)를 놓친다.
    let macos_dir = strip_data_volume_prefix(macos_dir);
    let home = strip_data_volume_prefix(home);
    if macos_dir.file_name().map(|n| n != "MacOS").unwrap_or(true) {
        return false;
    }
    let Some(contents) = macos_dir.parent() else {
        return false;
    };
    if contents.file_name().map(|n| n != "Contents").unwrap_or(true) {
        return false;
    }
    let Some(bundle) = contents.parent() else {
        return false;
    };
    if bundle.file_name().map(|n| n != "cys.app").unwrap_or(true) {
        return false;
    }
    let Some(parent) = bundle.parent() else {
        return false;
    };
    parent == std::path::Path::new("/Applications") || parent == home.join("Applications")
}

/// 설치 계획(순수): 가드 판정 + 소스 경로 + osascript 인자 + 경고. osascript 실행은 포함하지 않는다.
/// (I7) non-macOS 빌드에서는 소비자(`install_cli_to_path` 의 macOS 분기)가 사라지므로 dead_code 다 —
/// 형제 항목들과 같은 attr 를 단다(누락되면 비-macOS CI 가 경고로 시끄러워진다).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
struct CliInstallPlan {
    cys_src: std::path::PathBuf,
    cysd_src: std::path::PathBuf,
    osascript_arg: String, // `do shell script "..." with administrator privileges` (AppleScript 큰따옴표 리터럴)
    warnings: Vec<String>,
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn plan_cli_install(
    macos_dir: &std::path::Path,
    target_dir: &str,
    stamp: &str,
) -> Result<CliInstallPlan, String> {
    match classify_bundle_dir(macos_dir) {
        BundleKind::Translocated => {
            return Err("cys.app이 Gatekeeper에 의해 임시 위치에서 실행 중입니다. \
Finder에서 cys.app을 Applications 폴더로 옮긴 뒤 다시 열고 시도하세요."
                .into());
        }
        BundleKind::Backup => {
            return Err("백업 번들에서 실행 중입니다. \
정규 cys.app(Applications)에서 실행한 뒤 시도하세요."
                .into());
        }
        // ★D5(2026-08-23) NonStandard 경고 → **거부** 승격. 예전에는 경고만 달고 진행했으나,
        // 그 결과는 root 소유 심볼릭(/usr/local/bin/cys)이 **사용자가 쓸 수 있는 임의 경로**
        // (~/Downloads·USB 등)를 가리키는 상태다 — 그 경로의 파일을 바꿔 끼우는 것만으로 다음
        // sudo cys 실행이 남의 코드를 돌린다. 게다가 앱을 옮기면 즉시 죽은 링크가 되고 자가치유도
        // 불가능하다. 경고는 읽히지 않고 지나가므로 게이트로 올린다(autoregister_allowed 와 판정 수렴).
        BundleKind::NonStandard => {
            let bundle = macos_dir
                .parent()
                .and_then(|p| p.parent())
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|| macos_dir.to_string_lossy().to_string());
            return Err(format!(
                "cys.app이 표준 위치(Applications)가 아닌 곳에서 실행 중입니다: {bundle}\n\
Finder에서 cys.app을 Applications 폴더로 옮긴 뒤 다시 열고 시도하세요."
            ));
        }
        BundleKind::Canonical => {}
    }
    // ★MINOR-6(2026-08-25): Canonical 이어도 여기서 한 번 더 좁힌다. classify_bundle_dir 의
    // ends_with("/Applications") 판정은 /tmp/Applications·~/Downloads/Applications 처럼 사용자가
    // 직접 만든 디렉터리를 통과시키므로, D5 의 거부 근거(root 링크가 사용자 쓰기 가능 경로를
    // 가리키면 안 된다)가 실제로는 성립하지 않았다. 설치 경로에만 엄격 판정을 덧댄다.
    if !strict_install_bundle_ok(macos_dir, &cys::home_dir()) {
        let bundle = macos_dir
            .parent()
            .and_then(|p| p.parent())
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| macos_dir.to_string_lossy().to_string());
        return Err(format!(
            "cys.app이 표준 Applications 폴더가 아닌 곳에서 실행 중입니다: {bundle}\n\
정확히 /Applications 또는 홈 폴더의 Applications 안에 있는 cys.app에서만 설치할 수 있습니다. \
Finder에서 cys.app을 Applications 폴더로 옮긴 뒤 다시 열고 시도하세요."
        ));
    }
    // 가드를 모두 통과한 Canonical 경로만 여기까지 온다 — 위치 경고는 더 이상 존재하지 않는다.
    let warnings: Vec<String> = vec![];
    let cys_src = macos_dir.join("cys");
    let cysd_src = macos_dir.join("cysd");
    let script = build_install_script(&cys_src, &cysd_src, target_dir, stamp);
    // AppleScript `do shell script`는 큰따옴표 문자열 리터럴을 요구한다 — 작은따옴표로 감싸면
    // 실행 전 파스 단계에서 syntax error -2741로 거부된다(내부 셸 경로 인용은 build_install_script의
    // sh_squote가 담당). 따라서 바깥 래핑은 반드시 applescript_str(큰따옴표)여야 한다.
    let osascript_arg = format!(
        "do shell script {} with administrator privileges",
        applescript_str(&script)
    );
    Ok(CliInstallPlan {
        cys_src,
        cysd_src,
        osascript_arg,
        warnings,
    })
}

/// (D6) 자식 프로세스 실행에 기한을 건다. std 에는 프로세스 타임아웃이 없어 spawn + try_wait 폴링 +
/// 기한 초과 kill 로 직접 만든다 — 로그인 셸은 rc(nvm·conda·사내 프로필)가 매달리면 **무기한**
/// 블록하고, 동기 tauri 커맨드가 그대로 굳어 버튼이 영영 돌아오지 않는다(사용자에겐 '앱이 멈춤').
///
/// ★MAJOR-3(2026-08-25) **파이프 제거**: 예전 구현은 stdout 을 파이프로 받아 별도 스레드에서
/// `read_to_string` 으로 드레인하고 마지막에 그 스레드를 **기한 없이** join 했다. `read_to_string` 은
/// 파이프의 write-end 가 **전부** 닫혀야 EOF 를 본다 — 로그인 셸이 띄운 손자(ssh-agent·gpg-agent·
/// 백그라운드 잡 등)가 stdout 을 물고 있으면 부모를 kill 해도 EOF 가 오지 않아 join 이 무기한
/// 블록한다. 즉 **타임아웃이 있는데도 커맨드가 굳었다**. 기존 테스트가 초록이던 이유는
/// `sh -c "sleep 30"` 이 exec 대체되어 손자가 아예 없는 유일한 형태였기 때문이다.
///
/// 그래서 파이프와 드레인 스레드를 없애고 자식 stdout 을 **임시 파일**로 리다이렉트한다
/// (`Stdio::from(File)`). wait 또는 kill 이 끝난 뒤 그 파일을 읽으므로 EOF 의존이 사라지고 손자
/// 문제와 무관해진다. 파이프 버퍼(64KB) 포화 데드락도 같이 사라진다 — 파일은 차지 않는다.
/// 임시 파일 이름은 pid + 나노초 + 프로세스 내 시퀀스로 충돌을 피하고, 어느 경로로 빠져나가든
/// 반드시 지운다.
///
/// 반환은 `Ok((정상종료 여부, stdout))` / `Err(사유)` — **실패를 빈 출력으로 접지 않는다**. 이 구분이
/// 없으면 '측정 실패'와 '결과 없음'이 같은 값이 되어 D3 의 unverified 판정이 불가능해진다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn run_capture_with_timeout(
    program: &str,
    args: &[&str],
    limit: std::time::Duration,
) -> Result<(bool, String), String> {
    run_capture_with_timeout_in(&std::env::temp_dir(), program, args, limit)
}

/// 위 함수의 본체. 임시 파일을 놓을 디렉터리를 인자로 받는 이유는 **정리 검증을 결정론으로 만들기
/// 위해서**다 — 공유 TMPDIR 을 세면 병렬 테스트끼리 같은 pid 아래 파일을 만들어 카운트가 흔들린다.
/// 프로덕션은 언제나 `std::env::temp_dir()` 하나로 들어온다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn run_capture_with_timeout_in(
    tmp_dir: &std::path::Path,
    program: &str,
    args: &[&str],
    limit: std::time::Duration,
) -> Result<(bool, String), String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static PROBE_SEQ: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let out_path = tmp_dir.join(format!(
        "cys-probe-{}-{}-{}.out",
        std::process::id(),
        nanos,
        PROBE_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let sink = std::fs::File::create(&out_path)
        .map_err(|e| format!("{program} 출력 임시파일 생성 실패({}): {e}", out_path.display()))?;
    let mut command = std::process::Command::new(program);
    command
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::from(sink))
        .stderr(std::process::Stdio::null());
    // ★U5(0.14.41): 호출자가 지금은 macOS 전용이지만, 콘솔 없는 cys-app 의 콘솔 자식은 예외 없이
    // 창 정책을 건다(lib.rs census `consoleless_spawns_carry_window_policy`). 비 Windows 무동작.
    no_console(&mut command);
    let spawned = command.spawn();
    let mut child = match spawned {
        Ok(c) => c,
        Err(e) => {
            let _ = std::fs::remove_file(&out_path);
            return Err(format!("{program} 실행 실패: {e}"));
        }
    };
    let deadline = std::time::Instant::now() + limit;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Ok(st.success()),
            Ok(None) => {
                if std::time::Instant::now() > deadline {
                    let _ = child.kill();
                    let _ = child.wait(); // 좀비 수거
                    break Err(format!("{program} 타임아웃({}초 초과)", limit.as_secs_f32()));
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(e) => break Err(format!("{program} 상태 확인 실패: {e}")),
        }
    };
    // 자식이 끝났거나(kill 포함) 상태 확인이 실패한 **그 시점까지 쓰인 것**이 관측값이다.
    // 손자가 아직 물고 있어도 기다리지 않는다 — 기다리는 순간 타임아웃이 무의미해진다.
    let stdout = std::fs::read_to_string(&out_path).unwrap_or_default();
    let _ = std::fs::remove_file(&out_path);
    status.map(|ok| (ok, stdout))
}

/// (D3) which 프로브의 관측 결과. 실행 실패·타임아웃을 '빈 목록'으로 접으면 측정불능이 통과로
/// 둔갑하므로 성공/실패를 **타입으로** 갈라 둔다(예전 `.ok()` + `unwrap_or_default()` 가 정확히
/// 그 사고였다 — which 가 죽어도 shadowed_by=None + "설치 완료" 토스트가 나갔다).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
enum WhichProbe {
    /// which -a 가 끝까지 돌았고 precedence 순 경로 목록을 얻었다(비어 있을 수 있다).
    Completed(Vec<String>),
    /// 실행 실패·타임아웃 — 측정 자체를 못 했다(사유 동봉).
    Unmeasured(String),
}

/// (계약 v2 · 2026-08-25) `unverified` 의 **기계 판별자**. UI 는 이 값으로만 분기한다.
/// 검증 명령이 정상 종료했는데 그 셸의 PATH 에서 cys 를 못 찾았다 = 원인은 PATH 구성.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const UNVERIFIED_NOT_ON_PATH: &str = "not_on_path";
/// (계약 v2) 검증 명령 자체를 못 돌렸다 — 실행 실패·비정상 종료·타임아웃. PATH 안내를 하면 **거짓**이다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const UNVERIFIED_PROBE_FAILED: &str = "probe_failed";

/// (D3) 설치 등급 판정 결과. status 는 정확히 셋뿐이다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
struct InstallVerdict {
    status: &'static str,
    /// (계약 v2) status=="unverified" 일 때만 Some — 그 외에는 반드시 None.
    unverified_reason: Option<&'static str>,
    effective_cys: Option<String>,
    shadowed_by: Option<String>,
    warnings: Vec<String>,
}

/// (D3) 설치 등급 판정(순수). 헌장 원칙 "측정 불능은 어떤 게이트에서도 통과가 아니다" 를 타입으로
/// 강제한다 — 심볼릭 생성이 성공해도 **측정한 셸의 PATH 1순위가 우리 링크임을 확인했을 때만**
/// installed 다.
///
/// ★MAJOR-4(2026-08-25) 문구 정직화: 예전 주석·경고문은 "PATH 1순위"·"로그인 셸 PATH" 라는 **전칭**
/// 주장을 했지만 실제로 잰 것은 `bash -lc` 하나였다(macOS 10.15+ 기본 로그인 셸은 zsh 다). 이제
/// 무엇으로 쟀는지를 `shell_name` 으로 받아 문구에 밝힌다 — 잰 적 없는 것을 잰 척하지 않는다.
///
/// ★계약 v2(2026-08-25) **산문은 계약이 될 수 없다**: MINOR-9 는 "경고문 첫 구절을 안정 판별자로
/// 고정한다"고 선언했지만, 소비자(TS)는 접두가 아니라 문장 속 어절('찾지 못했'·'타임아웃')을 정규식
/// 으로 봤고 같은 warnings 배열에 백업 통보문까지 합류해 판정 대상 문자열이 오염됐다. 그래서 판별을
/// **기계 필드**로 올린다 — `unverified_reason` 이 유일한 계약이고 문구는 사람용 설명일 뿐이다:
/// - `Some("not_on_path")`  → 측정은 **정상**이었고 그 셸 PATH 에서 cys 를 못 찾았다(원인=PATH 구성).
/// - `Some("probe_failed")` → 검증 명령 자체를 못 돌렸다(실행 실패·비정상 종료·타임아웃).
/// - `None`                 → status 가 unverified 가 아니다.
///
/// - `installed`          : which -a cys 1순위 == target_cys
/// - `installed_shadowed` : 링크는 생겼으나 앞을 가리는 다른 cys 가 있다(사용자가 치는 cys 는 그쪽)
/// - `unverified`         : 위 두 분기 — 어느 쪽도 '설치 완료'로 올리지 않는다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn classify_install_status(
    probe: &WhichProbe,
    target_cys: &str,
    shell_name: &str,
) -> InstallVerdict {
    match probe {
        WhichProbe::Completed(entries) => match entries.first() {
            // ★I1(4R) 문자열 **완전일치**가 아니라 정규화 비교다. PATH 후행 슬래시 하나로
            // `/usr/local/bin//cys` 가 나오면 정상 설치가 그림자로 뒤집히고, 경고가 방금 만든
            // 자기 링크를 지우라고 안내했다(adv2). 정규화는 설치·해제·상태 조회 세 경로 공통이다.
            Some(first) if paths_equivalent(first, target_cys) => InstallVerdict {
                status: "installed",
                unverified_reason: None,
                effective_cys: Some(first.clone()),
                shadowed_by: None,
                warnings: vec![],
            },
            Some(first) => InstallVerdict {
                status: "installed_shadowed",
                unverified_reason: None,
                effective_cys: Some(first.clone()),
                shadowed_by: Some(first.clone()),
                warnings: vec![format!(
                    "PATH 확인 결과: 심볼릭은 만들었지만 로그인 셸({shell_name}) PATH 앞쪽의 다른 cys가 \
우선합니다: {first}. 새 터미널에서 'cys'를 치면 {target_cys}가 아니라 그쪽이 실행됩니다 — \
그 파일을 지우거나 PATH에서 /usr/local/bin을 앞으로 옮긴 뒤 다시 확인하세요."
                )],
            },
            None => InstallVerdict {
                status: "unverified",
                unverified_reason: Some(UNVERIFIED_NOT_ON_PATH),
                effective_cys: None,
                shadowed_by: None,
                // ★I7(4R) 중복 문구 제거: '비대화형 로그인 셸 기준' 단서가 Rust 산문과 TS 양쪽에
                // 있어 토스트에 두 번 나왔다. **백엔드는 사실만, 표현은 UI 소유**(master 결정) —
                // 그 단서는 ui/src/clipath.ts 의 NONINTERACTIVE_PROBE_NOTE 가 유일 발화처다.
                warnings: vec![format!(
                    "PATH 확인 결과: 검증 명령은 정상 실행됐지만 로그인 셸({shell_name}) PATH에서 cys를 \
찾지 못했습니다(PATH에 {target_cys}의 폴더가 없을 수 있습니다)."
                )],
            },
        },
        WhichProbe::Unmeasured(reason) => InstallVerdict {
            status: "unverified",
            unverified_reason: Some(UNVERIFIED_PROBE_FAILED),
            effective_cys: None,
            shadowed_by: None,
            warnings: vec![format!(
                "PATH 확인 실패: 심볼릭은 만들었지만 로그인 셸({shell_name})로 'which -a cys'를 \
실행하지 못했습니다: {reason}. 새 터미널에서 'which -a cys'로 직접 확인하세요."
            )],
        },
    }
}

/// ★C5(2026-08-25 4R) **cys ↔ cysd 대칭**: cysd 그림자 경고(순수).
///
/// 3R 까지 프로브는 cys 만 쟀다 — 링크는 둘 다 만들어 놓고 cysd 가 다른 곳에서 가려지면 사용자는
/// 알 방법이 없었다(adv9). 이제 같은 프로브로 cysd 도 재고 결과를 **경고로** 낸다.
///
/// ★설계 결정과 그 이유(주석으로 남기라는 지시대로 명시한다): **status 3값 계약은 건드리지 않고
/// cys 기준을 유지한다.** ①`status` 는 UI 토스트 등급과 `ok` 파생의 유일 진실원이고, 여기에 cysd
/// 축을 섞으면 "무엇이 실패했는지"가 한 값에 두 뜻으로 겹쳐 계약이 다시 산문화된다. ②사용자가 직접
/// 치는 명령은 `cys` 하나이고 `cysd` 는 그 하위에서 기동되는 데몬이라, cysd 그림자는 **즉시 체감되는
/// 실패가 아니라 나중에 이상하게 동작할 위험**이다 — 등급을 내릴 사안이 아니라 알릴 사안이다.
/// ③계약(3값)을 넓히면 TS 소비자·문서·테스트가 동시에 바뀌어야 하는데, 그 확장이 필요하다는 증거는
/// 아직 없다. 증거가 생기면 그때 계약을 넓힌다.
///
/// 측정 실패(`Unmeasured`)에는 아무 말도 하지 않는다 — 같은 셸 실행이 실패한 것이므로 cys 쪽
/// `unverified` 경고가 이미 같은 사실을 말하고 있고, 같은 사고를 두 번 알리면 소음이 된다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn cysd_shadow_warning(
    cys_probe: &WhichProbe,
    cysd_probe: &WhichProbe,
    target_cysd: &str,
    shell_name: &str,
) -> Option<String> {
    match cysd_probe {
        WhichProbe::Completed(entries) => match entries.first() {
            Some(first) if paths_equivalent(first, target_cysd) => None,
            Some(first) => Some(format!(
                "cysd 확인 결과: 로그인 셸({shell_name}) PATH 앞쪽의 다른 cysd가 우선합니다: {first}. \
{target_cysd}가 아니라 그쪽이 실행되므로 데몬 버전이 어긋날 수 있습니다."
            )),
            // ★G3(2026-08-25 5R) 중복 억제가 `Unmeasured` 분기에만 있고 **가장 흔한 경우**
            // (둘 다 Completed(empty) = PATH 에 /usr/local/bin 이 없다)에는 없었다. 그 경우 cys 축이
            // 이미 `unverified` + "PATH에서 cys를 찾지 못했습니다" 를 말했는데 cysd 축이 같은 원인을
            // 한 번 더 말해 토스트가 두 줄이 됐다. 원인이 하나면 한 번만 말한다.
            // 반대로 cys 는 찾혔는데 cysd 만 없다면 그것은 **새 사실**이므로 반드시 말한다.
            None => match cys_probe {
                WhichProbe::Completed(cys_entries) if cys_entries.is_empty() => None,
                _ => Some(format!(
                    "cysd 확인 결과: 로그인 셸({shell_name}) PATH에서 cysd를 찾지 못했습니다\
(PATH에 {target_cysd}의 폴더가 없을 수 있습니다)."
                )),
            },
        },
        WhichProbe::Unmeasured(_) => None,
    }
}

/// ★G4(2026-08-25 5R) **상태 조회용** 그림자 고지(순수). 설치 경로의 `classify_install_status` 는
/// 3값 등급 계약을 만들지만, 읽기전용 상태 조회는 등급을 만들지 않고 **사실만** 낸다.
/// cys·cysd 두 축이 같은 함수를 쓰도록 이름을 인자로 받는다 — 한쪽만 고치면 또 갈라진다(계열).
/// 측정 실패는 침묵하지 않는다(헌장: 측정 불능은 통과가 아니다).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn path_shadow_note(
    probe: &WhichProbe,
    target: &str,
    name: &str,
    shell_name: &str,
) -> Option<String> {
    match probe {
        WhichProbe::Completed(entries) => match entries.first() {
            Some(first) if paths_equivalent(first, target) => None,
            Some(first) => Some(format!(
                "{name} 확인 결과: 로그인 셸({shell_name}) PATH 앞쪽의 다른 {name}가 우선합니다: {first}. \
새 터미널에서 '{name}'를 치면 {target}가 아니라 그쪽이 실행됩니다."
            )),
            None => Some(format!(
                "{name} 확인 결과: 로그인 셸({shell_name}) PATH에서 {name}를 찾지 못했습니다\
(PATH에 {target}의 폴더가 없을 수 있습니다)."
            )),
        },
        WhichProbe::Unmeasured(reason) => Some(format!(
            "PATH 확인 실패: 로그인 셸({shell_name})로 'which -a {name}'를 실행하지 못했습니다: {reason}."
        )),
    }
}

#[cfg(target_os = "macos")]
fn managed_cli_bridge() -> Result<Option<(cys::cli_path_bridge::installer::Installer, std::path::PathBuf)>, String> {
    use cys::cli_path_bridge::installer::{protected_install_record_present, Installer};
    let home = cys::home_dir();
    let path = match Installer::managed_user_command(&home).map_err(|error| error.to_string())? {
        Some(path) => path,
        None if protected_install_record_present().map_err(|error| error.to_string())?
            && std::fs::symlink_metadata("/usr/local/bin/cys").is_ok() => "/usr/local/bin/cys".into(),
        None => return Ok(None),
    };
    let executable = std::env::current_exe().map_err(|error| error.to_string())?.with_file_name("cys");
    let installer = Installer::user(&home, &executable).map_err(|error| error.to_string())?;
    Ok(Some((installer, path)))
}

#[derive(serde::Serialize)]
struct InstallCliReport {
    /// status 파생값이다 — **두 개의 진실을 만들지 않는다**. 부분 성공(그림자·측정불능)은 false.
    ok: bool,
    /// (D3) 등급. 정확히 "installed" | "installed_shadowed" | "unverified" 셋 중 하나.
    /// UI 는 이 값으로 토스트 등급을 나눈다 — installed 만 성공이고 나머지 둘은 경고다.
    /// serde rename 없음 = JS 에서 `r.status`(snake_case 그대로).
    status: String,
    target_dir: String,
    cys_link: String,
    cysd_link: String,
    source_cys: String,
    effective_cys: Option<String>, // which -a cys 1순위
    shadowed_by: Option<String>,   // /usr/local/bin/cys 앞을 가리는 다른 cys
    /// (계약 v2 · 2026-08-25) `status=="unverified"` 일 때만 Some("not_on_path"|"probe_failed").
    /// **UI 는 이 필드로만 분기한다** — warnings 문구를 정규식으로 파싱하지 않는다. 산문은 사람용
    /// 설명이고 계약이 아니다(같은 배열에 백업 통보문도 합류하므로 문자열 판정은 구조적으로 오염된다).
    unverified_reason: Option<String>,
    warnings: Vec<String>,
}

/// 명시 메뉴 트리거. macOS에서 cys·cysd를 /usr/local/bin에 1회 승격으로 심볼릭한다.
///
/// ★MAJOR-3(2026-08-25 7R) **`async fn` 이다 — 동기로 되돌리지 마라.** 동기 커맨드는 메인
/// 스레드에서 그대로 돌기 때문에, 되돌리면 `osascript` 관리자 승인 창이 떠 있는 **내내** UI 전체가
/// 멎는다(승인 대기에는 기한이 없다). 근거 전문은 `cli_install_status` 위 주석에 있다.
#[tauri::command]
async fn install_cli_to_path() -> Result<InstallCliReport, String> {
    #[cfg(not(target_os = "macos"))]
    {
        return Err("이 기능은 macOS 전용입니다.".into());
    }
    #[cfg(target_os = "macos")]
    {
        if managed_cli_bridge()?.is_some() {
            return Err("Cys already has an installer-managed command. Use the shell command removal action to undo it.".into());
        }
        let target_dir = "/usr/local/bin";
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let macos_dir = exe
            .parent()
            .ok_or("번들 디렉토리 해석 실패")?
            .to_path_buf();

        // (BLOCK-1) 백업 이름은 Rust 가 먼저 확정한다 — 셸에서 date 를 부르면 실제 파일명과
        // 사용자에게 보고하는 이름이 갈라질 수 있다.
        let stamp = backup_stamp(std::time::SystemTime::now());
        let plan = plan_cli_install(&macos_dir, target_dir, &stamp)?;
        if !plan.cys_src.exists() || !plan.cysd_src.exists() {
            return Err("번들 내 cys/cysd 바이너리를 찾지 못했습니다.".into());
        }

        // (BLOCK-1c) 승격 **전** 관측. 사후에 보면 이미 심볼릭으로 바뀐 뒤라 "원래 무엇이 있었는지"를
        // 알 수 없다. 여기서 잡은 것만이 스크립트가 백업으로 옮길 대상이다.
        let pre_probes: Vec<LinkProbe> = ["cys", "cysd"]
            .iter()
            .map(|n| probe_link(&format!("{target_dir}/{n}")))
            .collect();
        let expected_backups = plan_install_backups(&pre_probes, &stamp);

        // osascript 1회 승격(cys·cysd 동시 → 단일 프롬프트).
        let out = std::process::Command::new("osascript")
            .arg("-e")
            .arg(&plan.osascript_arg)
            .output()
            .map_err(|e| format!("osascript 실행 실패: {e}"))?;
        // ★I5(2026-08-25 4R) 스크립트 **자기보고**를 읽는다. `do shell script` 의 stdout 은
        // osascript stdout 으로 나오고, 실패 시에는 AppleScript 오류 문자열(stderr)에 실려 나올 수
        // 있으므로 **양쪽 스트림 모두** 훑는다. 이것이 승격 창 안에서 실제로 일어난 일이다.
        let script_said = {
            let mut s = String::from_utf8_lossy(&out.stdout).to_string();
            s.push('\n');
            s.push_str(&String::from_utf8_lossy(&out.stderr));
            s
        };
        let reported_backups = parse_pair_markers(&script_said, BACKUP_MARK);

        if !out.status.success() {
            // (BLOCK-1) osascript 오류 문자열도 CR 구분이다 — 사람에게 보이기 전에 LF 로 편다.
            let err = osascript_text_to_lf(&String::from_utf8_lossy(&out.stderr));
            // ★MAJOR-N1(2026-08-25) 실패 반환 **전에** 백업 후보를 재관측한다. 스크립트는 `cys` 를
            // 백업하고 링크까지 만든 뒤 `cysd` 에서 실패할 수 있다(부분 성공). 예전에는 여기서 곧장
            // return 해 아래 백업 보고 루프에 도달하지 못했고, 사용자는 자기 실체 바이너리가
            // `.cys-backup-<epoch초>` 라는 추측 불가능한 이름으로 옮겨진 사실을 **어디서도** 알 수
            // 없었다. 취소 분기도 함께 재관측한다 — 인증 취소면 목록이 비어 문구가 그대로다.
            // ★I5: 재관측(계획 기반)과 자기보고(사실 기반)를 **합집합**으로 쓴다.
            let observed = merge_backup_facts(
                reported_backups.clone(),
                observe_existing_backups(&expected_backups),
            );
            if err.contains("-128") || err.contains("User canceled") {
                return Err(install_failure_message(
                    "설치가 취소되었습니다.",
                    &observed,
                ));
            }
            return Err(install_failure_message(
                &format!("심볼릭 생성 실패: {}", err.trim()),
                &observed,
            ));
        }

        // 검증: **사용자의 로그인 셸($SHELL, 없으면 bash) 기준** which -a cys — 전 시스템 PATH 가
        // 아니라 "그 셸에서 무엇이 잡히는가" 하나만 잰다(MAJOR-4). **측정 실패를 성공으로 접지 않는다**(D3) —
        // 예전 코드는 `.ok()` + `unwrap_or_default()` 로 실행 실패를 빈 목록으로 삼켜 '그림자 없음'과
        // 구분이 불가능했고, 그 상태로 ok:true "설치 완료" 토스트가 나갔다. 기한 5초(D6):
        // 로그인 셸 rc 가 매달려도 버튼은 반드시 돌아온다.
        let target_cys = format!("{target_dir}/cys");
        let target_cysd = format!("{target_dir}/cysd");
        // (G4) 셸 결정·폴백·별칭 정규화는 상태 조회와 **같은 관측 헬퍼**가 맡는다.
        let probe = probe_path_shadows(&target_cys, &target_cysd);
        let verdict = classify_install_status(&probe.cys, &target_cys, &probe.shell_name);

        let mut warnings = plan.warnings;
        // (BLOCK-1c · I5) 백업이 정말로 생겼는지 **재관측**하고, 스크립트 자기보고와 합집합해서
        // 보고한다. 사용자는 자기 파일이 어디로 갔고 어떻게 되돌리는지를 반드시 알아야 한다.
        // 자기보고를 섞는 이유: 승격 창 안에서 계획 밖의 일이 일어나도 사실은 남아야 하기 때문이다.
        let backup_facts = merge_backup_facts(
            reported_backups,
            observe_existing_backups(&expected_backups),
        );
        for (orig, bak) in &backup_facts {
            // (G2) 사실만 싣는다 — 되돌리기·삭제 명령 문장은 UI 소유다(같은 사실을 상시 기계 필드
            // cli_install_status.backups 도 들고 있어, 여기서 문장을 만들면 토스트가 두 벌이 된다).
            warnings.push(format!(
                "{orig}에 우리 것이 아닌 파일/링크가 있어 지우지 않고 {bak}로 백업한 뒤 링크를 만들었습니다."
            ));
        }
        // 계획했는데 사실로도 관측으로도 확인되지 않은 백업은 **모른다**고 말한다(성공으로 접지 않는다).
        for (orig, bak) in &expected_backups {
            if !backup_facts.iter().any(|(o, b)| o == orig && b == bak) {
                warnings.push(format!(
                    "{orig}의 기존 파일을 {bak}로 백업하려 했으나 백업본을 확인하지 못했습니다 — \
'ls -l {orig}'로 현재 상태를 직접 확인하세요."
                ));
            }
        }
        warnings.extend(verdict.warnings);
        // ★C5(4R) cysd 그림자도 잰다. status 계약은 cys 기준으로 유지하고 여기서는 경고만 낸다.
        // ★G3(5R) cys 축이 이미 '못 찾음'을 말했으면 같은 사실을 두 번 말하지 않는다.
        if let Some(w) =
            cysd_shadow_warning(&probe.cys, &probe.cysd, &target_cysd, &probe.shell_name)
        {
            warnings.push(w);
        }

        Ok(InstallCliReport {
            ok: verdict.status == "installed",
            status: verdict.status.to_string(),
            target_dir: target_dir.to_string(),
            cys_link: target_cys,
            cysd_link: target_cysd,
            source_cys: plan.cys_src.to_string_lossy().to_string(),
            effective_cys: verdict.effective_cys,
            shadowed_by: verdict.shadowed_by,
            unverified_reason: verdict.unverified_reason.map(|r| r.to_string()),
            warnings,
        })
    }
}

// ── CLI PATH 해제(비가역) — 관측/판정 순수 헬퍼 ─────────────────
/// 링크 한 경로의 파일시스템 관측값. **순수 판정부는 이 값만 본다** — 판정 안에서 파일시스템을
/// 다시 조회하면(`exists()`·`canonicalize()`) 대상이 사라진 **dangling 심볼릭**에서 판정이 실패한다.
/// 그런데 그게 바로 청소가 가장 필요한 경우다(앱을 이미 지웠고 root 소유 링크만 남은 상태). 그래서
/// 관측(symlink_metadata·read_link)과 판정을 갈라 두고, 판정은 문자열/불리언만 본다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Debug, Clone)]
struct LinkProbe {
    path: String,
    /// symlink_metadata 성공 여부 — 링크 자체를 보므로 dangling 링크도 true 다.
    present: bool,
    is_symlink: bool,
    /// read_link 결과. 대상 파일이 없어도 경로 문자열은 읽힌다.
    link_target: Option<String>,
}

/// 해제 판정 결과(순수). **비가역 삭제**이므로 '지운다'는 결론은 두 가드를 모두 통과할 때만 나온다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(PartialEq, Debug)]
enum UninstallAction {
    /// 심볼릭 + 대상이 cys.app 번들 안의 cys/cysd → 제거해도 되는 우리 링크.
    Remove,
    /// 경로가 없다 — 이미 해제된 상태(할 일 없음).
    SkipAbsent,
    /// ★일반 파일·디렉터리 — 절대 건드리지 않는다. 다른 도구(Homebrew·수동 빌드)가 설치한 실체
    /// 바이너리를 지우는 것은 남의 설치본 파괴이고 되돌릴 수 없다.
    SkipNotSymlink,
    /// 심볼릭이지만 대상이 cys.app 번들 밖 — 우리가 만든 링크가 아니므로 남긴다.
    SkipForeignTarget,
}

/// 심볼릭 대상이 **cys.app 번들 안의 cys/cysd** 인가(순수). 문자열만 본다 — 대상이 이미 삭제된
/// dangling 링크에서도 판정이 서야 하기 때문이다. `cys.app.bak-*`·`*.prev*` 나 타 앱 번들
/// (`Other.app/Contents/MacOS/cys`)은 마커가 어긋나 자동으로 거부된다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
/// ★I1(4R) 비교 전에 경로를 **정규화**한다 — `/Applications//cys.app/Contents/MacOS/cys` 같은
/// 연속 슬래시 형태(심볼릭 대상 문자열은 만든 사람이 쓴 그대로 보존된다)가 마커 대조에서 어긋나
/// 우리 링크가 '남의 링크'로 오판되면 해제가 영영 불가능해진다. 설치·해제·상태 조회 세 경로가
/// 이 함수를 공유하므로 여기 한 곳에서 정규화하면 계열 전체에 적용된다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn links_into_cys_bundle(target: &str) -> bool {
    // ★MAJOR-6(5R) `split_once`(첫 마커) → **접미사 정확 일치**. 셸 `case` 의 `*/…/cys` 는 접미사
    // 대조이므로, 마커가 두 번 나오는 경로에서 예전 판정은 셸과 반대 결론을 냈다.
    let target = normalize_path_str(target);
    target.ends_with(BUNDLE_LINK_SUFFIX_CYS) || target.ends_with(BUNDLE_LINK_SUFFIX_CYSD)
}

/// 한 경로의 해제 판정(순수). 가드는 둘이고 순서가 곧 안전성이다: ①심볼릭이 아니면 즉시 포기
/// ②심볼릭이어도 대상이 우리 번들이 아니면 포기.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn decide_cli_uninstall(p: &LinkProbe) -> UninstallAction {
    if !p.present {
        return UninstallAction::SkipAbsent;
    }
    if !p.is_symlink {
        return UninstallAction::SkipNotSymlink;
    }
    match p.link_target.as_deref() {
        Some(t) if links_into_cys_bundle(t) => UninstallAction::Remove,
        _ => UninstallAction::SkipForeignTarget,
    }
}

/// `do shell script` 본문: 확인된 심볼릭만 **경로를 하나씩 박아** 제거한다. 경로 전개(와일드카드)·
/// `rm -r` 없음 — 삭제 범위가 새는 사고를 구조적으로 막는다. 인용은 설치와 같은 sh_squote 재사용.
///
/// ★MAJOR-2(2026-08-25) **TOCTOU 봉합**: `probe_link` → `decide_cli_uninstall` 은 비특권 **사전
/// 관측**이고 실제 집행은 root 다. 그 사이에는 사용자가 관리자 비밀번호를 치는 **시간 제한 없는
/// 창**이 있다 — 그 창에서 링크가 실체 파일로 바뀌거나 대상이 남의 경로로 바뀌면 예전 본문
/// (`rm -f <경로>`)은 그것을 그대로 root 권한으로 지웠다. 비특권 관측은 특권 집행의 가드가 될 수
/// 없다. 그래서 **스크립트 자신이 집행 직전에 다시 검사한다**:
///   ① `[ -L ]` — 심볼릭이 아니면 지우지 않는다(남의 실체 파일 보호. SkipNotSymlink 와 같은 규칙)
///   ② `readlink` 결과가 `*/cys.app/Contents/MacOS/{cys,cysd}` 가 아니면 지우지 않는다
/// 두 조건은 Rust 순수 판정 `links_into_cys_bundle` 과 **같은 마커**를 본다 — 한쪽만 고치면 안 된다.
/// `case` 안의 `*` 는 파일명 전개가 아니라 **문자열 패턴 대조**다(rm 인자는 여전히 리터럴 인용 경로).
///
/// ★I4(2026-08-25 4R) 설치와 **같은 대칭 수리**: `do shell script` 가 상속하는 PATH 를 안전한 값으로
/// 덮고(`SCRIPT_PATH_PRELUDE`) `readlink`·`rm`·`mv` 를 절대경로로 부른다(TN2065).
///
/// ★I3③(2026-08-25 4R) **설치 ↔ 해제 복원 대칭**: 설치가 남의 파일을 백업했는데 해제가 그것을
/// 되돌려주지 않으면, 사용자의 `cys` 명령은 설치 **전보다 나쁜 상태**(아예 없음)로 남는다(adv4).
/// 그래서 우리 링크를 지운 자리에 **우리 이름 규칙에 정확히 일치하는 백업본만** 되돌린다.
/// 순서가 안전성이다: ①우리 링크였음을 재검증하고 지운 뒤 ②그 자리가 정말 비었을 때만 ③백업본을
/// mv 한다. 셋 중 하나라도 어긋나면 아무 일도 하지 않는다(덮어쓰기 사고 차단).
/// 이것은 파괴가 아니라 **복원**이므로 비가역 게이트를 새로 열지 않는다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn build_uninstall_script(paths: &[String], restore: &[(String, String)]) -> String {
    let mut stmts: Vec<String> = paths
        .iter()
        .map(|p| {
            let q = sh_squote(p);
            format!(
                "if [ -L {q} ]; then _cys_t=$(/usr/bin/readlink {q} | {SHELL_PATH_NORMALIZER}); \
case \"$_cys_t\" in {BUNDLE_LINK_PATTERN}) /bin/rm -f {q};; esac; fi"
            )
        })
        .collect();
    for (bak, orig) in restore {
        let b = sh_squote(bak);
        let o = sh_squote(orig);
        let mark = sh_squote(&format!("{RESTORE_MARK}{bak}:{orig}"));
        stmts.push(format!(
            "if [ ! -e {o} ] && [ ! -L {o} ] && {{ [ -e {b} ] || [ -L {b} ]; }}; \
then /bin/mv {b} {o} && echo {mark}; fi"
        ));
    }
    format!("{SCRIPT_PATH_PRELUDE}{}", stmts.join("; "))
}

/// (I3①③) 우리가 만든 백업본 이름인가(순수). `<원본 이름>.cys-backup-<stamp>` 에 **정확히** 일치할
/// 때만 참이다 — 남이 만든 `.bak`·`.old` 를 우리 것이라 착각하면 복원이 곧 남의 파일 파괴가 된다.
/// stamp 는 epoch 초(숫자)이므로 숫자 여부까지 본다(`backup_stamp` 와 같은 규약).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn is_our_backup_name(file_name: &str, base_name: &str) -> bool {
    let prefix = format!("{base_name}.cys-backup-");
    match file_name.strip_prefix(prefix.as_str()) {
        Some(stamp) => !stamp.is_empty() && stamp.chars().all(|c| c.is_ascii_digit()),
        None => false,
    }
}

/// (I3③) 한 대상 경로에 되돌릴 백업본 하나를 고른다(순수). 여러 개면 **스탬프가 가장 큰(최신)**
/// 것 — 마지막 설치가 밀어낸 것이 사용자가 마지막으로 갖고 있던 상태이기 때문이다.
/// 후보는 같은 디렉터리의 전체 경로 목록이고, 이름 규칙에 맞지 않는 것은 전부 버린다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn pick_restore_backup(target: &str, candidates: &[String]) -> Option<String> {
    let target = normalize_path_str(target);
    let base = std::path::Path::new(&target)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())?;
    let dir = std::path::Path::new(&target).parent()?.to_path_buf();
    let mut best: Option<(u64, String)> = None;
    for c in candidates {
        let cp = std::path::Path::new(c);
        if cp.parent() != Some(dir.as_path()) {
            continue;
        }
        let Some(name) = cp.file_name().map(|n| n.to_string_lossy().to_string()) else {
            continue;
        };
        if !is_our_backup_name(&name, &base) {
            continue;
        }
        let stamp: u64 = name
            .rsplit("-")
            .next()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        if best.as_ref().map(|(s, _)| stamp >= *s).unwrap_or(true) {
            best = Some((stamp, c.clone()));
        }
    }
    best.map(|(_, p)| p)
}

/// (I3①) 대상 디렉터리에 남아 있는 **우리 백업본**을 관측한다(판정 없음). 디렉터리가 없거나 읽기
/// 권한이 없으면 빈 목록 — 관측 실패를 '없음'으로 접지만, 소비처(notes)는 고지일 뿐 게이트가 아니다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn observe_leftover_backups(dir: &str, base_names: &[&str]) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return vec![];
    };
    let mut out: Vec<String> = rd
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            if base_names.iter().any(|b| is_our_backup_name(&name, b)) {
                Some(e.path().to_string_lossy().to_string())
            } else {
                None
            }
        })
        .collect();
    out.sort();
    out
}

/// 해제 계획(순수): 관측 목록 → 제거 대상 + 건너뛴 사유(사용자 고지용) + osascript 인자.
/// 제거 대상이 하나도 없으면 `osascript_arg` 는 None 이다 — 지울 것도 없는데 관리자 프롬프트를
/// 띄우는 '헛 승격'을 막는다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
struct CliUninstallPlan {
    remove: Vec<String>,
    skipped: Vec<String>,
    /// ★C3(4R) `skipped` 와 **인덱스가 1:1로 대응**하는 기계 판별자. 값은 아래 세 상수 중 하나뿐이다.
    skipped_reasons: Vec<String>,
    /// ★I3③(4R) (백업본, 되돌릴 원본) 쌍. 우리 링크를 지운 자리에만 복원한다.
    restore: Vec<(String, String)>,
    osascript_arg: Option<String>,
}

/// ★C3(2026-08-25 4R) **산문 금지 대칭** — 해제 skip 사유의 기계 판별자.
///
/// 설치 경로는 3R 에서 `unverified_reason` 기계 필드로 옮겼는데, 해제 경로의 소비자(TS `isBenignSkip`)는
/// 여전히 Rust 산문('이미 해제')을 정규식으로 파싱해 등급(성공 volatile ↔ ⚠부분완료 sticky)을 정했다.
/// Rust 가 문구를 한 단어만 다듬으면 **정상 해제가 조용히 '부분 완료'로 오보고**된다. 그래서 판별을
/// 필드로 올린다 — 문구는 사람용 설명이고 계약이 아니다.
///
/// `absent` 만이 **무해**(지울 게 없었다)이고, 나머지 둘은 "우리가 손대지 않기로 한 남의 것이 남아
/// 있다"는 사실 고지라 무해가 아니다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const SKIP_REASON_ABSENT: &str = "absent";
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const SKIP_REASON_NOT_SYMLINK: &str = "not_symlink";
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const SKIP_REASON_FOREIGN_TARGET: &str = "foreign_target";

/// (C3) 해제 판정 → 기계 태그(순수). `Remove` 는 skip 이 아니므로 None.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn skip_reason_tag(action: &UninstallAction) -> Option<&'static str> {
    match action {
        UninstallAction::Remove => None,
        UninstallAction::SkipAbsent => Some(SKIP_REASON_ABSENT),
        UninstallAction::SkipNotSymlink => Some(SKIP_REASON_NOT_SYMLINK),
        UninstallAction::SkipForeignTarget => Some(SKIP_REASON_FOREIGN_TARGET),
    }
}

/// (C3) 건너뛴 것이 **전부 '지울 게 없었다'** 류인가(순수). 이 하나가 UI 등급의 유일 계약이다.
/// skip 이 아예 없으면 참(건너뛴 것 중 무해하지 않은 게 없다).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn all_skips_benign(reasons: &[String]) -> bool {
    reasons.iter().all(|r| r == SKIP_REASON_ABSENT)
}

/// (I3③) 계획 단계에서 **복원 후보**를 고른다(순수 판정 + 넘겨받은 관측). `backups` 는
/// `observe_leftover_backups` 가 실제로 본 경로 목록이고, 그중 이름 규칙에 정확히 맞는 것만 쓴다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn plan_cli_uninstall(probes: &[LinkProbe], backups: &[String]) -> CliUninstallPlan {
    let mut remove: Vec<String> = vec![];
    let mut skipped: Vec<String> = vec![];
    let mut skipped_reasons: Vec<String> = vec![];
    let mut restore: Vec<(String, String)> = vec![];
    for p in probes {
        let action = decide_cli_uninstall(p);
        if let Some(tag) = skip_reason_tag(&action) {
            skipped_reasons.push(tag.to_string());
        }
        match action {
            UninstallAction::Remove => {
                // (I3③) 우리 링크를 지운 자리에만 복원한다 — 남의 파일 위에 덮지 않는다.
                if let Some(bak) = pick_restore_backup(&p.path, backups) {
                    restore.push((bak, p.path.clone()));
                }
                remove.push(p.path.clone());
            }
            UninstallAction::SkipAbsent => {
                skipped.push(format!("{} — 없음(이미 해제된 상태)", p.path));
            }
            UninstallAction::SkipNotSymlink => {
                skipped.push(format!(
                    "{} — 심볼릭이 아니라 실제 파일입니다. 다른 도구가 설치한 것일 수 있어 건드리지 않았습니다.",
                    p.path
                ));
            }
            UninstallAction::SkipForeignTarget => {
                skipped.push(format!(
                    "{} — cys.app 번들이 아닌 곳({})을 가리키는 링크라 건드리지 않았습니다.",
                    p.path,
                    p.link_target.as_deref().unwrap_or("대상 읽기 실패")
                ));
            }
        }
    }
    // AppleScript `do shell script` 는 큰따옴표 리터럴을 요구한다(작은따옴표면 파스 단계 -2741).
    // 설치 경로와 동일한 규약 — 바깥은 applescript_str, 내부 경로는 sh_squote.
    let osascript_arg = if remove.is_empty() {
        None
    } else {
        Some(format!(
            "do shell script {} with administrator privileges",
            applescript_str(&build_uninstall_script(&remove, &restore))
        ))
    };
    CliUninstallPlan {
        remove,
        skipped,
        skipped_reasons,
        restore,
        osascript_arg,
    }
}

/// ★C2(2026-08-25 4R) **부분 실패 대칭**: 해제가 도중에 실패했을 때의 에러 문구(순수).
///
/// 설치는 3R 에서 실패 반환 **전에** 재관측(`observe_existing_backups`)을 넣어 "이미 옮겨진 것"을
/// 알렸는데, `uninstall_cli_from_path` 의 Err 조기반환에는 같은 조치가 없었다 — 사용자는 두 링크 중
/// 하나가 이미 지워졌는지 남았는지 알 수 없었다. 설치와 **같은 형태**로 사실을 담는다.
///
/// ★MAJOR-5/G1(2026-08-25 5R) **성공 경로에만 있던 `restored` 예외를 실패 경로에도 준다.**
/// 성공 경로는 "복원이 일어난 자리는 남아 있는 것이 정상"이라는 예외를 갖는데(`paths_equivalent`),
/// 실패 경로는 실패 직전에 이미 `restored` 를 파싱해 놓고도 쓰지 않았다 — 그래서 **방금 되돌린
/// 사용자 원본**을 '아직 남아 있는 것'으로 세고 지우라고 안내했다. 이제 셋을 갈라 싣는다.
///
/// ★G2(5R) `sudo rm` 문장은 여기서 만들지 않는다 — 남은 경로는 사실이고, 없애는 방법의 문장은 UI 몫.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn uninstall_failure_message(
    base: &str,
    gone: &[String],
    left: &[String],
    restored: &[String],
) -> String {
    if gone.is_empty() && left.is_empty() && restored.is_empty() {
        return base.to_string();
    }
    let mut msg = String::from(base);
    if !gone.is_empty() {
        msg.push_str("\n\n※ 실패 전에 이미 제거된 것:");
        for p in gone {
            msg.push_str(&format!("\n  · {p}"));
        }
    }
    if !restored.is_empty() {
        msg.push_str("\n\n※ 실패 전에 이미 되돌린 것(설치 때 백업해 둔 원본이 제자리로 왔습니다):");
        for p in restored {
            msg.push_str(&format!("\n  · {p}"));
        }
    }
    if !left.is_empty() {
        msg.push_str("\n\n※ 아직 남아 있는 것(자동으로 제거하지 못했습니다):");
        for p in left {
            msg.push_str(&format!("\n  · {p}"));
        }
    }
    msg
}

/// (C2) 계획한 제거 대상을 **재관측**해 (이미 사라진 것, 아직 남은 것)으로 가른다(관측 — 판정 없음).
///
/// ★MAJOR-5/G1(5R) `restored` 를 받는다. 복원이 일어난 자리는 파일이 **있는 것이 정상**이므로
/// (우리 링크는 사라졌고 사용자 원본이 그 자리에 왔다) '아직 남은 것'이 아니라 '제거된 것'이다 —
/// 성공 경로(`uninstall_cli_from_path`)의 예외와 **같은 규칙·같은 비교 함수**를 쓴다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn observe_removed(planned: &[String], restored: &[String]) -> (Vec<String>, Vec<String>) {
    let mut gone: Vec<String> = vec![];
    let mut left: Vec<String> = vec![];
    for p in planned {
        if restored.iter().any(|r| paths_equivalent(r, p)) {
            gone.push(p.clone());
        } else if probe_link(p).present {
            left.push(p.clone());
        } else {
            gone.push(p.clone());
        }
    }
    (gone, left)
}

/// ★G10(2026-08-25 5R) 계획한 복원이 **실제로 일어났는지** 재관측한다(관측 — 판정 없음).
///
/// 설치 쪽 `observe_existing_backups`(계획된 백업의 실재 확인)의 해제 짝이다. 백업본이 사라지고
/// 원본 자리가 채워졌을 때만 '복원됨'으로 센다 — 스크립트 자기보고(`CYS-RESTORED:`)가 유실되는
/// 실패 경로에서도 사실이 남게 하는 두 번째 채널이고, 동시에 `CliUninstallPlan.restore` 를
/// **소비**해 그 필드가 장식이 되지 않게 한다(dead_code 경고의 원인이 바로 미소비였다).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn observe_restored(planned: &[(String, String)]) -> Vec<String> {
    planned
        .iter()
        // ★MAJOR-C(2026-08-25 6R) 백업본 존재 판정을 `Path::exists()` → `symlink_metadata().is_ok()`.
        // exists() 는 심볼릭을 추종하므로 **dangling 백업본**(C1 이 남의 심볼릭을 백업하면 정상적으로
        // 생긴다)을 '사라졌다'고 답한다. 그 상태에서 사용자가 승격 프롬프트를 **취소**하면 아무 일도
        // 일어나지 않았는데 `!exists(bak)`=true 이고 우리 링크는 그대로라 `probe_link(orig).present`
        // 도 true → "복원됨" 이라는 전부 거짓인 보고가 나갔다. 더 나쁘게는 그 거짓 목록이
        // `observe_removed` 의 `restored` 예외로 들어가 링크가 남아 있는데 '제거됨'으로 세어져
        // "✅ 해제 완료" 까지 갔다. 집행 셸의 `{ [ -e b ] || [ -L b ]; }` 와 같은 뜻으로 맞춘다.
        .filter(|(bak, orig)| {
            std::fs::symlink_metadata(bak).is_err() && probe_link(orig).present
        })
        .map(|(_, orig)| orig.clone())
        .collect()
}

/// (I5 대칭) 자기보고 ∪ 재관측 — 순서는 자기보고 우선, 중복은 접는다(`merge_backup_facts` 의 단일값판).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn merge_restored_facts(reported: Vec<String>, observed: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for p in reported.into_iter().chain(observed.into_iter()) {
        if !out.iter().any(|q| paths_equivalent(q, &p)) {
            out.push(p);
        }
    }
    out
}

/// 설치 상태(순수): 두 링크 관측 → UI 버튼 라벨을 가르는 상태 하나. 판정은 해제 판정을 그대로
/// 재사용한다 — '해제' 라벨은 **실제로 지울 것이 있을 때만** 떠야 하기 때문이다(라벨과 행동 일치).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(PartialEq, Debug)]
enum CliLinkState {
    /// 우리 링크가 하나도 없다 → "셸에 cys 설치"
    Absent,
    /// cys·cysd 둘 다 우리 번들 심볼릭 → "셸 cys 해제"
    Ours,
    /// 한쪽만 우리 것(중단된 설치·부분 삭제 잔재) → 해제로 청소 가능
    Partial,
    /// 파일은 있으나 우리 것이 아니다(실체 파일·타 대상 링크) → 설치 라벨 유지 + 고지
    Foreign,
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn classify_cli_links(probes: &[LinkProbe]) -> CliLinkState {
    let ours = probes
        .iter()
        .filter(|p| decide_cli_uninstall(p) == UninstallAction::Remove)
        .count();
    let foreign = probes
        .iter()
        .filter(|p| {
            matches!(
                decide_cli_uninstall(p),
                UninstallAction::SkipNotSymlink | UninstallAction::SkipForeignTarget
            )
        })
        .count();
    match (ours, foreign) {
        (0, 0) => CliLinkState::Absent,
        (0, _) => CliLinkState::Foreign,
        (n, _) if n == probes.len() => CliLinkState::Ours,
        _ => CliLinkState::Partial,
    }
}

// ★G9(2026-08-25 5R) **삭제됨: `CliButtonLabel` 열거형과 `cli_button_label` 판정.**
//
// I2 가 만든 이 판정은 프로덕션에서 **아무도 부르지 않는 죽은 코드**였다(버튼 라벨은 전적으로
// ui/src/clipath.ts 의 `cliButtonIntent` 가 정한다). 그런데 규칙이 TS 와 달랐고, Rust adv8 테스트가
// TS 와 **반대 규칙**을 초록으로 못박고 있어서 "두 곳이 같은 규칙" 이라는 주석이 거짓이 됐다.
// 죽은 두 번째 진실원은 계약을 지키는 게 아니라 계약이 갈라진 사실을 숨긴다.
//
// → **TS 가 유일 진실원이다.** 이관 위치: `ui/src/clipath.ts :: cliButtonIntent`,
//   단언 이관 위치: `ui/src/clipath.test.ts`(bun test). Rust adv8 의 라벨 단언도 함께 삭제했고,
//   남은 절반(같은 순간의 링크 상태 ↔ 설치 등급이 실제로 어긋난다는 전제)은 테스트에 그대로 있다.

/// 파일시스템 관측(얇은 래퍼 — 판정 없음). symlink_metadata 는 링크 자체를 보므로 대상이 사라진
/// dangling 링크도 present=true 로 잡힌다. `/usr/local/bin` 자체가 없는 기계(클린 macOS)에서도
/// Err 가 아니라 present=false 로 매끄럽게 떨어진다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn probe_link(path: &str) -> LinkProbe {
    let p = std::path::Path::new(path);
    let md = std::fs::symlink_metadata(p).ok();
    let is_symlink = md
        .as_ref()
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false);
    LinkProbe {
        path: path.to_string(),
        present: md.is_some(),
        is_symlink,
        link_target: if is_symlink {
            std::fs::read_link(p)
                .ok()
                .map(|t| t.to_string_lossy().to_string())
        } else {
            None
        },
    }
}

#[derive(serde::Serialize)]
struct UninstallCliReport {
    /// 계획한 제거가 전부 실측으로 확인됐는가(지울 것이 없었던 경우도 true).
    ok: bool,
    removed: Vec<String>,
    /// "경로 — 사유" 형식. 왜 안 지웠는지를 사용자가 읽을 수 있어야 한다.
    /// ★이 배열은 **사람용 설명**이다 — 등급 판정에 쓰지 않는다(정규식 파싱 금지). 계약은 아래 둘.
    skipped: Vec<String>,
    /// ★C3(계약 v3 · 2026-08-25 4R) `skipped` 와 **인덱스 1:1 대응**하는 기계 판별자.
    /// 값은 정확히 `"absent"` | `"not_symlink"` | `"foreign_target"` 셋 중 하나.
    /// UI 는 줄별 분류가 필요하면 이 배열을 보고, 문구를 읽지 않는다.
    skipped_reasons: Vec<String>,
    /// ★C3 등급의 **유일 계약**: 건너뛴 것이 전부 '지울 게 없었다'(absent) 류인가.
    /// true = 정상 해제(성공 등급) / false = 남의 것이 남아 있음(⚠부분 완료 등급).
    /// skip 이 하나도 없으면 true.
    skipped_benign: bool,
    /// ★I3③(2026-08-25 4R) 해제하며 **되돌린 원본** 경로(설치 때 백업해 둔 것). 없으면 빈 배열.
    restored: Vec<String>,
    warnings: Vec<String>,
}

/// (D4a) 명시 메뉴 트리거. `/usr/local/bin` 의 cys·cysd 심볼릭을 osascript 1회 승격으로 제거한다.
/// **비가역**이므로 순수 판정(plan_cli_uninstall)이 Remove 로 결론낸 경로만, 이름을 박아 지운다.
/// 앱만 지우고 root 소유 링크가 남아 죽은 명령이 PATH 에 눌러앉던 결함(설치는 있는데 해제가 없었다)
/// 의 수리다.
///
/// ★MAJOR-3(2026-08-25 7R) **`async fn` 이다 — 동기로 되돌리지 마라.** 동기 커맨드는 메인
/// 스레드에서 그대로 돌기 때문에, 되돌리면 `osascript` 관리자 승인 창이 떠 있는 **내내** UI 전체가
/// 멎는다(승인 대기에는 기한이 없다). 근거 전문은 `cli_install_status` 위 주석에 있다.
#[tauri::command]
async fn uninstall_cli_from_path() -> Result<UninstallCliReport, String> {
    #[cfg(not(target_os = "macos"))]
    {
        return Err("이 기능은 macOS 전용입니다.".into());
    }
    #[cfg(target_os = "macos")]
    {
        if let Some((installer, path)) = managed_cli_bridge()? {
            let message = installer.undo_message().map_err(|error| error.to_string())?;
            return Ok(UninstallCliReport {
                ok: true,
                removed: if std::fs::symlink_metadata(&path).is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound) {
                    vec![path.display().to_string()]
                } else {
                    vec![]
                },
                skipped: vec![], skipped_reasons: vec![], skipped_benign: true,
                restored: vec![], warnings: vec![message],
            });
        }
        let target_dir = "/usr/local/bin";
        let probes: Vec<LinkProbe> = ["cys", "cysd"]
            .iter()
            .map(|n| probe_link(&format!("{target_dir}/{n}")))
            .collect();
        // (I3③) 설치가 남겨 둔 백업본을 관측해 계획에 넣는다 — 우리 이름 규칙에 맞는 것만.
        let backups = observe_leftover_backups(target_dir, &["cys", "cysd"]);
        let plan = plan_cli_uninstall(&probes, &backups);
        let skipped_benign = all_skips_benign(&plan.skipped_reasons);
        let Some(arg) = plan.osascript_arg.clone() else {
            // 지울 것이 없다 = 이미 해제됐거나 우리 링크가 아니다. 승격 프롬프트를 띄우지 않는다.
            return Ok(UninstallCliReport {
                ok: true,
                removed: vec![],
                skipped: plan.skipped,
                skipped_reasons: plan.skipped_reasons,
                skipped_benign,
                restored: vec![],
                warnings: vec![],
            });
        };

        let out = std::process::Command::new("osascript")
            .arg("-e")
            .arg(&arg)
            .output()
            .map_err(|e| format!("osascript 실행 실패: {e}"))?;
        // (I5 대칭) 해제 스크립트도 자기가 한 일을 stdout 으로 보고한다 — 성공·실패 양쪽에서 읽는다.
        let script_said = {
            let mut s = String::from_utf8_lossy(&out.stdout).to_string();
            s.push('\n');
            s.push_str(&String::from_utf8_lossy(&out.stderr));
            s
        };
        // (I5 대칭 · G10) 자기보고 ∪ 재관측. 자기보고는 승격 창 안의 사실을 알지만 실패 경로에서
        // 유실될 수 있고, 재관측은 늘 가능하지만 계획 밖의 일은 모른다 — 설치 쪽과 같은 합집합이다.
        // 여기서 `plan.restore` 를 **소비**한다(예전에는 필드가 읽히지 않아 dead_code 였다).
        let restored: Vec<String> = merge_restored_facts(
            parse_pair_markers(&script_said, RESTORE_MARK)
                .into_iter()
                .map(|(_, orig)| orig)
                .collect(),
            observe_restored(&plan.restore),
        );

        if !out.status.success() {
            // (BLOCK-1) osascript 오류 문자열도 CR 구분이다 — 사람에게 보이기 전에 LF 로 편다.
            let err = osascript_text_to_lf(&String::from_utf8_lossy(&out.stderr));
            // ★C2(2026-08-25 4R) 실패 반환 **전에** 제거 대상을 재관측한다 — 설치 쪽 MAJOR-N1 과
            // 같은 형태. 해제 스크립트는 `cys` 를 지운 뒤 `cysd` 에서 거부될 수 있다(부분 성공).
            // 예전에는 여기서 곧장 Err 만 던져 "무엇이 이미 지워졌는지"가 어디에도 남지 않았다.
            // ★MAJOR-5/G1(5R) `restored` 를 넘긴다 — 복원된 자리를 '지워야 할 잔존물'로 세지 않는다.
            let (gone, left) = observe_removed(&plan.remove, &restored);
            if err.contains("-128") || err.contains("User canceled") {
                // 취소면 아무것도 지워지지 않았을 것이다 — 그래도 **재관측 결과를 그대로** 싣는다.
                return Err(uninstall_failure_message(
                    "해제가 취소되었습니다.",
                    &gone,
                    &left,
                    &restored,
                ));
            }
            return Err(uninstall_failure_message(
                &format!("심볼릭 제거 실패: {}", err.trim()),
                &gone,
                &left,
                &restored,
            ));
        }

        // 사후 재관측 — 산출자의 자기신고를 믿지 않는다. 정말 사라졌을 때만 removed 로 보고한다.
        let mut removed: Vec<String> = vec![];
        let mut warnings: Vec<String> = vec![];
        for path in &plan.remove {
            // (I3③) 복원이 일어난 자리는 '남아 있음'이 정상이다 — 되돌린 원본이 그 자리에 있다.
            if restored.iter().any(|r| paths_equivalent(r, path)) {
                removed.push(path.clone());
                continue;
            }
            if probe_link(path).present {
                // (G2) 사실만 — 'sudo rm' 문장은 UI 가 조립한다.
                warnings.push(format!("{path} 가 아직 남아 있습니다 — 자동으로 제거하지 못했습니다."));
            } else {
                removed.push(path.clone());
            }
        }
        for orig in &restored {
            warnings.push(format!(
                "{orig} — 설치 때 백업해 둔 원본을 그 자리에 되돌렸습니다(해제 전 상태로 복구)."
            ));
        }
        // ★G10/설치 대칭(5R) 계획했는데 사실로도 관측으로도 확인되지 않은 복원은 **모른다**고 말한다
        // (설치 쪽 `expected_backups` 미확인 고지와 같은 형태 — 성공으로 접지 않는다).
        for (bak, orig) in &plan.restore {
            if !restored.iter().any(|r| paths_equivalent(r, orig)) {
                warnings.push(format!(
                    "{bak} 를 {orig} 로 되돌리려 했으나 복원을 확인하지 못했습니다 — 현재 상태를 직접 확인하세요."
                ));
            }
        }
        // (I3①) 되돌리지 못하고 남은 백업본은 계속 고지한다 — 사용자가 자기 파일을 잃지 않아야 한다.
        // (G2) 삭제 명령 문장은 UI 소유다. 같은 사실은 `cli_install_status.backups` 기계 필드가 상시 든다.
        for bak in observe_leftover_backups(target_dir, &["cys", "cysd"]) {
            warnings.push(format!(
                "{bak} — 설치 때 백업해 둔 원본이 아직 남아 있습니다."
            ));
        }
        Ok(UninstallCliReport {
            // (I3③) 복원 통보는 실패가 아니다 — ok 는 '계획한 제거가 확인됐는가' 하나만 본다.
            ok: removed.len() == plan.remove.len(),
            removed,
            skipped: plan.skipped,
            skipped_reasons: plan.skipped_reasons,
            skipped_benign,
            restored,
            warnings,
        })
    }
}

#[derive(serde::Serialize)]
struct CliInstallStatusReport {
    /// macOS 전용 기능이다. UI 는 이 값 하나로 버튼 노출 여부를 정할 수 있다(false 면 숨김).
    platform_supported: bool,
    /// true 면 UI 라벨은 '해제', false 면 '설치'.
    installed: bool,
    /// "absent" | "ours" | "partial" | "foreign" | "unsupported".
    state: String,
    cys_link: String,
    cysd_link: String,
    /// 설치도 해제도 아닌 상태(실체 파일·타 대상 링크)의 사유 — 사용자 고지용(**사람용 문구**).
    notes: Vec<String>,
    /// ★I3①(2026-08-25 4R) `/usr/local/bin` 에 남아 있는 **우리 백업본 전체 경로**(기계 필드).
    ///
    /// BLOCK-1 이 확인 모달 없는 1클릭을 정당화한 근거는 "잃는 것이 없다"였다. 그런데 백업본을
    /// 알리는 유일한 통로가 60초짜리 sticky 토스트뿐이었고(수용처 alarmHistory 는 메모리 전용),
    /// 상태 조회는 `*.cys-backup-*` 를 보지도 않았다 — 토스트를 놓치면 사용자는 자기 파일이 어디로
    /// 갔는지 **다시는** 알 수 없었다. 이제 상태 조회가 상시로 들고 온다.
    ///
    /// ★C3 원리 적용: `notes` 산문에 섞지 않고 **별도 기계 필드**로 낸다 — UI 가 문구를 정규식으로
    /// 캐내지 않아야 하고, 되돌리기 명령 문장은 표현이므로 UI 소유다(I7 의 '백엔드는 사실만').
    /// 이름 규칙(`<이름>.cys-backup-<epoch초>`)에 정확히 맞는 것만 담긴다.
    backups: Vec<String>,
}

/// (D4b) 읽기전용 상태 조회. **승격하지 않는다** — 심볼릭 메타데이터만 본다. UI 는 Control Center
/// 를 열 때 1회, 설치·해제 직후 1회만 호출한다(폴링 금지 — 타이머 증식 차단 원칙).
/// non-macOS 에서 Err 를 던지지 않는 이유: CC 를 열 때마다 실패 토스트가 뜨기 때문이다. 대신
/// platform_supported=false 로 답한다(install/uninstall 쪽 non-macOS Err 는 심층방어로 존치).
///
/// ★MAJOR-3(2026-08-25 7R) **`async fn` 이다 — 동기로 되돌리지 마라(계열 셋 공통 근거).**
///
/// `#[tauri::command]` 는 함수에 `async` 가 없으면 wrapper 를 `ExecutionContext::Blocking` 으로
/// 만든다(tauri-macros). Blocking 은 별도 스폰 없이 **wry 의 IPC 핸들러 스레드(macOS 에서는 메인
/// 스레드)에서 본문을 그대로 돌린다**는 뜻이다. 이 계열 셋은 전부 오래 막힌다:
///   · `cli_install_status` → `probe_path_shadows` 가 로그인 셸 `-lc "which -a …"` 를 띄운다
///     (기한 5초 · `-lc` 폴백 재시도까지 최대 10초). 게다가 이 호출은 사용자 클릭이 아니라
///     **Control Center 를 여는 자동 경로**에 걸려 있다 — 아무것도 누르지 않았는데 창이 멎는다.
///   · `install_cli_to_path` · `uninstall_cli_from_path` → `osascript` 관리자 승인 프롬프트를
///     **기한 없이** 기다린다. 사용자가 비밀번호 창을 그대로 두면 UI 가 그동안 통째로 죽는다.
///
/// `async fn` 이면 wrapper 가 `ExecutionContext::Async` 로 바뀌어 tauri 의 async 런타임에서 돌고
/// 메인 스레드는 즉시 풀린다. 이 리포의 지배 관례이기도 하다(async 커맨드 48 : 동기 30).
///
/// 프런트 계약은 그대로다 — `invoke()` 는 원래 Promise 이고 세 호출부(ui/src/main.ts)는 모두
/// `await` 한다. 새 동시성도 열리지 않는다: 설치·해제는 버튼 `disabled` 가 in-flight 이중 클릭을
/// 막고, 상태 조회는 **읽기 전용**(symlink_metadata·read_dir·셸 1회)이라 설치와 겹쳐 읽어도 파일을
/// 건드리지 않으며 겹친 순간의 값은 액션 직후 재조회가 덮는다.
#[tauri::command]
async fn cli_install_status() -> Result<CliInstallStatusReport, String> {
    let target_dir = "/usr/local/bin";
    let cys_link = format!("{target_dir}/cys");
    let cysd_link = format!("{target_dir}/cysd");
    #[cfg(not(target_os = "macos"))]
    {
        return Ok(CliInstallStatusReport {
            platform_supported: false,
            installed: false,
            state: "unsupported".into(),
            cys_link,
            cysd_link,
            notes: vec![],
            backups: vec![],
        });
    }
    #[cfg(target_os = "macos")]
    {
        if let Some((_, path)) = managed_cli_bridge()? {
            return Ok(CliInstallStatusReport {
                platform_supported: true, installed: true, state: "partial".into(),
                cys_link: path.display().to_string(), cysd_link,
                notes: vec!["Cys manages this command through its reversible installer. The removal action uses the installer record.".into()],
                backups: vec![],
            });
        }
        let probes: Vec<LinkProbe> = vec![probe_link(&cys_link), probe_link(&cysd_link)];
        let state = classify_cli_links(&probes);
        let mut notes: Vec<String> = probes
            .iter()
            .filter_map(|p| match decide_cli_uninstall(p) {
                UninstallAction::SkipNotSymlink => Some(format!(
                    "{} — 심볼릭이 아닌 실제 파일이 이미 있습니다(다른 도구 설치본일 수 있어 자동으로 제거하지 않습니다).",
                    p.path
                )),
                UninstallAction::SkipForeignTarget => Some(format!(
                    "{} — cys.app 번들 밖({})을 가리키는 링크입니다.",
                    p.path,
                    p.link_target.as_deref().unwrap_or("대상 읽기 실패")
                )),
                _ => None,
            })
            .collect();
        // ★G4(2026-08-25 5R) **상태 조회에도 cysd 를 넣는다(계열).** 4R 까지 PATH 축(그림자) 관측은
        // 설치 경로에만 있었다 — 그래서 "cysd 가 다른 곳에서 가려진다"는 사실은 설치 직후 토스트
        // 한 번뿐이었고, 그것을 놓친 사용자는 데몬 버전이 어긋나는 이유를 **다시는** 알 수 없었다.
        // 링크가 하나도 없으면(Absent·Foreign) 그림자를 잴 대상 자체가 없으므로 셸을 띄우지 않는다
        // — 읽기전용 조회에 로그인 셸 1회(기한 5초)를 무는 비용은 잴 것이 있을 때만 낸다.
        if matches!(state, CliLinkState::Ours | CliLinkState::Partial) {
            let probe = probe_path_shadows(&cys_link, &cysd_link);
            if let Some(n) = path_shadow_note(&probe.cys, &cys_link, "cys", &probe.shell_name) {
                notes.push(n);
            }
            // (G3) cys 축이 이미 '못 찾음'을 말했으면 cysd 는 같은 원인을 두 번 말하지 않는다.
            if let Some(n) =
                cysd_shadow_warning(&probe.cys, &probe.cysd, &cysd_link, &probe.shell_name)
            {
                notes.push(n);
            }
        }
        // ★I3①(2026-08-25 4R) 잔존 백업본은 **기계 필드**(backups)로 상시 노출한다 — 문구는 UI 소유.
        Ok(CliInstallStatusReport {
            platform_supported: true,
            installed: matches!(state, CliLinkState::Ours | CliLinkState::Partial),
            state: match state {
                CliLinkState::Absent => "absent",
                CliLinkState::Ours => "ours",
                CliLinkState::Partial => "partial",
                CliLinkState::Foreign => "foreign",
            }
            .to_string(),
            cys_link,
            cysd_link,
            notes,
            backups: observe_leftover_backups(target_dir, &["cys", "cysd"]),
        })
    }
}

/// 업데이트 재시작 후 자동복귀 마커 경로 — install_update(재시작 직전)가 쓰고, 재시작된 cys-app
/// setup이 읽는다. 두 프로세스가 공유하는 ~/.cys 아래에 둔다.
fn pending_restore_path() -> std::path::PathBuf {
    cys::home_dir().join(".cys/.pending-restore")
}

/// (T1) 마지막으로 팩반영·복원을 완료한 앱 버전 스탬프 경로. 홈페이지 수동 설치(.app 번들만 교체·
/// 복귀 마커 없음)를 '버전변경'으로 감지하는 진실원 — 인앱 업데이트(마커)와 수동 설치(스탬프) 두
/// 경로 모두에서 재시작 후 팩반영·복원이 돌게 한다. pending_restore_path와 같은 ~/.cys 아래에 둔다.
fn last_app_version_path() -> std::path::PathBuf {
    cys::home_dir().join(".cys/.last-app-version")
}

/// ★(0.14.43 · J2) 업데이트 '시도 기록' 경로 — 인앱 업데이트가 설치기를 띄우기 **직전**에 쓰고, 다시 뜬 앱의
/// `update_attempt_report` 가 한 번 읽어 판정한다. 윈도우에서는 업데이터 플러그인이 설치기를 `ShellExecuteW` 로 띄운
/// 뒤 반환값을 버리고 `std::process::exit(0)` 하므로, 설치기가 막혀도(스마트 앱 컨트롤 등) 앱은 이미 종료돼 있고
/// `install_update` 의 그 아래 코드(검증·핸드오프)는 실행되지 않는다 — 이 파일이 '설치하려 했다'는 유일한 흔적이다.
/// pending_restore_path 와 같은 ~/.cys 아래에 둔다(두 프로세스 공유).
fn update_attempt_path() -> std::path::PathBuf {
    cys::home_dir().join(".cys/.update-attempt.json")
}

/// 시도 기록 파일의 내용 — `{"from": 설치 직전 버전, "to": 설치하려던 버전, "at": 유닉스 초}`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct UpdateAttempt {
    from: String,
    to: String,
    at: u64,
}

/// 기록 나이가 이 값(초) 미만이면 판정을 미룬다 — 설치기가 아직 도는 중일 수 있어 성급한 오보를 피한다.
const UPDATE_ATTEMPT_MIN_AGE_SECS: u64 = 90;

/// 재시작 뒤 1회 판정 결과 — 부작용 없는 순수 값(기록 파일 처리는 `update_attempt_report_at` 이 한다).
#[derive(Debug, PartialEq, Eq)]
enum AttemptVerdict {
    /// 기록 없음(또는 판독 실패로 지워졌다) — 침묵.
    None,
    /// 알릴 것이 없다 — 현재 버전 ≠ 기록의 from: 새 버전이 깔렸거나 그 사이 다른 버전을 손으로 깔았다.
    Moot,
    /// 현재 버전 == from 인데 기록이 너무 젊다 — 설치기가 아직 도는 중일 수 있다. `wait_secs` 뒤에 다시 본다.
    TooYoung { wait_secs: u64 },
    /// 현재 버전 == from 이고 충분히 지났다 — 업데이트가 설치되지 않았다.
    Failed { from: String, to: String, at: u64 },
}

/// ★(성찰 2회차 R2F-UI · A4 n1) 앱의 되돌리기 노브(`CYS_UPDATE_VERIFY` · `CYS_UPDATE_CHECKED_LAUNCH` · `CYS_DEPT_CREATE_STREAM`) 값 해석 **하나** — **앞뒤 공백을 걷은 값이 `0`** 이면 끈다(데몬의 다른 노브와 같은 규칙).
/// 종전은 정확히 `"0"` 만 꺼서, 윈도우 cmd 의 `set X=0 && …` 가 값 끝에 붙이는 공백(`"0 "`)이면 되돌리기 손잡이가 듣지 않았다. 셋은 모두 이 함수의 부정이다(검체가 셋의 본문을 같은 식으로 묶는다).
fn knob_turned_off(v: Option<&str>) -> bool {
    v.map(str::trim) == Some("0")
}

/// `CYS_UPDATE_VERIFY` 해석(되돌리기 노브) — 앞뒤 공백을 걷은 값이 `"0"` 이면 끈다(그 밖의 값·빈 값·미설정은 켬 — `knob_turned_off`). 끄면 `install_update` 는
/// 시도 기록을 쓰지 않고 `update_attempt_report` 는 늘 null 을 돌려준다(이 기능이 없던 때와 같은 거동).
fn update_verify_from_env(v: Option<&str>) -> bool {
    !knob_turned_off(v)
}

/// ★(0.14.43 · WU) `CYS_UPDATE_CHECKED_LAUNCH` 해석(되돌리기 노브) — 앞뒤 공백을 걷은 값이 `"0"` 이면 끈다(그 밖의 값·빈 값·미설정은 켬 — `knob_turned_off`). 끄면 윈도우 `install_update` 는
/// 종전 경로(업데이터 플러그인의 `download_and_install` 그대로 — 설치기를 띄운 뒤 반환값을 보지 않고 곧바로 종료)를 쓴다. 읽는 곳은
/// `install_update` 한 곳이다. 맥·리눅스는 이 노브를 보지 않는다(분기 자체가 컴파일되지 않는다).
#[cfg_attr(not(windows), allow(dead_code))]
fn update_checked_launch_from_env(v: Option<&str>) -> bool {
    !knob_turned_off(v)
}

/// ★(0.14.43 · WU) 설치기 실행 결과의 처리 정책(윈도우 `install_update` 분기가 쓴다 · 부작용 없는 순수 함수 — 시험은 맥에서도 돈다):
/// 띄웠으면(`Ok`) 아무것도 하지 않고 `Ok` 를 돌려주고(그 뒤의 종료는 호출부 몫이다), 막혔으면(`Err`) `on_failed`(임시 설치 파일 정리·시도 기록 삭제)만
/// 한 번 하고 `installer_launch_failed:<코드>:<반환값>` 오류 문자열을 돌려준다. **어느 쪽도 여기서 프로세스를 끝내지 않는다.**
#[cfg_attr(not(windows), allow(dead_code))]
fn settle_launch(launched: Result<(), cys::update_launch::LaunchError>, on_failed: impl FnOnce()) -> Result<(), String> {
    match launched {
        Ok(()) => Ok(()),
        Err(e) => {
            on_failed();
            Err(e.to_string())
        }
    }
}

/// 시도 기록 판정 — 부작용 없는 순수 함수(검체 대상). `now - at` 은 `saturating_sub` 라 시계가 거꾸로 간 기록(at > now)은
/// 나이 0 으로 본다(→ TooYoung). 판독 실패는 호출부(`read_update_attempt_at`)가 기록을 지우고 `None` 으로 접는다.
fn decide_update_attempt(attempt: Option<&UpdateAttempt>, current: &str, now: u64) -> AttemptVerdict {
    let Some(a) = attempt else {
        return AttemptVerdict::None;
    };
    if current != a.from {
        return AttemptVerdict::Moot;
    }
    let age = now.saturating_sub(a.at);
    if age < UPDATE_ATTEMPT_MIN_AGE_SECS {
        return AttemptVerdict::TooYoung {
            wait_secs: UPDATE_ATTEMPT_MIN_AGE_SECS - age,
        };
    }
    AttemptVerdict::Failed {
        from: a.from.clone(),
        to: a.to.clone(),
        at: a.at,
    }
}

fn unix_now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// 시도 기록 쓰기(최선 노력 — 호출부는 실패를 무시하고 설치를 계속한다. 이 기록이 업데이트를 막아서는 안 된다).
fn write_update_attempt_at(path: &std::path::Path, from: &str, to: &str, at: u64) -> std::io::Result<()> {
    let rec = UpdateAttempt {
        from: from.to_string(),
        to: to.to_string(),
        at,
    };
    let json = serde_json::to_string(&rec).map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
    std::fs::write(path, json)
}

/// ★(0.14.43 · R1F-UA · S3 minor 2) 설치기가 **뜬 직후** 시도 기록의 기준 시각(`at`)을 `now` 로 다시 쓴다 — 최선 노력(실패는 무시한다: 이 기록이 설치를 막아서는 안 된다).
/// 처음 기록은 **받기 전**에 찍힌다(`install_update`) — 느린 회선에서는 설치기가 뜰 때 판정 보류 창(`UPDATE_ATTEMPT_MIN_AGE_SECS` · 90초)이 이미 지나 있어, 설치기가 도는 동안
/// 사용자가 구 앱을 다시 열면(설치기가 첫 단계에서 GUI 를 끝내므로 "꺼졌네" 하고 다시 여는 경우) 설치가 진행 중인데도 "설치되지 않았습니다"가 뜬다.
/// 창의 기준을 '설치기가 뜬 시각'으로 옮긴다(`from`·`to` 는 처음 기록과 같은 값을 받는다). `verify_on` 이 꺼져 있으면(`CYS_UPDATE_VERIFY=0`) 아무것도 쓰지 않는다 —
/// 처음에도 쓰지 않았으니 이 노브가 기록을 되살려서는 안 된다.
#[cfg_attr(not(windows), allow(dead_code))]
fn restamp_update_attempt_at(verify_on: bool, path: &std::path::Path, from: &str, to: &str, now: u64) {
    if verify_on {
        let _ = write_update_attempt_at(path, from, to, now);
    }
}

/// 시도 기록 삭제(최선 노력 · 없어도 무해).
fn clear_update_attempt_at(path: &std::path::Path) {
    let _ = std::fs::remove_file(path);
}

/// 시도 기록 읽기 — 파일이 없으면 None. **내용이 깨졌으면**(깨진 JSON·필드 누락·UTF-8 아님) 기록을 지우고 None(침묵 — 읽지 못한
/// 기록으로 오보하지 않고, 같은 깨진 파일을 다음 기동에도 되풀이해 읽지 않는다). 내용이 아니라 **읽기 자체**가 일시적으로 실패하면
/// (다른 프로그램이 잠근 파일·권한) None 만 돌려주고 기록은 남긴다 — 멀쩡한 기록을 일시 오류 때문에 지우지 않고 다음 기동에 다시 본다.
fn read_update_attempt_at(path: &std::path::Path) -> Option<UpdateAttempt> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(e) if e.kind() == std::io::ErrorKind::InvalidData => {
            clear_update_attempt_at(path); // UTF-8 이 아니다 = 깨진 내용
            return None;
        }
        Err(_) => return None, // 일시적 읽기 오류 — 지우지 않는다
    };
    match serde_json::from_str::<UpdateAttempt>(&text) {
        Ok(a) => Some(a),
        Err(_) => {
            clear_update_attempt_at(path);
            None
        }
    }
}

/// 재시작 뒤 1회 보고(`update_attempt_report` 의 몸통 — 경로·시각·OS·SAC 조회를 인자로 받아 검체가 임시 디렉터리 위에서 돈다).
///  · None → null · Moot → 기록 삭제 후 null
///  · TooYoung → 기록 **유지** · `{"pending": true, "wait_secs": N}`
///  · Failed → 기록 **삭제**(1회만 알린다 — 재시도·반복 알림 없음) · `{"failed": true, "from", "to", "at", "os", "sac"}`
/// `sac`(스마트 앱 컨트롤 조회 — 윈도우에서는 `reg query` 1회)는 **Failed 일 때만** 부른다.
fn update_attempt_report_at(
    path: &std::path::Path,
    current: &str,
    now: u64,
    os: &str,
    sac: impl FnOnce() -> Option<&'static str>,
) -> Option<Value> {
    let attempt = read_update_attempt_at(path);
    match decide_update_attempt(attempt.as_ref(), current, now) {
        AttemptVerdict::None => None,
        AttemptVerdict::Moot => {
            clear_update_attempt_at(path);
            None
        }
        AttemptVerdict::TooYoung { wait_secs } => Some(json!({"pending": true, "wait_secs": wait_secs})),
        AttemptVerdict::Failed { from, to, at } => {
            let report = json!({"failed": true, "from": from, "to": to, "at": at, "os": os, "sac": sac()});
            clear_update_attempt_at(path);
            Some(report)
        }
    }
}

/// `reg query` 출력에서 스마트 앱 컨트롤 상태를 읽는다 — `VerifiedAndReputablePolicyState    REG_DWORD    0x1` 꼴의 줄을 찾아
/// `0x0` → "off" · `0x1` → "on" · `0x2` → "eval"(평가 모드) · 그 밖·줄 없음 → None. 값 이름은 대소문자를 가리지 않고 칸 사이의
/// 공백은 가변이다. 순수 함수(검체 대상 — 양쪽 OS 에서 컴파일된다).
#[cfg_attr(not(windows), allow(dead_code))]
fn parse_sac_state(reg_stdout: &str) -> Option<&'static str> {
    for line in reg_stdout.lines() {
        let mut cols = line.split_whitespace();
        let (Some(name), Some(kind), Some(value)) = (cols.next(), cols.next(), cols.next()) else {
            continue;
        };
        if !name.eq_ignore_ascii_case("VerifiedAndReputablePolicyState") || !kind.eq_ignore_ascii_case("REG_DWORD") {
            continue;
        }
        let hex = value.strip_prefix("0x").or_else(|| value.strip_prefix("0X"))?;
        return match u32::from_str_radix(hex, 16).ok()? {
            0 => Some("off"),
            1 => Some("on"),
            2 => Some("eval"),
            _ => None,
        };
    }
    None
}

/// 이 PC 의 Windows 스마트 앱 컨트롤 상태 — "on" | "off" | "eval" | None(판정 불가·윈도우 아님). 읽기 전용 · 최선 노력.
/// 플랫폼 갈라짐은 **본문 안**에 둔다(`bundle_integrity` 와 같은 형태 — 최상위 cfg 로 아이템을 지우지 않는다).
/// `reg.exe` 는 콘솔 창이 번쩍이지 않게 `no_console` 을 건다. 실패·비 0 종료는 None(침묵 — 모르면 말하지 않는다).
fn smart_app_control_state() -> Option<&'static str> {
    #[cfg(windows)]
    {
        let reg = std::env::var_os("SystemRoot")
            .map(|r| std::path::PathBuf::from(r).join("System32").join("reg.exe"))
            .unwrap_or_else(|| std::path::PathBuf::from("reg.exe"));
        let mut cmd = std::process::Command::new(reg);
        cmd.args([
            "query",
            r"HKLM\SYSTEM\CurrentControlSet\Control\CI\Policy",
            "/v",
            "VerifiedAndReputablePolicyState",
        ]);
        no_console(&mut cmd);
        let out = cmd.output().ok()?;
        if !out.status.success() {
            return None;
        }
        return parse_sac_state(&String::from_utf8_lossy(&out.stdout));
    }
    #[allow(unreachable_code)]
    None
}

/// ★(0.14.43 · J2) 재시작 뒤 1회 판정 pull — 기동 때 UI 가 부른다(emit 이 listen 등록 전에 유실되는 것을 pull 로 회수하는
/// 저장소 관례). 응답: null(알릴 것 없음) · `{"pending": true, "wait_secs": N}`(설치기가 아직 도는 중일 수 있다 — 기록 유지)
/// · `{"failed": true, "from", "to", "at", "os", "sac"}`(설치되지 않았다 — 기록은 이 호출이 지웠다: 1회만 알린다).
/// `CYS_UPDATE_VERIFY=0` 이면 늘 null. 판독·조회 실패는 전부 null — 이 기능 때문에 부팅이나 업데이트가 막히지 않는다.
#[tauri::command]
async fn update_attempt_report() -> Option<Value> {
    if !update_verify_from_env(cys::env_compat("CYS_UPDATE_VERIFY").as_deref()) {
        return None;
    }
    tokio::task::spawn_blocking(|| {
        update_attempt_report_at(
            &update_attempt_path(),
            env!("CARGO_PKG_VERSION"),
            unix_now_secs(),
            std::env::consts::OS,
            smart_app_control_state,
        )
    })
    .await
    .ok()
    .flatten()
}

/// ★(0.14.43 · J2) 이 PC 의 스마트 앱 컨트롤 상태 pull — 패치 설치 확인 창이 열리기 전에 UI 가 부른다. "on" | "off" | "eval" | null.
/// 윈도우가 아니면 프로세스를 띄우지 않고 곧바로 null. 읽기 전용 · 실패는 null.
#[tauri::command]
async fn smart_app_control() -> Option<String> {
    tokio::task::spawn_blocking(smart_app_control_state)
        .await
        .ok()
        .flatten()
        .map(str::to_string)
}

/// ★(0.14.43 · R1F-UA) 윈도우 `install_update` 가 '확인 실행'(설치기를 띄운 결과를 보고, 막혔으면 앱을 닫지 않고 알린다 — `CYS_UPDATE_CHECKED_LAUNCH`)을 쓰는지의 순수 판정.
/// 그 노브는 윈도우만 본다(맥·리눅스는 분기 자체가 컴파일되지 않는다) — 그 밖 OS 는 늘 `true`(기본값). 노브 값의 해석은 `update_checked_launch_from_env` 하나다.
fn update_checked_launch_enabled_for(is_windows: bool, v: Option<&str>) -> bool {
    !is_windows || update_checked_launch_from_env(v)
}

/// ★(0.14.43 · R1F-UA) 확인 실행이 켜져 있는지 pull — 패치 설치 확인 창이 스마트 앱 컨트롤 안내 문단의 판을 고르려고 UI 가 부른다(스마트 앱 컨트롤이 **켜짐**일 때만 부른다 — 윈도우뿐).
/// 꺼져 있으면(`CYS_UPDATE_CHECKED_LAUNCH=0`) 막혀도 앱이 알림 없이 닫히므로 문단이 그 사실을 말한다. 읽기 전용 · 노브를 읽는 식은 `install_update` 의 윈도우 분기와 같다.
/// 등록은 `smart_app_control` 과 같다 — `generate_handler!` 한 곳(별도 권한·capability 항목 없음: 앱 자체 명령은 `capabilities/default.json` 에 적지 않고 `tauri_build::build()` 기본값으로 열린다).
#[tauri::command]
async fn update_checked_launch_enabled() -> bool {
    update_checked_launch_enabled_for(cfg!(windows), cys::env_compat("CYS_UPDATE_CHECKED_LAUNCH").as_deref())
}

/// GUI 온보딩 완료 마커 — "이 GUI가 이 바이너리 버전에서 온보딩(팩+hook(+win: schtasks))을
/// **성공** 완료했는가". writer는 GUI 온보딩 성공 경로 단 하나다 — CLI autostart·잔존 schtasks·
/// ONLOGON 등 어떤 순서로 cysd가 먼저 돌아도 이 마커를 선점할 수 없다(0.12.52 cys-neo 회귀 시정:
/// 팩 마커(.pack-version) 기반 게이트를 CLI-선행 cysd 스윕이 선점 → ~/.claude hook 영구 미설치 →
/// "너는 마스터다" 부트스트랩 무력화). ★.pack-version(팩 최신 여부·install 계층 writer)·
/// .last-app-version(복원 필요 여부·L2 writer)과 질문·작성자가 전부 다르다 — 통합 금지:
/// .last-app-version은 --no-install-hook 경로(Apply)가 전진시키므로 "스탬프 있음=hook 있음"이 거짓.
fn gui_onboarded_path() -> std::path::PathBuf {
    cys::home_dir().join(".cys/.gui-onboarded")
}

/// GUI 온보딩 실행 여부 — 부작용 없는 순수 판정(단위테스트 대상). 마커 내용이 현재 바이너리 버전과 정확히
/// 일치하고 **온보딩의 결과(각성 훅)가 실제로 있을 때만** 스킵. 부재·불일치·읽기 실패·훅 부재·판정 불가 = 실행
/// 대상(fail-open — 치유 방향). 판정 불가(W-4-a)를 실제로 몇 번 돌릴지는 `plan_gui_onboard` 가 정한다(W-4-b).
/// ★W-3-a(2026-09-11 · reviewer-codex R3-B1): 마커는 '온보딩이 한 번 성공했다'는 기록일 뿐 지금 훅이 있다는
/// 증거가 아니다. 완전 초기화와 늦게 끝난 온보딩이 어떤 순서로 겹쳐도 — 초기화 뒤에 마커가 다시 써지거나,
/// 초기화가 목록을 뽑은 뒤 마커가 생겨 격리를 피하거나 — 남는 것은 '마커는 맞고 훅은 없는' 상태이고, 그 상태는
/// 다음 기동에 온보딩을 다시 돌려 스스로 치유된다. 쓰는 순서를 락 없이 맞추려던 래치(W-2 A4)는 경쟁이 남아
/// 버렸다 — 경쟁을 이기려 하지 않고 결과를 무해하게 만든다. 이 기능과 무관하게 이미 있던 '훅만 사후 유실
/// (마커 무결)' 상태도 같은 길로 치유된다(종전엔 doctor --fix·버전 전이에 미뤘다).
/// ★0.15.0 M11 마(묘비 인지 · 설계 §6-11 마 "앱 온보딩 조건"): 이 조건이 보는 것은 각성 훅(`AWAKENING_HOOKS` —
/// session-start.sh·role-bootstrap.sh)뿐이고 둘 다 생명줄이라 묘비(장부에 기록된 삭제·해제)가 결코 적용되지 않는다
/// — 그러므로 묘비 때문에 온보딩이 매 실행 반복되거나 건너뛰어지는 경로는 구조로 없다(`pack.rs`
/// `m11_awakening_hooks_are_lifelines` 가 고정).
fn needs_gui_onboard(marker: Option<&str>, current_version: &str, presence: &HookPresence) -> bool {
    *presence != HookPresence::Installed || marker.map(str::trim) != Some(current_version)
}

/// ★W-4-a(2026-09-11 · reviewer-codex R4-M1): 각성 훅 관측 3상태 — 대상 settings 하나에도, 한 기동의 집계에도 쓴다.
///  · `Installed` — 등재가 있다(command 축 · `hook_registered_in`).
///  · `Missing` — 등재가 없고 온보딩이 **고칠 수 있다**(파일·등재 부재 · 팩 훅 스크립트 부재).
///  · `Undeterminable(사유)` — init-pack 의 병합기(`cys::pack::merge_desired_hooks`)가 **계약상 거부하는** 대상(손상 JSON·
///    읽기 불가·등재 없는 symlink·형식 불일치)이라 온보딩을 몇 번 돌려도 상태가 바뀌지 않는다. 22b59ff 는 이것을 '없음'으로
///    보고 매 GUI 실행마다 온보딩을 돌렸다(R4-M1). ★절대 `Installed` 로 뭉개지 않는다 — 모든 오류를 '설치됨'으로 보면 훅 없는
///    영구 반쪽(R3-B1)이 조용히 돌아온다. 대신 시도 횟수를 제한하고(W-4-b) 상한에서 어느 파일이 왜 문제인지 보인다(W-4-c).
#[derive(Debug, Clone, PartialEq, Eq)]
enum HookPresence {
    Installed,
    Missing,
    Undeterminable(String),
}

/// 대상 settings 하나의 3상태 — `merge_desired_hooks` 가 거부하는 조건을 **같은 순서**로 본다(symlink → 읽기 → 파싱 →
/// 루트 형식 → 추가할 자리의 형식). 등재가 이미 있으면 symlink 를 따라 읽었어도 `Installed` 다(Claude Code 는 링크를 따라
/// 읽는다 — 병합기가 거부하는 것은 쓰기뿐이다). 빈 파일·파일 부재는 병합기가 새로 쓰므로 `Missing`.
fn classify_hook_settings(settings: &std::path::Path, pack: &std::path::Path) -> HookPresence {
    let is_link = std::fs::symlink_metadata(settings)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false);
    let root: serde_json::Value = match std::fs::read_to_string(settings) {
        Ok(s) if s.trim().is_empty() => json!({}),
        Ok(s) => match serde_json::from_str(&s) {
            Ok(v) => v,
            Err(e) => return HookPresence::Undeterminable(format!("JSON 형식이 깨져 있습니다({e})")),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && !is_link => return HookPresence::Missing,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return HookPresence::Undeterminable("가리키는 파일이 없는 링크(심볼릭 링크)입니다".into())
        }
        Err(e) => return HookPresence::Undeterminable(format!("파일을 읽을 수 없습니다({e})")),
    };
    let unregistered: Vec<&cys::pack::DesiredHook> = cys::pack::AWAKENING_HOOKS
        .iter()
        .filter(|h| !cys::pack::hook_registered_in(&root, h.event, &cys::pack::hook_command_for(pack, h.script)))
        .collect();
    if unregistered.is_empty() {
        return HookPresence::Installed;
    }
    if is_link {
        return HookPresence::Undeterminable("다른 파일을 가리키는 링크(심볼릭 링크)라 cys 가 고쳐 쓰지 않습니다".into());
    }
    let Some(obj) = root.as_object() else {
        return HookPresence::Undeterminable("맨 바깥이 JSON 객체({ … })가 아닙니다".into());
    };
    if let Some(hooks) = obj.get("hooks") {
        if !hooks.is_object() {
            return HookPresence::Undeterminable("\"hooks\" 항목이 JSON 객체가 아닙니다".into());
        }
        if let Some(h) = unregistered.iter().find(|h| hooks.get(h.event).is_some_and(|v| !v.is_array())) {
            return HookPresence::Undeterminable(format!("\"hooks.{}\" 항목이 배열이 아닙니다", h.event));
        }
    }
    HookPresence::Missing
}

/// 한 기동의 관측 — 팩 훅 스크립트 실재 + 대상 settings 별 3상태(W-4-a). 부서 팩은 대상이 없다(= `Installed`).
#[derive(Debug, Clone, PartialEq, Eq)]
struct HookObservation {
    scripts_missing: bool,
    targets: Vec<(std::path::PathBuf, HookPresence)>,
}

impl HookObservation {
    /// 집계 3상태. 고칠 수 있는 부재(훅 스크립트·등재 누락)가 하나라도 있으면 `Missing` — 이번 온보딩이 그것을 고치므로
    /// 시도 상한에 세지 않는다(판정 불가 프로필 하나 때문에 다른 프로필의 복구까지 멈추면 그 프로필이 조용한 영구 반쪽이
    /// 된다). 고칠 것이 없고 판정 불가만 남으면 `Undeterminable`, 아무것도 없으면 `Installed`.
    fn presence(&self) -> HookPresence {
        if self.scripts_missing || self.targets.iter().any(|(_, s)| *s == HookPresence::Missing) {
            return HookPresence::Missing;
        }
        match self.undeterminable_reason() {
            Some(why) => HookPresence::Undeterminable(why),
            None => HookPresence::Installed,
        }
    }

    /// 판정 불가 대상 전부의 `<경로> — <사유>` — 시도 기록의 '같은 상태' 열쇠이자 상한 안내의 본문.
    fn undeterminable_reason(&self) -> Option<String> {
        let parts: Vec<String> = self
            .targets
            .iter()
            .filter_map(|(p, s)| match s {
                HookPresence::Undeterminable(why) => Some(format!("{} — {why}", p.display())),
                _ => None,
            })
            .collect();
        (!parts.is_empty()).then(|| parts.join(" · "))
    }
}

/// ★W-3-a: GUI 온보딩의 결과가 **실제로 있는가** — `cys init-pack`(src/bin/cys.rs run_init_pack)이 등록하는
/// 것과 같은 대상·명령·집합을 본다: 홈 직하 개인 Claude 프로필(`~/.claude`·`~/.claude-*`) settings.json 전부
/// (프로필이 하나도 없으면 init-pack 이 만드는 `~/.claude/settings.json`)에 각성 훅(`cys::pack::AWAKENING_HOOKS`)이
/// 이 팩을 가리키는 명령 그대로 등재돼 있고, 그 훅 스크립트 파일이 팩에 있어야 '설치됨'이다. 부서 팩은 init-pack 이
/// 개인 프로필에 훅을 쓰지 않으므로 판정 대상이 아니다(설치됨으로 본다).
/// 등재는 command 축만 본다(`hook_registered_in` — `cys doctor`·부트 경고와 같은 관측 술어): timeout 만 달라진
/// 설치를 '없음'으로 보면 매 기동 온보딩이 돈다.
/// 비용(부팅마다 1회): 홈 디렉터리 목록 1회 + 프로필마다 lstat 1회·작은 JSON 읽기 + 훅 스크립트 stat 2회.
/// ★W-4-a: 결과는 '있다/없다'가 아니라 3상태 관측(`HookObservation` · 대상별 분류 = `classify_hook_settings`)이다.
fn observe_gui_hooks_under(home: &std::path::Path, pack: &std::path::Path) -> HookObservation {
    if cys::pack::dept_scope_of(pack).is_some() {
        return HookObservation { scripts_missing: false, targets: Vec::new() };
    }
    let scripts_missing = !cys::pack::AWAKENING_HOOKS
        .iter()
        .all(|h| pack.join("hooks").join(h.script).is_file());
    let mut targets: Vec<std::path::PathBuf> = cys::pack::personal_profile_dirs_under(home)
        .into_iter()
        .map(|d| d.join("settings.json"))
        .collect();
    if targets.is_empty() {
        targets.push(home.join(".claude/settings.json"));
    }
    let targets = targets
        .into_iter()
        .map(|settings| {
            let state = classify_hook_settings(&settings, pack);
            (settings, state)
        })
        .collect();
    HookObservation { scripts_missing, targets }
}

fn observe_gui_hooks() -> HookObservation {
    observe_gui_hooks_under(&cys::home_dir(), &cys::pack::pack_dir())
}

/// ★W-4-b: 판정 불가(`Undeterminable`)일 때 온보딩을 실제로 돌리는 상한 — 같은 앱 버전·같은 사유가 이어지는 동안.
/// N=2 근거: ① 판정 불가 대상은 온보딩의 병합기가 계약상 거부하므로 재시도가 고칠 수 있는 것은 **일시 조건**뿐이다
/// (다른 프로그램이 그 파일을 막 다시 쓰는 순간 반쪽을 읽음·잠깐의 권한 문제) — 그런 조건은 다음 실행 한 번이면
/// 드러난다 ② 시도마다 init-pack 전체(팩 반영 + 훅 등록 · Windows 는 자동 시작 등록까지)가 돌아 앱이 늦게 뜬다 —
/// 고칠 수 없는 시도는 사용자가 치르는 비용일 뿐이다 ③ 상한에서 안내가 뜬다(W-4-c) — 2 면 두 번째 실행에 원인과
/// 처방을 본다(3 이면 이유 모르는 느린 실행을 한 번 더 겪는다).
const GUI_ONBOARD_MAX_UNDETERMINABLE_ATTEMPTS: u32 = 2;

/// 한 기동의 온보딩 계획(W-4-b).
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GuiOnboardPlan {
    /// 할 일 없음 — 훅 있음 + 현재 버전 마커.
    Skip,
    /// 온보딩 — 신선·업그레이드·고칠 수 있는 부재(종전 그대로 · 상한 없음).
    Run,
    /// 판정 불가 상태의 n번째 시도(n ≤ 상한) — 실제로 돌기 **직전에** 기록한다(도중에 죽어도 센다).
    RunCounted(u32),
    /// 상한 도달 — 더 시도하지 않는다. ★`Installed` 로 치는 것이 아니다: 마커를 쓰지 않고, 매 기동 다시 관측하고,
    /// 안내를 띄운다. 파일이 고쳐지면(사유가 바뀌거나 판정 불가가 사라지면) 기록이 초기화돼 다시 시도한다.
    /// ★W-5: 시도 기록을 읽거나 남길 수 없을 때도 이것이다 — 몇 번 시도했는지 기억할 수 없으면 반복하지 않는다.
    Capped,
}

/// 순수 판정 — `needs` 는 `needs_gui_onboard`, `prior_attempts` 는 같은 버전·같은 사유로 이미 한 시도 수.
fn plan_gui_onboard(needs: bool, presence: &HookPresence, prior_attempts: u32) -> GuiOnboardPlan {
    if !needs {
        return GuiOnboardPlan::Skip;
    }
    match presence {
        HookPresence::Undeterminable(_) if prior_attempts >= GUI_ONBOARD_MAX_UNDETERMINABLE_ATTEMPTS => {
            GuiOnboardPlan::Capped
        }
        HookPresence::Undeterminable(_) => GuiOnboardPlan::RunCounted(prior_attempts + 1),
        _ => GuiOnboardPlan::Run,
    }
}

/// ★W-4-b: 판정 불가 시도 기록 — 마커(`.gui-onboarded`) 옆 별도 파일 `{"version","reason","attempts"}`. 마커는 '성공'만
/// 기록하므로(질문이 다르다) 섞지 않는다. writer 는 setup 의 `record_gui_onboard_attempt` 하나다. 완전 초기화 인벤토리
/// (src/factory_reset.rs CYS_BASE_EXACT)에 마커와 나란히 올라 있다 — 미등록 파일은 초기화가 '오너 파일'로 보존한다.
fn gui_onboard_attempts_path() -> std::path::PathBuf {
    cys::home_dir().join(".cys/.gui-onboard-attempts")
}

/// 기록된 시도 수 — **같은 앱 버전·같은 사유**일 때만 이어 센다. 버전이 바뀌면(새 온보딩 코드·새 팩) 또는 사유가 바뀌면
/// (파일이 달라졌다) 0 — 상태가 바뀌면 초기화. 기록 부재·손상 내용도 0 — 이번 시도 직전에 새 기록으로 덮으므로 상한은 여전히
/// 걸린다(덮지 못하면 그 기동은 `Capped` — W-5-a). 읽기 자체가 실패한 기록은 여기 오지 않는다(W-5-c · `gui_onboard_plan_under`).
fn prior_gui_onboard_attempts(record: Option<&str>, version: &str, reason: &str) -> u32 {
    let Some(v) = record.and_then(|s| serde_json::from_str::<Value>(s).ok()) else {
        return 0;
    };
    if v["version"].as_str() != Some(version) || v["reason"].as_str() != Some(reason) {
        return 0;
    }
    v["attempts"].as_u64().map_or(0, |n| u32::try_from(n).unwrap_or(u32::MAX))
}

/// 한 기동의 계획(읽기만 — 기록 갱신은 실제 시도 직전의 `record_gui_onboard_attempt`). 반환 = (계획, 시도 기록을 기억할 수 없는 사유).
/// ★W-5-b/c: 기록은 판정 불가일 때만 읽는다. **부재**는 신선 기계·첫 판정 불가의 정상 상태라 0 부터 센다. 그 밖의 읽기 실패는
/// 몇 번 시도했는지 모른다는 뜻이다 — 0 으로 읽으면 매 기동이 첫 시도가 되어 상한이 오지 않는다(de6ef66 의 `.ok()`). 기억할 수
/// 없으면 반복하지 않는다: `Capped` + 사유(상한 안내에 실린다). `Installed` 로 치는 것이 아니다.
fn gui_onboard_plan_under(
    seen: &HookObservation,
    marker: Option<&str>,
    attempts_path: &std::path::Path,
    version: &str,
) -> (GuiOnboardPlan, Option<String>) {
    let presence = seen.presence();
    let prior = match &presence {
        HookPresence::Undeterminable(why) => match std::fs::read_to_string(attempts_path) {
            Ok(record) => prior_gui_onboard_attempts(Some(&record), version, why),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => 0,
            Err(e) => {
                eprintln!("[cys-app] onboarding attempts record unreadable — 이번 기동은 시도하지 않는다: {e}");
                return (
                    GuiOnboardPlan::Capped,
                    Some(format!("시도 기록을 읽을 수 없어({} — {e})", attempts_path.display())),
                );
            }
        },
        _ => 0,
    };
    (plan_gui_onboard(needs_gui_onboard(marker, version, &presence), &presence, prior), None)
}

/// 시도 기록 갱신 — 판정 불가 대상이 없으면 지운다(상태가 바뀌었다 = 초기화) · `RunCounted(n)` 이면 n 을 쓴다. 반환 = 이 기동이
/// 실제로 따를 (계획, 시도 기록을 기억할 수 없는 사유) — 들어온 그대로, 또는 아래 W-5-a.
/// ★W-5-a(R5-M1): `RunCounted(n)` 을 남기지 못하면 그 기동은 `Capped`(시도 안 함) + 사유다. 상한은 이 기록에만 기대므로, 남기지
/// 못한 채 시도하면 다음 기동이 또 첫 시도로 읽어 상한이 영영 오지 않는다(de6ef66: 5기동 5시도·안내 0). 기억할 수 없으면 반복하지
/// 않는다 — `Installed` 로 치는 것이 아니다(마커 미기록 · 매 기동 재관측 · 안내). 부모 폴더 부재는 실패가 아니다(W-5-b — 팩이
/// ~/.cys 밖이면 신선 기계에 ~/.cys 가 아직 없다): 만들고 쓴다.
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
fn record_gui_onboard_attempt(
    attempts_path: &std::path::Path,
    version: &str,
    seen: &HookObservation,
    plan: GuiOnboardPlan,
    unrecorded: Option<String>,
) -> (GuiOnboardPlan, Option<String>) {
    match (seen.undeterminable_reason(), plan) {
        (None, _) => {
            let _ = std::fs::remove_file(attempts_path);
        }
        (Some(why), GuiOnboardPlan::RunCounted(n)) => {
            let body = json!({"version": version, "reason": why, "attempts": n}).to_string();
            let written = attempts_path
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::write(attempts_path, body));
            if let Err(e) = written {
                eprintln!("[cys-app] onboarding attempts record write failed — 이번 기동은 시도하지 않는다: {e}");
                return (
                    GuiOnboardPlan::Capped,
                    Some(format!("시도 기록을 남길 수 없어({} — {e})", attempts_path.display())),
                );
            }
        }
        _ => {}
    }
    (plan, unrecorded)
}

/// ★W-4-c/d: 한 기동의 온보딩 결과 중 사용자에게 보여야 하는 것(순수 — 단위 테스트 대상). `(kind, 본문)`.
///  · "capped" — 판정 불가로 시도 상한에 닿았다(방금이 마지막 시도였거나 이미 상한 · 또는 시도 기록을 기억할 수 없어
///    멈췄다 — W-5 `unrecorded`). 어느 파일이 왜 문제인지·무엇을 하면 되는지. 상한인 동안 **매 기동** 띄운다(한 번 띄우고
///    조용해지면 그것이 조용한 영구 반쪽이다).
///  · "restored" — 온보딩을 마친 적이 있는데(마커 있음) 등재가 빠져 있던 settings 에 이번 기동이 훅을 다시 넣었다.
///    사용자가 손으로 지운 것을 되살렸을 수 있으므로 조용히 하지 않는다(영속 끄기는 이번 범위 밖 — 백로그).
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
fn gui_onboard_notices(
    plan: GuiOnboardPlan,
    before: &HookObservation,
    after: &HookObservation,
    had_marker: bool,
    unrecorded: Option<&str>,
) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    let at_cap = match plan {
        GuiOnboardPlan::Capped => true,
        GuiOnboardPlan::RunCounted(n) => n >= GUI_ONBOARD_MAX_UNDETERMINABLE_ATTEMPTS,
        _ => false,
    };
    if let (true, Some(why)) = (at_cap, after.undeterminable_reason()) {
        let message = match unrecorded {
            // ★W-5: 시도 기록을 기억할 수 없어 멈췄다 — 몇 번 시도했는지는 모르므로 적지 않고, 그 사실(`unrecorded`)을 적는다.
            Some(u) => format!(
                "Claude 설정 파일에 cys 연결 설정(훅)을 넣을 수 없는 상태인데 {u} 자동 복구를 반복하지 않고 멈췄습니다. \
                 문제 파일: {why}. 이 파일을 고치거나 지운 뒤 앱을 다시 여세요."
            ),
            None => format!(
                "Claude 설정 파일에 cys 연결 설정(훅)을 넣지 못해 자동 복구를 멈췄습니다({}번 시도). 문제 파일: {why}. \
                 이 파일을 고치거나 지운 뒤 앱을 다시 여세요.",
                GUI_ONBOARD_MAX_UNDETERMINABLE_ATTEMPTS
            ),
        };
        out.push(("capped", message));
    }
    if had_marker {
        let restored: Vec<String> = before
            .targets
            .iter()
            .filter(|(p, s)| {
                *s == HookPresence::Missing
                    && after.targets.iter().any(|(q, t)| q == p && *t == HookPresence::Installed)
            })
            .map(|(p, _)| p.display().to_string())
            .collect();
        if !restored.is_empty() {
            out.push((
                "restored",
                format!(
                    "Claude 설정 파일에 빠져 있던 cys 연결 설정(훅)을 다시 넣었습니다: {}. 직접 지우셨다면 앱을 열 때 다시 \
                     들어갑니다(끄는 설정은 아직 없습니다).",
                    restored.join(", ")
                ),
            ));
        }
    }
    out
}

/// ★W-4-c/d: 온보딩 안내 저장소 — 프런트는 부팅 뒤(재설치 안내창이 닫힌 뒤)에야 listen 을 걸어서, 그 전에 나간 emit 은
/// 유실된다(emit-before-listen — bundle-damaged 의 F3 격차와 같은 기제). 그래서 **먼저 여기 쌓고 emit** 하고, 프런트는
/// listen 을 건 **직후** `onboard_notices` 로 한 번 당긴다(같은 kind = 같은 토스트 id 라 둘 다 와도 한 줄).
static ONBOARD_NOTICES: Mutex<Vec<(&'static str, String)>> = Mutex::new(Vec::new());

#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
fn push_onboard_notice(app: &AppHandle, kind: &'static str, message: String) {
    if let Ok(mut v) = ONBOARD_NOTICES.lock() {
        v.retain(|(k, _)| *k != kind);
        v.push((kind, message.clone()));
    }
    let _ = app.emit("onboard-notice", json!({"kind": kind, "message": message}));
}

/// ★U15(0.14.41) 개발자 도구(CLT) 없는 맥 안내의 onboard-notice kind — 프런트 `showOnboardNotice` 가 **같은
/// 문자열**로 분기한다(배선 3자 핀 `devtools_notice_is_wired_backend_setup_and_frontend`).
///
/// 채널 선택: 재설치 채널(bundle-damaged)이 아니다 — 고장이 아니라 **환경 안내**다. 기존 onboard-notice 는
/// "먼저 쌓고 emit + 프런트 listen 직후 pull" 이라 emit-before-listen 유실이 구조적으로 없다(봉인 자가진단의
/// pull 백스톱과 같은 틀 · 반박 D-3: 데몬이 UI 보다 먼저 뜨는 cysd 에 두면 1회성 알림이 유실된다).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const DEVTOOLS_NOTICE_KIND: &str = "devtools-missing";

/// 버전당 1회 스로틀 마커 — `~/.cys/state/devtools-notice-<version>`(봉인 자가진단 마커와 같은 자리·같은 규약:
/// 업데이트되면 새 번들이므로 다시 본다).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn devtools_notice_marker() -> std::path::PathBuf {
    cys::home_dir()
        .join(".cys/state")
        .join(format!("devtools-notice-{}", env!("CARGO_PKG_VERSION")))
}

/// 안내를 낼 차례인가(순수 — 회귀 핀 대상). macOS 이고 이 버전에서 아직 알리지 않았고 CLT 도구가 빠졌을 때만
/// 안내문. 문구는 lib 정본(`macos_devtools::devtools_missing_notice`) 그대로다(사본 금지).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn devtools_notice_due(
    os: &str,
    already_shown: bool,
    python_present: bool,
    git_present: bool,
) -> Option<String> {
    if os != "macos" || already_shown {
        return None;
    }
    cys::macos_devtools::devtools_missing_notice(python_present, git_present)
}

/// setup(macOS 블록)에서 부른다 — 판정은 파일 stat 몇 번(셔임 실행 0)이라 부트 무차단이다. 마커 쓰기는
/// best-effort(실패해도 다음 기동에 한 번 더 알릴 뿐 — 무해). 에이전트 큐(`cys send`)로는 보내지 않는다(①폭주 무관).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn maybe_push_devtools_notice(handle: &AppHandle) {
    let marker = devtools_notice_marker();
    // ★S1 버그2(오너 2026-11-22): '있음' = CLT 에 있거나 **좌석이 받는 대역이 내준다**(lib `seat_tool_present`).
    //   대역이 도는 맥의 좌석에서는 python3·git 이 앱에 든 것으로 풀리고 설치 창이 뜨지 않는다 — 그 맥에 이
    //   안내를 내면 거짓이다. 대역이 없는 번들(개발 빌드·손상)은 CLT 판정과 같아 종전 안내가 그대로 나간다.
    //   exe 를 못 구하면 빈 경로 = 번들 없음 = CLT 판정만(종전 동작).
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|e| cys::macos_devtools::canonicalized_exe_parent(&e))
        .unwrap_or_default();
    let Some(msg) = devtools_notice_due(
        std::env::consts::OS,
        marker.exists(),
        cys::macos_devtools::seat_tool_present(&exe_dir, "python3"),
        cys::macos_devtools::seat_tool_present(&exe_dir, "git"),
    ) else {
        return;
    };
    push_onboard_notice(handle, DEVTOOLS_NOTICE_KIND, msg);
    if let Some(dir) = marker.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(&marker, "shown");
}

/// 프런트 pull — 이번 기동에 쌓인 온보딩 안내(없으면 빈 목록).
#[tauri::command]
fn onboard_notices() -> Vec<Value> {
    ONBOARD_NOTICES
        .lock()
        .map(|v| v.iter().map(|(k, m)| json!({"kind": k, "message": m})).collect())
        .unwrap_or_default()
}

/// ★(0.14.41 · U14) macOS 폴더 접근 경고 저장소 — 온보딩 안내(ONBOARD_NOTICES)와 **같은 기제**를
/// 같은 이유로 쓴다. 평소 재시작에서 백엔드 점검(`nudge_folder_permissions`)은 daemon-ready 직후
/// 수 ms 안에 끝나고, 프런트는 await 사슬을 한참 지나서야 `perm-warning` 을 listen 한다 — 맨 emit 은
/// 그 사이에 사라졌다(emit-before-listen · phase1 U14 반박 §1-2). 그래서 **먼저 쌓고 emit** 하고,
/// 프런트는 listen 직후 `perm_warnings` 로 한 번 당긴다(같은 폴더 = 같은 토스트 id 라 둘 다 와도 한 장).
/// 폴더당 1건(중복 제거) — 기동 1회 점검이라 커질 수 없다.
/// ⚠ 기존 `onboard-notice` 경로에 태우지 않는다: 그 프런트 처리기는 capped/restored 두 kind 만
/// 그리고 나머지를 버린다(반박 U18 R6 — 태우면 경고가 0건이 된다).
static PERM_WARNINGS: Mutex<Vec<String>> = Mutex::new(Vec::new());

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn push_perm_warning(app: &AppHandle, folder: &str) {
    if let Ok(mut v) = PERM_WARNINGS.lock() {
        stash_perm_warning(&mut v, folder);
    }
    let _ = app.emit("perm-warning", json!({"folder": folder}));
}

/// 폴더당 1건 — 같은 폴더는 최신 1건으로 바꿔 넣는다(순수 · 테스트 핀).
fn stash_perm_warning(v: &mut Vec<String>, folder: &str) {
    v.retain(|f| f != folder);
    v.push(folder.to_string());
}

/// 프런트 pull — 이번 기동에 쌓인 폴더 접근 경고(비-macOS 는 항상 빈 목록).
#[tauri::command]
fn perm_warnings() -> Vec<Value> {
    PERM_WARNINGS.lock().map(|v| perm_warnings_from(&v)).unwrap_or_default()
}

/// `perm_warnings()` 의 pull 본체(순수) — 저장소 내용을 `[{folder}]` 모양으로 옮긴다.
/// 리뷰1 m1: `perm_warnings()` 자체는 락 해제만 하고 이 함수에 위임한다 — U14 R5(유실 방지)의
/// 핵심인 "저장된 경고가 실제로 나온다"를 여기서 직접 잰다(예전엔 `take(0)` 뮤테이션이
/// cys-app 138/138·permwiring 9/9 를 모두 통과했다 — 무검체).
fn perm_warnings_from(v: &[String]) -> Vec<Value> {
    v.iter().map(|f| json!({"folder": f})).collect()
}

/// ★(0.14.41 · U14) 시스템 설정 화면 고정 URL 표(순수 · 모든 OS 컴파일). UI 는 target 이름만 넘기고
/// URL 을 만들 수 없다 — 기존 `open_url` 화이트리스트(https 전용)와 별개의 닫힌 목록이다.
/// 전체 디스크 접근 앵커는 넣지 않는다: 이 기계의 설정 확장에서 문자열이 확인되지 않았고(조사 §2-3),
/// 자율 에이전트 앱에 권할 권한도 아니다(반박 D2 — 매뉴얼의 최후 수단으로만).
fn privacy_settings_url(target: &str) -> Option<&'static str> {
    match target {
        "files" => Some("x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders"),
        "login" => Some("x-apple.systempreferences:com.apple.LoginItems-Settings.extension"),
        _ => None,
    }
}

/// 시스템 설정의 해당 화면을 연다(macOS 전용 — 그 밖은 Err). `/usr/bin/open` 절대경로(PATH 무의존)
/// · 클릭 1회 = 실행 1회 · 자식은 별도 스레드가 거둔다(좀비 0).
#[tauri::command]
fn open_privacy_settings(target: String) -> Result<(), String> {
    let url = privacy_settings_url(&target).ok_or_else(|| format!("unknown target: {target}"))?;
    #[cfg(target_os = "macos")]
    let r: Result<(), String> = std::process::Command::new("/usr/bin/open")
        .arg(url)
        .spawn()
        .map(|mut child| {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        })
        .map_err(|e| e.to_string());
    #[cfg(not(target_os = "macos"))]
    let r: Result<(), String> = {
        let _ = url;
        Err("macOS 전용".to_string())
    };
    r
}

/// ★재설치 감지 마커 — "이 사용자 데이터를 마지막으로 본 **설치본**이 무엇인가". 앱 번들을 지웠다
/// 다시 깔면 번들이 새로 생성돼 이 스탬프가 달라진다. `.gui-onboarded`(버전 질문)·`.last-app-version`
/// (복원 필요 질문)과 **질문도 작성자도 다르다 — 통합 금지**(위 마커들의 분리 교리와 동일 계열).
/// 이 파일의 writer 는 아래 `fresh_start_ack` 단 하나다(사용자가 선택을 마친 순간에만 전진).
fn install_identity_path() -> std::path::PathBuf {
    cys::home_dir().join(".cys/.install-identity")
}

/// 현재 실행 중인 앱 **설치본의 신원** — `"<장치>:<inode>|<버전>"`.
///
/// ★리뷰 실측 반증(reviewer-codex): 처음엔 번들 **생성시각(birthtime)** 을 썼으나, 같은 tar 를 서로
/// 다른 시각에 새 디렉터리로 풀어도 생성시각이 같았다 — "다시 설치하면 반드시 달라진다"는 가정이
/// 성립하지 않았다(설치본이 아카이브의 시각을 그대로 들고 온다). `(장치, inode)` 로 바꾼다: 새로
/// 복사된 번들은 **다른 파일 객체**이므로 inode 가 달라진다. inode 재사용으로 같아질 수는 있으나
/// 그 결과는 "묻지 않음"(= 종전 동작)이라 안전한 방향이다.
///
/// 버전을 같은 문자열에 박제하는 이유: 업그레이드도 번들을 교체하므로 신원만 보면 정상 업데이트를
/// 재설치로 오탐한다. `.pending-restore` 마커로 가르려던 첫 설계는 그 마커가 ①번들 교체 뒤
/// best-effort 작성 ②복원 성공 시 제거 ③수동 업그레이드엔 부재 — 셋 다 오탐을 만들어 폐기했다.
///
/// **엄격 설치 경로가 아니면 `None`** — 개발 빌드(`cargo tauri dev`)와 **App Translocation**
/// (Gatekeeper 가 앱을 무작위 읽기전용 경로에서 실행)에서 경로·inode 가 매 실행 달라져 매번 묻게
/// 되는 것을 막는다. 판정 불능은 언제나 "묻지 않음"으로 닫힌다.
fn current_install_stamp() -> Option<String> {
    install_stamp_for(
        &std::env::current_exe().ok()?,
        &cys::home_dir(),
        env!("CARGO_PKG_VERSION"),
    )
}

/// 위 함수의 테스트 가능한 심장 — `current_exe()`·홈·버전을 주입받는다. 실제 설치 경로
/// (`/Applications/cys.app/Contents/MacOS/<exe>`)가 통과하는지 테스트로 **고정**해, 훗날 경로
/// 판정이 바뀌어 이 기능이 **조용히 죽는 것**(늘 `None` → 영영 안 물음)을 막는다.
///
/// ★W-1(2026-09-11 · v0.14.34 태그 레인 windows-latest 컴파일 실패 — E0433 `unix` · E0599 `dev`/`ino`):
/// `(dev, ino)` 는 유닉스 전용 API 인데 cfg 없이 불러 Windows 빌드가 죽었다. 아이템은 모든 플랫폼에
/// 두고 **본문 안에서** 가른다(`same_file_ident` 형태 · BLOCK-B 계약). 유닉스 밖은 `None`(= 묻지 않음):
///  · 판정 대상은 macOS 앱 번들이다. 위 경로 게이트는 `…/cys.app/Contents/MacOS` 만 통과시키므로
///    Windows 설치 경로에서는 원래부터 여기서 `None` 이었다 — dev/ino 줄은 Windows 에서 닿지 않는 코드였다.
///  · Windows 의 대응 신원(`volume_serial_number`·`file_index`)은 stable 에 없다(`windows_by_handle` 불안정).
///  · 판정 불능을 "묻지 않음"으로 닫는 것은 이 기능의 교리(미탐 = 종전 동작 · 오탐 = 데이터 격리)와 같은 방향이다.
fn install_stamp_for(
    exe: &std::path::Path,
    home: &std::path::Path,
    version: &str,
) -> Option<String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let macos_dir = exe.parent()?;
        if !strict_install_bundle_ok(macos_dir, home) {
            return None;
        }
        let bundle = macos_dir.parent()?.parent()?;
        let md = std::fs::metadata(bundle).ok()?;
        return Some(format!("{}:{}|{version}", md.dev(), md.ino()));
    }
    #[cfg(not(unix))]
    {
        // 유닉스 밖에는 번들 신원을 잴 stable API 가 없다 → 판정 불능 = 묻지 않음(위 교리).
        let _ = (exe, home, version);
        return None;
    }
}

/// `"<신원>|<버전>"` → (신원, 버전). 버전 구분자가 없으면 구형식(신원만).
fn split_install_stamp(s: &str) -> (&str, Option<&str>) {
    match s.trim().rsplit_once('|') {
        Some((ident, ver)) => (ident, Some(ver)),
        None => (s.trim(), None),
    }
}

#[derive(Debug, PartialEq, Eq)]
enum FreshStartPrompt {
    /// 묻지 않는다(최초 설치·개발 빌드·같은 설치본).
    Skip,
    /// 스탬프만 기록하고 넘어간다 — 도입 전 설치본·업그레이드는 **심문하지 않는다**.
    Seed,
    /// 재설치로 보인다 — 이전 데이터 처리를 묻는다.
    Ask,
}

/// "이전 데이터를 어떻게 할지 물어볼 것인가" — 부작용 없는 순수 판정(단위테스트 대상).
///
/// 설계 원칙: **오탐(업데이트를 재설치로 오인)은 데이터 격리를 부르므로 치명적이고, 미탐(재설치를
/// 못 알아봄)은 종전 동작(그대로 복원)일 뿐이다.** 그래서 모든 모호한 경우는 묻지 않는 쪽으로 닫는다.
///
///  · 이전 데이터 없음 / 스탬프 판정 불능        → Skip  (최초 설치·개발 빌드)
///  · 기록 없음                                  → Seed  (이 기능 도입 전 설치본 — 소급 심문 금지)
///  · 기록 == 현재                               → Skip  (같은 설치본을 계속 쓰는 중)
///  · 신원 변경 + 버전 동일                      → Ask   (같은 버전인데 번들만 교체 = 재설치)
///  · 신원 변경 + 버전 변경                      → Seed  (업그레이드 — 인앱·수동 모두. 묻지 않는다)
///
/// ★W-2 결정 B(2026-09-11 · reviewer-codex R-1 BLOCKER 1): '최근 휴지통 흔적'(~/.Trash 의 cys*.app mtime)
/// 신호를 **버렸다.** ①mtime 은 휴지통에 넣은 시각이 아니다(옮겨도 보존된다) — 오래된 앱을 기록 이후에
/// 버리면 놓치고 ②이름만 보므로 무관한 cys-*.app 사본 하나로 정상 업그레이드가 Ask 로 오탐됐다(데이터
/// 격리 쪽 오류) ③~/.Trash 는 macOS 전체 디스크 접근(TCC) 보호 대상이라 권한 없는 프로세스의 읽기는
/// EPERM 으로 조용히 꺼진다 — 기계마다 판정이 달라지는 신호였다. 그래서 "지우고 **새 버전**을 받은" 경우는
/// 미탐(= 종전 동작)으로 둔다. 같은 버전을 덮어써 고친 설치(수리용 덮어쓰기)는 여전히 Ask 다 — 안전한 쪽
/// 오탐이고, 기본 선택이 "이어서 사용하기"이며, [새로 시작]도 부팅 뒤 문구 확인을 거친다(결정 A).
fn decide_fresh_start_prompt(
    prior_data_exists: bool,
    recorded: Option<&str>,
    current: Option<&str>,
) -> FreshStartPrompt {
    if !prior_data_exists {
        return FreshStartPrompt::Skip;
    }
    let Some(current) = current else {
        return FreshStartPrompt::Skip;
    };
    let Some(recorded) = recorded else {
        return FreshStartPrompt::Seed;
    };
    if recorded.trim() == current {
        return FreshStartPrompt::Skip;
    }
    let (_, rec_ver) = split_install_stamp(recorded);
    let (_, cur_ver) = split_install_stamp(current);
    match (rec_ver, cur_ver) {
        // 같은 버전인데 번들이 다른 파일 객체 = 지웠다 다시 깔았다(또는 같은 버전 덮어쓰기)
        (Some(r), Some(c)) if r == c => FreshStartPrompt::Ask,
        // 버전이 다르다 = 업그레이드(지우고 새 버전을 받은 경우와 구별할 신호가 없다 — 결정 B) ·
        // 구형식·손상 기록 = 알 수 없다 → 둘 다 안전한 쪽(Seed)으로 닫는다.
        _ => FreshStartPrompt::Seed,
    }
}

/// (T1) 재시작 후 팩반영·복원을 돌릴지 판정 — 부작용(파일·프로세스) 없는 순수 함수(단위테스트 대상).
#[derive(Debug, PartialEq, Eq)]
enum PendingUpdatePlan {
    /// 마커 없음 + 스탬프가 현재 버전과 일치 → 정상 정상상태, 아무 것도 안 함.
    Skip,
    /// 스탬프 부재 + 기존 설치 증거 없음(진짜 최초 설치) → 스탬프만 기록·팩반영·복원 스킵(복원할 topology 없음·온보딩이 팩 처리).
    RecordStampOnly,
    /// 마커 존재(인앱 업데이트) OR 스탬프≠현재버전(홈페이지 수동설치) → 팩반영 + 성공 시 조직 복원.
    Apply,
}

/// 발동 조건 = 마커 존재 OR 버전변경 감지. 마커가 최우선(구버전이 이 릴리스로 올라올 때 마커를 남김).
/// prior_state_exists = 기존 설치 증거(~/.cys/pack/.pack-version 존재). 스탬프 부재(≤0.12.50엔 스탬프
/// 파일 자체가 없다) 시 이 증거로 '전환기 기존 사용자의 홈페이지 수동설치'(Apply)와 '진짜 최초
/// 설치'(RecordStampOnly)를 가른다 — 오너가 홈페이지 설치본을 배포할 예정이라 이 경로가 실경로다.
fn decide_pending_update(
    marker_exists: bool,
    stamp: Option<&str>,
    current_version: &str,
    prior_state_exists: bool,
) -> PendingUpdatePlan {
    if marker_exists {
        return PendingUpdatePlan::Apply;
    }
    match stamp {
        // 스탬프 부재 + 기존 설치 증거 있음 = 전환기 기존 사용자(≤0.12.50)가 홈페이지로 0.12.51+ 설치 → 복원 필요.
        None if prior_state_exists => PendingUpdatePlan::Apply,
        None => PendingUpdatePlan::RecordStampOnly,
        Some(v) if v != current_version => PendingUpdatePlan::Apply,
        Some(_) => PendingUpdatePlan::Skip,
    }
}

/// 업데이트(인앱 재시작 OR 홈페이지 수동설치로 인한 버전변경)이면 두 가지를 한다:
///  ① 새 기능 배포 — 새 cys 바이너리에 embed된 팩(pack.rs include_str! + build.rs PACK_SKILLS)을
///     `cys init-pack --no-install-hook`으로 ~/.cys/pack에 반영한다. --no-install-hook: hook 등록은
///     최초 설치/launch-agent에서 끝나므로 매 업데이트마다 settings.json을 건드리지 않는다(.bak-cys
///     백업 파괴·활성 프로필 재직렬화 방지 — 적대검증 serious). force 없이 호출하므로 preserve-gate가
///     사용자 수정 파일을 보존하고 비수정·신규만 갱신한다.
///  ② 자동복귀 — 팩 반영 성공 시에만 조직 전체(본부+등록 부서) 노드를 복원(T2 spawn_org_restore).
///     init-pack 실패 시 마커·스탬프를 보존하고 복원을 보류해, 노드가 구 디렉티브로 조용히 각성하는
///     침묵 실패를 막는다(적대검증 fatal). restore는 멱등(run_restore).
fn maybe_apply_pending_update(app: &AppHandle) {
    // ★W-2 결정 A: 팩 반영(init-pack)이 도는 동안 초기화 관문을 닫는다 — setup 밖 호출(rotate_daemon)도 같은 관문.
    let _boot_guard = BootWorkGuard::enter();
    let marker = pending_restore_path();
    let stamp_path = last_app_version_path();
    let current = env!("CARGO_PKG_VERSION");
    let marker_exists = marker.exists();
    let stamp = std::fs::read_to_string(&stamp_path)
        .ok()
        .map(|s| s.trim().to_string());
    // 기존 설치 증거 — 디스크 팩 버전 파일(check_pack_update:1711·install_pack_update:1895와 동일 SOT).
    let prior_state = cys::pack::pack_dir().join(".pack-version").exists();
    match decide_pending_update(marker_exists, stamp.as_deref(), current, prior_state) {
        PendingUpdatePlan::Skip => return,
        PendingUpdatePlan::RecordStampOnly => {
            // 최초 설치 — 복원할 topology가 없다. 스탬프만 기록해 다음 재시작을 정상상태로 만든다.
            let _ = std::fs::write(&stamp_path, current);
            return;
        }
        PendingUpdatePlan::Apply => {}
    }
    // ① 새 팩(새 기능) 반영 — 성공 여부를 검사한다(침묵 실패 차단).
    // ★U-19 도달성 앵커(2026-08-24): 인앱 업데이트는 **항상** `--no-install-hook` 이다. 즉
    //   `pack.rs setup_isolated_config_dir` 의 `if !install_hooks { return; }` **아래**에 놓인
    //   시드·치유는 **업데이트로 올라온 사용자 전원에게 영영 도달하지 않는다**(신규 설치에만
    //   닿는다 = `agents.json` 값 수정이 기존 기계에 안 닿는 K-1 과 같은 계열의 도달성 결함).
    //   첫기동 관문 시드(`seed_first_run_gates`)는 그래서 훅과 **독립 플래그**로 제어되며 그
    //   조기 return **위**에 있다 — 순서가 뒤집히면 H-SEED-U19 가 적색이 된다.
    // ★W3(2026-08-29): 봉인 조립점 경유 — 업데이트 적용 창에서 소켓이 죽어 있으면 그 순간의
    //   디스크 바이트(반추출 가능)가 라이벌 cysd 로 autostart 되는 경로를 봉쇄한다.
    let mut init_cmd = sealed_sidecar_cys(&["init-pack", "--no-install-hook"]);
    let pack_ok = init_cmd
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !pack_ok {
        // 실패 — 마커·스탬프를 보존(다음 재시작에 재시도)하고 노드 복원을 보류한다. 구 디렉티브로
        // 조용히 각성하는 것을 막고 사용자에게 알린다.
        //
        // ★M2(0.14.55 · P3): **복원 분기를 추가하지 않는다.** 이 보류는 적대검증이 fatal 로 판정한
        //   침묵 실패(노드가 구 디렉티브로 조용히 각성)를 막는 장치이고, 복원을 안전하게 만드는
        //   세대 증인(generation witness)은 이 판에 없다(이관: D5H-20261027-P3-RESTORE-WITNESS).
        //   바뀌는 것은 **문면뿐**이다.
        // ★문면 규칙(reviewer1 r3 m1): ⛔"잃은 것 없음 / 이전 팩 그대로"를 **단정하지 않는다**.
        //   위 호출은 `.status()` 로 **종료코드만** 받는다 — init-pack 의 stderr 도, 교체가 어디서
        //   멈췄는지도, 디스크에 어느 세대가 남았는지도 이 자리에서는 **알 수 없다**. 아는 것만 적는다:
        //   ①새 팩이 반영되지 않았다 ②좌석 복원을 **의도적으로** 보류했고 그 이유 ③팩의 현재 상태는
        //   여기서 판정하지 않는다(읽기 전용 점검 명령을 안내) ④다음 재시작에 자동 재시도한다.
        let _ = app.emit(
            "update-error",
            "새 팩 반영(init-pack) 실패 — 새 팩은 반영되지 않았습니다.\n· 노드(좌석) 복원을 의도적으로 보류했습니다: 새 바이너리와 맞지 않을 수 있는 디렉티브로 노드가 조용히 각성하는 것을 막기 위함입니다.\n· 팩이 지금 어떤 상태인지는 이 알림이 판정하지 않습니다. 읽기 전용으로 확인하십시오:\n\x20    python3 \"$CYS_PACK_DIR/bin/javis_preflight.py\" --safe\n\x20    cys pack-plan   (쓰기 0 · 업데이트가 무엇을 할지 미리보기)\n· 다음 재시작에 자동으로 다시 시도합니다(마커·스탬프를 보존했습니다).",
        );
        return;
    }
    // 성공 후에만 마커 제거 + 스탬프 전진 + 조직 복원. (마커 없는 버전변경 경로면 remove_file은 no-op.)
    let _ = std::fs::remove_file(&marker);
    let _ = std::fs::write(&stamp_path, current);
    spawn_org_restore(app.clone());
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RestoreAttempt {
    CommandCompleted,
    Failed,
    Unverified,
}

impl RestoreAttempt {
    fn from_exit(code: Option<i32>) -> Self {
        match code {
            Some(0) => Self::CommandCompleted,
            // cys restore's exit contract distinguishes an unknown write (91) from failure.
            Some(91) | None => Self::Unverified,
            Some(_) => Self::Failed,
        }
    }

    fn event_value(self) -> &'static str {
        match self {
            Self::CommandCompleted => "command-completed",
            Self::Failed => "failed",
            Self::Unverified => "unverified",
        }
    }
}

/// Run the same restore command while retaining its result for the organization progress event.
async fn run_sidecar_restore(socket: Option<std::path::PathBuf>) -> RestoreAttempt {
    restore_sidecar_attempt(socket, resolve_sidecar(if cfg!(windows) { "cys.exe" } else { "cys" })).await
}

async fn run_sidecar_restore_using(socket: Option<std::path::PathBuf>, cys: std::path::PathBuf) -> bool {
    restore_sidecar_attempt(socket, cys).await == RestoreAttempt::CommandCompleted
}

async fn restore_sidecar_attempt(socket: Option<std::path::PathBuf>, cys: std::path::PathBuf) -> RestoreAttempt {
    tokio::task::spawn_blocking(move || {
        let mut cmd = std::process::Command::new(cys);
        cmd.arg("restore").arg("--include-master");
        cmd.env("CYS_NO_AUTOSTART", "1"); // 죽은 소켓에 빈 데몬 autostart 금지(사이드카 CLI 가드)
        if let Some(sock) = socket {
            cmd.env(cys::ENV_SOCKET, sock);
        }
        no_console(&mut cmd);
        let Ok(mut child) = cmd.spawn() else {
            return RestoreAttempt::Failed;
        };
        RestoreAttempt::from_exit(child.wait().ok().and_then(|status| status.code()))
    })
    .await
    .unwrap_or(RestoreAttempt::Unverified)
}

/// ★TCC 처방(오너 2026-07-15 — EPERM 실사고 구조 수리): 서명이 바뀌는 업그레이드마다 macOS가
/// 폴더 접근 권한(TCC)을 리셋해 pane 자식(claude 등)이 작업 폴더 읽기에서 EPERM으로 죽는다.
/// ①GUI(UI 프로세스)가 기동 시 데스크톱/문서를 read_dir — 미결정 상태면 macOS 권한 팝업이 떠
///   선제 해결된다(UI 프로세스만 팝업 표시 가능 · CLI 자식은 팝업 없이 조용히 거부됨).
/// ②이미 거부된 상태(팝업 재유도 불가)면 perm-warning 이벤트 → 프론트 sticky 토스트로 설정
///   경로 안내. 매 기동 실행 — 저비용·멱등(허용 상태면 무음).
#[cfg(target_os = "macos")]
fn nudge_folder_permissions(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let home = cys::home_dir();
        for folder in ["Desktop", "Documents"] {
            let p = home.join(folder);
            let denied = tokio::task::spawn_blocking(move || {
                matches!(std::fs::read_dir(&p),
                         Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied)
            })
            .await
            .unwrap_or(false);
            if denied {
                // ★(0.14.41 · U14) 쌓고 나서 쏜다(PERM_WARNINGS doc) — 맨 emit 은 평소 재시작에서 유실됐다.
                push_perm_warning(&app, folder);
            }
        }
    });
}

/// (T2) 업데이트 후 조직 전체 복원 — setup 완료를 막지 않도록 백그라운드 태스크로 순차 실행하며
/// restore-progress를 emit한다(update-progress emit 스타일 동형). 본부=기본 소켓 사이드카 restore →
/// list_depts() 순회: 부서 데몬이 살아있으면 사이드카 restore(부서 소켓), 죽었으면 기존 launch 경로
/// (launch_dept_daemon)로 재기동한다 — 재기동된 부서 데몬은 콜드부트 auto-restore로 노드를 되살린다
/// (src/bin/cysd/main.rs). run_restore 멱등이라 콜드부트 복원과 겹쳐도 안전.
fn spawn_org_restore(app: AppHandle) {
    // ★W-2 결정 A: 조직 복원이 도는 동안 초기화 관문을 닫는다 — 초기화가 방금 죽인 부서 데몬을 복원이
    // 되살리는 경합 차단(spawn 전에 무장 · 태스크가 끝나면 Drop).
    let boot_guard = BootWorkGuard::enter();
    tauri::async_runtime::spawn(async move {
        let _boot_guard = boot_guard;
        let _ = app.emit("restore-progress", json!({"phase": "start"}));
        // 본부(기본 소켓) — setup의 ensure_daemon으로 이미 가동 확정.
        let hq_result = run_sidecar_restore(None).await;
        // ★WP-3 리바이버 게이트: base 데몬 dept 묘비 — 삭제-의도 부서는 재기동에서 제외(+생존 시 reap).
        //
        // ★fail-closed 전환(2026-09-17 · v0.14.37 성찰 3회). 종전 주석은 "RPC 실패=빈 집합(보수적
        // fail-open)" 이었다. 그 방향이 보수적이 아니다 — 빈 집합이면 **삭제한 부서가 되살아나고**,
        // 그 launch 는 성공 말미에 묘비까지 지운다(cysjavis-pack/bin/cys-dept). 즉 일시적 RPC 실패
        // 한 번이 "지운 부서는 되살아나지 않는다"는 계약을 **영구히** 깨고 그 부서의 팀까지 다시
        // 띄운다(비가역). 반대 방향의 대가는 "이번 복원에서 부서 재기동을 건너뛴다" 뿐이고,
        // 그것은 다음 앱 기동이 그대로 회복한다. UI 쪽(ui/src/wsreconcile.ts missingKnownWorkspaces)
        // 도 같은 판정으로 통일돼 있다 — 두 리바이버가 반대 방향이면 약한 쪽이 계약을 무효화한다.
        let tombs: Option<std::collections::HashSet<String>> =
            rpc_oneshot(&cys::socket_path(), "dept_tombstone.list", json!({}))
                .await
                .ok()
                .and_then(|v| {
                    v.get("dept_tombstones").and_then(|a| a.as_array()).map(|a| {
                        a.iter().filter_map(|x| x.as_str().map(String::from)).collect()
                    })
                });
        // ★보류 범위는 **되살리는 행위**로 좁힌다(성찰 3회 정밀화). 순회 자체를 건너뛰면 살아 있는
        // 부서의 사이드카 복원까지 막는데, 그쪽은 부활이 아니라 이미 도는 데몬의 노드 복원이라
        // 묘비와 무관하다. 막아야 할 것은 '죽은 부서를 다시 띄우는 것' 하나다.
        let tomb_unknown = tombs.is_none();
        if tomb_unknown {
            let _ = app.emit(
                "restore-progress",
                json!({"phase": "skip", "detail": "삭제 기록을 읽지 못함 — 죽은 부서 재기동만 보류(살아 있는 부서는 그대로 복원 · 다음 기동 재시도)"}),
            );
        }
        let tombs = tombs.unwrap_or_default();
        // 부서 순회 — 등록 부서(depts.json)만 대상(유령 부서 재-launch 차단).
        let mut unverified = 0usize;
        let mut fail = 0usize;
        // ★D5-b(2026-09-17 4라운드): 레지스트리 판독 실패(cp949·손상 JSON — C2 정책으로 Err)는 종전 `if let Ok` 로
        // 부서 0개를 **무음** 순회했다. 데이터 손실은 없으나 '왜 부서가 하나도 복원되지 않았는지'가 어디에도 남지
        // 않았다 — 전건 보류를 skip 이벤트(dept 없음)로 emit 한다(UI 가 토스트 1회 · 다음 기동 재시도).
        let reg = match list_depts() {
            Ok(reg) => reg,
            Err(e) => {
                let _ = app.emit(
                    "restore-progress",
                    json!({"phase": "skip", "detail": format!("부서 레지스트리(depts.json)를 읽지 못해 부서 복원을 전건 보류(원본 보존 · 다음 기동 재시도): {e}")}),
                );
                json!({ "depts": {} })
            }
        };
        {
            if let Some(depts) = reg.get("depts").and_then(|d| d.as_object()) {
                for (name, meta) in depts {
                    let sock = meta
                        .get("socket")
                        .and_then(|s| s.as_str())
                        .map(std::path::PathBuf::from)
                        .unwrap_or_else(|| dept_socket_path(name));
                    // 생존확인(org_fleet 동형·2초 timeout) — identify 응답 = 데몬 살아있음.
                    let alive = tokio::time::timeout(
                        std::time::Duration::from_secs(2),
                        rpc_oneshot(&sock, "system.identify", json!({})),
                    )
                    .await
                    .map(|r| r.is_ok())
                    .unwrap_or(false);
                    // ★WP-3: 묘비 부서 — 재기동 금지. 생존이면 reap(정리 대기 프로세스 — 묘비가
                    // 부활을 이미 차단하므로 좀비 아님. teardown 실패=WARN·차회 부팅 재평가로 수렴).
                    if tombs.contains(name.as_str()) {
                        let mut detail = "삭제-의도 묘비 — 재기동 제외".to_string();
                        if alive {
                            // ★D1(2026-09-17 4라운드): teardown 이 이제 비0 rc(rc 10 = 레지스트리 판독 실패 · kill 0)를
                            // Err 로 준다 — 실패 사유를 skip 이벤트 detail 에 싣는다. 재프로브(★R4 D-IMPL-4)는 그대로
                            // 유지한다: Ok 라도 실제 사망은 소켓으로 확인해야 하고, Err 라도 이미 죽었을 수 있다.
                            let stop_err = stop_dept_daemon_by_socket(
                                sock.to_string_lossy().to_string(),
                            )
                            .await
                            .err();
                            let still = tokio::time::timeout(
                                std::time::Duration::from_secs(2),
                                rpc_oneshot(&sock, "system.identify", json!({})),
                            )
                            .await
                            .map(|r| r.is_ok())
                            .unwrap_or(false);
                            detail = if still {
                                format!(
                                    "삭제-의도 묘비 — teardown 미확정(WARN·차회 시작 시 재시도){}",
                                    stop_err.map(|e| format!(" · {e}")).unwrap_or_default()
                                )
                            } else {
                                "삭제-의도 묘비 — 잔존 데몬 정리 완료".into()
                            };
                        }
                        let _ = app.emit(
                            "restore-progress",
                            json!({"phase": "skip", "dept": name, "detail": detail}),
                        );
                        continue;
                    }
                    // ★묘비 미상이면 **죽은 부서를 되살리지 않는다**(부활은 비가역 — UI 쪽
                    // missingKnownWorkspaces 와 같은 방향). 살아 있는 부서는 아래 정상 경로.
                    if !alive && tomb_unknown {
                        let _ = app.emit(
                            "restore-progress",
                            json!({"phase": "skip", "dept": name, "detail": "삭제 기록 미상 — 재기동 보류"}),
                        );
                        continue;
                    }
                    let attempt = if alive {
                        run_sidecar_restore(Some(sock.clone())).await
                    } else if launch_dept_daemon(app.clone(), name.clone()).await.is_ok() {
                        // Daemon identification is available before cold-boot seat restore completes.
                        RestoreAttempt::Unverified
                    } else {
                        RestoreAttempt::Failed
                    };
                    match attempt {
                        RestoreAttempt::Failed => fail += 1,
                        RestoreAttempt::CommandCompleted | RestoreAttempt::Unverified => unverified += 1,
                    }
                }
            }
        }
        if hq_result == RestoreAttempt::Failed && unverified == 0 && fail == 0 {
            // 본부 복원조차 못 돌고 부서도 없음 = 복원 경로 자체 실패 → 가시화(UI health 토스트).
            let _ = app.emit(
                "restore-progress",
                json!({"phase": "error", "detail": "본부 노드 복원 실행 실패"}),
            );
            return;
        }
        // This event reports attempts. A command exit or daemon startup never establishes
        // a department's restored seats.
        let _ = app.emit(
            "restore-progress",
            json!({"phase": "done", "hq_result": hq_result.event_value(), "fail": fail, "unverified": unverified}),
        );
    });
}

/// D5/P1: UI 발 키 전송 — surface.send_key RPC 래퍼. send_input(send_text)과 달리 Return 등 키 전송 가능.
/// human 플래그 미사용(데몬 send_key 핸들러는 전부 프로그램 경로 — 읽지 않음).
#[tauri::command]
async fn send_key(socket: Option<String>, surface_id: u64, key: String) -> Result<(), String> {
    rpc_on(&resolve_socket(&socket), "surface.send_key",
        json!({"surface_id": surface_id, "key": key})).await.map(|_| ())
}

/// D5/SB-1: 스킬 버튼 보드 카탈로그 읽기(pack/board-catalog.json) — 정적 파일 read(데몬 무변경).
#[tauri::command]
fn read_board_catalog() -> Result<Value, String> {
    let path = cys::pack::pack_dir().join("board-catalog.json");
    let raw = std::fs::read_to_string(&path)
        .map_err(|e| format!("board-catalog.json 없음 ({}): {e}", path.display()))?;
    serde_json::from_str(&raw).map_err(|e| format!("카탈로그 파싱 실패: {e}"))
}

/// D6: 청중 프로파일(~/.cys/profile.json·사용자 로컬·pack 밖) audience 읽기 — 없으면 "custom"(전체보기 폴백·안전).
fn read_profile_audience() -> String {
    let path = cys::home_dir().join(".cys/profile.json");
    std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v.get("audience").and_then(|a| a.as_str()).map(String::from))
        .filter(|a| !a.is_empty())
        .unwrap_or_else(|| "custom".to_string())
}

/// CC v2 WS-B: run_id 생성 — 산출물 dir·생애주기 추적의 결정론 키. ascii kebab만
/// (skillrun.rs run_started 검증과 정합 — 경로 성분 금지).
fn make_run_id(slug: Option<&str>, task: &str) -> String {
    let base: String = slug
        .unwrap_or(task)
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .collect::<String>()
        .split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let base = if base.is_empty() { "skill".to_string() } else { base };
    let epoch = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{base}-{epoch}")
}

/// D5: 무계약 차단의 결정론 강제점 — task-prompt 티켓(성공기준·4규칙)을 생성한다(UI가 직접 워커에 명령 못 함).
/// --no-survival-gate(B2): fresh 경로는 surface를 실행 시점에 만들므로 지금 워커 생존 확인 불요.
/// D6: 청중 프로파일 audience를 scope에 주입 — 스킬이 Implications Domain 질문을 건너뛴다(custom=전체보기).
/// CC v2 WS-B: 반환이 {ticket, run_id}로 확장 — 산출물 위치를 run_id dir로 핀(실행↔산출물 결정론 연결).
#[tauri::command]
fn make_ticket(
    task: String,
    scope: String,
    success: String,
    to: String,
    slug: Option<String>,
) -> Result<Value, String> {
    let script = cys::pack::pack_dir().join("bin").join("javis_orchestra.py");
    let run_id = make_run_id(slug.as_deref(), &task);
    let out_fmt = format!(
        "산출물을 ~/.cys/_round/skill-out/{run_id}/ (절대경로) 아래에 저장하라(결정론 회수 위치·SB-6). \
         산출물에 '🔒 AI 보조 생성 · 오너 검수 전' 신뢰선 라벨을 부착하라(과대약속 금지)."
    );
    let audience = read_profile_audience();
    let scope_full = if audience != "custom" {
        format!("{scope} · 청중 프로파일: {audience}(이 청중 맞춤으로 산출·Implications Domain 질문 생략)")
    } else {
        scope.clone()
    };
    let mut orch_cmd = std::process::Command::new("python3");
    inject_runtime_path(&mut orch_cmd); // RC-5: 동봉 runtime(python3.exe) PATH 주입
    orch_cmd
        .arg(&script)
        .arg("task-prompt")
        .args(["--task", &task, "--scope", &scope_full, "--success", &success, "--to", &to])
        .arg("--no-survival-gate")
        .args(["--output-format", &out_fmt]);
    no_console(&mut orch_cmd);
    let output = orch_cmd
        .output()
        .map_err(|e| format!("javis_orchestra 실행 실패: {e}"))?;
    if !output.status.success() {
        return Err(format!("task-prompt 실패: {}", String::from_utf8_lossy(&output.stderr)));
    }
    Ok(json!({"ticket": String::from_utf8_lossy(&output.stdout).to_string(), "run_id": run_id}))
}

/// D5/SB-2: 보이는 일회용 워커로 스킬 실행 — cys skill run(schedule --fresh) spawn(새 RPC 0·invisible -p 금지).
/// CC v2 WS-B: run_id(make_ticket 발급)를 --run-id로 관통 — 데몬 run 생애주기 추적.
#[tauri::command]
fn run_skill(
    name: String,
    ticket: String,
    agent: Option<String>,
    close_after: Option<u64>,
    run_id: Option<String>,
) -> Result<Value, String> {
    if ticket.trim().is_empty() {
        return Err("ticket 비어 있음 — 무계약 실행 금지".into());
    }
    let cys = resolve_sidecar(if cfg!(windows) { "cys.exe" } else { "cys" });
    let mut cmd = std::process::Command::new(&cys);
    cmd.arg("skill").arg("run").arg(&name)
        .args(["--ticket", &ticket])
        .args(["--agent", agent.as_deref().unwrap_or("claude")]);
    if let Some(ca) = close_after {
        cmd.args(["--close-after", &ca.to_string()]);
    }
    if let Some(rid) = run_id.as_ref() {
        cmd.args(["--run-id", rid]);
    }
    cmd.stdin(std::process::Stdio::null());
    no_console(&mut cmd);
    cmd.spawn()
        .map_err(|e| format!("cys skill run 실행 실패 ({}): {e}", cys.display()))?;
    Ok(json!({"ok": true, "name": name, "run_id": run_id}))
}

/// CC v2 WS-B: 최근 스킬 run 목록(생애주기 카드) — 로컬 데몬 skill.runs 위임.
#[tauri::command]
async fn skill_runs(limit: Option<u64>) -> Result<Value, String> {
    rpc("skill.runs", json!({"limit": limit.unwrap_or(20)})).await
}

/// CC v2 WS-B(B5): 실행 전 자원 사전 게이트 — javis_resource_gate.py check --json.
/// exit 0=allow 1=soft(경고 후 진행 가능) 2=hard(차단). 스크립트 부재·실행 실패는 allow
/// (게이트가 보드를 죽이지 않는다 — fail-open, 게이트 자체는 사전 경고 장치).
#[tauri::command]
fn resource_gate_check() -> Result<Value, String> {
    let script = cys::pack::pack_dir().join("bin").join("javis_resource_gate.py");
    if !script.exists() {
        return Ok(json!({"exit_code": 0, "report": Value::Null}));
    }
    let mut cmd = std::process::Command::new("python3");
    inject_runtime_path(&mut cmd);
    cmd.arg(&script).arg("check").arg("--json");
    no_console(&mut cmd);
    match cmd.output() {
        Ok(out) => {
            let code = out.status.code().unwrap_or(0);
            let report =
                serde_json::from_slice::<Value>(&out.stdout).unwrap_or(Value::Null);
            Ok(json!({"exit_code": code, "report": report}))
        }
        Err(_) => Ok(json!({"exit_code": 0, "report": Value::Null})),
    }
}

/// CC v2 WS-A: 계정 rate limit 전 조직 병합 뷰 — org_fleet 동형 fan-out(본부+부서, 2s 타임아웃).
/// 병합 = (provider, account_id) 최신 updated_at 승자 · profiles 합집합. 부서 다운은 무시(로컬 우선).
#[tauri::command]
async fn usage_accounts_all() -> Result<Value, String> {
    use std::time::Duration;
    let mut targets: Vec<std::path::PathBuf> = vec![default_socket()];
    if let Ok(reg) = list_depts() {
        if let Some(depts) = reg.get("depts").and_then(|d| d.as_object()) {
            for (name, meta) in depts {
                let sock = meta
                    .get("socket")
                    .and_then(|s| s.as_str())
                    .map(std::path::PathBuf::from)
                    .unwrap_or_else(|| dept_socket_path(name));
                targets.push(sock);
            }
        }
    }
    let resps = fanout_usage_accounts(targets, Duration::from_secs(2)).await;
    Ok(json!({"accounts": merge_account_rows(&resps)}))
}

/// 소켓마다 `usage.accounts` 를 **동시에** 묻는다(소켓당 상한은 그대로 · 0.14.42 RC6).
/// 종전엔 순차라 무응답 부서 N개가 N×2초만큼 전체를 늦췄고, JS 상한(T_ACCT)을 넘기면 부분 성공까지 버려져
/// 그 부서에서만 관측되는 계정이 '관측 없음'으로 떨어졌다. 결과 순서는 targets 순서(본부 먼저) 그대로다.
/// 실패·시간 초과 소켓은 건너뛴다(종전과 같음 — 병합은 받은 것만).
async fn fanout_usage_accounts(
    targets: Vec<std::path::PathBuf>,
    per_socket: std::time::Duration,
) -> Vec<Value> {
    let handles: Vec<_> = targets
        .into_iter()
        .map(|sock| {
            tauri::async_runtime::spawn(async move {
                tokio::time::timeout(per_socket, rpc_oneshot(&sock, "usage.accounts", json!({})))
                    .await
            })
        })
        .collect();
    let mut out = Vec::new();
    for h in handles {
        if let Ok(Ok(Ok(resp))) = h.await {
            out.push(resp);
        }
    }
    out
}

/// usage_accounts_all 병합(순수 — 핀). 키 (provider, account_id) · updated_at 큰 쪽 승 · profiles 합집합.
/// ★source_error(관측 경로 고장 코드): 승자가 **관측 전**(updated_at 없음)이고 자기 오류가 없으면 다른 데몬의
/// 오류를 이어받는다 — 본부(좌석 없음 · 오류 없음)가 먼저 오면 부서 agy 의 거부 코드가 묻혔다. 관측된 승자에는
/// 남의 오류를 덧씌우지 않는다.
/// ★0.14.43 가산 키 셋(구버전 데몬은 키가 없다 — `current_profiles` 는 신 데몬이 이번에 읽지 못한 폴더가 낀 행에서도 없다 · UI 가 키 부재·null·빈 배열을 다르게 읽으므로 병합은 셋을 뭉개지 않는다):
///  · current_profiles(지금 이 계정으로 로그인된 설정 폴더): 승자와 무관하게 합집합(정렬·중복 제거 — profiles 와 같은 방식).
///    어느 응답에도 이 키(배열)가 없으면(전부 구버전 **또는 신 데몬이 이번에 읽지 못한 폴더가 낀 행** — 신 데몬도 그런 행에서는 키를 뺀다: accounts.rs `current_profiles_for`) 결과에도 만들지 않는다 —
///    UI 는 '키 없음 → profiles 폴백', '빈 배열 → 이전 로그인'으로 읽는다. 일부 응답에만 있으면 있는 것들의 합집합(★키 없는 신 데몬 행 + 빈 배열 신 데몬 행 → 빈 배열 — 지금의 사양이고 문서가 그렇게 적었다 · 검체
///    `r2fui_merge_new_daemon_missing_key_plus_new_daemon_empty_array_is_empty_array`). 배열이 아닌 값은 키 없음으로 본다.
///  · in_use: 승자 값이 아니라 같은 계정 행 전체로 정한다 — 하나라도 true → true · 아니면 하나라도 null/키 부재 → null ·
///    전부 false → false. 병합이 일어난 행은 전부 키 부재여도 null 이다(UI 는 null·키 없음을 같게 읽는다 · 데몬이 하나뿐이라
///    병합할 것이 없는 행은 그대로).
///  · alias: 승자의 값이 비어 있으면(null·키 부재·빈 문자열·문자열 아님) 다른 행의 비어 있지 않은 값을 이어받는다.
///  · rate·rate_observed_at·updated_at·source 등 그 밖 키는 종전대로 승자(updated_at 큰 쪽) 값 그대로다.
fn merge_account_rows(resps: &[Value]) -> Vec<Value> {
    let mut merged: std::collections::HashMap<(String, String), Value> =
        std::collections::HashMap::new();
    for resp in resps {
        for a in resp["accounts"].as_array().into_iter().flatten() {
            let key = (
                a["provider"].as_str().unwrap_or("").to_string(),
                a["account_id"].as_str().unwrap_or("").to_string(),
            );
            match merged.get_mut(&key) {
                None => {
                    merged.insert(key, a.clone());
                }
                Some(cur) => {
                    let cur_ts = cur["updated_at"].as_f64().unwrap_or(0.0);
                    let new_ts = a["updated_at"].as_f64().unwrap_or(0.0);
                    // profiles 합집합은 승자와 무관하게 유지
                    let mut profs: Vec<String> = cur["profiles"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .chain(a["profiles"].as_array().into_iter().flatten())
                        .filter_map(|p| p.as_str().map(String::from))
                        .collect();
                    profs.sort();
                    profs.dedup();
                    // ★0.14.43 current_profiles 합집합 — profiles 와 같은 방식이되 배열로 온 응답이 하나라도 있을 때만 만든다
                    let (cur_cp, new_cp) = (cur["current_profiles"].as_array(), a["current_profiles"].as_array());
                    let cprofs = (cur_cp.is_some() || new_cp.is_some()).then(|| {
                        let mut v: Vec<String> = cur_cp
                            .into_iter()
                            .flatten()
                            .chain(new_cp.into_iter().flatten())
                            .filter_map(|p| p.as_str().map(String::from))
                            .collect();
                        v.sort();
                        v.dedup();
                        v
                    });
                    // ★0.14.43 in_use: true > (null · 키 부재 · 그 밖) > false — 두 행 가운데 큰 쪽(승자 값이 아니다)
                    let use_rank = |v: &Value| match v {
                        Value::Bool(true) => 2u8,
                        Value::Bool(false) => 0,
                        _ => 1,
                    };
                    let in_use = match use_rank(&cur["in_use"]).max(use_rank(&a["in_use"])) {
                        2 => json!(true),
                        0 => json!(false),
                        _ => Value::Null,
                    };
                    // ★0.14.43 alias: 승자의 값이 비어 있으면 진 쪽의 비어 있지 않은 값을 이어받는다
                    let alias_of = |v: &Value| v["alias"].as_str().filter(|t| !t.is_empty()).map(String::from);
                    let alias = if new_ts > cur_ts {
                        alias_of(a).or_else(|| alias_of(&*cur))
                    } else {
                        alias_of(&*cur).or_else(|| alias_of(a))
                    };
                    let carried = [cur["source_error"].clone(), a["source_error"].clone()]
                        .into_iter()
                        .find(|e| e.as_str().map_or(false, |t| !t.is_empty()));
                    if new_ts > cur_ts {
                        *cur = a.clone();
                    }
                    cur["profiles"] = json!(profs);
                    if let Some(v) = cprofs {
                        cur["current_profiles"] = json!(v);
                    }
                    cur["in_use"] = in_use;
                    if let Some(t) = alias {
                        cur["alias"] = json!(t);
                    }
                    let unobserved = cur["updated_at"].as_f64().map_or(true, |t| t <= 0.0);
                    let own_err = cur["source_error"].as_str().map_or(false, |t| !t.is_empty());
                    if unobserved && !own_err {
                        if let Some(e) = carried {
                            cur["source_error"] = e;
                        }
                    }
                }
            }
        }
    }
    let mut accounts: Vec<Value> = merged.into_values().collect();
    accounts.sort_by(|x, y| {
        (x["provider"].as_str().unwrap_or(""), x["label"].as_str().unwrap_or(""))
            .cmp(&(y["provider"].as_str().unwrap_or(""), y["label"].as_str().unwrap_or("")))
    });
    accounts
}

/// D5/SB-6: 산출물 회수 결정론 위치(~/.cys/_round/skill-out) — make_ticket output_format과 정합.
#[tauri::command]
fn skill_out_dir() -> String {
    cys::home_dir()
        .join(".cys/_round/skill-out")
        .to_string_lossy()
        .to_string()
}

#[tauri::command]
async fn rename_surface(socket: Option<String>, surface_id: u64, title: String) -> Result<(), String> {
    rpc_on(
        &resolve_socket(&socket),
        "surface.rename",
        json!({"surface_id": surface_id, "title": title}),
    )
    .await
    .map(|_| ())
}

#[tauri::command]
async fn resize_surface(
    socket: Option<String>,
    surface_id: u64,
    rows: u16,
    cols: u16,
) -> Result<(), String> {
    rpc_on(
        &resolve_socket(&socket),
        "surface.resize",
        json!({"surface_id": surface_id, "rows": rows, "cols": cols}),
    )
    .await
    .map(|_| ())
}

#[tauri::command]
async fn close_surface(
    state: State<'_, Attachments>,
    socket: Option<String>,
    surface_id: u64,
) -> Result<(), String> {
    let sock = resolve_socket(&socket);
    close_surface_with(&state, &sock, surface_id, read_operator_token_for,
        |socket, params| async move { rpc_full(&socket, "surface.close", params).await }).await
}

// Close confirmation owns detachment. A rejected/uncertain request leaves the
// current stream alone, including a stream replaced while the RPC was pending.
async fn close_surface_with<ReadOwner, Call, Reply>(
    state: &Attachments,
    socket: &std::path::Path,
    surface_id: u64,
    read_owner: ReadOwner,
    call: Call,
) -> Result<(), String>
where
    ReadOwner: FnOnce(&std::path::Path) -> Option<String>,
    Call: FnOnce(std::path::PathBuf, Value) -> Reply,
    Reply: std::future::Future<Output = Result<Value, String>>,
{
    let mut params = json!({"surface_id": surface_id});
    if let Some(token) = read_owner(socket).filter(|token| !token.trim().is_empty()) {
        params["owner_token"] = json!(token);
    }
    let response = call(socket.to_path_buf(), params).await
        .map_err(|error| error.chars().take(300).collect::<String>())?;
    let confirmed = response["ok"].as_bool() == Some(true)
        && response["result"]["closed"].as_bool() == Some(true)
        && response["result"]["surface_id"].as_u64() == Some(surface_id);
    let gone = response["ok"].as_bool() == Some(false)
        && response["error"]["code"].as_str() == Some("not_found");
    if !confirmed && !gone {
        if response["ok"].as_bool() != Some(false) {
            return Err(format!("surface.close returned an invalid confirmation for surface {surface_id}"));
        }
        let error = &response["error"];
        if error["code"].as_str() == Some("close_denied")
            && error["reason"].as_str() == Some("pane_ancestor_running")
        {
            return Err(close_pane_veto_message(std::env::consts::OS));
        }
        let code: String = error["code"].as_str().unwrap_or("close_failed").chars().take(64).collect();
        let message: String = error["message"].as_str().unwrap_or("unknown error").chars().take(300).collect();
        return Err(format!("{code}: {message}"));
    }
    // No map lock spans await. For this same target incarnation, confirmation
    // closes whichever attachment is current, not a handle captured before RPC.
    let key = (sock_slug(socket), surface_id);
    if let Some(handle) = state.0.lock().unwrap().remove(&key) {
        handle.abort();
    }
    Ok(())
}

fn close_pane_veto_message(platform: &str) -> String {
    let launcher = match platform {
        "windows" => "Windows Explorer or the Start menu",
        "macos" => "Finder",
        _ => "your desktop launcher",
    };
    format!("Close refused because this app has a live pane ancestor in the selected daemon. Relaunch it from {launcher}, then try again.")
}

#[tauri::command]
async fn feed_list(status: Option<String>) -> Result<Value, String> {
    rpc("feed.list", json!({"status": status})).await
}

/// ★GUI 오퍼레이터 승인(오너 2026-07-15 · R4 2026-08-02 소켓 인지 확장):
/// **지정한 소켓의 데몬**이 쓴 state 디렉토리에서 operator.token 을 읽는다.
/// cysd `state::state_dir`(RC-13) 미러 — unix=소켓의 부모 디렉토리,
/// windows=%LOCALAPPDATA%\cys(기본 데몬) 또는 그 하위 pipe 슬러그 디렉토리(부서 데몬).
///
/// ★부서 데몬 분기가 R4 에서 필요해진 이유: `send_input` 은 부서 워크스페이스 pane 에도 쓰이는데
/// (`socket: Some(...)`), 기본 데몬의 토큰을 붙이면 부서 데몬에서 **불일치**가 되어 오너 GUI
/// 키 입력이 배달 원장에 기록된다(불변식 ② 이탈). 토큰은 반드시 그 pane 이 붙은 데몬의 것이어야 한다.
/// 매 호출 신선 재독(캐시 금지) — 데몬 재시작(churn)마다 토큰이 재발급되기 때문.
/// 부재·빈 파일=None(구 데몬 호환 — 첨부 없이 호출).
fn read_operator_token_for(socket: &std::path::Path) -> Option<String> {
    let dir = operator_token_dir_for(socket)?;
    let tok = std::fs::read_to_string(dir.join("operator.token")).ok()?;
    let tok = tok.trim().to_string();
    (!tok.is_empty()).then_some(tok)
}

/// 소켓이 가리키는 데몬의 **조작자 토큰 파일이 놓이는 폴더**(맥·리눅스 = 소켓의 부모 폴더 · 윈도우 = `%LOCALAPPDATA%\cys` 아래의 파이프 슬러그 폴더).
/// `read_operator_token_for` 가 쓰던 계산을 그대로 뺐다(동작 불변) — 부서 항목 응답 허용 판정(`feed_reply_socket_allowed_with`)이 같은 계산을 쓴다.
fn operator_token_dir_for(socket: &std::path::Path) -> Option<std::path::PathBuf> {
    #[cfg(windows)]
    {
        Some(windows_token_dir(&std::path::PathBuf::from(std::env::var("LOCALAPPDATA").ok()?), &socket.to_string_lossy()))
    }
    #[cfg(not(windows))]
    {
        Some(socket.parent()?.to_path_buf())
    }
}

/// 윈도우 토큰 폴더 계산(순수 — 맥에서도 시험된다). cysd `state::pipe_slug` 미러: `\\.\pipe\<name>` 의 마지막 컴포넌트에서 파일시스템
/// 안전 문자만 남긴다. 기본 데몬(`cys`)은 루트 유지, 부서는 슬러그 하위(격리). ★소켓의 부모 폴더로 비교하면 안 된다 —
/// 윈도우에서는 모든 파이프의 부모가 `\\.\pipe` 로 같아 부서 소켓이 전부 거부된다(Fable 검증 V3).
#[cfg_attr(not(windows), allow(dead_code))]
fn windows_token_dir(local_app_data: &std::path::Path, socket: &str) -> std::path::PathBuf {
    let root = local_app_data.join("cys");
    let last = socket.rsplit(|c| c == '\\' || c == '/').next().unwrap_or("").to_string();
    let slug: String = last.chars().filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_').collect();
    if slug.is_empty() || slug == "cys" {
        root
    } else {
        root.join(slug)
    }
}

/// ★0.14.44 C2 — 사람(앱 화면)이 응답을 보낼 수 있는 소켓인가(순수 — 폴더 계산은 주입).
/// 허용: 본부 소켓, 그리고 세 조건을 **모두** 채우는 부서 소켓뿐 — ① 부서 등록부에 있음 ② 이름 규칙(`cys-dept-<이름>`)에 맞음
/// ③ 그 소켓의 조작자 토큰 폴더가 본부의 그것과 **다름**. ③을 두는 이유: 등록부에 본부와 같은 토큰 폴더의 소켓이 끼어들면 본부 토큰이
/// 엉뚱한 소켓으로 간다(설계 리뷰 1 의 22번). 폴더는 `operator_token_dir_for` 가 끌어낸 것으로 비교한다 — 소켓의 부모 폴더로 비교하면 안 된다
/// (윈도우에서는 모든 파이프의 부모가 같다 · Fable 검증 V3).
fn feed_reply_socket_allowed_with(
    sock: &std::path::Path,
    head: &std::path::Path,
    registered: &[std::path::PathBuf],
    dir_of: &dyn Fn(&std::path::Path) -> Option<std::path::PathBuf>,
) -> bool {
    if sock == head {
        return true;
    }
    if !registered.iter().any(|r| r == sock) {
        return false;
    }
    if dept_name_from_socket(&sock.to_string_lossy()).is_none() {
        return false;
    }
    // 윈도우 파이프: 이름의 마지막 요소가 슬러그 허용 글자만으로 이루어져야 한다 — 슬러그가 글자를 걸러 내므로(`cys-dept-x.` → `cys-dept-x`)
    // 다른 파이프가 부서 x 의 토큰 폴더로 풀리는 길을 닫는다(리뷰 1 의 7번).
    let ss = sock.to_string_lossy();
    if ss.starts_with("\\\\") && !pipe_name_is_slug_exact(&ss) {
        return false;
    }
    match (dir_of(sock), dir_of(head)) {
        (Some(a), Some(b)) => a != b,
        _ => false,
    }
}

type ApprovalDept = (String, std::path::PathBuf, Option<String>);

// The approval view distinguishes a known empty roster from any failed or malformed read.
// Other list_depts consumers intentionally keep their existing startup semantics.
fn read_approval_registry(path: &std::path::Path) -> Result<Vec<ApprovalDept>, String> {
    let mut registry = read_json_or_empty("depts.json", path, Value::Null)?;
    let valid = registry.get("depts").and_then(Value::as_object).is_some_and(|depts| {
        depts.iter().all(|(name, row)| !name.is_empty() && row.is_object() &&
            row.get("socket").is_none_or(|value| value.is_string() || value.is_null()))
    });
    if !valid {
        return Err("department registry unavailable".into());
    }
    fill_canonical_dept_sockets(&mut registry);
    let depts = registry["depts"].as_object().ok_or("department registry unavailable")?;
    let mut out = depts.iter().map(|(name, row)| {
        let socket = row["socket"].as_str().map(std::path::PathBuf::from).ok_or("department socket unavailable")?;
        let label = row["display_name"].as_str().map(str::to_owned);
        Ok((name.clone(), socket, label))
    }).collect::<Result<Vec<_>, &str>>()?;
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ApprovalSocket { Allowed, NotAllowed, RegistryUnknown }

fn approval_socket_with(
    sock: &std::path::Path,
    head: &std::path::Path,
    registered: Option<&[std::path::PathBuf]>,
    dir_of: &dyn Fn(&std::path::Path) -> Option<std::path::PathBuf>,
) -> ApprovalSocket {
    if sock == head { return ApprovalSocket::Allowed; }
    let Some(registered) = registered else { return ApprovalSocket::RegistryUnknown; };
    if feed_reply_socket_allowed_with(sock, head, registered, dir_of) {
        ApprovalSocket::Allowed
    } else {
        ApprovalSocket::NotAllowed
    }
}

fn approval_scope_rows(depts: &[ApprovalDept], head: &std::path::Path) -> Vec<Value> {
    let registered: Vec<_> = depts.iter().map(|(_, path, _)| path.clone()).collect();
    depts.iter().filter(|(_, socket, _)| socket != head).map(|(dept, socket, label)| {
        let replyable = feed_reply_socket_allowed_with(socket, head, &registered, &|p| canonical_dir(operator_token_dir_for(p)));
        json!({"socket": socket.to_string_lossy(), "dept": dept, "display_name": label, "replyable": replyable})
    }).collect()
}

#[tauri::command]
fn approval_scope() -> Value {
    let head = default_socket();
    let registry = read_approval_registry(&depts_registry_path());
    let lanes = registry.as_ref().map(|depts| approval_scope_rows(depts, &head)).unwrap_or_default();
    json!({"base_socket": head.to_string_lossy(), "known": registry.is_ok(), "lanes": lanes})
}

/// 파이프 이름의 마지막 요소가 슬러그 허용 글자(영숫자 · `-` · `_`)로만 이루어졌는가(순수).
fn pipe_name_is_slug_exact(socket: &str) -> bool {
    let last = socket.rsplit(|c| c == '\\' || c == '/').next().unwrap_or("");
    !last.is_empty() && last.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_')
}

/// 토큰 폴더를 실경로로 정규화한다(순수 — 심볼릭 링크를 풀어 본부 폴더와 같은 곳을 가리키는 소켓 경로를 가려낸다). 폴더가 없거나 풀지 못하면 None(= 거부, fail-closed).
fn canonical_dir(dir: Option<std::path::PathBuf>) -> Option<std::path::PathBuf> {
    dir?.canonicalize().ok()
}

fn check_approval_socket(sock: &std::path::Path) -> ApprovalSocket {
    let head = default_socket();
    if sock == head { return ApprovalSocket::Allowed; }
    let registered = read_approval_registry(&depts_registry_path()).ok().map(|depts| {
        depts.into_iter().map(|(_, path, _)| path).collect::<Vec<_>>()
    });
    approval_socket_with(sock, &head, registered.as_deref(), &|p| canonical_dir(operator_token_dir_for(p)))
}

fn feed_reply_socket_allowed(sock: &std::path::Path) -> bool {
    check_approval_socket(sock) == ApprovalSocket::Allowed
}

/// ★0.14.44 C2 — 본부와 등록된 부서의 승인 Feed 를 한꺼번에 묻는다(소켓당 2초 · 동시 · 응답 없는 부서는 빼지 않고 오류 행으로).
/// 반환 `{sockets:[{socket, dept(이름|null=본부), display_name, ok, items, error, replyable}]}` — 본부가 맨 앞, 부서는 이름순.
/// `replyable` = 그 소켓에 이 앱이 응답을 보낼 수 있는가(`feed_reply_socket_allowed` 와 같은 판정 — 화면이 단추를 내릴 근거).
/// 종전 `feed_list`(본부 전용)는 그대로 둔다 — 승인 전환 스케줄러·팔레트 등 다른 호출처는 본부 전용이다.
#[tauri::command]
async fn feed_list_all(status: Option<String>) -> Result<Value, String> {
    use std::time::Duration;
    let head = default_socket();
    let mut targets: Vec<(Option<String>, std::path::PathBuf, Option<String>)> = vec![(None, head.clone(), None)];
    let depts = read_approval_registry(&depts_registry_path()).unwrap_or_default();
    let registered: Vec<std::path::PathBuf> = depts.iter().map(|(_, p, _)| p.clone()).collect();
    for (name, sock, display) in depts {
        targets.push((Some(name), sock, display));
    }
    let handles: Vec<_> = targets
        .iter()
        .map(|(_, sock, _)| {
            let sock = sock.clone();
            let params = json!({"status": status});
            tauri::async_runtime::spawn(async move {
                tokio::time::timeout(Duration::from_secs(2), rpc_oneshot(&sock, "feed.list", params)).await
            })
        })
        .collect();
    let mut rows: Vec<Value> = Vec::new();
    for ((dept, sock, display), h) in targets.iter().zip(handles) {
        let replyable = feed_reply_socket_allowed_with(sock, &head, &registered, &|p| canonical_dir(operator_token_dir_for(p)));
        let (ok, items, error) = match h.await {
            Ok(Ok(Ok(resp))) => (true, resp.get("items").cloned().unwrap_or_else(|| json!([])), Value::Null),
            Ok(Ok(Err(e))) => (false, json!([]), json!(e)),
            Ok(Err(_)) => (false, json!([]), json!("timeout")),
            Err(e) => (false, json!([]), json!(e.to_string())),
        };
        rows.push(json!({
            "socket": sock.to_string_lossy(),
            "dept": dept,
            "display_name": display,
            "ok": ok,
            "items": items,
            "error": error,
            "replyable": replyable,
        }));
    }
    Ok(json!({"sockets": rows}))
}

// ─── S8 휴지통(번들 S8-UI 의 백엔드 절반) ─────────────────────────────────────────────────────
//
// 네 명령 모두 **기지 데몬**만 쓴다 — `socket` 인자를 받지 않는다(휴지통은 기계에 하나이고, 부서
// 데몬은 `base_daemon_only` 로 거절한다). 읽기 둘은 토큰 없이, 쓰기 둘은 **기지 소켓의**
// operator token 을 매 호출 새로 읽어 붙인다(`feed_reply` 의 부착 방식 그대로 · 데몬을 다시
// 띄우면 토큰이 바뀐다). 토큰은 이 백엔드에서만 다루고 화면으로 내보내지 않는다.
//
// ★`rpc_full` 을 쓰는 이유: 데몬의 **error.code** 가 화면까지 살아서 올라가야 한다
// (`not_certifiable`·`producer_active`·`confirm_expired`·`recent_may_be_in_use`·
// `names_not_in_preview`·`busy`·`unsupported_platform_pending_validation`·`base_daemon_only` 를
// 화면이 구분해 문구와 단추를 정한다 — message 만 올리면 전부 한 덩어리가 된다).
fn trash_err(resp: &Value) -> String {
    let code = resp["error"]["code"].as_str().unwrap_or("unknown");
    let msg = resp["error"]["message"].as_str().unwrap_or("");
    format!("{code}: {msg}")
}

/// 읽기 전용 목록 — 토큰 없음. 감사자가 거부당하지 않는 면이다(설계 4.1).
#[tauri::command]
async fn trash_list() -> Result<Value, String> {
    let sock = default_socket();
    let resp = rpc_full(&sock, "trash.list", json!({})).await?;
    if resp["ok"].as_bool() == Some(true) {
        Ok(resp["result"].clone())
    } else {
        Err(trash_err(&resp))
    }
}

/// 읽기 전용 명령 상태 — 토큰 없음.
#[tauri::command]
async fn trash_order(order_id: String) -> Result<Value, String> {
    let sock = default_socket();
    let resp = rpc_full(&sock, "trash.order", json!({"order_id": order_id})).await?;
    if resp["ok"].as_bool() == Some(true) {
        Ok(resp["result"].clone())
    } else {
        Err(trash_err(&resp))
    }
}

/// ★S8 재착륙 §1 — 비동기 미리보기 **기동**. 오너 등급. 즉시 `{job_id}` 로 돌아온다.
///
/// ★이 명령은 **순회를 기다리지 않는다**: 데몬이 배경 스레드를 띄우고 바로 응답하므로 이 호출이
/// 쥐는 공유 연결 셀(`conn_cell(&default_socket())`)의 점유는 **상수시간**이다. 그것이 MJR-6 을
/// 닫는 기제다 — 종전 동기 `trash_preview` 는 순회가 끝날 때까지 그 셀을 쥐고 있어서 그 동안
/// 오너의 키 입력·`surface.send_text`·제어센터 폴링이 **그 뒤에 줄을 섰다**.
#[tauri::command]
async fn trash_preview_start(names: Vec<String>) -> Result<Value, String> {
    let sock = default_socket();
    let mut params = json!({"names": names, "client": "tauri-app"});
    if let Some(tok) = read_operator_token_for(&sock) {
        params["operator_token"] = json!(tok);
    }
    let resp = rpc_full(&sock, "trash.preview_start", params).await?;
    if resp["ok"].as_bool() == Some(true) {
        Ok(resp["result"].clone())
    } else {
        Err(trash_err(&resp))
    }
}

/// ★S8 재착륙 §1 — 비동기 미리보기 **폴링**. 오너 등급. 즉시 상태로 돌아온다.
/// 화면은 500 ms 타이머로 이것을 부른다(델타 §1.3 상태 전이표 넷째 칸).
#[tauri::command]
async fn trash_preview_poll(job_id: String) -> Result<Value, String> {
    let sock = default_socket();
    let mut params = json!({"job_id": job_id, "client": "tauri-app"});
    if let Some(tok) = read_operator_token_for(&sock) {
        params["operator_token"] = json!(tok);
    }
    let resp = rpc_full(&sock, "trash.preview_poll", params).await?;
    if resp["ok"].as_bool() == Some(true) {
        Ok(resp["result"].clone())
    } else {
        Err(trash_err(&resp))
    }
}

/// 명령 — 오너 등급. 미리보기가 준 `confirm_id` 와 `digest` 를 그대로 되보낸다(한 번만 쓰인다).
/// 즉시 `order_id` 로 돌아오고, 결과는 `trash_order` 로 읽는다.
#[tauri::command]
async fn trash_delete(
    confirm_id: String,
    names: Vec<String>,
    digest: String,
) -> Result<Value, String> {
    let sock = default_socket();
    let mut params = json!({"confirm_id": confirm_id, "names": names, "digest": digest,
                            "client": "tauri-app"});
    if let Some(tok) = read_operator_token_for(&sock) {
        params["operator_token"] = json!(tok);
    }
    // ★MJR-4 — 삭제는 **비멱등**이다. 전송 실패를 두 부류로 갈라 올리고, Class 2(전송 불확실)는
    //   코드로 표시해 화면이 「지우지 않았습니다」라고 **말하지 못하게** 한다(델타 §2.2 엄격 금지선).
    //   ⛔재전송은 하지 않는다: `rpc_once` 의 AfterSend 는 이미 재시도 없이 올라오고, 여기서도
    //   다시 보내지 않는다(맹목 재전송은 삭제를 두 번 거는 길이다).
    match rpc_full_classified(&sock, "trash.delete", params).await {
        Ok(resp) => {
            if resp["ok"].as_bool() == Some(true) {
                Ok(resp["result"].clone())
            } else {
                // 데몬의 정형 거부 = Class 1(인텐트 기록 전 명시적 거부) — 사유 코드를 그대로 올린다.
                Err(trash_err(&resp))
            }
        }
        Err((TransportClass::Uncertain, e)) => Err(format!("{TRASH_DELETE_UNCERTAIN_CODE}: {e}")),
        Err((TransportClass::Definite, e)) => Err(e),
    }
}

/// `socket` — 부서 항목에 응답할 때만(없으면 종전처럼 본부). 허용 소켓은 `feed_reply_socket_allowed` 가 가른다(본부 · 세 조건을 채우는 부서).
/// 그 소켓의 조작자 토큰을 **매번 새로** 읽어 붙인다(데몬을 다시 띄우면 바뀐다). 토큰은 이 백엔드에서만 다루고 화면으로 내보내지 않는다.
#[tauri::command]
async fn feed_reply(request_id: String, decision: String, socket: Option<String>) -> Result<(), String> {
    let sock = resolve_socket(&socket);
    if socket.is_some() && !feed_reply_socket_allowed(&sock) {
        return Err("socket_not_allowed: 이 소켓의 항목은 앱에서 처리할 수 없습니다(부서 등록부에 없거나 토큰 폴더가 본부와 같습니다)".to_string());
    }
    // ★GUI 오퍼레이터 승인(오너 2026-07-15): operator.token을 첨부해 §3.2 자기승인 가드의 GUI 오탐
    // (부서 생성 체인 pgid 각인 + surface 미귀속 fail-closed)을 면제한다. 첨부 지점은 이 Tauri 백엔드
    // 단 한 곳 — 공용 cys CLI 무첨부는 워커의 **우발적** 면제만 차단한다(의도적 동일사용자
    // 프로세스는 토큰 파일을 읽어 raw RPC로 우회 가능 — M11 수준·사고 방지용).
    async fn call(sock: &std::path::Path, request_id: &str, decision: &str) -> Result<Value, String> {
        let mut params = json!({"request_id": request_id, "decision": decision});
        if let Some(tok) = read_operator_token_for(sock) {
            params["operator_token"] = json!(tok);
        }
        rpc_full(sock, "feed.reply", params).await
    }
    let mut resp = call(&sock, &request_id, &decision).await?;
    // ★REVIEW1 m4: `owner_gui_required` 도 같은 좁은 창(토큰 회전 경합)에서 난다 — 팀 제안
    // 해소는 operator token 전용(team_spec::reply_allowed)이라, 첫 호출의 파일 읽기와 데몬
    // 재시작(토큰 회전)이 겹치면 방금 읽은 토큰이 이미 낡아 이 코드로 떨어진다. 그대로 두면
    // "팀은 만들었으나 제안 정리 실패" 로만 보여 오너가 재시도 필요성을 모른다(팀 생성 자체는
    // allocate 가 이미 끝낸 뒤라 이 재시도는 순수 해소 재시도이고, allocate 를 다시 부르지
    // 않는다 — 멱등 우려 없음).
    if resp["ok"].as_bool() != Some(true)
        && matches!(
            resp["error"]["code"].as_str(),
            Some("self_approval_denied") | Some("owner_gui_required")
        )
    {
        // 첫 호출의 파일 읽기와 데몬 재시작(토큰 회전)이 겹친 좁은 창 — 신선 재독으로 1회만 재시도.
        resp = call(&sock, &request_id, &decision).await?;
    }
    if resp["ok"].as_bool() == Some(true) {
        Ok(())
    } else {
        // UI가 사유를 분류·표시할 수 있게 코드를 보존해 반환(에러 은폐 제거의 짝).
        Err(format!(
            "{}: {}",
            resp["error"]["code"].as_str().unwrap_or("error"),
            resp["error"]["message"].as_str().unwrap_or("unknown error")
        ))
    }
}

// 「스스로 해결」(0.15.0 · TRACKS §6.4) 앱 명령 세 개 — 승인 둘(목록 · 결정)은 T5b(C5 O-C5-3), 되돌리기는 T6.
//   위의 `repair_office_assets`(화면 자산 복구)와는 무관하다.
//   ★승인 둘은 `feed_reply` 와 같은 두 장치를 그대로 다시 쓴다(새로 만들지 않는다): 부서 소켓 관문
//   (`feed_reply_socket_allowed`) · 그 소켓의 조작자 토큰을 **매번 새로** 읽어 붙인다(`read_operator_token_for`).
//   토큰은 '그 클릭이 주인의 앱에서 왔다'는 증거가 아니다(C5 5.10) — 승인을 만드는 것은 데몬이 띄운 도우미의
//   운영체제 본인 확인이다. `approve` 는 도우미를 **시작만** 하고 곧바로 돌아온다(결과는 사건으로 온다 — 기다리지 않는다).

/// 데몬 응답 → 결과 값 또는 `코드: 문장`(UI 가 사유를 분류·표시할 수 있게 코드를 보존한다).
fn repair_rpc_result(resp: Value) -> Result<Value, String> {
    if resp["ok"].as_bool() == Some(true) {
        Ok(resp["result"].clone())
    } else {
        Err(format!(
            "{}: {}",
            resp["error"]["code"].as_str().unwrap_or("error"),
            resp["error"]["message"].as_str().unwrap_or("unknown error")
        ))
    }
}

/// 승인 **목록 읽기** 하나 — `feed_list_all` 의 읽기와 같은 길(풀 비경유 일회성 연결 + 2초 상한). 답 없는 목록이 그 소켓의
/// 풀 연결을 붙잡지 않으므로 같은 소켓의 회신·결정이 늦어지지 않는다. 메서드는 여기 못박혀 있다 — 결정·승인 단계는 이 길을 타지 않는다.
async fn repair_approval_list_read(sock: &std::path::Path, params: Value) -> Result<Value, String> {
    use std::time::Duration;
    tokio::time::timeout(Duration::from_secs(2), rpc_oneshot(sock, "repair.approval_list", params))
        .await
        .unwrap_or_else(|_| Err("timeout".to_string()))
}

/// 수리 최종 승인 요청 RPC 하나 — 소켓 관문 → 그 소켓의 조작자 토큰(매번 새로) → 호출.
fn repair_approval_params(
    access: ApprovalSocket,
    mut params: Value,
    token: impl FnOnce() -> Option<String>,
) -> Result<Value, String> {
    match access {
        ApprovalSocket::Allowed => {},
        ApprovalSocket::NotAllowed => return Err("socket_not_allowed: 이 소켓의 수리 승인 요청은 앱에서 처리할 수 없습니다".into()),
        ApprovalSocket::RegistryUnknown => return Err("registry_unavailable: 부서 등록부를 확인할 수 없습니다".into()),
    }
    if let Some(token) = token() {
        params["operator_token"] = json!(token);
    }
    Ok(params)
}

async fn repair_approval_rpc(socket: &Option<String>, method: &str, params: Value) -> Result<Value, String> {
    let sock = resolve_socket(socket);
    let access = if socket.is_some() { check_approval_socket(&sock) } else { ApprovalSocket::Allowed };
    let params = repair_approval_params(access, params, || read_operator_token_for(&sock))?;
    if method == "repair.approval_list" {
        return repair_approval_list_read(&sock, params).await;
    }
    repair_rpc_result(rpc_full(&sock, method, params).await?)
}

#[tauri::command]
async fn repair_approval_list(socket: Option<String>) -> Result<Value, String> {
    repair_approval_rpc(&socket, "repair.approval_list", json!({})).await
}

#[tauri::command]
async fn repair_approval_decide(request_id: String, decision: String, socket: Option<String>) -> Result<(), String> {
    let method = match decision.as_str() {
        "approve" => "repair.approval_start",
        "reject" => "repair.approval_reject",
        _ => return Err("invalid_decision: decision 은 approve 또는 reject 입니다".to_string()),
    };
    repair_approval_rpc(&socket, method, json!({ "request_id": request_id })).await.map(|_| ())
}

/// 「스스로 해결」 T6 — 앱의 '직전 수리 되돌리기'(설계 §4-9 · §6-9 (7)): 이 레인에서 가장 최근의 시험 기간·사용 중
/// 수리 한 건을 데몬이 규칙 하나(맞바꾸기)로 되돌린다. 모든 창이 죽어 있어도 동작한다 — 좌석·창을 거치지 않고 데몬
/// 소켓에 직접 두 요청(`repair.list` → `repair.revert`)만 보낸다. 데몬을 띄우지 않는다(부록 A 1-16: `rpc_full` 은
/// 소켓에 붙기만 한다 — 죽은 소켓이면 그 사실을 문장으로 돌려준다). 되돌리기 요청에는 그 소켓의 조작자 토큰을 매번
/// 새로 읽어 붙인다(해석 36 — 사람의 버튼; 토큰은 이 백엔드에서만 다루고 화면으로 내보내지 않는다).
#[tauri::command]
async fn repair_revert_last(socket: Option<String>) -> Result<Value, String> {
    let sock = resolve_socket(&socket);
    let params = repair_revert_last_params(read_operator_token_for(&sock));
    let resp = rpc_full(&sock, "repair.revert", params).await.map_err(|e| {
        format!("데몬에 닿지 못했습니다(앱은 데몬을 띄우지 않습니다) — 되돌리지 않았습니다: {e}")
    })?;
    if resp["ok"].as_bool() == Some(true) {
        Ok(resp["result"].clone())
    } else {
        Err(format!(
            "{}: {}",
            resp["error"]["code"].as_str().unwrap_or("error"),
            resp["error"]["message"].as_str().unwrap_or("unknown error")
        ))
    }
}

/// The request '직전 수리 되돌리기' sends (pure; RULINGS CT11): the DAEMON chooses the most recently
/// applied repair of this lane by the lane's own application evidence (`{"latest": true}`) — the app
/// no longer picks by repair number or by origin.
fn repair_revert_last_params(operator_token: Option<String>) -> Value {
    let mut params = json!({"latest": true});
    if let Some(tok) = operator_token {
        params["operator_token"] = json!(tok);
    }
    params
}

// ═══════════════════════════════════════════════════════════════════════════════════════════════
// 0.14.44 WP-B B5·B6 — 오피스 브리지 건강 확인(`office_health`)과 화면 자산 복구(`repair_office_assets`)
//
// ★건강 확인 탐침은 lib 도우미(`cys::bridge_probe_get` — 데몬 감독과 같은 코드)를 쓴다(아래 별칭). 탐침의 정의 = 접속 → 0.3초 → `GET /health` → 전송 뒤 5초 안에 200 과 본문
//   min(Content-Length, 64KB) 바이트 · 404 면 같은 꼴로 `/world`. 판정(`office_health_value`)과 화면 계약은 이 파일이 가진다.
// ★화면 안(127.0.0.1:8642 에서 온 내용)은 이 명령을 부를 수 없다 — capabilities 에 `remote` 가 없고 tauri 가 원격 출처의 앱 명령을
//   기본 거부한다(`tauri-2.11.2/src/webview/mod.rs:1818-1822`). 핀: `office_iframe_has_no_ipc_path`.
// ═══════════════════════════════════════════════════════════════════════════════════════════════

use cys::{
    bridge_parse_head as office_parse_head, bridge_probe_get as office_probe_get, BridgeProbeError as OfficeProbeError,
    BridgeProbeReply as OfficeProbeReply, BRIDGE_PROBE_BODY_CAP as OFFICE_PROBE_BODY_CAP, OFFICE_BRIDGE_PORT,
};
/// B6 파일당 복구 명령의 시간 상한(설계 B6).
const OFFICE_REPAIR_TIMEOUT_SECS: u64 = 10;
/// B6-2 윈도우의 [복구] 단추 — CI 윈도우 레인(데몬·브리지가 도는 중의 실행)과 실기 확인을 통과하기 전에는 꺼 둔다.
/// 켜는 것은 코드 변경이고 릴리스 결재 사항이다(설계 B6 · §5-4 ㉥).
const OFFICE_REPAIR_WINDOWS_BUTTON: bool = false;
/// 화면 자산 세 파일 — (`/health` 의 `assets` 키, 팩 상대경로).
const OFFICE_ASSET_FILES: [(&str, &str); 3] = [
    ("office3d_html", "web/office3d.html"),
    ("office_boot_js", "web/office-boot.js"),
    ("three_module_js", "web/vendor/three.module.js"),
];
/// 앱 세션당 자동 복구 1회 상한(설계 B6-2).
static OFFICE_AUTO_REPAIR_TRIED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 건강 확인 결과를 화면 계약으로 모은다(순수 — 탐침은 주입).
/// `/health` 가 200 이면 그 본문에서 기동 식별자·팩 버전·자산 유무를 읽고, 404 면(옛 스크립트) 같은 꼴로 `/world` 를 본다(legacy).
/// ok = 탐침 통과(상태 200 ∧ 본문을 다 받음). 반환 키: ok · reachable · reason · legacy · boot_id · pack_version · assets_missing(팩 상대경로 목록).
fn office_health_value(probe: &dyn Fn(&str) -> Result<OfficeProbeReply, OfficeProbeError>) -> Value {
    let fail = |reachable: bool, reason: String, legacy: bool| {
        json!({"ok": false, "reachable": reachable, "reason": reason, "legacy": legacy,
               "boot_id": Value::Null, "pack_version": Value::Null, "assets_missing": Vec::<String>::new()})
    };
    let err_reason = |e: &OfficeProbeError| match e {
        OfficeProbeError::NoConnect => ("no_connect".to_string(), false),
        OfficeProbeError::NoResponse => ("no_response".to_string(), true),
        OfficeProbeError::BadReply => ("bad_reply".to_string(), true),
    };
    match probe("/health") {
        Ok(r) if r.status == 200 && r.complete => {
            let v: Value = serde_json::from_slice(&r.body).unwrap_or(Value::Null);
            let boot_id = v.get("boot_id").and_then(|x| x.as_str()).map(|s| s.to_string());
            let pack_version = v.get("pack_version").and_then(|x| x.as_str()).map(|s| s.to_string());
            // 자산: `assets` 객체가 있을 때만 판정한다 — 키가 없거나 모양이 다르면 '모름'(빈 목록 · 지어내지 않는다). false 인 것만 없는 것.
            let mut missing: Vec<String> = Vec::new();
            if let Some(a) = v.get("assets").and_then(|x| x.as_object()) {
                for (key, rel) in OFFICE_ASSET_FILES {
                    if a.get(key).and_then(|x| x.as_bool()) == Some(false) {
                        missing.push(rel.to_string());
                    }
                }
            }
            json!({"ok": true, "reachable": true, "reason": "ok", "legacy": false,
                   "boot_id": boot_id, "pack_version": pack_version, "assets_missing": missing})
        }
        Ok(r) if r.status == 404 => match probe("/world") {
            Ok(w) if w.status == 200 && w.complete => json!({"ok": true, "reachable": true, "reason": "ok", "legacy": true,
                "boot_id": Value::Null, "pack_version": Value::Null, "assets_missing": Vec::<String>::new()}),
            Ok(w) => fail(true, format!("status_{}", w.status), true),
            Err(e) => {
                let (reason, reachable) = err_reason(&e);
                fail(reachable, reason, true)
            }
        },
        Ok(r) => fail(true, if r.status == 200 { "incomplete".to_string() } else { format!("status_{}", r.status) }, false),
        Err(e) => {
            let (reason, reachable) = err_reason(&e);
            fail(reachable, reason, false)
        }
    }
}

/// 자산 복구의 실행 방식(순수) — `auto`(자동 실행 + 단추) · `button`(단추만) · `none`(안내 문구만).
/// 윈도우: 자동 없음, 단추는 `windows_button` 플래그 뒤(꺼져 있으면 none). 그 밖(맥·리눅스): 정책 파일이 끄지 않았으면 auto, 껐으면 button.
fn office_repair_mode(is_windows: bool, policy_off: bool, windows_button: bool) -> &'static str {
    if is_windows {
        if windows_button {
            "button"
        } else {
            "none"
        }
    } else if policy_off {
        "button"
    } else {
        "auto"
    }
}

/// 정책 파일의 `CYS_OFFICE_ASSET_REPAIR` 값이 '끔'인가 — 0 · "0" · false 만 끈다(그 밖·키 없음은 기본 = 켬). 끄는 값만 받는다.
fn office_policy_value_is_off(v: Option<&Value>) -> bool {
    match v {
        Some(Value::Number(n)) => n.as_i64() == Some(0),
        Some(Value::String(s)) => s.trim() == "0",
        Some(Value::Bool(b)) => !*b,
        _ => false,
    }
}

fn office_asset_repair_policy_off() -> bool {
    let path = cys::home_dir().join(".cys").join("policy.json");
    let Ok(text) = std::fs::read_to_string(&path) else { return false };
    let Ok(v) = serde_json::from_str::<Value>(strip_utf8_bom(&text)) else { return false };
    office_policy_value_is_off(v.get("CYS_OFFICE_ASSET_REPAIR"))
}

/// B5 — 오피스 브리지 건강 확인. 오피스 탭이 보이는 동안 화면이 부른다(실리지 않았을 때 3초 · 3분 뒤 15초 간격 — 간격은 화면이 정한다).
/// 반환: office_health_value 의 키 + `repair`(auto|button|none — B6 의 실행 방식).
#[tauri::command]
async fn office_health() -> Result<Value, String> {
    let mut v = tokio::task::spawn_blocking(|| office_health_value(&|p| office_probe_get(OFFICE_BRIDGE_PORT, p)))
        .await
        .map_err(|e| e.to_string())?;
    let mode = office_repair_mode(cfg!(windows), office_asset_repair_policy_off(), OFFICE_REPAIR_WINDOWS_BUTTON);
    if let Some(o) = v.as_object_mut() {
        o.insert("repair".into(), json!(mode));
    }
    Ok(v)
}

/// 자식 프로세스를 시간 상한 안에서 기다린다 — 표준입력은 닫고(물려주면 질문을 기다리며 멈춘 실측이 있다 · R8) 출력은 버린다.
/// 상한을 넘기면 그 프로세스만 끝낸다(`Child::kill` — 그룹 신호 아님). 성공 = 종료코드 0.
fn run_command_with_timeout(mut cmd: std::process::Command, limit: std::time::Duration) -> Result<(), String> {
    use std::process::Stdio;
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let mut child = cmd.spawn().map_err(|e| format!("spawn: {e}"))?;
    let deadline = std::time::Instant::now() + limit;
    loop {
        match child.try_wait() {
            Ok(Some(st)) => {
                return if st.success() { Ok(()) } else { Err(format!("exit {}", st.code().map(|c| c.to_string()).unwrap_or_else(|| "signal".into()))) };
            }
            Ok(None) => {
                if std::time::Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("timeout".into());
                }
                std::thread::sleep(std::time::Duration::from_millis(40));
            }
            Err(e) => return Err(format!("wait: {e}")),
        }
    }
}

/// 동봉 CLI 의 `pack-heal --missing-only <rel>` 한 번 — 사이드카 실행 도우미(`sealed_sidecar_cys`)로 띄운다(새 스폰 지점을 만들지 않는다 · 독립 검증 X14).
fn run_pack_heal_missing_only(rel: &str) -> Result<(), String> {
    let cmd = sealed_sidecar_cys(&["pack-heal", "--missing-only", rel]);
    run_command_with_timeout(cmd, std::time::Duration::from_secs(OFFICE_REPAIR_TIMEOUT_SECS))
}

/// B6 — 없는 화면 자산만 되살린다(순수 조율 — 팩 폴더·앱 버전·실행기는 주입).
/// 순서: ① 팩 버전 표식(`.pack-version`)이 앱 버전과 같을 때만(다르면 `version_mismatch` — 판이 섞인다) ② 없는 파일 고르기(없으면 `nothing_missing` · 명령은 한 번도 안 부른다)
/// ③ 병합 대기 원장에 항목이 이미 있는 파일은 건드리지 않는다(`skipped` — 사용자가 손댄 이력) ④ 나머지를 한 번에 하나씩 실행하고 파일이 실제로 생겼는지 확인한다.
/// 반환 status: repaired · partial · failed · ledger_entry · nothing_missing · version_mismatch.
fn repair_office_assets_with(dir: &std::path::Path, app_version: &str, run: &mut dyn FnMut(&str) -> Result<(), String>) -> Value {
    let disk_version = std::fs::read_to_string(dir.join(".pack-version")).ok().map(|s| s.trim().to_string());
    if disk_version.as_deref() != Some(app_version) {
        return json!({"status": "version_mismatch", "pack_version": disk_version, "app_version": app_version,
                      "repaired": Vec::<String>::new(), "failed": Vec::<String>::new(), "skipped": Vec::<String>::new()});
    }
    let missing: Vec<&str> = OFFICE_ASSET_FILES.iter().map(|(_, rel)| *rel).filter(|rel| !dir.join(rel).is_file()).collect();
    if missing.is_empty() {
        return json!({"status": "nothing_missing", "repaired": Vec::<String>::new(), "failed": Vec::<String>::new(), "skipped": Vec::<String>::new()});
    }
    let ledger = cys::pack::load_merge_pending(dir);
    let (mut repaired, mut failed, mut skipped) = (Vec::<String>::new(), Vec::<String>::new(), Vec::<String>::new());
    for rel in &missing {
        if ledger.contains_key(*rel) {
            skipped.push((*rel).to_string());
            continue;
        }
        match run(rel) {
            Ok(()) if dir.join(rel).is_file() => repaired.push((*rel).to_string()),
            _ => failed.push((*rel).to_string()),
        }
    }
    let status = if repaired.len() == missing.len() {
        "repaired"
    } else if repaired.is_empty() && failed.is_empty() {
        "ledger_entry"
    } else if repaired.is_empty() {
        "failed"
    } else {
        "partial"
    };
    json!({"status": status, "repaired": repaired, "failed": failed, "skipped": skipped})
}

/// B6 — 앱 백엔드 명령. 오피스 탭이 `/health` 에서 '자산이 없다'를 보면 화면이 부른다.
/// `manual` = 사람이 단추를 눌렀는가. 자동(manual=false)은 실행 방식이 auto 일 때만, 앱 세션당 1회 — 두 번째부터는 `already_tried`.
/// 윈도우는 자동 없음, 단추는 플래그 뒤(꺼져 있으면 `unavailable`). 정책 파일 `CYS_OFFICE_ASSET_REPAIR: 0` 이면 자동은 `auto_disabled`(단추만).
#[tauri::command]
async fn repair_office_assets(manual: Option<bool>) -> Result<Value, String> {
    let manual = manual.unwrap_or(false);
    let mode = office_repair_mode(cfg!(windows), office_asset_repair_policy_off(), OFFICE_REPAIR_WINDOWS_BUTTON);
    if mode == "none" {
        return Ok(json!({"status": "unavailable"}));
    }
    if !manual {
        if mode != "auto" {
            return Ok(json!({"status": "auto_disabled"}));
        }
        if OFFICE_AUTO_REPAIR_TRIED.swap(true, std::sync::atomic::Ordering::SeqCst) {
            return Ok(json!({"status": "already_tried"}));
        }
    }
    tokio::task::spawn_blocking(|| {
        let dir = cys::pack::pack_dir();
        repair_office_assets_with(&dir, env!("CARGO_PKG_VERSION"), &mut |rel| run_pack_heal_missing_only(rel))
    })
    .await
    .map_err(|e| e.to_string())
}

/// Attach: 부서 소켓의 surface PTY 출력을 base64 이벤트로 webview에 스트리밍.
/// 이벤트명은 (소켓 slug, surface_id)로 데몬 간 충돌을 막고, 그 이름을 반환해 UI가 구독한다
/// (백엔드 단일 진실 — UI 독립 재계산 금지, 검증 mustFix).
#[tauri::command]
async fn attach_surface(socket: Option<String>, surface_id: u64) -> Result<Value, String> {
    // 이벤트명만 반환 — 실제 스트림은 start_surface_stream이 시작한다. UI가 이 이름으로 listen을
    // 먼저 등록한 뒤 start를 호출해야, 데몬이 attach 직후 보내는 초기 화면 snapshot(프롬프트)이
    // listen 등록 전에 emit돼 유실되는 race(런치 시 첫 pane 빈 화면)를 차단한다.
    let sock = resolve_socket(&socket);
    let slug = sock_slug(&sock);
    Ok(json!({
        "output_event": format!("surface-output-{slug}-{surface_id}"),
        "exited_event": format!("surface-exited-{slug}-{surface_id}"),
    }))
}

/// 실제 PTY 스트림 시작 — 이전 핸들 abort + connect + surface.attach + 초기 화면 snapshot + live 스트림.
/// UI는 attach_surface로 이벤트명을 받아 listen을 등록한 뒤 이 명령을 호출한다(snapshot 유실 방지).
#[tauri::command]
async fn start_surface_stream(
    app: AppHandle,
    state: State<'_, Attachments>,
    socket: Option<String>,
    surface_id: u64,
) -> Result<(), String> {
    let sock = resolve_socket(&socket);
    let slug = sock_slug(&sock);
    let key = (slug.clone(), surface_id);
    if let Some(prev) = state.0.lock().unwrap().remove(&key) {
        prev.abort();
    }
    let event_name = format!("surface-output-{slug}-{surface_id}");
    let event_exited = format!("surface-exited-{slug}-{surface_id}");
    let (en, ee) = (event_name.clone(), event_exited.clone());
    let handle = tauri::async_runtime::spawn(async move {
        let Ok(mut stream) = connect_to(&sock).await else {
            let _ = app.emit(&ee, ());
            return;
        };
        let req =
            json!({"id": 1, "method": "surface.attach", "params": {"surface_id": surface_id}});
        let mut line = serde_json::to_vec(&req).unwrap_or_default();
        line.push(b'\n');
        if stream.write_all(&line).await.is_err() {
            let _ = app.emit(&ee, ());
            return;
        }
        let mut reader = BufReader::new(stream);
        let mut ack = String::new();
        // ack 검증 — not_found 등 에러 ack에서 read 블록·무신호 죽은 pane이 되지 않게
        if reader.read_line(&mut ack).await.unwrap_or(0) == 0 {
            let _ = app.emit(&ee, ());
            return;
        }
        let ack_v: Value = serde_json::from_str(ack.trim()).unwrap_or(Value::Null);
        if ack_v["ok"].as_bool() != Some(true) {
            let _ = app.emit(&ee, ());
            return;
        }
        let mut buf = [0u8; 8192];
        loop {
            match reader.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let b64 = base64::engine::general_purpose::STANDARD.encode(&buf[..n]);
                    if app.emit(&en, b64).is_err() {
                        break;
                    }
                }
            }
        }
        let _ = app.emit(&ee, ());
    });
    state.0.lock().unwrap().insert(key, handle);
    Ok(())
}

/// ★C (0.14.52 update repair, design rev9 section 0): the deadline of one readiness probe.
const DAEMON_ANSWER_DEADLINE: std::time::Duration = std::time::Duration::from_secs(2);

/// Why one `system.identify` probe did not answer (A2's stop plan). Only `TimedOut` is the hung shape (the socket
/// accepts, the daemon never replies); a refused connect, a missing socket or an error reply is `Failed`.
#[cfg_attr(not(unix), allow(dead_code))]
#[derive(Debug, PartialEq)]
enum IdentifyMiss {
    TimedOut,
    Failed,
}

/// ★A2: one `system.identify` on a private single-use connection (`rpc_oneshot`, never the pooled one) under ONE hard
/// elapsed limit `deadline` over the whole call: connect, write and read together. On timeout the future is dropped and its connection closes with it, so the shared
/// pool (conn_cell) is not desynchronized. It only judges (CEO ruling 5, absolute condition;
/// `c_probe_and_a2_never_stop_a_process_source_pin`). The readiness rows use `probe_readiness` instead (C-LOUD).
#[cfg_attr(not(unix), allow(dead_code))]
async fn identify_within(
    socket: &std::path::Path,
    deadline: std::time::Duration,
) -> Result<Value, IdentifyMiss> {
    match tokio::time::timeout(deadline, rpc_oneshot(socket, "system.identify", json!({}))).await {
        Ok(Ok(v)) => Ok(v),
        Ok(Err(_)) => Err(IdentifyMiss::Failed),
        Err(_) => Err(IdentifyMiss::TimedOut),
    }
}

/// ★C-LOUD (0.14.52 update repair, CEO ruling 2026-10-19 option B: C is loud only): what one readiness probe saw.
#[derive(Debug, PartialEq)]
enum Readiness {
    /// `system.identify` answered `ok` within the deadline.
    Answers,
    /// The socket accepted the connection, but no `ok` answer came within the deadline (`why`: no reply, an error reply,
    /// or a close without a reply). A process holds the socket, so this is never a reason to start a cysd.
    NotAnswering(String),
    /// The connect itself failed (no socket file, nobody listening): the base "no daemon". The only shape after which
    /// rows 3 and 5 may start one.
    Unreachable,
}

/// ★C-LOUD: one readiness probe on a private single-use connection (never the pooled one). Two phases, bounded
/// differently: (1) the connect is the base presence check, unchanged and NOT bounded here (Unix: returns at once,
/// accepted or refused; Windows: `connect_to` retries a busy pipe for up to `cys::PIPE_BUSY_RETRY_DEADLINE`, 5 s), so the
/// spawn decision stays the base one; (2) the exchange on that connection (write the `system.identify` request, read one
/// reply line) runs under `deadline` as one hard elapsed limit. Dropping the timed-out future closes the connection. It
/// only judges (CEO ruling 5, absolute condition; `c_probe_and_a2_never_stop_a_process_source_pin`).
async fn probe_readiness(socket: &std::path::Path, deadline: std::time::Duration) -> Readiness {
    let Ok(stream) = connect_to(socket).await else {
        return Readiness::Unreachable;
    };
    let mut conn = Some(BufReader::new(stream));
    let mut line = serde_json::to_vec(&json!({"id": 1, "method": "system.identify", "params": {}})).unwrap_or_default();
    line.push(b'\n');
    match tokio::time::timeout(deadline, rpc_once(socket, &mut conn, &line)).await {
        Err(_) => Readiness::NotAnswering("확인 요청(system.identify)에 답이 없음".into()),
        Ok(Err(RpcErr::BeforeSend(e) | RpcErr::AfterSend(e))) => {
            Readiness::NotAnswering(format!("확인 요청(system.identify) 뒤 답 없이 실패: {e}"))
        }
        Ok(Ok(resp)) => match serde_json::from_str::<Value>(resp.trim()) {
            Ok(v) if v["ok"].as_bool() == Some(true) => Readiness::Answers,
            Ok(v) => Readiness::NotAnswering(format!(
                "확인 요청(system.identify)에 오류 응답: {}",
                v["error"]["message"].as_str().unwrap_or("unknown error")
            )),
            Err(e) => Readiness::NotAnswering(format!("확인 요청(system.identify)의 응답을 읽을 수 없음: {e}")),
        },
    }
}

/// ★C (rows 4, 5): poll until the daemon answers (no spawn here). `attempts` x 100 ms (the budget of the removed
/// `wait_for_connect`) bounds when a try may START, not the wall time: before each try the time left is computed; the
/// try's connect is not bounded (see `probe_readiness`), its exchange is bounded by the smaller of the time left and 2 s,
/// and a 100 ms pause follows a try that got no answer. So the call returns within the budget + the last try's connect
/// time + 100 ms (on Unix the connect returns at once; on Windows a busy pipe can hold it for up to 5 s).
/// Result: `Answers` as soon as a try answers; otherwise `NotAnswering` if ANY try was accepted but not answered
/// (★C-LOUD-STICKY: a later failed connect does not replace it, because the same daemon's backlog fills with unaccepted
/// connections and then refuses them - measured on Darwin - so a refusal after an accept is not "no daemon");
/// `Unreachable` only if no try ever connected. Design row 1: the old helper served only rows 4 and 5, so the call sites
/// changed and the presence helper was removed.
async fn wait_for_readiness(socket: &std::path::Path, attempts: u32) -> Readiness {
    let budget = readiness_budget(attempts);
    let started = std::time::Instant::now();
    let mut last = Readiness::Unreachable;
    loop {
        let left = budget.saturating_sub(started.elapsed());
        if left.is_zero() {
            return last;
        }
        match probe_readiness(socket, left.min(DAEMON_ANSWER_DEADLINE)).await {
            Readiness::Answers => return Readiness::Answers,
            // ★C-LOUD-STICKY: accepted-but-unanswered evidence is never downgraded to "no daemon".
            Readiness::Unreachable if matches!(last, Readiness::NotAnswering(_)) => {}
            seen => last = seen,
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
}

/// The wait budget of `wait_for_readiness(.., attempts)` (the removed `wait_for_connect`'s `attempts` x 100 ms).
fn readiness_budget(attempts: u32) -> std::time::Duration {
    std::time::Duration::from_millis(100 * u64::from(attempts))
}

/// ★C (row 4): the post-spawn wait, 40 x 100 ms = 4 s, as before. ★C (row 5): the launchd-owned boot wait, 5 s.
const ROW4_ATTEMPTS: u32 = 40;
const ROW5_ATTEMPTS: u32 = 50;

/// ★C-LOUD: the head of every "accepts but does not answer" error. The boot keys on it (`is_not_answering`).
const DAEMON_NOT_ANSWERING: &str = "cysd 가 연결은 받지만 응답하지 않습니다";

/// ★C-LOUD: the specific error of rows 3, 4 and 5 for a daemon that accepts but does not answer. `waited` = the whole
/// check window this decision gave the daemon (row 3: one 2 s probe; rows 4/5: the 4 s / 5 s wait), so the user reads
/// the wait that matters, not the slice the last try happened to have left (gemini R1 minor 1 on e18372bb).
/// `spawned` = row 4 (this call started a cysd before waiting).
fn not_answering_error(why: &str, waited: std::time::Duration, spawned: bool) -> String {
    let what = if spawned {
        "cysd 를 띄운 뒤에도 답이 없었습니다"
    } else {
        "새 cysd 를 띄우지 않았고, 떠 있는 cysd 를 멈추지도 않았습니다"
    };
    format!("{DAEMON_NOT_ANSWERING} ({why}, 확인 시간 {}초) — {what}", waited.as_secs())
}

fn is_not_answering(e: &str) -> bool {
    e.starts_with(DAEMON_NOT_ANSWERING)
}

/// ★C-LOUD (option ii, head 2026-10-19): at boot a daemon that accepts but does not answer is announced, not waited
/// for: one stderr line and the `daemon-error` text (`emit`), after which the caller goes on as base did (`daemon-ready`,
/// event forwarder, the UI's degraded mode for a daemon that accepts and does not answer). It starts and stops nothing.
fn announce_not_answering(e: String, emit: impl FnOnce(String)) {
    eprintln!("[cys-app] {e}");
    emit(e);
}

/// ★C-LOUD (rows 5 and 3): the boot's first daemon step. launchd-owned: wait up to 5 s for an answer; only a failed
/// connect falls back to starting a sibling (`ensure_daemon_on`); a daemon that accepts but does not answer is
/// reported, not replaced. Not launchd-owned: `ensure_daemon_on`. A not-answering result is announced and the boot
/// goes on (`Ok`); any other result is returned as before (the retry loop handles an `Err`).
async fn boot_first_daemon_step(
    socket: &std::path::Path,
    launchd_owns: bool,
    reset_in_progress: impl FnOnce() -> bool,
    spawn: impl FnOnce() -> Result<(), String>,
    emit_error: impl FnOnce(String),
) -> Result<(), String> {
    let result = if launchd_owns {
        // ★C (row 5): the launchd-owned daemon is ready when it answers (same 5 s budget as before).
        match wait_for_readiness(socket, ROW5_ATTEMPTS).await {
            Readiness::Answers => Ok(()),
            Readiness::NotAnswering(why) => Err(not_answering_error(&why, readiness_budget(ROW5_ATTEMPTS), false)),
            Readiness::Unreachable => {
                eprintln!("[cys-app] launchd-owned cysd not ready in 5s — 형제 spawn 폴백");
                ensure_daemon_on(socket, reset_in_progress, spawn).await
            }
        }
    } else {
        ensure_daemon_on(socket, reset_in_progress, spawn).await
    };
    match result {
        Err(e) if is_not_answering(&e) => {
            announce_not_answering(e, emit_error);
            Ok(())
        }
        other => other,
    }
}

/// 앱 첫 실행 시 cysd를 launchd에 자동등록(RunAtLoad·KeepAlive) — 재부팅 후에도 데몬 생존.
/// 수동 `cys daemon install`의 opt-in을 자동화한다(`cys::launchd`와 plist 포맷 단일화).
/// 반환값 = **launchd가 cysd 기동을 책임지는가**. true면 setter가 수동 spawn을 건너뛰고
/// launchd-owned cysd의 socket-ready를 폴링해야 한다(중복 spawn·flock 경합 방지 — codex BLOCKER).
#[cfg(target_os = "macos")]
async fn maybe_autoregister_launchd() -> bool {
    // 번들 동봉 cysd 절대경로(ensure_daemon과 동일 규칙) — current_exe()=.../Contents/MacOS/cys-app,
    // 그 parent 가 곧 <bundle>/Contents/MacOS(=classify_bundle_dir 입력)이자 형제 cysd 의 디렉터리다.
    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(_) => return false,
    };
    let macos_dir = match exe.parent() {
        Some(d) => d,
        None => return false,
    };
    // ★번들 위치 가드: plist 를 쓰기 **전에** 실행 번들 위치를 분류해 **Canonical(/Applications·
    // ~/Applications)만** 자동등록한다. 명시 사용자설치(plan_cli_install)와 **같은 기준**이다
    // — D5(2026-08-23)로 저쪽도 NonStandard 를 거부하면서 판정이 수렴했다: 휘발/이동 경로 — Translocated
    // (/AppTranslocation/…)·Backup(cys.app.bak*/prev*)·NonStandard(~/Downloads·/Volumes/USB 등) — 가
    // plist ProgramArguments 에 각인되면 언마운트·삭제·앱 이동 시 죽은 경로 데몬을 무한 스폰한다(사용자
    // "손상됨"·앱 반복소실의 근본원인). 비-Canonical 은 자동등록만 skip 하고 ensure_daemon 런타임 폴백
    // (휘발성 데몬)으로 안전하게 흐른다.
    let kind = classify_bundle_dir(macos_dir);
    if !autoregister_allowed(&kind) {
        eprintln!(
            "[cys-app] launchd autoregister skipped: 비정규 실행 위치({kind:?}) — \
             Finder에서 cys.app을 Applications로 옮겨 다시 여세요"
        );
        return false;
    }
    // 형제 cysd가 없으면 보류(기존 동작 보존).
    let daemon = macos_dir.join("cysd");
    if !daemon.exists() {
        return false;
    }
    let running = connect().await.is_ok();
    match cys::launchd::register_if_absent(&daemon, running) {
        Ok(outcome) => {
            eprintln!("[cys-app] launchd autoregister: {outcome:?}");
            cys::launchd::launchd_will_serve(outcome)
        }
        Err(e) => {
            eprintln!("[cys-app] launchd autoregister skipped: {e}");
            false
        }
    }
}

/// 첫 기동 온보딩 공용 단계 — `cys init-pack`으로 팩 파일 + Claude SessionStart hook 등록.
/// install은 preserve, hook은 중복 dedup(already→skip·.bak-cys 무변경)이라 **멱등** — 반복 실행해도
/// 안전하다. 호출은 setup의 needs_gui_onboard 게이트(.gui-onboarded 마커)로 조건화된다(v4 · 2026-07-12):
/// 마커 부재(신선 머신·직전 실패)·버전 불일치(업그레이드)에만 실행 — 평시 부트 비용 제거.
/// Windows·macOS 온보딩이 공유한다(autostart는 OS별로 분리: Windows=schtasks·macOS=launchd).
/// 반환 = init-pack 성공 여부(★hook 등록 실패도 rc=1 — cys.rs run_init_pack). false면 호출자가
/// 마커를 기록하지 않아 다음 부트에 재시도된다(best-effort + 재시도 내장). 실패해도 세션은 진행.
#[cfg(any(windows, target_os = "macos"))]
fn onboard_init_pack(cys: &std::path::Path) -> bool {
    let mut init = std::process::Command::new(cys);
    init.arg("init-pack");
    no_console(&mut init);
    match init.status() {
        Ok(s) if s.success() => {
            eprintln!("[cys-app] onboarding: init-pack ok");
            true
        }
        Ok(s) => {
            eprintln!("[cys-app] onboarding: init-pack exited {s}");
            false
        }
        Err(e) => {
            eprintln!("[cys-app] onboarding: init-pack spawn failed: {e}");
            false
        }
    }
}

/// Windows 첫 기동 온보딩(RC-1) — 순정 Windows엔 hook 자동등록 경로가 없어 "너는 마스터다"
/// 부트스트랩(SessionStart hook)이 미발동했다(T1 증상①).
/// ① `onboard_init_pack`: 팩 + Claude hook 등록(멱등).
/// ② `cys daemon install`: 기존 schtasks ONLOGON 자동기동 등록 재사용(cys.rs `run_daemon_cmd` 의 `schtasks /Create /XML … /F` — 멱등).
#[cfg(windows)]
fn maybe_windows_onboard() -> bool {
    let cys = resolve_sidecar("cys.exe");
    let init_ok = onboard_init_pack(&cys);
    // ② autostart 등록 (기존 cys daemon install = schtasks ONLOGON 재사용, /F 멱등)
    let mut reg = std::process::Command::new(&cys);
    reg.arg("daemon").arg("install");
    no_console(&mut reg);
    let reg_ok = match reg.status() {
        Ok(s) if s.success() => {
            eprintln!("[cys-app] windows onboarding: daemon install (schtasks) ok");
            true
        }
        Ok(s) => {
            eprintln!("[cys-app] windows onboarding: daemon install exited {s}");
            false
        }
        Err(e) => {
            eprintln!("[cys-app] windows onboarding: daemon install spawn failed: {e}");
            false
        }
    };
    // 둘 다 성공해야 완료 — 부분 실패는 마커 미기록 → 다음 부트 재시도(멱등이라 안전).
    init_ok && reg_ok
}

/// macOS 첫 기동 온보딩 — Windows 온보딩의 대칭(RC-17·T5). macOS DMG 소비자는 launchd
/// 자동시작(maybe_autoregister_launchd)만 있고 hook 자동등록 경로가 없어 "너는 마스터다"
/// 부트스트랩이 미발동했다. autostart는 launchd가 담당하므로 여기서는 Windows와 대칭으로
/// 팩+Claude hook만 등록한다. init-pack 멱등 — 기존 사용자에 재실행돼도 무해(already→skip·.bak-cys 불변).
#[cfg(target_os = "macos")]
fn maybe_macos_onboard() -> bool {
    let cys = resolve_sidecar("cys");
    onboard_init_pack(&cys)
}

/// Windows: GUI(windows_subsystem)가 콘솔 바이너리(cys/cysd/python3)를 스폰할 때 콘솔 창이
/// 뜨지 않게 CREATE_NO_WINDOW 를 붙인다(검은 빈 Windows Terminal 창·ConPTY 오염 방지). 타 OS 무동작.
fn no_console(cmd: &mut std::process::Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    {
        let _ = cmd;
    }
}

/// ★W3(2026-08-29 · 설치 중 라이벌 데몬 차단): GUI 가 낳는 **관측·업데이트류** 사이드카
/// `cys` 커맨드의 단일 조립점 — `CYS_NO_AUTOSTART=1` 봉인 포함. 소켓이 죽어 있으면 모든
/// `cys` 호출이 autostart 게이트(cys.rs connect)로 **그 순간의 $INSTDIR 바이트**를 cysd 로
/// 띄우므로, 설치기가 파일을 갈아끼우는 창에서는 반쯤 추출된 바이너리가 **라이벌 데몬**으로
/// 부팅한다(스펙 W3 · 2026-08-28 감사 근본원인). 진단(agent-detect)·업데이트 팩 반영(init-pack)·
/// 재시작 전 drain 은 "데몬이 죽어 있으면 그냥 실패해도 되는" 경로라 autostart 를 봉인한다 —
/// cysd 형제 스폰 규약(`.no_autostart()` · lib.rs `daemon_spawned_cli_children_seal_autostart`)의
/// GUI 대칭이며, 호출부마다 `.env` 한 줄씩 더하면 새 스폰이 생길 때 또 빠지므로 조립점 하나에
/// 둔다(inject_runtime_path 와 같은 논거).
///
/// ★범위 계약(스펙 W3 명시): pane env(사용자가 직접 치는 `cys`)는 건드리지 않는다 — 사용자
/// CLI 의 autostart 는 주인님 앵커다. 사용자 버튼류 스폰(start_master·run_skill 등)과 rotate
/// 계열 drain 의 편입은 master 결정 사안이라 이 조립점을 태우지 않았다(SPAWN-MAP §C-3).
fn sealed_sidecar_cys(args: &[&str]) -> std::process::Command {
    use cys::SpawnPolicy as _;
    let mut cmd =
        std::process::Command::new(resolve_sidecar(if cfg!(windows) { "cys.exe" } else { "cys" }));
    cmd.args(args);
    cmd.no_autostart();
    no_console(&mut cmd);
    cmd
}

/// RC-5: GUI 직스폰(bash/python3)에 동봉 runtime PATH 주입. GUI(Explorer/Finder) 프로세스 PATH엔
/// runtime이 없어 순정 Windows서 bash/python3 lookup 실패 → ＋부서·티켓 무반응이었다(cysd PTY 자식만
/// 주입 수혜). 타 OS는 exe_dir만 얹혀 사실상 무영향(제거 없음).
///
/// ★SEAL-1(2026-08-01 실사고): PYTHONDONTWRITEBYTECODE 도 함께 얹는다. **이 함수가
/// 하는 일이 곧 "자식이 번들 python 을 쓰게 만드는 것"**이므로, 번들 python 이 자기 번들에
/// `__pycache__/*.pyc` 를 써서 코드서명 봉인을 깨는 경로와 호출부 집합이 정확히 같다
/// (직스폰 python3 + bash 경유로 python 을 부르는 곳 전부). 호출부마다 한 줄씩 더하면
/// 새 스폰이 생길 때 또 빠진다 — 배선의 단일 지점에 둔다. 근거·대안 비교는 lib.rs
/// `ENV_PY_NO_BYTECODE` 주석. python 이 아닌 자식(cys/bash)에게는 무해한 무시 변수다.
///
/// ★W-B2(감사 blocker #4 의 GUI 절반): 손수 PATH·SEAL-1 두 키만 얹던 이 함수를 pane 스폰
/// (state.rs)·스케줄 발화(schedule.rs)와 **같은 공용 규약**(`cys::spawn_env_pairs_from_process`)
/// 소비로 교체한다 — GUI 직스폰 env 키 집합이 pane 스폰 runtime 규약 키 집합의 **상위집합**이
/// 된다(회귀 핀 `gui_spawn_env_matches_pane_spawn_env`). 종전 누락 2종이 이걸로 닫힌다:
///   · PYTHONUTF8=1 — 한국어 Windows(cp949)에서 GUI 직스폰 부트 체인(`javis_orchestra.py
///     check`)이 '✓' 한 글자에 UnicodeEncodeError 로 즉사하던 무보호 경로. pane 경로는
///     state.rs literal(RC-6)로 이미 막혀 있었고, **훅이 죽은 사용자가 정확히 이 GUI 직스폰
///     경로로 몰리므로** 두 결함이 같은 사람에게 겹쳤다.
///   · HOME←USERPROFILE backfill — Windows 비로그인 bash.exe 자식의
///     `${CYS_PACK_DIR:-$HOME/.cys/pack}` 이 `/.cys/pack` 으로 붕괴하던 경로(W1a 와 동일
///     기제의 GUI 절반 · HOME 이 이미 있으면 무접촉이라 mac/unix 는 무변경).
///
/// 순서 계약: 무조건 쌍 2종(SEAL-1·UTF-8)을 규약 **앞에** 상수로 한 번 더 얹는다 —
/// current_exe 실패(이론상)에도 이 둘만은 잃지 않는 방어선이다. `spawn_env_pairs` 가 같은
/// 키를 다시 얹지만 std `Command` env 는 맵이라 나중 주입이 이기고 값이 동일("1")해 무해하다.
/// 호출부들이 이 함수 **뒤에** 거는 CYS_SOCKET/CYS_ROLE 등 명시 env(env/env_remove)는 규약과
/// 키가 겹치지 않아 종전 순서 의미가 그대로 보존된다.
fn inject_runtime_path(cmd: &mut std::process::Command) {
    cmd.env(cys::ENV_PY_NO_BYTECODE, cys::PY_NO_BYTECODE_ON);
    cmd.env(cys::ENV_PY_UTF8, cys::PY_UTF8_ON);
    if let Some(exe_dir) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
    {
        // pane(state.rs)·스케줄(schedule.rs)과 동일 SOT — PATH 선두주입·HOME backfill·
        // SEAL-1·UTF-8 이 한 규약에서 나온다(사본 금지 · 검체 H-WIN-8 의 GUI 확장).
        for (k, v) in cys::spawn_env_pairs_from_process(&exe_dir) {
            cmd.env(k, v);
        }
    }
}

/// ★0.15.3 ROTATE-STALE-ROLE — the ONE place a GUI-spawned lifecycle child is built (`cys-dept launch|allocate|create|
/// down|down-sock|rotate|promote-*`, `javis_org.py destroy`). The app is not a seat; but an app started from a seat's
/// shell (or re-executed by an older app at update) carries that seat's CYS_ROLE / CYS_SURFACE_ID / ... and the
/// single-owner gate in `cys-dept` then refuses every button (measured 2026-12-02: exit 7 on rotate, create, close,
/// purge). Order contract: scrub FIRST, explicit `.env(..)` of the call site AFTER (purge sets CYS_ROLE=cso on purpose).
/// A test (`stale_role_tests`) fails when one of these children is built anywhere else.
fn gui_lifecycle_command(program: &str) -> std::process::Command {
    let mut cmd = std::process::Command::new(program);
    inject_runtime_path(&mut cmd); // RC-5: bundled runtime PATH
    cys::scrub_seat_identity(&mut cmd);
    cmd
}

/// The cysd the app starts (`spawn_bundled_cysd`). A daemon passes its whole environment to every pane it spawns and
/// sets CYS_ROLE only for a pane that has a role, so a daemon born with a stale CYS_ROLE hands it to role-less terminals.
fn bundled_cysd_command(program: &std::path::Path) -> std::process::Command {
    let mut command = std::process::Command::new(program);
    command.stdin(std::process::Stdio::null());
    cys::scrub_seat_identity(&mut command);
    command
}

/// Whether CYS_SURFACE_ID was set when the app started, captured BEFORE the start-up scrub removes it
/// (`factory_reset_execute` refuses an app that was started inside a pane).
static LAUNCHED_INSIDE_SURFACE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

fn note_launch_identity(found: cys::InheritedSeatIdentity) {
    let _ = LAUNCHED_INSIDE_SURFACE.set(found.surface_id_was_set);
}

fn launched_inside_surface_from(captured: Option<bool>, env_surface_id: Option<&str>) -> bool {
    // the captured start-up fact wins (the start-up scrub has removed the variable); the environment still counts so
    // the guard never gets weaker than the base reading (tests, calls before main captured anything)
    let in_env = env_surface_id.map(|v| !v.is_empty()).unwrap_or(false);
    captured.unwrap_or(false) || in_env
}

fn launched_inside_surface() -> bool {
    launched_inside_surface_from(
        LAUNCHED_INSIDE_SURFACE.get().copied(),
        std::env::var("CYS_SURFACE_ID").ok().as_deref(),
    )
}

/// Ensure aitermd is running: try to connect, otherwise spawn the bundled/sibling binary.
async fn ensure_daemon() -> Result<(), String> {
    ensure_daemon_on(&default_socket(), cys::factory_reset::reset_in_progress, spawn_bundled_cysd).await
}

/// ★C-LOUD: `ensure_daemon` with its socket and its two outside effects passed in, so rig tests drive the real decision
/// without the live reset sentinel (its check deletes a stale one) and without starting a real cysd.
async fn ensure_daemon_on(
    socket: &std::path::Path,
    reset_in_progress: impl FnOnce() -> bool,
    spawn: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    // ★C-LOUD (row 3, CEO ruling 2026-10-19 option B): ready = answers identify within 2 s. Only a failed connect (the
    // base predicate) leads to the spawn below. A daemon that accepts but does not answer is reported and left alone:
    // no second cysd, so cysd's own reclaim of a holder stays out of the GUI's reach.
    match probe_readiness(socket, DAEMON_ANSWER_DEADLINE).await {
        Readiness::Answers => return Ok(()),
        Readiness::NotAnswering(why) => return Err(not_answering_error(&why, DAEMON_ANSWER_DEADLINE, false)),
        Readiness::Unreachable => {}
    }
    // ★A3(성찰 확정): 완전 초기화 진행 중에는 데몬을 스폰하지 않는다 — 이 경로가 리셋 도중
    // cysd 를 되살리는 주 통로였다(부트 재시도 루프·재시작·drain 사이드카가 모두 여기로 온다).
    // fail-open 판정(TTL·pid 생존)이라 리셋이 비정상 종료해도 다음 기동은 정상이다.
    if reset_in_progress() {
        return Err("완전 초기화가 진행 중 — 데몬 기동을 보류한다(완료 후 앱을 다시 실행하라)".into());
    }
    spawn()?;
    // ★C (row 4): GUI readiness after a spawn = the daemon answers (same 4 s budget as before).
    match wait_for_readiness(socket, ROW4_ATTEMPTS).await {
        Readiness::Answers => Ok(()),
        Readiness::NotAnswering(why) => Err(not_answering_error(&why, readiness_budget(ROW4_ATTEMPTS), true)),
        Readiness::Unreachable => Err("cysd did not come up within 4s".into()),
    }
}

/// Start the bundled/sibling cysd: the spawn half of `ensure_daemon`, moved unchanged (C-LOUD); no readiness wait here.
fn spawn_bundled_cysd() -> Result<(), String> {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()));
    let daemon_name = if cfg!(windows) { "cysd.exe" } else { "cysd" };
    let candidate = exe_dir.as_ref().map(|d| d.join(daemon_name));
    let program = match candidate {
        Some(p) if p.exists() => p,
        _ => std::path::PathBuf::from(daemon_name), // fall back to PATH
    };
    let mut command = bundled_cysd_command(&program);
    // ★W1-b: 앱-스폰 데몬의 stdout/stderr 를 기본 데몬 로그(launchd StandardErrorPath 와 동일 파일 규약)에
    // O_APPEND 로 잇는다 — 과거 Stdio::null() 로 버려, 락 경쟁 패배·데드맨 판정 등 앱-스폰 데몬의 부트
    // 진단이 통째로 증발했다(launchd-스폰 데몬만 로그가 남았다). open 실패 시 기존 null() 폴백 —
    // 로그를 못 열어도 부트는 막지 않는다(fail-open).
    #[cfg(target_os = "macos")]
    {
        let log = cys::launchd::log_path();
        match std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log)
        {
            Ok(f) => match f.try_clone() {
                Ok(f2) => {
                    command
                        .stdout(std::process::Stdio::from(f))
                        .stderr(std::process::Stdio::from(f2));
                }
                Err(_) => {
                    command
                        .stdout(std::process::Stdio::from(f))
                        .stderr(std::process::Stdio::null());
                }
            },
            Err(_) => {
                command
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null());
            }
        }
    }
    // launchd::log_path 는 mac 전용 경로 규약(#![cfg(target_os = "macos")])이라 그 외 OS(windows 포함)는
    // 기존 null() 을 유지한다 — 별도 로그 파일 규약이 정해지면 그때 동등 배선한다.
    #[cfg(not(target_os = "macos"))]
    {
        command
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
    }
    no_console(&mut command);
    command
        .spawn()
        .map_err(|e| format!("failed to start cysd ({}): {e}", program.display()))?;
    Ok(())
}

/// Background: 한 데몬의 push 이벤트 스트림을 구독해 webview로 전달.
/// 데몬별 event forwarder 중복 spawn 방지 — restore가 ws마다 launch_dept_daemon을 재호출해도
/// socket당 forwarder 1개만 유지(태스크 누수·daemon-event 중복 emit 차단).
static FORWARDERS: std::sync::OnceLock<Mutex<std::collections::HashSet<std::path::PathBuf>>> =
    std::sync::OnceLock::new();

/// 데몬마다 spawn — 페이로드에 출처 socket_slug를 주입해 UI가 부서를 구분한다(멀티마스터 F3).
fn spawn_event_forwarder(app: AppHandle, socket: std::path::PathBuf) {
    // 멱등 가드: 이 socket의 forwarder가 이미 돌고 있으면 no-op.
    {
        let set = FORWARDERS.get_or_init(|| Mutex::new(std::collections::HashSet::new()));
        if !set.lock().unwrap().insert(socket.clone()) {
            return;
        }
    }
    let slug = sock_slug(&socket);
    tauri::async_runtime::spawn(async move {
        let mut after_seq: Option<u64> = None;
        let mut fails: u32 = 0;
        loop {
            let mut connected = false;
            let attempt: Result<(), String> = async {
                let mut stream = connect_to(&socket).await?;
                connected = true; // 연결 수립 — dead-socket 아님
                let req = json!({"id": 1, "method": "events.stream",
                                 "params": {"after_seq": after_seq}});
                let mut line = serde_json::to_vec(&req).unwrap_or_default();
                line.push(b'\n');
                stream.write_all(&line).await.map_err(|e| e.to_string())?;
                let mut lines = BufReader::new(stream).lines();
                while let Ok(Some(l)) = lines.next_line().await {
                    if let Ok(mut v) = serde_json::from_str::<Value>(&l) {
                        if v["type"] == "event" {
                            if let Some(seq) = v["seq"].as_u64() {
                                after_seq = Some(seq);
                            }
                            if let Some(obj) = v.as_object_mut() {
                                obj.insert("socket_slug".into(), json!(slug));
                            }
                            let _ = app.emit("daemon-event", v);
                        }
                    }
                }
                Err("event stream closed".into())
            }
            .await;
            let _ = attempt;
            // dead-socket 회수: 연속 연결 실패(스트림 수립 실패)가 ~30s 넘으면 forwarder 종료.
            // 스트림 수립 후 종료(데몬 재시작 등)는 정상 재연결 대상이라 카운터를 리셋한다.
            if connected {
                fails = 0;
            } else {
                fails += 1;
                if fails >= 30 {
                    if let Some(set) = FORWARDERS.get() {
                        set.lock().unwrap().remove(&socket);
                    }
                    return;
                }
            }
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        }
    });
}

/// 부서 운용 정식 도구 cys-dept 경로(pack_dir/bin/cys-dept).
fn dept_tool() -> std::path::PathBuf {
    cys::pack::pack_dir().join("bin").join("cys-dept")
}

/// 부서 데몬 소켓 경로 — RC-4: 공용 규약(cys::dept_socket_path)에 위임.
/// Windows=named pipe `\\.\pipe\cys-dept-<name>`, unix=~/.local/state/cys-dept-<name>/cys.sock.
/// (구: HOME 직접사용 unix .sock 고정 → Windows named pipe 미대응·HOME 미설정 이중결함 RC-4/RC-7.)
fn dept_socket_path(name: &str) -> std::path::PathBuf {
    cys::dept_socket_path(name)
}

/// 새 부서 workspace 런칭 = 부서 데몬 spawn. 단일 진입점 cys-dept launch를 OS 호출해
/// 레지스트리·ACL 시드·CEO 승격을 일임한다(직접 cysd spawn 금지, 검증 mustFix). 성공 시
/// 그 데몬용 이벤트 forwarder를 추가 spawn하고 socket·slug·identify를 반환한다.
#[tauri::command]
async fn launch_dept_daemon(app: AppHandle, name: String) -> Result<Value, String> {
    let tool = dept_tool();
    let n = name.clone();
    let out = tokio::task::spawn_blocking(move || {
        let mut cmd = gui_lifecycle_command("bash"); // 0.15.3: runtime PATH + seat identity scrub
        cmd.arg(&tool).arg("launch").arg(&n);
        no_console(&mut cmd);
        cmd.output()
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).to_string());
    }
    let sock = dept_socket_path(&name);
    spawn_event_forwarder(app.clone(), sock.clone());
    let mut info = rpc_on(&sock, "system.identify", json!({"caller": "ui"})).await?;
    if let Some(obj) = info.as_object_mut() {
        obj.insert("socket".into(), json!(sock.to_string_lossy()));
        obj.insert("socket_slug".into(), json!(sock_slug(&sock)));
    }
    Ok(info)
}

/// 새 부서 번호 백엔드 원자 발급. 번호 계산을 UI가 아닌 레지스트리 flock RMW에 일임해
/// lowest-unused 재사용 + 멀티창 충돌0을 보장한다. stdout 마지막 줄이 확정 name(dept-N).
/// ＋부서 자동화(패치5): `catalog_key`=Some(k) → `cys-dept create <k>`(카탈로그 기반 부서명·계정·미션·각성),
/// None → `cys-dept allocate`(레거시 무변경). create 경로는 레지스트리에서 display_name 을 조회해 반환한다.
///
/// ★U16(0.14.41) `team_spec`=Some — 오너가 팀 제안 카드의 확인 창에서 [만들기]를 누른 팀(이름·하는 일).
///   새 생성 경로가 아니다: 같은 `cys-dept allocate` 에 인자 하나(`--team-spec-b64`)를 더할 뿐이다.
///   ① catalog_key 와 동시 지정 거부 ② lib `cys::team_spec::validate`(한도·제어문자·권위어)
///   ③ **생성 직전 대조** — 기본 데몬 feed.list 에서 같은 id 가 아직 pending 이고 본문이 오너가 본 것과
///      같은가(확인 창이 떠 있는 동안 제안이 거둬지거나 바뀌었으면 만들지 않는다 — TOCTOU · fail-closed)
///   ④ 인자는 URL-safe b64(ASCII) — 한글이 argv·코드페이지·MSYS 경로 변환을 지나지 않는다.
///   ⑤ **REVIEW1 M-1 — 팩 버전 어긋남 fail-closed**: 스폰 **전** `dept_tool_supports_team_spec` 으로
///      설치된 cys-dept 가 이 인자를 아는지 정적 확인(구버전이면 거부) · 스폰 **뒤**
///      `dept_team_proposal_id(name) == spec.id` 로 레지스트리가 실제로 이 제안으로 등재됐는지
///      대조(아니면 실패 — 팩이 조용히 "보통 팀"을 만든 것을 성공으로 보고하지 않는다). 표시명
///      폴백은 이 사후 조건을 통과했을 때만 쓴다.
///   실패는 카탈로그 경로와 같은 `dept-create:<code>:` 형식(UI 가 사유를 분류해 보인다).
///   feed 응답(allow)은 여기서 하지 않는다 — UI 가 **생성 성공 뒤에만** 보낸다(실패 시 카드 pending 유지).
///
/// ★0.14.43(GU) 진행 표시: `progress_id`=Some 이면 자식을 **스트리밍**으로 돌린다 — cys-dept 가 stderr 에 내는 단계 표지 한 줄
///   (`[cys-dept] @stage <키>`)을 읽는 즉시 'dept-create-progress' 이벤트 `{id, stage}` 로 올린다(화면의 대기 문구용 · 표시 전용 · 어떤 명령도 아니다).
///   None 이면 종전과 같다(이벤트 없음). **종료 코드 해석·stdout 마지막 줄=부서 이름·`dept-create:<code>:<stderr>`·레지스트리 사후 조건은 한 줄도 바꾸지 않았다** —
///   바뀐 것은 자식 실행 방식(`run_dept_child` — 종전 `cmd.output()` 과 같은 `Output`)뿐이다. 실패 메시지의 stderr 에서는 표지 줄을 뺀다
///   (화면은 stderr 의 앞 300자만 보이므로 표지 5~6줄이 실패 사유를 밀어내지 않게 — `strip_stage_lines` · 스트리밍 판·종전 판 양쪽).
///   되돌리기 노브 `CYS_DEPT_CREATE_STREAM=0` = 종전 `cmd.output()` 경로(`dept_create_stream_from_env`).
/// ★R2F-UI(A3 n1) 응답 객체의 가산 키 `spawned`(불리언) — 이 호출이 데몬을 띄웠는가(`spawn` 표지를 읽었는가). 표지를 하나도 읽지 못했으면(구 팩·스트리밍 끔·진행 id 없음) 키가 **없다**(`DeptStageSeen`).
///   화면은 그 값이 있으면 그것으로 '새로 만든 팀' 표지를 세우고, 없으면 종전 식(이벤트가 채운 pendingSpawned·pendingStage)을 쓴다 — 이벤트와 응답의 도착 순서에 기대지 않는다.
#[tauri::command]
async fn allocate_dept_daemon(
    app: AppHandle,
    catalog_key: Option<String>,
    team_spec: Option<cys::team_spec::TeamSpec>,
    progress_id: Option<String>,
) -> Result<Value, String> {
    let team_b64 = match &team_spec {
        None => None,
        Some(spec) => {
            if catalog_key.is_some() {
                return Err("dept-create:2:catalog_key 와 team_spec 은 함께 쓸 수 없다".into());
            }
            cys::team_spec::validate(spec).map_err(|e| format!("dept-create:2:{e}"))?;
            // ★REVIEW1 M-1 ①(스폰 전 능력 확인·fail-closed): 앱과 설치된 팩이 어긋나면(팩이
            //   구버전) cys-dept 가 `--team-spec-b64` 를 모른 채 인자를 무시하고 rc=0 으로
            //   "보통 팀"을 만든다 — 팀 소개·셋-부재 번호 보호가 조용히 빠지고 Tauri 가 성공으로
            //   잘못 읽는다(fail-open). 부작용 0 인 정적 확인으로 여기서 먼저 막는다.
            dept_tool_supports_team_spec(&dept_tool()).map_err(|e| {
                format!(
                    "dept-create:2:팩이 구버전이라 팀 제안을 만들 수 없다({e}) — 앱을 다시 시작해 팩을 갱신하라"
                )
            })?;
            let list = rpc("feed.list", json!({"status": null}))
                .await
                .map_err(|e| format!("dept-create:1:팀 제안을 확인하지 못했다(기본 데몬 응답 없음): {e}"))?;
            cys::team_spec::match_pending(&list, spec).map_err(|e| format!("dept-create:2:{e}"))?;
            Some(cys::team_spec::to_b64(spec))
        }
    };
    let tool = dept_tool();
    let ck = catalog_key.clone();
    let tb = team_b64.clone();
    // ★0.14.43(GU): 진행 id 가 있고 노브가 꺼져 있지 않을 때만 스트리밍 판 — 그 밖은 종전 경로(이벤트 없음). 판정 코드는 아래에서 그대로다.
    let streaming = progress_id.is_some() && dept_create_stream_from_env(std::env::var("CYS_DEPT_CREATE_STREAM").ok().as_deref());
    let emit_app = app.clone();
    let emit_id = progress_id.clone();
    // ★R2F-UI(A3 n1): 읽은 단계 표지를 기억해 응답 객체에 `spawned` 를 싣는다(아래 응답 조립 끝). 콜백(판독 스레드)에 복제본을 주고, 자식이 끝난 뒤 이쪽에서 읽는다.
    let stage_seen = std::sync::Arc::new(DeptStageSeen::default());
    let stage_seen_cb = stage_seen.clone();
    let out = tokio::task::spawn_blocking(move || {
        let mut cmd = gui_lifecycle_command("bash"); // 0.15.3: runtime PATH + seat identity scrub
        cmd.arg(&tool);
        match &ck {
            Some(k) => {
                cmd.arg("create").arg(k);
            } // ＋부서 자동화: 카탈로그 키 기반 생성(stdout 마지막 줄=name)
            None => {
                cmd.arg("allocate");
                // ★U16: 팀 제안이면 인자 하나만 더한다(없으면 레거시 바이트 무변경).
                if let Some(b) = &tb {
                    cmd.arg("--team-spec-b64").arg(b);
                }
            } // 레거시: 번호만 발급(회귀 무변경)
        }
        no_console(&mut cmd);
        // ★0.14.43(GU): 실행 방식만 바뀐다 — 종전 `cmd.output()` 과 같은 `Output`(status·stdout·stderr · stderr 는 표지 줄만 뺀다)을 돌려준다.
        run_dept_child(cmd, streaming, move |key: &str| {
            stage_seen_cb.note(key);
            let _ = emit_app.emit("dept-create-progress", json!({"id": emit_id, "stage": key}));
        })
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).to_string();
        // ＋부서 자동화(gemini R2 ①): create 경로는 exit code 를 'dept-create:<code>:<stderr>' 로 GUI 에 전달해
        //   보안 분기를 가능케 한다 — exit5(account dir 미존재)=계정누수 → 레거시 폴백 절대 금지(하드 에러)·
        //   exit4(키 부재)=에러·exit3(카탈로그 부재)=레거시 허용. 레거시 allocate(None) 경로는 평문 stderr 유지.
        if catalog_key.is_some() || team_spec.is_some() {
            let code = out.status.code().unwrap_or(-1);
            return Err(format!("dept-create:{code}:{stderr}"));
        }
        return Err(stderr);
    }
    let name = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| !l.trim().is_empty())
        .last()
        .unwrap_or("")
        .trim()
        .to_string();
    if name.is_empty() {
        return Err("allocate: empty name".into());
    }
    let sock = dept_socket_path(&name);
    spawn_event_forwarder(app.clone(), sock.clone());
    let mut info = rpc_on(&sock, "system.identify", json!({"caller": "ui"})).await?;
    if let Some(obj) = info.as_object_mut() {
        obj.insert("socket".into(), json!(sock.to_string_lossy()));
        obj.insert("socket_slug".into(), json!(sock_slug(&sock)));
        obj.insert("name".into(), json!(name));
        if let Some(spec) = &team_spec {
            // ★REVIEW1 M-1 ②(사후 조건·fail-closed): 레지스트리의 name 항목이 **이** 제안
            //   (team_proposal_id == spec.id)으로 만들어졌다는 표지가 없으면 실패로 판정한다.
            //   ①의 정적 확인을 지나쳤더라도(예: 팩이 새 문자열은 갖고 있으나 다른 이유로
            //   등재를 안 한 경우) 여기서 다시 막는다 — 표시명 폴백은 검증을 통과했을 때만
            //   쓴다(폴백이 실패를 가리는 것을 반박 M-1 이 지적했다).
            match dept_team_proposal_id(&name) {
                Some(tpid) if tpid == spec.id => {
                    // ★U16: cys-dept 가 예약과 같은 원자 기록으로 display_name 을 등재한다 —
                    //   판독 실패 시 오너가 확인 창에서 본 이름으로 대신한다(같은 값).
                    let disp = dept_display_name(&name).unwrap_or_else(|| spec.display.clone());
                    obj.insert("display_name".into(), json!(disp));
                }
                _ => {
                    return Err(format!(
                        "dept-create:2:팀 '{name}' 이 이 제안으로 만들어지지 않았다(레지스트리에 team_proposal_id 표지가 없다) — 팩이 구버전일 수 있다. 앱을 다시 시작해 팩을 갱신하라"
                    ));
                }
            }
        } else if catalog_key.is_some() {
            // ＋부서 자동화: create 경로면 레지스트리(cys-dept reg_set_meta 가 기록)에서 display_name 조회 →
            // 탭 표시명. create stdout 은 name only(cys-dept 코어 재구현 금지)이므로 depts.json 이 표시명 진실원.
            if let Some(disp) = dept_display_name(&name) {
                obj.insert("display_name".into(), json!(disp));
            }
        }
    }
    // ★R2F-UI(A3 n1 · 가산 키): 이 호출이 데몬을 띄웠는가(`spawn` 표지를 읽었는가) — 화면이 '새로 만든 팀' 표지를 세울지 정하는 근거다. 표지를 한 번도 못 읽었으면(None) 키를 싣지 않는다(화면은 종전 식으로 판정).
    if let (Some(obj), Some(spawned)) = (info.as_object_mut(), stage_seen.spawned()) {
        obj.insert("spawned".into(), json!(spawned));
    }
    Ok(info)
}

/// ★(성찰 2회차 R2F-UI · A3 n1) `allocate_dept_daemon` 이 읽은 **단계 표지의 기억** — 응답 객체의 `spawned` 의 근거.
/// 화면은 종전에 응답이 도착한 순간의 `pendingSpawned`·`pendingStage`(이벤트가 채운 값)를 봤다. 이벤트는 `eval` 로, 명령 응답은 다른 통로(사용자 정의 프로토콜·채널)로 가서 두 통로 사이의 순서가
/// 보장되지 않는다 — 표지가 `done` 하나뿐인 갈래(멱등 반환)에서 응답이 이벤트를 앞지르면 '표지 없음 = 구 팩' 으로 읽혀 기존 팀에 새 팀 안내가 떴다. 백엔드는 표지를 읽는 쪽이라 **그 자리에서 기억**하면 순서 의존이 사라진다.
/// 기록은 두 비트 — `any`(표지를 하나라도 읽었다) · `spawn`(`spawn` 표지를 읽었다). 콜백은 stderr 판독 스레드에서, 읽기는 자식이 끝나 그 스레드가 join 된 뒤 호출 스레드에서 한다.
#[derive(Default)]
struct DeptStageSeen {
    any: std::sync::atomic::AtomicBool,
    spawn: std::sync::atomic::AtomicBool,
}

impl DeptStageSeen {
    /// 단계 표지 하나를 읽었다(콜백이 부른다).
    fn note(&self, key: &str) {
        self.any.store(true, std::sync::atomic::Ordering::SeqCst);
        if key == "spawn" {
            self.spawn.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }

    /// 응답에 싣는 값 — `Some(true)` = `spawn` 표지를 읽었다(이 호출이 데몬을 띄웠다) · `Some(false)` = 다른 표지만 읽었다(기존 팀을 돌려받았다: create 의 REUSE_UP·REUSE_BOOTING · allocate 의 멱등 반환 · 이미 가동 중인 데몬 재사용) ·
    /// `None` = 표지를 하나도 읽지 못했다(진행 표지를 내지 않는 구 팩 · 스트리밍 끔(`CYS_DEPT_CREATE_STREAM=0`) · 진행 id 없음 — 콜백이 불리지 않는다) → 키를 싣지 않는다. 이 경우 화면의 종전 식은
    /// '표지를 한 번도 못 받았으면 새 팀으로 본다(현행 유지)' 이고, `false` 를 싣는 것은 그 규칙을 뒤집는 것이다.
    fn spawned(&self) -> Option<bool> {
        self.any.load(std::sync::atomic::Ordering::SeqCst).then(|| self.spawn.load(std::sync::atomic::Ordering::SeqCst))
    }
}

// ───────── ★0.14.43(GU) 「팀 직접 만들기」 진행 표시 — cys-dept 단계 표지(`@stage`)의 스트리밍 판독 ─────────
//
// cys-dept 는 팀을 만드는 동안 stderr 에 `[cys-dept] @stage <키>` 한 줄씩을 낸다(키 7종 — 팩 `dept_stage` · reserve probe spawn wait up seat done).
// 종전 `cmd.output()` 은 자식이 끝날 때까지 아무것도 돌려주지 않아 화면이 25~30초(느린 PC 는 1분+) 동안 경과·단계를 말할 수 없었다. 스트리밍 판은
// stderr 를 **별도 스레드**가 줄 단위로 읽으며 표지 줄이면 콜백(= 'dept-create-progress' 이벤트)을 부르고, 본 스레드는 stdout 을 모으며 종료를 기다린다.
// 결과는 종전 `Output` 과 같은 세 값(status·stdout·stderr)이라 호출부의 판정 코드는 한 줄도 달라지지 않는다.
//
// ★교착·행 방지 4항(스트리밍으로 바꾸면서 새로 생기는 위험 — 각각 아래 코드에 표지가 있다):
//   (a) stdin 은 **명시적으로** null — `output()` 은 암묵으로 그렇게 했지만 `spawn()` 의 기본은 상속이다(`run_dept_child_streaming_with`).
//   (b) stderr 는 **EOF 까지 끝까지** 읽는다 — 디코드 오류·콜백 실패(패닉 포함)가 나도 멈추지 않는다. `lines()` 는 UTF-8 이 아니면 Err 로 끊기므로
//       쓰지 않고 `read_until(b'\n')` + `from_utf8_lossy` 로 읽는다(윈도우 cp949 출력)(`pump_dept_stderr`).
//   (c) stdout 과 stderr 를 한 스레드에서 차례로 읽지 않는다 — 한쪽 파이프가 차면(64KiB 안팎) 자식이 멈추고 이쪽은 다른 파이프의 EOF 를 기다린다
//       (`run_dept_child_streaming_with`: stderr = 전용 스레드 · stdout = 본 스레드).
//   (d) 스레드 `join` 이 패닉이면 빈 stderr 로 접는다 — **status 는 그대로**다(실패를 성공으로 바꾸지 않는다)(`run_dept_child_streaming_with`).

/// 팩의 단계 표지 한 줄 → 키. `[cys-dept] @stage <key>` 꼴이면 key(영소문자·숫자·`_`·`-` · 1~32자), 아니면 None.
/// 줄 끝의 `\n`·`\r\n` 은 한 번씩 견딘다(윈도우 출력). 접두는 대소문자·공백까지 정확히 맞아야 한다 — ui/src/deptprogress.ts `parseDeptStageLine` 과 같은 규칙이다
/// (같은 입력 벡터를 두 검체가 함께 잰다).
fn parse_dept_stage_line(line: &str) -> Option<&str> {
    let s = line.strip_suffix('\n').unwrap_or(line);
    let s = s.strip_suffix('\r').unwrap_or(s);
    let key = s.strip_prefix("[cys-dept] @stage ")?;
    if (1..=32).contains(&key.len()) && key.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-')) {
        Some(key)
    } else {
        None
    }
}

/// stderr 에서 단계 표지 줄만 뺀다 — 나머지 바이트·순서·줄바꿈(CRLF 포함)은 그대로. 실패 메시지(`dept-create:<code>:<stderr>`)에 넣는 stderr 에 쓴다:
/// 화면(ui/src/teamproposal.ts `teamCreateErrorText`)은 stderr 의 **앞 300자만** 보이므로 표지 5~6줄이 앞자리를 차지하면 정작 실패 사유(대기 예산·실제 경과 초·로그 경로·노브 안내)가 잘려 나간다.
fn strip_stage_lines(stderr: &str) -> String {
    let mut out = String::with_capacity(stderr.len());
    for seg in stderr.split_inclusive('\n') {
        if parse_dept_stage_line(seg).is_none() {
            out.push_str(seg);
        }
    }
    out
}

/// 되돌리기 노브 `CYS_DEPT_CREATE_STREAM` — 앞뒤 공백을 걷은 값이 `0` 이면 종전 `cmd.output()` 경로(false), 그 밖(미설정·빈 값·다른 값)은 스트리밍(true — `knob_turned_off`).
fn dept_create_stream_from_env(v: Option<&str>) -> bool {
    !knob_turned_off(v)
}

/// (b) stderr 를 EOF 까지 줄 단위로 읽는다 — 전량을 모아 돌려주고, 표지 줄이면 콜백을 부른다. **어떤 줄도 읽기를 멈추게 하지 않는다**: `lines()` 가 아니라
/// `read_until(b'\n')` 로 바이트를 받고 `from_utf8_lossy` 로 판정하므로 UTF-8 이 아닌 바이트가 섞여도 끝까지 읽고, 콜백의 패닉도 가둔다(이벤트 전달 실패가
/// 읽기를 끊으면 파이프가 차서 자식이 멈춘다). 진짜 읽기 오류(EOF 가 아닌 Err)는 더 읽을 수 없으니 지금까지 모은 것을 돌려준다 — 이 함수가 끝나면 파이프가 닫혀
/// 자식은 멈추는 대신 쓰기 오류를 받는다.
fn pump_dept_stderr<R: std::io::Read>(reader: R, mut on_stage: impl FnMut(&str)) -> Vec<u8> {
    use std::io::BufRead as _;
    let mut br = std::io::BufReader::new(reader);
    let mut all: Vec<u8> = Vec::new();
    let mut line: Vec<u8> = Vec::new();
    loop {
        line.clear();
        match br.read_until(b'\n', &mut line) {
            Ok(0) => break, // EOF — 자식이 stderr 를 닫았다
            Ok(_) => {
                all.extend_from_slice(&line);
                let text = String::from_utf8_lossy(&line);
                if let Some(key) = parse_dept_stage_line(&text) {
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| on_stage(key)));
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => {
                all.extend_from_slice(&line);
                break;
            }
        }
    }
    all
}

/// 종전 판 — `cmd.output()` 그대로(노브 `CYS_DEPT_CREATE_STREAM=0` · 진행 id 가 없을 때).
fn run_dept_child_plain(mut cmd: std::process::Command) -> std::io::Result<std::process::Output> {
    cmd.output()
}

/// 스트리밍 판의 본체 — stderr 를 읽는 함수(`pump`)를 주입받는다(검체가 패닉하는 판독기로 (d) 를 잰다). 종전 `output()` 과 같은 `Output` 을 돌려준다.
fn run_dept_child_streaming_with<F>(mut cmd: std::process::Command, pump: F) -> std::io::Result<std::process::Output>
where
    F: FnOnce(std::process::ChildStderr) -> Vec<u8> + Send + 'static,
{
    // (a) stdin 은 명시적으로 null — `output()` 은 암묵으로 그렇게 했지만 `spawn()` 의 기본은 상속이다(자식이 입력을 기다리며 매달릴 수 있다).
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    // (c) stderr 는 **별도 스레드**가 읽고 stdout 은 이 스레드가 읽는다 — 한 스레드가 두 파이프를 차례로 읽으면 한쪽이 차서 자식이 멈추고, 그 순간 이쪽은
    //   다른 파이프의 EOF 를 기다려 서로 영원히 기다린다. 스레드는 **자식을 띄우기 전에** 만든다: 못 만들면 자식이 아직 없으니 종전 판으로 되돌아가면 되고,
    //   만든 뒤 자식 기동이 실패해도 채널을 닫으면 스레드가 곧바로 끝난다(반쯤 만든 팀을 죽이는 일이 없다).
    let (tx, rx) = std::sync::mpsc::channel::<std::process::ChildStderr>();
    let reader = match std::thread::Builder::new().name("dept-create-stderr".into()).spawn(move || match rx.recv() {
        Ok(pipe) => pump(pipe),
        Err(_) => Vec::new(),
    }) {
        Ok(h) => h,
        Err(_) => return cmd.output(),
    };
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            drop(tx);
            let _ = reader.join();
            return Err(e);
        }
    };
    if let Some(pipe) = child.stderr.take() {
        let _ = tx.send(pipe);
    }
    drop(tx);
    // 본 스레드: stdout 을 EOF 까지 모으고 종료를 기다린다(stdin 은 위에서 null · stderr 는 전용 스레드가 가져갔다 → 이쪽은 파이프 하나만 읽으므로 교착이 없다).
    let waited = child.wait_with_output();
    // (d) 스레드 join 이 패닉이면 빈 stderr 로 접는다 — status 는 그대로다(실패를 성공으로 바꾸지 않는다).
    let stderr = reader.join().unwrap_or_default();
    let done = waited?;
    Ok(std::process::Output { status: done.status, stdout: done.stdout, stderr })
}

/// 스트리밍 판 — stderr 의 표지 줄마다 `on_stage(키)` 를 부른다(전용 스레드에서 · 이 함수가 돌아오기 전에 스레드는 끝난다).
fn run_dept_child_streaming(
    cmd: std::process::Command,
    on_stage: impl FnMut(&str) + Send + 'static,
) -> std::io::Result<std::process::Output> {
    run_dept_child_streaming_with(cmd, move |pipe| pump_dept_stderr(pipe, on_stage))
}

/// 팀 만들기 자식 실행기 — 스트리밍 판(`stream`=true)과 종전 판(false)이 같은 세 값(status·stdout·stderr)을 낸다. 어느 판이든 stderr 에서는 표지 줄을 **여기서 한 번** 뺀다
/// (실패 메시지가 앞 300자 안에 사유를 담도록 — `strip_stage_lines`). 종전 판에서는 콜백이 불리지 않는다.
fn run_dept_child(
    cmd: std::process::Command,
    stream: bool,
    on_stage: impl FnMut(&str) + Send + 'static,
) -> std::io::Result<std::process::Output> {
    let mut out = if stream {
        run_dept_child_streaming(cmd, on_stage)?
    } else {
        run_dept_child_plain(cmd)?
    };
    out.stderr = strip_stage_lines(&String::from_utf8_lossy(&out.stderr)).into_bytes();
    Ok(out)
}

/// ★REVIEW1 M-1 ①: cys-dept 파일이 팀 제안 인자(`--team-spec-b64`)를 아는지 정적으로 확인한다
/// (부작용 0 · spawn 없음). 구버전 cys-dept 에는 이 리터럴이 없어 인자를 조용히 무시하고
/// rc=0 으로 "보통 팀"을 만든다(fail-open) — 그 사고를 스폰 이전에 막는 가벼운 결정론 게이트다.
fn dept_tool_supports_team_spec(tool: &std::path::Path) -> Result<(), String> {
    let src = std::fs::read_to_string(tool).map_err(|e| format!("cys-dept 판독 실패: {e}"))?;
    if src.contains("--team-spec-b64") {
        Ok(())
    } else {
        Err("설치된 cys-dept 에 팀 제안 지원(--team-spec-b64)이 없다".into())
    }
}

/// ★REVIEW1 M-1 ②: 레지스트리에서 이 부서가 어느 팀 제안(team_proposal_id)으로 만들어졌는지
/// 조회 — 사후 조건 확인용(dept_display_name 과 같은 판독 규약: 부재는 None).
fn dept_team_proposal_id(name: &str) -> Option<String> {
    let v = read_json_or_empty("depts.json", &depts_registry_path(), json!({ "depts": {} })).ok()?;
    v.get("depts")?
        .get(name)?
        .get("team_proposal_id")?
        .as_str()
        .map(|s| s.to_string())
}

/// ★D1(2026-09-17 4라운드 · codex 2차 ③ · 부트체인 must_fix B): `cys-dept down`/`down-sock` 의 **결과를 전달**하는 단일 실행기.
///
/// 무엇이 깨져 있었나: 두 stop 커맨드가 `let _ = …; Ok(())` 로 spawn 실패·JoinError·비0 status 를 전부 버렸다. 팩이
/// `down` 을 "레지스트리 판독 먼저(실패 시 rc 10 · kill 0 · 등재 제거 0)" 로 바꾼 뒤에는 이 폐기가 곧 **무음 좀비**다 —
/// GUI 는 탭을 이미 지웠고 성공으로 알며, 데몬·등재는 그대로 남고, UI 의 `.catch(e => toast)` 는 발화한 적이 없었다
/// (그 문구 "부활은 차단됨(삭제 의도 기록됨)" 도 rc 10 에서는 거짓). 이제 `Err("cys-dept down(-sock) rc=<n>: <stderr>")` 로
/// 사실을 돌려주고, 삼킬지는 호출측이 이유를 적고 정한다(spawn_org_restore 는 재프로브와 함께 detail 에 싣는다).
async fn run_dept_teardown(verb: &'static str, arg: String) -> Result<(), String> {
    let tool = dept_tool();
    let out = tokio::task::spawn_blocking(move || {
        let mut cmd = gui_lifecycle_command("bash"); // 0.15.3: runtime PATH + seat identity scrub
        cmd.arg(&tool).arg(verb).arg(&arg);
        no_console(&mut cmd);
        cmd.output()
    })
    .await
    .map_err(|e| format!("cys-dept {verb} join: {e}"))?
    .map_err(|e| format!("cys-dept {verb} spawn: {e}"))?;
    if !out.status.success() {
        let rc = out
            .status
            .code()
            .map(|c| c.to_string())
            .unwrap_or_else(|| "signal".to_string());
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(format!("cys-dept {verb} rc={rc}: {stderr}"));
    }
    Ok(())
}

/// 부서 workspace 닫기 = 부서 데몬 teardown. cys-dept down에 일임(SIGTERM·소켓 정리·레지스트리·CEO 강등).
/// ★D1: 비0 rc·spawn·join 실패는 Err(run_dept_teardown) — rc 10 = 레지스트리 판독 실패로 **종료 완료 미확인**
/// (이미 종료됐을 수 있다: 사전 조회뿐 아니라 kill·소켓 정리·묘비 **뒤**의 reg_remove 재판독에서도 10 이 난다).
#[tauri::command]
async fn stop_dept_daemon(name: String) -> Result<(), String> {
    run_dept_teardown("down", name).await
}

/// ★K2-03(2026-09-17 한글 사용자명 감사): 선두 UTF-8 BOM(U+FEFF)을 벗긴다. 한국어 Windows 편집기("UTF-8(BOM)")로
/// 손질한 dept-catalog.json 은 BOM 을 달고 오는데 `serde_json` 은 그것을 문법 오류로 거부한다(src/bin/cys.rs
/// read_hook_input 과 같은 결함 부류 · 그쪽 주석 참조). 판독 단일 지점에서만 벗기고 값 안의 바이트는 건드리지 않는다.
/// ★3라운드(C3-c): 구현은 lib 공용 `cys::strip_utf8_bom` 하나다 — CLI 판독기(cys.rs drain_verify_targets · run_fleet)와
/// 이 GUI 가 같은 함수를 쓴다(사본 금지 · 한쪽만 BOM-blind 로 갈리면 같은 파일이 GUI 엔 보이고 CLI 집계에선 빠진다).
use cys::strip_utf8_bom;

/// ★K2-03: 레지스트리/카탈로그 판독 실패를 **가시화**한다. 종전엔 `read_to_string` 의 Err(cp949 저장 = InvalidData 등)를
/// 무음으로 빈 값에 접어, 팝업이 레거시만 보여도 원인을 알 길이 없었다. 부재(NotFound)는 정상 상태(아직 부서 없음)라
/// 호출측이 이 함수를 부르지 않는다(read_json_or_empty 의 분기). ★3라운드: 세 판독 지점(list_depts · dept_display_name ·
/// read_dept_catalog)이 전부 read_json_or_empty 를 지나므로 경고는 세 지점에서 빠짐없이 난다 — 2라운드까지는
/// dept_display_name 만 `.ok()?` 로 침묵했다. Windows GUI(no_console)에선 stderr 가 보이지 않을 수 있다(2라운드 B-6 한계 유지).
fn warn_json_read_err(what: &str, path: &std::path::Path, e: &dyn std::fmt::Display) {
    let reason = e.to_string();
    if !json_read_warn_first(path, &reason) {
        return; // 같은 (경로, 사유) 는 이미 알렸다 — 복구(read_json_or_empty Ok)되면 json_read_warn_reset 이 지운다
    }
    eprintln!(
        "[cys-app] {what} 판독 실패({}) — 호출측에 Err 로 전달(빈 값 대체 아님). UTF-8 로 저장됐는지 확인(BOM 은 허용): {reason}",
        path.display()
    );
}

/// ★D5-a(2026-09-17 4라운드 · 성찰 1회 minor): 판독 실패 경고의 **(경로, 사유) 단위 1회 dedupe**. 컨트롤센터가 5초마다
/// `usage_accounts_all` → `list_depts` 를 부르므로, 레지스트리가 손상돼 있는 동안 같은 경고가 5초마다 stderr 에 쌓였다
/// (기능 영향 0 · 로그 누적). 첫 발생만 알리고, 그 경로가 다시 정상 판독되면(`json_read_warn_reset`) 기억을 지워 다음
/// 손상은 다시 알린다 — 사유가 바뀌면(cp949 → 절단) 별개로 알린다.
static JSON_READ_WARNED: std::sync::OnceLock<Mutex<std::collections::HashSet<(String, String)>>> =
    std::sync::OnceLock::new();

fn json_read_warned() -> &'static Mutex<std::collections::HashSet<(String, String)>> {
    JSON_READ_WARNED.get_or_init(|| Mutex::new(std::collections::HashSet::new()))
}

/// 처음 보는 (경로, 사유) 면 true(= 알려라), 이미 알린 것이면 false.
fn json_read_warn_first(path: &std::path::Path, reason: &str) -> bool {
    let key = (path.display().to_string(), reason.to_string());
    match json_read_warned().lock() {
        Ok(mut set) => set.insert(key),
        Err(_) => true, // 락 오염이면 dedupe 를 포기하고 알린다(경고 누락보다 반복이 낫다)
    }
}

/// 그 경로의 판독이 정상으로 돌아왔다 — 그 경로의 기억을 전부 지운다(다음 손상은 다시 알린다).
fn json_read_warn_reset(path: &std::path::Path) {
    let p = path.display().to_string();
    if let Ok(mut set) = json_read_warned().lock() {
        set.retain(|(kp, _)| *kp != p);
    }
}

/// ★C2(2026-09-17 3라운드 · 부트체인 must_fix): JSON 파일 판독의 **단일 정책** — 부재(NotFound)만 `Ok(빈 값)`, 그 외
/// 판독 실패(InvalidData = cp949/UTF-16 저장 · 권한 · 손상 JSON)는 `Err(사유)`.
///
/// 무엇이 깨져 있었나: 종전엔 모든 실패가 `Ok(빈 값)` 이라 UI 복원(main.ts)이 '못 읽음'을 '부서 0' 으로 읽어, 죽은 부서
/// 탭을 미등재 유령으로 **드롭하고 저장본에서 지웠다**(레지스트리는 멀쩡한데 화면에서 부서가 사라진다). Err 면 UI 는
/// `registered=null`(전부 보존 · 드롭 0) · '지금 켜기'는 사유에 '판독 실패' 명시 · ＋부서 팝업은 필터 없이 전체 제시 +
/// 카탈로그 실패 토스트 — 전부 보수 경로다. Rust 내부 호출자(org_fleet · ensure_dept_forwarders · spawn_org_restore ·
/// usage_accounts_all · dept_count 2곳)는 모두 `if let Ok`/`.ok()` 라 Err = 건너뜀(종전 serde 오류와 같은 형태 · 파괴 없음).
fn read_json_or_empty(what: &str, path: &std::path::Path, empty: Value) -> Result<Value, String> {
    match std::fs::read_to_string(path) {
        Ok(s) => serde_json::from_str::<Value>(strip_utf8_bom(&s))
            .map(|v| {
                json_read_warn_reset(path); // ★D5-a: 정상 판독 = 복구 — 경고 dedupe 기억을 지운다
                v
            })
            .map_err(|e| {
                warn_json_read_err(what, path, &e);
                format!("{what} JSON 형식 오류({}): {e}", path.display())
            }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(empty),
        Err(e) => {
            warn_json_read_err(what, path, &e);
            Err(format!("{what} 판독 실패({}): {e}", path.display()))
        }
    }
}

/// 부서 레지스트리(depts.json) 경로 — cys-dept 와 같은 규약(CYS_DEPTS_JSON 또는 $HOME/.cys/depts.json).
fn depts_registry_path() -> std::path::PathBuf {
    std::env::var("CYS_DEPTS_JSON")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| cys::home_dir().join(".cys/depts.json"))
}

/// 부서 레지스트리(depts.json) 조회 — restore가 등록된 부서(진실원)와 대조해 죽은 socket의 유령 ws를
/// 무비판 재-launch하지 않게 한다(옛 테스트 잔재·삭제된 부서 차단). 부재 시 빈 depts · **판독 실패는 Err**(C2 · 위 정책).
/// ★D4: socket 필드가 없는 정상 등재에는 canonical `dept_socket_path(name)` 을 채워 돌려준다(아래 fill_canonical_dept_sockets).
#[tauri::command]
fn list_depts() -> Result<Value, String> {
    let mut reg = read_json_or_empty("depts.json", &depts_registry_path(), json!({ "depts": {} }))?;
    fill_canonical_dept_sockets(&mut reg);
    Ok(reg)
}

/// ★D4(2026-09-17 4라운드 · codex 2차 ⑦): socket 필드가 **없거나 빈** 정상 등재에 canonical `dept_socket_path(name)` 을 채운다.
///
/// 무엇이 깨져 있었나: `{depts:{"dept-1":{display_name:"영업부"}}}` 같은 등재(표시명만 · socket 없음)에서 UI 의 `registered`
/// (등재 socket 집합)·`displayBySocket`(새 탭 원천)이 비어, 저장된 canonical 소켓이 죽어 있으면 그 탭을 '미등재 유령'으로
/// 드롭했다. Rust 복원기(spawn_org_restore · usage_accounts_all)는 같은 항목에 `unwrap_or_else(|| dept_socket_path(name))`
/// 폴백을 이미 갖고 있어 두 소비자의 해석이 갈렸다 — 채움을 list_depts 한 곳에 두어 GUI·Rust 가 같은 등재를 본다.
/// 값이 있는 socket 은 건드리지 않는다(레거시 파일경로형·다른 HOME 의 등재를 canonical 로 덮으면 그쪽이 유령이 된다).
fn fill_canonical_dept_sockets(reg: &mut Value) {
    let Some(depts) = reg.get_mut("depts").and_then(|d| d.as_object_mut()) else { return };
    for (name, meta) in depts.iter_mut() {
        let Some(obj) = meta.as_object_mut() else { continue };
        let has_socket = obj
            .get("socket")
            .and_then(|s| s.as_str())
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);
        if !has_socket {
            obj.insert("socket".into(), json!(dept_socket_path(name).to_string_lossy()));
        }
    }
}

/// 부서 레지스트리(depts.json)에서 표시명 조회 — cys-dept reg_set_meta 가 기록한 display_name.
/// create stdout 은 name only 이므로 표시명의 진실원은 레지스트리다. 부재/오류 시 None(=name 폴백 · 반환 정책 무변경).
/// ★3라운드: 종전 `.ok()?` 는 판독 실패를 침묵했다 — 이제 read_json_or_empty 가 경고를 낸 뒤 None 으로 접는다.
fn dept_display_name(name: &str) -> Option<String> {
    let v = read_json_or_empty("depts.json", &depts_registry_path(), json!({ "depts": {} })).ok()?;
    v.get("depts")?
        .get(name)?
        .get("display_name")?
        .as_str()
        .map(|s| s.to_string())
}

/// 부서 카탈로그(dept-catalog.json) 조회 — ＋부서 선택 팝업용. cys-dept 와 동일 경로 규약
/// (CYS_DEPT_CATALOG 또는 $HOME/.cys/dept-catalog.json). 부재 시 빈 departments(팝업=레거시 폴백) ·
/// **판독 실패(손상·인코딩)는 Err**(C2 — UI 가 사유 토스트 뒤 레거시로 진행).
#[tauri::command]
fn read_dept_catalog() -> Result<Value, String> {
    let cat = std::env::var("CYS_DEPT_CATALOG")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| cys::home_dir().join(".cys/dept-catalog.json"));
    read_json_or_empty("dept-catalog.json", &cat, json!({ "departments": {} }))
}

/// ★WP-3(BOOTSTRAP_HARDENING): 소켓 문자열에서 부서명 파생 — cys-dept-<name> 슬러그
/// (unix `.../cys-dept-<n>/cys.sock` · pipe `\\.\pipe\cys-dept-<n>` 공통 · cys-dept D8 파생과 동일 규약).
fn dept_name_from_socket(sock: &str) -> Option<String> {
    let norm = sock.replace('\\', "/");
    norm.split('/')
        .find_map(|seg| seg.strip_prefix("cys-dept-").map(str::to_string))
        .filter(|n| !n.is_empty())
}

/// ★WP-3 의도 선기록: 부서 삭제 클릭의 **제1행위** — base 데몬에 dept 묘비를 기록한다(견고
/// writer=데몬 RPC·topology.json 영속). 이후의 teardown(bash→python 체인·reg_remove)이 무음
/// 실패해도 리바이버(spawn_org_restore·프론트 복원)가 이 묘비를 게이트로 읽어 부활을 차단한다.
/// ★G3-b(2026-09-17 10라운드 · codex 5차 ④): `name` 은 **프론트가 해소한 부서명**이다(등재 키 우선 —
/// ui/src/deptlabel.ts deptLaunchName). 종전에는 이 함수가 소켓 파서로만 이름을 뽑았는데, 등재 키가
/// `dept-2` 이고 저장 소켓이 `\\.\pipe\cys-dept-DEPT-2`(named pipe 는 대소문자 무구분 = 같은 파이프)면
/// **기록자는 `DEPT-2`, 복원 판독기는 `dept-2`** 를 봐서 삭제 의도가 유실됐다(지운 부서가 되살아난다).
/// 기록자와 판독기가 같은 식별자를 쓰게 인자로 받는다. 미지정·공백이면 종전대로 소켓에서 파생한다
/// (계약 후퇴 없음 — 구 프론트·다른 호출자도 그대로 동작한다).
#[tauri::command]
async fn dept_tombstone_by_socket(socket: String, name: Option<String>) -> Result<Value, String> {
    let name = name
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
        .or_else(|| dept_name_from_socket(&socket))
        .ok_or_else(|| format!("부서명 파생 실패(비표준 소켓): {socket}"))?;
    rpc_oneshot(&cys::socket_path(), "dept_tombstone.set", json!({"name": name})).await
}

/// ★WP-3 리바이버 게이트 소스: base 데몬의 dept 묘비 목록(프론트 복원이 유령 판정에 사용).
#[tauri::command]
async fn dept_tombstones() -> Result<Vec<String>, String> {
    let v = rpc_oneshot(&cys::socket_path(), "dept_tombstone.list", json!({})).await?;
    Ok(v.get("dept_tombstones")
        .and_then(|a| a.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
        .unwrap_or_default())
}

/// ★WP-1 결정 e(설계 v1.1): "마스터 시작" — cys launch-agent --role master 배선. worker/cso와
/// 동일 메커니즘(앵커 준수: 시스템은 노드만 띄우고 지휘하지 않는다). CYS_SOCKET 제거로 항상
/// base 데몬 대상(부서 오염 불가 — 소켓 격리와 동일 축). 생성된 surface는 GUI 자동입양이 수용.
#[tauri::command]
async fn start_master(app: AppHandle) -> Result<(), String> {
    let cys = resolve_sidecar("cys");
    let out = tokio::task::spawn_blocking(move || {
        let mut cmd = std::process::Command::new(&cys);
        inject_runtime_path(&mut cmd);
        cmd.env_remove("CYS_SOCKET");
        cmd.arg("launch-agent").arg("--role").arg("master").arg("--agent").arg("claude");
        no_console(&mut cmd);
        cmd.output()
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    // ★(U-11) 3분기: 성공 / **관문 보류**(pane 은 살아 있다) / 실패.
    //   보류에서 팀 부트를 이어가면 안 된다 — 체인이 그 pane 에 claim-role 을 귀속시키고 지침을
    //   주입하는데, 관문 창에 붙여넣는 순간 그 Return 이 실측상 면책 창의 `No, exit` 을 눌러
    //   마스터를 종료시킨다. 좌석은 이미 보존됐으니(닫지 않았다) 사람이 그 pane 에서 관문을
    //   통과시키면 그대로 쓴다 — 사용자에게는 그 처방만 올린다.
    //   ★0.14.41 U7(WP-C1 · 반박 M1): 2.1.261+ 는 폴더신뢰 창도 기본 선택이 `No, exit` 다 — 처방이 두 창을
    //   함께 경고한다(문안만 · 코퍼스·자동확인 무접촉 · 핀 = tests::u7_gate_pending_prescriptions_…).
    if out.status.code() == Some(cys::EXIT_GATE_PENDING) {
        return Err(format!(
            "마스터 pane 은 떴고 프로세스도 살아 있으나 **첫기동 관문**에 갇혀 있습니다(pane 은 \
             닫지 않았습니다). 그 pane 에서 관문을 1회 통과시킨 뒤 다시 시작하세요 — 순서는 \
             테마 → 로그인방식 → OAuth → 폴더신뢰 → 면책 → 새기능안내이고, ★폴더신뢰(2.1.261+)·면책 \
             창 **둘 다** 기본 선택이 `No, exit` 이라 그대로 Enter 를 누르면 종료됩니다(아래 방향키 1회 뒤 Enter). \
             버전을 모르면 라벨로 확인하세요: `Yes, I trust this folder`/`Yes, I accept` 위에 커서를 두고 \
             Enter — `No, exit` 위에서는 Enter 금지.\n{}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    if out.status.success() {
        // ★(W4 · B5) launch-agent 는 생성한 surface ref 를 stdout 으로 낸다 — 팀 부트 1차 경로
        //   (javis_bootstrap.py)가 ③claim-role 을 **이 pane 에 귀속**시키려면 그 값이 필요하다.
        //   없으면 GUI 는 surface 밖 프로세스라 claim 왕복이 exit 10(세션 컨텍스트 오류)로 죽는다.
        let sref = launched_surface_ref(&out.stdout);
        spawn_orchestra_boot(app, None, sref); // ★절대규칙: 마스터=팀 결정론 스폰(LLM 환각 무관)
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// `cys launch-agent` stdout → 생성된 surface ref("surface:N"). 진단 산문은 stderr 로 가므로
/// stdout 마지막 비어있지 않은 줄이 계약이다(cys.rs run_launch_agent_opts 의 `println!`).
fn launched_surface_ref(stdout: &[u8]) -> Option<String> {
    String::from_utf8_lossy(stdout)
        .lines()
        .rev()
        .map(str::trim)
        .find(|l| l.starts_with("surface:"))
        .map(|l| l.to_string())
}

// ════════════════════════════════════════════════════════════════════════════
// 팀 부트 **단일 계약**(T-0147-7 W4 · B5·B15·B16 · H-DOC-8)
//
// ## 무엇이 틀렸었나
// 팀 부트 진입점이 셋(훅 → javis_bootstrap.py 체인 / GUI 버튼 → `cys boot` 직접 / 산문 §0)이었고,
// GUI 만 **체인을 건너뛰어** 자기만의 판정을 갖고 있었다:
//   · 판정 재료가 stdout **산문 문자열**("신규 기동 0"·"미설치")이었다 — 문구가 바뀌면 조용히
//     오작동하고(RC1 사본 드리프트), 정상 상황도 오경보로 읽혔다.
//   · `건강한 팀 + grok 미설치`(사실상 모든 기계)에서 재부트 한 번에 '팀 기동 실패' 토스트가
//     떴다(P3-B16 — 반복성 위경보). 반대로 `claude 만 설치 → 리뷰어 0` 은 **무경고**였다(R5).
//   · 플랫폼별 설치 힌트가 GUI 사본에만 없어서(P3-B15) macOS 명령을 Windows 사용자에게 안내했다.
//
// ## 계약(경로 2 · 계약 1 — 비평2 D-4)
//   1차: `javis_bootstrap.py run` — **훅과 같은 체인**이다(preflight→claim→④boot --json→⑤check).
//        판정은 그 체인의 **타입드 exit 공간**(0/3/4/6/7/8/9/10/11/64)을 소비한다.
//   폴백: python 해소 실패·스크립트 부재 시 `cys boot --json` **직접** 호출 — 이때도 판정은
//        **typed role 표**(outcome·mandatory·install_hint)로 하고, 강등 자체를 `boot-degraded`
//        이벤트로 **기록**한다(조용한 강등 금지). 두 경로가 같은 계약을 소비하므로 '진입점 통일'
//        없이도 판정 이원화가 소멸한다.
//
// ## 경고 규율(B16)
//   경고는 **mandatory(Fatal) 역할이 없을 때만** 낸다. 리뷰어·grok(Degrade)은 대체 폴백·
//   익명 peer-review 로 보완되므로 경고 대상이 아니다. busy(exit 75/11)는 '다른 런이 세우는 중'
//   이라 경고가 아니라 정보다. install_hint 는 **생산자 문구 그대로** 표출한다(사본 금지).
//   ★T-0147-3 정합: 새 신호도 sticky 기본 TTL(60s)로 자동 소멸한다 — '절대 안 사라지는 종류'를
//   만들지 않는다. 단 auto-dismiss 는 이 수리의 대체재가 아니다(오진 이력은 그대로 쌓이므로).
// ════════════════════════════════════════════════════════════════════════════

/// 팀 부트 결과의 사용자 신호 등급 — 조용한 실패·조용한 강등을 **타입으로** 불가능하게 만든다.
#[derive(Debug, Clone, PartialEq)]
enum BootSignal {
    /// 신호 없음(정상 완주 · Degrade-only 포함).
    Silent,
    /// 정보: 실패가 아니지만 사용자가 알아야 하는 상태(busy skip·부서 단독 각성).
    Info(String),
    /// 경고: 팀의 최소 실행 단위가 없다(Fatal) 또는 체인이 깨졌다.
    Warn(String),
}

/// GUI 가 팀 부트 1차 경로에 쓸 python 인터프리터 후보(우선순위).
/// ★후보를 2개로 둔 이유: 동봉 runtime 은 `python3` 를 제공하지만 순정 Windows CPython 은
/// `python` 만 있는 경우가 있다. 이 경로는 **비파괴**(부트 체인)이고 boot 락·싱글플라이트가
/// 중복을 막으므로 후보 확대가 안전하다 — 파괴 경로(reclaim)에서 후보를 넓히지 않는 보수
/// 판정(cys.rs escalate_reclaim)과는 위험 방향이 반대다.
const BOOT_PY_CANDIDATES: [&str; 2] = ["python3", "python"];

/// stdout 에서 **마지막 JSON 오브젝트**를 뽑는다 — 진행 산문과 기계 계약의 공존 규약
/// (python `javis_bootstrap._parse_boot_json` 과 동일 규칙: 마지막 `\n{`…부터 끝까지).
fn parse_last_json_object(s: &str) -> Option<Value> {
    let t = s.trim();
    let cand = match t.rfind("\n{") {
        Some(i) => &t[i + 1..],
        None if t.starts_with('{') => t,
        None => return None,
    };
    serde_json::from_str::<Value>(cand).ok().filter(|v| v.is_object())
}

/// `cys boot --json` role 표 → **Fatal 경고 문구**(없으면 None).
/// 규칙: `mandatory == true` 이고 `outcome ∈ {failed, missing}` 인 역할만 경고 대상이고,
/// `install_hint` 는 **그대로** 인용한다(플랫폼 분기는 생산자 = cys.rs `install_hint()` 소유).
fn boot_json_fatal_message(stdout: &str) -> Option<String> {
    let v = parse_last_json_object(stdout)?;
    let roles = v.get("roles")?.as_array()?;
    let bad: Vec<String> = roles
        .iter()
        .filter(|r| {
            r.get("mandatory").and_then(Value::as_bool).unwrap_or(false)
                && matches!(
                    r.get("outcome").and_then(Value::as_str),
                    Some("failed") | Some("missing")
                )
        })
        .map(|r| {
            let role = r.get("role").and_then(Value::as_str).unwrap_or("?");
            let outcome = r.get("outcome").and_then(Value::as_str).unwrap_or("?");
            match r.get("install_hint").and_then(Value::as_str) {
                Some(h) => format!("{role}={outcome} → {h}"),
                None => format!("{role}={outcome}"),
            }
        })
        .collect();
    if bad.is_empty() {
        return None;
    }
    Some(format!(
        "마스터는 시작됐으나 **의무 노드**가 빠졌습니다: {}. 팀 없이도 마스터 단독 사용은 가능합니다.",
        bad.join(" · ")
    ))
}

/// 폴백 경로(`cys boot --json` 직접)의 판정 — bare exit 신계약(0/1/75)과 typed role 표를 함께 읽는다.
fn cys_boot_signal(code: Option<i32>, stdout: &str) -> BootSignal {
    // busy(75) = 무스폰 skip. 다른 boot(훅 경로 등)가 팀을 세우는 중이므로 경고가 아니다.
    if code == Some(cys::EXIT_BOOT_BUSY) {
        return BootSignal::Info(
            "다른 팀 기동이 이미 진행 중이어서 이번 요청은 건너뜁니다(중복 스폰 방지) — 곧 팀이 올라옵니다."
                .into(),
        );
    }
    if let Some(msg) = boot_json_fatal_message(stdout) {
        return BootSignal::Warn(msg);
    }
    match code {
        Some(0) => BootSignal::Silent,
        // exit 1 = Fatal 이지만 role 표를 못 읽은 경우(스큐·파싱 실패) — fail-closed 로 경고한다.
        Some(c) => BootSignal::Warn(format!(
            "팀 기동이 실패했습니다(cys boot exit {c}) — `cys list` 로 노드 상태를 확인하세요."
        )),
        None => BootSignal::Warn("팀 기동 프로세스가 비정상 종료했습니다(시그널) — `cys list` 확인.".into()),
    }
}

/// 1차 경로(`javis_bootstrap.py run`)의 판정 — 체인의 **타입드 exit 공간**을 그대로 소비한다.
/// 근거 문서: `javis_bootstrap.py` 헤더 exit 표(0/3/4/5/6/7/8/9/10/11/64).
/// stderr 는 실패 상세(`[bootstrap] 단계 실패: <단계> (exit N)\n<detail>`)를 담으며, detail 에는
/// 생산자가 만든 install_hint 가 **그대로** 들어 있다(B15) — GUI 는 그 꼬리를 인용만 한다.
fn bootstrap_chain_signal(code: Option<i32>, stdout: &str, stderr: &str) -> BootSignal {
    let detail = stderr
        .lines()
        .rev()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .take(6)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<Vec<_>>()
        .join("\n");
    match code {
        Some(0) => {
            // 완주(completed) 또는 부서 단독 각성(solo_awakening — CEO 티켓 부재). 둘 다 성공
            // 경로이므로 stdout 최종 JSON 을 읽어 구분한다(산문 매칭 금지).
            let solo = parse_last_json_object(stdout)
                .and_then(|v| v.get("solo_awakening").and_then(Value::as_bool))
                .unwrap_or(false);
            if solo {
                BootSignal::Info(
                    "부서장이 단독 각성했습니다 — 부서 팀 기동에는 CEO 티켓이 필요합니다\
                     (본부 master 에서 `javis_bootstrap.py issue-ticket --dept <부서>` 발급 후 재시도)."
                        .into(),
                )
            } else {
                BootSignal::Silent
            }
        }
        // 11 = 싱글플라이트 패자(정상 skip · 실패 아님) — 훅이 먼저 발화한 정상 상황이다.
        Some(11) => BootSignal::Info(
            "팀 기동이 이미 진행 중이어서 이번 요청은 건너뜁니다(중복 방지) — 곧 팀이 올라옵니다.".into(),
        ),
        // 7 = claim 정당거부: 살아있는 master 가 이미 있다(이 pane 은 master 가 아니다).
        Some(7) => BootSignal::Warn(
            "이미 다른 master 노드가 있어 이 탭은 master 로 등록되지 않았습니다 — 기존 master 탭을 사용하세요(조직당 master 1명)."
                .into(),
        ),
        Some(c) => BootSignal::Warn(format!(
            "팀 기동 체인이 {} 단계에서 멈췄습니다(javis_bootstrap exit {c}).\n{detail}",
            match c {
                3 => "데몬 확인(②ping)",
                4 => "팀 기동(④cys boot)",
                6 => "노드 생존 확인(⑤check)",
                8 => "레인↔팩 정합(⓪lane-pack)",
                9 => "자원 게이트(④′resource-gate)",
                10 => "세션 컨텍스트(③claim-role)",
                64 => "명령 사용오류(EX_USAGE — 배선 점검)",
                _ => "알 수 없는",
            }
        )),
        None => BootSignal::Warn(format!(
            "팀 기동 체인이 비정상 종료했습니다(시그널).\n{detail}"
        )),
    }
}

/// The environment of the team-boot chain the app spawns (moved out of `spawn_orchestra_boot` unchanged, so the rig can
/// build the same child): runtime PATH, the lane socket and pack, and the surface the claim belongs to (if any).
fn apply_orchestra_boot_env(
    cmd: &mut std::process::Command,
    socket: Option<&str>,
    lane_pack: Option<&std::path::Path>,
    surface_ref: Option<&str>,
) {
    inject_runtime_path(cmd);
    match socket {
        Some(s) => {
            cmd.env("CYS_SOCKET", s);
            if let Some(p) = lane_pack {
                cmd.env("CYS_PACK_DIR", p);
            }
        }
        None => {
            cmd.env_remove("CYS_SOCKET");
        }
    }
    if let Some(sref) = surface_ref {
        cmd.env("CYS_SURFACE_ID", sref);
    }
    // the window policy stays at the call site (`no_console(cmd)` in the `apply_env` closure): the spawn-policy census
    // reads it there (lib.rs consoleless_spawns_carry_window_policy)
}

/// ★절대규칙(오너 2026-07-15): 모든 마스터(본부·부서장)는 CSO·워커·리뷰어2 팀을 반드시 갖는다.
/// 종전에는 이 팀 스폰이 마스터 LLM의 `cys boot`(디렉티브 §0 ④) 실행에 의존했는데, dept-master가
/// "부서장 스코프=단독 대기"를 **환각**해 boot를 건너뛰는 치명 실사고가 발생했다(2026-07-15). 산문
/// 의존을 제거하고 버튼 경로에서 팀 기동을 코드 결정론으로 강제한다 — 체인은 이미 가동 중인 역할을
/// 건너뛰고(멱등·boot 락·싱글플라이트로 직렬화) 마스터가 나중에 스스로 선언해도 중복이 없다.
/// ★(W4 · B5) 1차 경로가 `cys boot` 직접 호출에서 **`javis_bootstrap.py run` 체인**으로 바뀌었다 —
/// 위 [팀 부트 단일 계약] 주석 참조. fire-and-forget(체인 최악 예산이 길어 UI 무블록).
/// socket=Some 이면 그 부서 소켓 대상(+레인 팩 동반 주입 — G34), None 이면 본부.
/// surface_ref=Some 이면 체인의 ③claim-role 이 그 pane 에 귀속된다(없으면 exit 10 을 맞는다).
///
/// ★범위 정직 등재(R3-GUI-4 · 2026-08-26 적대검증) — **이 경로는 부트 결정론 캠페인
/// (P1 좌석 토큰 · P2 boot.enqueue 프런트도어)의 범위 밖이다. 후속 티켓으로 이월했다.**
/// 근거(오독 방지 — '이미 위탁됐다'고 읽지 마라):
///   · **P1 미적용**: 좌석 토큰은 pane PTY env 로 배달되는데 이 경로는 **Tauri 프로세스의
///     자식**으로 체인을 돌린다 — Tauri 프로세스 env 에 `CYS_SEAT_TOKEN` 이 없으므로 토큰이
///     실리지 않고, `run_claim_role` 은 env 부재 시 종전 조상 체인 경로로 흐른다.
///   · **P2 미적용**: `cys boot-intent`(프런트도어)를 타지 않는다. 그리고 위탁을 그대로
///     구현해도 `boot.enqueue` 는 caller_pid 조상 체인으로 좌석을 도출하므로 GUI 호출자는
///     `caller_unresolved` 로 거절된다 — **설계 자체가 미완**이다(2차 성찰 P1 ⓐ 의
///     '위탁' 교차참조는 미구현 상태로 남아 있다).
///   · 따라서 이 경로의 ③ claim 은 조상 체인이 pane 에 닿지 않으면 여전히 rc 6 → exit 10
///     이라는 캠페인 이전 결말을 유지한다(아래 `bootstrap_chain_signal` 의 exit 10 분기가
///     그 실재를 이미 문면으로 인정한다). 캠페인의 'rc 6 클래스 소멸' 주장은 훅·§0 두
///     진입점에 한정되며, 초보자 주 경로인 이 버튼은 **실기 미검증·미수리**다.
/// 실수리 방향(이월 티켓): GUI 가 `cys launch-agent` 로 얻은 **pane 안에서** 부트를
/// 트리거하는 구조(pane stdin 주입 또는 pane 자손으로 스폰)로 바꾸면 토큰·조상 체인이
/// 자연히 성립한다 — 그때 P1·P2 가 이 경로에도 무개조로 적용된다.
fn spawn_orchestra_boot(app: AppHandle, socket: Option<String>, surface_ref: Option<String>) {
    let cys = resolve_sidecar("cys");
    tokio::task::spawn_blocking(move || {
        // 레인 팩 유도(G34) — 부서 소켓이면 그 부서 팩이어야 한다. 본부는 기본 팩.
        let lane_pack: Option<std::path::PathBuf> = socket
            .as_deref()
            .and_then(|s| cys::pack::lane_pack_for_socket(std::path::Path::new(s)));
        let pack = lane_pack.clone().unwrap_or_else(cys::pack::pack_dir);
        let script = pack.join("bin").join("javis_bootstrap.py");

        // 공통 env 배선(두 경로가 **같은 레인**을 보게 한다).
        let apply_env = |cmd: &mut std::process::Command| {
            apply_orchestra_boot_env(cmd, socket.as_deref(), lane_pack.as_deref(), surface_ref.as_deref());
            no_console(cmd);
        };

        // ── 1차: javis_bootstrap.py run(훅과 동일 체인) ──
        let why = if script.is_file() {
            let mut last_err = String::new();
            for py in BOOT_PY_CANDIDATES {
                let mut cmd = std::process::Command::new(py);
                apply_env(&mut cmd);
                cmd.arg(&script).arg("run");
                match cmd.output() {
                    Ok(o) => {
                        let signal = bootstrap_chain_signal(
                            o.status.code(),
                            &String::from_utf8_lossy(&o.stdout),
                            &String::from_utf8_lossy(&o.stderr),
                        );
                        emit_boot_signal(&app, signal);
                        return;
                    }
                    Err(e) => last_err = format!("{py}: {e}"),
                }
            }
            format!("python 인터프리터 해소 실패({last_err})")
        } else {
            format!("부트 체인 스크립트 부재({})", script.display())
        };

        // ── 폴백: cys boot --json 직접(경로 2·계약 1) + **typed 강등 신호**(조용한 강등 금지) ──
        let _ = app.emit(
            "boot-degraded",
            format!(
                "팀 부트 1차 경로(javis_bootstrap.py 체인)를 쓸 수 없어 `cys boot --json` 직접 호출로 \
                 강등했습니다 — 사유: {why}. 팀은 기동되지만 preflight·역할 등록·생존 확인 단계는 \
                 생략됩니다(팩·python 배선을 점검하세요)."
            ),
        );
        let mut cmd = std::process::Command::new(&cys);
        apply_env(&mut cmd);
        cmd.arg("boot").arg("--json");
        match cmd.output() {
            Ok(o) => emit_boot_signal(
                &app,
                cys_boot_signal(o.status.code(), &String::from_utf8_lossy(&o.stdout)),
            ),
            Err(e) => emit_boot_signal(
                &app,
                BootSignal::Warn(format!("팀 기동(cys boot) 실행 실패: {e}")),
            ),
        }
    });
}

/// 판정 → 이벤트. Silent 는 아무것도 내지 않는다(위경보 0). Info/Warn 은 각자 채널로 —
/// UI 는 둘 다 sticky 토스트로 받고 T-0147-3 의 TTL(60s)로 자동 소멸한다.
fn emit_boot_signal(app: &AppHandle, signal: BootSignal) {
    match signal {
        BootSignal::Silent => {}
        BootSignal::Info(m) => {
            let _ = app.emit("boot-info", m);
        }
        BootSignal::Warn(m) => {
            let _ = app.emit("boot-warning", m);
        }
    }
}

/// ★R8(WP-2·적대검증 W2): CEO 승격 대기(PENDING) 여부 — cys-dept가 기록한 상태 파일 존재 검사.
/// 프론트가 시작 시 1회+팔레트 온디맨드로 읽는다(신규 타이머 금지 — WINAUDIT 타이머 증식 방지).
#[tauri::command]
fn ceo_pending() -> bool {
    cys::home_dir().join(".cys/state/ceo-pending").exists()
}

/// ★D4(v4 · 결정 D4): CEO 승격 드리프트 — [.pre-ceo 존재 ∧ md≠라이브 CEO_TEMPLATE] 여부.
/// 팔레트 'CEO 승격 재실행(템플릿 전진 적용)' 항목의 노출 게이트로, 템플릿 전진 릴리스 직후
/// "이미 승격된 md 가 구본화된" 상태를 감지한다(스펙 §3 R2·`.pristine` 등가 판정의 위경보 교정 짝).
/// 판정은 순수 함수로 분리(회귀 핀 대상) — 판독 불가(파일 부재·IO 실패)는 노출 억제(보수적 false):
/// 비정형 승격 상태의 진단·안내는 preflight C03 의 관할이지 팔레트가 아니다.
/// 경로 규약 = cys-dept `ceo_promote`(`$PACK_DEFAULT/directives/…`)와 동일 파일 쌍 · ceo_pending 관례
/// (동기 fn·프론트 온디맨드 조회 — 신규 타이머 금지).
///
/// ★0.15.0 「스스로 해결」 T8(C11 11.8–11.9 · 설계 §4-14): CEO 지침은 이제 **조립**이다 — 생성된 머리말 + 구분선 +
/// 사용자 본부 지침. 그래서 '지침 ≠ 틀'은 정상 상태다(본문 = 사용자 지침 — 종전 판정은 사용자가 본부 지침을 고치기만 해도
/// 늘 켜져 '재적용'(통째 복사 = 수정 소실)을 권했다 · W4 CH-19 §9). 드리프트 = 승격 상태(`.pre-ceo` 실재 또는 조립된 지침)
/// 인데 지침의 머리말(첫 구분선 앞 바이트)이 현행 틀의 머리말과 다를 때만이다 — 틀이 전진했거나 구분선 없는 옛 승격본이다.
/// 이때의 재실행은 머리말만 다시 조립하고 본문은 그대로 둔다(사용자가 고친 머리말은 cys-dept 가 시각 붙여 먼저 보관).
/// 틀에 구분선이 없거나 판독 불가면 노출하지 않는다(보수 — 비정형 상태 안내는 C03 관할).
fn ceo_drift_verdict(pre_ceo_exists: bool, md: Option<&[u8]>, template: Option<&[u8]>) -> bool {
    if !ceo_promoted(pre_ceo_exists, md) {
        return false;
    }
    let (Some(md), Some(template)) = (md, template) else {
        return false;
    };
    let Some(current_header) = ceo_header(template) else {
        return false;
    };
    match ceo_header(md) {
        Some(header) => header != current_header,
        None => true, // 구분선 없는 옛 승격본(.pre-ceo 실재) — 조립으로 다시 승격하라고 노출
    }
}

/// ★RULINGS CB1 — '승격'의 한 뜻: `.pre-ceo` 실재 ∨ 살아 있는 MASTER 에 생성기의 조립 구분선(LF·CRLF)이 있다.
/// 같은 술어: A12(`src/bin/cys.rs`)·`cys::pack::ceo_promoted_in`·javis_preflight(파이썬 정본)·javis_org·cys-dept —
/// `cysjavis-pack/bin/tests/fixtures/ceo-promoted-cases.json` 한 벌이 전부를 같은 답으로 묶는다.
fn ceo_promoted(pre_ceo_exists: bool, md: Option<&[u8]>) -> bool {
    pre_ceo_exists || md.and_then(ceo_header).is_some()
}

/// ★RULINGS CG2 — 디렉티브 폴더에서 같은 술어를 판정한다. `.pre-ceo` 의 실재는 사전적이다(`symlink_metadata` — 끊긴 링크·
/// 읽을 수 없는 파일·폴더도 '있다'; A12·preflight·javis_org·cys-dept 와 같은 판정).
fn ceo_pre_ceo_present(dir: &std::path::Path) -> bool {
    std::fs::symlink_metadata(dir.join("MASTER_DIRECTIVE.md.pre-ceo")).is_ok()
}

#[cfg(test)] // 파리티 시험이 실제 파일로 부르는 경로 — 운영 경로(ceo_promotion_drift)는 같은 두 조각을 쓴다
fn ceo_promoted_at(dir: &std::path::Path) -> bool {
    ceo_promoted(
        ceo_pre_ceo_present(dir),
        std::fs::read(dir.join("MASTER_DIRECTIVE.md"))
            .ok()
            .as_deref(),
    )
}

/// 조립 구분선 — `scripts/gen_ceo_template.py` 의 `SEPARATOR` 와 같은 바이트(시험 `ceo_separator_matches_generator`
/// 가 고정한다 · cys-dept·preflight·javis_org 사본은 `test_ceo_composition.py` 가 고정).
const CEO_SEPARATOR: &str = "\n---\n\n# [본문 — 표준 MASTER 운영 계약 전문]\n\n";

/// 조립된 지침의 머리말(첫 구분선 앞 바이트) — 구분선이 없으면 None. CRLF 로 바뀐 파일의 같은 구분선도 본다(cys-dept 와 같은 규칙).
fn ceo_header(b: &[u8]) -> Option<&[u8]> {
    let lf = CEO_SEPARATOR.as_bytes();
    let crlf = CEO_SEPARATOR.replace('\n', "\r\n");
    let find = |needle: &[u8]| b.windows(needle.len()).position(|w| w == needle);
    match (find(lf), find(crlf.as_bytes())) {
        (Some(a), Some(c)) => Some(&b[..a.min(c)]),
        (Some(a), None) => Some(&b[..a]),
        (None, Some(c)) => Some(&b[..c]),
        (None, None) => None,
    }
}

#[tauri::command]
fn ceo_promotion_drift() -> bool {
    let dir = cys::pack::pack_dir().join("directives");
    ceo_drift_verdict(
        ceo_pre_ceo_present(&dir),
        std::fs::read(dir.join("MASTER_DIRECTIVE.md"))
            .ok()
            .as_deref(),
        std::fs::read(dir.join("CEO_TEMPLATE.md")).ok().as_deref(),
    )
}

/// ★R8: PENDING 해소 실행 — cys-dept promote-if-pending(대기형·자체 동의 게이트 feed --wait 경유).
/// GUI는 role-less(CYS_ROLE 제거 명시)라 단일소유 가드를 통과한다. async라 UI 무블록,
/// feed --wait의 timeout(deny/timeout=보류) 규약이 상한을 보장한다.
#[tauri::command]
async fn promote_pending_ceo() -> Result<String, String> {
    let tool = dept_tool();
    let out = tokio::task::spawn_blocking(move || {
        let mut cmd = gui_lifecycle_command("bash"); // 0.15.3: runtime PATH + seat identity scrub
        cmd.env_remove("CYS_SOCKET");
        cmd.arg(&tool).arg("promote-if-pending");
        no_console(&mut cmd);
        cmd.output()
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    let txt = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    if out.status.success() {
        Ok(txt.trim().to_string())
    } else {
        Err(txt.trim().to_string())
    }
}

/// ★CEO 승격 Allow 결함 수리(오너 2026-07-15): 승격 요청은 cys-dept가 `feed push --wait`로 만드는
/// 단명 프로세스인데, 오너가 Allow를 누를 무렵 그 대기자는 이미 timeout으로 죽어 있어 승격 행위가
/// 실행되지 않았다(버튼이 먹통). 결정을 대기자에서 분리 — Allow 시 GUI가 이 커맨드로 승격을 **직접**
/// 집행한다. `cys-dept promote-ceo`(오너 지명=consented 경로)는 feed 재질의 없이 directive를 교체한다.
/// role-less(CYS_ROLE 제거)로 단일소유 가드 통과·base 소켓(CYS_SOCKET 제거) 대상.
#[tauri::command]
async fn approve_ceo_promotion() -> Result<String, String> {
    let tool = dept_tool();
    let out = tokio::task::spawn_blocking(move || {
        let mut cmd = gui_lifecycle_command("bash"); // 0.15.3: runtime PATH + seat identity scrub
        cmd.env_remove("CYS_SOCKET");
        cmd.arg(&tool).arg("promote-ceo");
        no_console(&mut cmd);
        cmd.output()
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    let txt = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    if out.status.success() {
        Ok(txt.trim().to_string())
    } else {
        Err(txt.trim().to_string())
    }
}

/// ★조직 모델(오너 2026-07-15): 부서 탭의 "▶부서장" — 해당 부서 데몬에 master(부서장) 노드 기동.
/// start_master(base=CEO 자리)와 대칭·동일 메커니즘(launch-agent). CYS_SOCKET=부서 소켓으로
/// 그 부서 데몬이 pane을 spawn하므로 부서 팩 디렉티브(MASTER_DIRECTIVE)가 자동 주입되고,
/// claim도 그 부서 레지스트리 대상(데몬당 살아있는 마스터 1명 규칙은 부서별 독립 적용).
/// ★(W4 · G34 의 GUI 지점) **CYS_SOCKET 단독 주입 금지** — 부서 소켓만 주면 데몬·자식이 **본부 팩**을
/// 물려받아 ①그 부서 마스터 선언이 레인↔팩 가드에 `exit 8` 로 **영구 차단**되고 ②본부 팩을 교차
/// 서빙해 계정 격리가 붕괴하고 schedule 이 중복 발화한다(재현: 부서 데몬 사망 후 ▶부서장 클릭).
/// 그래서 (소켓, 팩) **쌍**을 함께 주입한다. 유도는 `cys::pack::lane_pack_for_socket` **단일 소스**를
/// 쓴다(CLI autostart 가 쓰는 그 함수 — 중복 구현 금지). 유도 불가·팩 미실재는 **Err**(토스트)로
/// 거부한다: 새 부서 팩을 자동 창설하지 않는다(부서 실체 없이 데몬만 뜨는 유령 레인 방지).
#[tauri::command]
async fn start_dept_master(app: AppHandle, socket: String) -> Result<(), String> {
    let cys = resolve_sidecar("cys");
    let lane_pack = cys::pack::lane_pack_for_socket(std::path::Path::new(&socket)).ok_or_else(|| {
        format!("부서 팩 경로를 유도할 수 없습니다(비표준 소켓: {socket}) — 부서를 정규 이름으로 재생성하세요.")
    })?;
    if !lane_pack.is_dir() {
        return Err(format!(
            "부서 팩이 없습니다({}) — 이 부서는 실체가 없습니다. 부서를 다시 생성한 뒤 부서장을 기동하세요\
             (본부 팩으로 부서 데몬을 띄우면 부서 부트가 영구 차단됩니다).",
            lane_pack.display()
        ));
    }
    let socket_boot = socket.clone(); // 아래 팀 부트용(첫 클로저가 socket을 move)
    let pack_env = lane_pack.clone();
    let out = tokio::task::spawn_blocking(move || {
        let mut cmd = std::process::Command::new(&cys);
        inject_runtime_path(&mut cmd);
        cmd.env("CYS_SOCKET", &socket);
        cmd.env("CYS_PACK_DIR", &pack_env); // ★G34: 소켓과 팩은 항상 쌍으로 간다
        cmd.arg("launch-agent").arg("--role").arg("master").arg("--agent").arg("claude");
        no_console(&mut cmd);
        cmd.output()
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    // ★(U-11) 부서장도 같은 3분기 — 보류 pane 에 팀 부트를 이어 붙이면 그 주입이 관문 창의
    //   Return 이 된다(= 부서장 사망). 좌석은 보존돼 있으니 처방만 올린다.
    if out.status.code() == Some(cys::EXIT_GATE_PENDING) {
        return Err(format!(
            "부서장 pane 은 떴고 프로세스도 살아 있으나 **첫기동 관문**에 갇혀 있습니다(pane 은 \
             닫지 않았습니다). 그 pane 에서 관문을 1회 통과시킨 뒤 다시 시작하세요 — ★폴더신뢰(2.1.261+)·면책 \
             창 **둘 다** 기본 선택이 `No, exit` 이라 그대로 Enter 를 누르면 종료됩니다(아래 방향키 1회 뒤 Enter). \
             버전을 모르면 라벨로 확인하세요: `Yes, I trust this folder`/`Yes, I accept` 위에 커서를 두고 \
             Enter — `No, exit` 위에서는 Enter 금지.\n{}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    if out.status.success() {
        // ★절대규칙: 부서장도 팀 결정론 스폰(환각 무관). 부서 레인은 ④-c CEO 티켓 게이트를 타므로
        //   티켓이 없으면 체인이 '단독 각성'(exit 0·solo_awakening)으로 강등되고, GUI 는 그 사실을
        //   boot-info 로 **명시**한다(조용한 무동작 금지 — 종전 GUI 는 티켓 게이트를 우회했다).
        let sref = launched_surface_ref(&out.stdout);
        spawn_orchestra_boot(app, Some(socket_boot), sref);
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// 부서 데몬 teardown(socket 기준) — ws 이름 변경(rename)으로 name→socket 매핑이 끊겨도 정확히 종료.
/// cys-dept down-sock에 일임(레지스트리 역인덱스로 부서명 해석 후 teardown).
/// ★D1: 비0 rc·spawn·join 실패는 Err(run_dept_teardown) — UI 탭 닫기 핸들러의 catch 가 사실 문구로 알린다.
#[tauri::command]
async fn stop_dept_daemon_by_socket(socket: String) -> Result<(), String> {
    run_dept_teardown("down-sock", socket).await
}

/// ★기능2(2026-07-15): 부서 완전 폐역(purge) — teardown을 넘어 대화기억(state·transcripts.db)까지
/// 격리해 부활을 영구 차단한다. javis_org.py destroy 오케스트레이터에 일임(state·pack-dept
/// 2디렉토리를 ~/.local/state/cys-trash/ 로 격리·묘비 영구 존치·재발견 glob 절단). CSO 전용 게이트라
/// CYS_ROLE=cso 로 호출하고, base 레지스트리 대상이므로 CYS_SOCKET 은 제거한다(부서 소켓 오염 방지).
/// 실패는 Err 로 GUI 에 정직 표기(무음 삼킴 금지). stop_dept_daemon_by_socket 과 socket→name 규약 공유.
/// ★D2a(purge-safety 2026-07-16): --purge-workdir 는 GUI 에서 요청하지 않는다 — 실사고: 전 부서
/// 레지스트리 cwd=$HOME(공유 에이전트 작업 디렉토리)라 홈 전체 스냅샷(TCC .Trash 에서 사망)·성공 시
/// 홈 mv 파괴 경로였다. 백엔드 D1a 게이트(workdir_owned 선언제)가 이중 방어하나 GUI 계약도 정직하게
/// "작업 폴더 보존"으로 고정한다(모달 고지문과 동일 커밋 — 변경 결합).
#[tauri::command]
async fn purge_dept_daemon_by_socket(socket: String) -> Result<String, String> {
    let name = dept_name_from_socket(&socket)
        .ok_or_else(|| format!("부서명 파생 실패(비표준 소켓): {socket}"))?;
    let script = cys::pack::pack_dir().join("bin").join("javis_org.py");
    let out = tokio::task::spawn_blocking(move || {
        let mut cmd = gui_lifecycle_command("python3"); // 0.15.3: runtime PATH + seat identity scrub (before the explicit role)
        cmd.env_remove("CYS_SOCKET"); // base 레지스트리 대상(부서 소켓 오염 방지)
        cmd.env("CYS_ROLE", "cso"); // destroy 는 CSO 전용 게이트(require_cso)
        cmd.arg(&script)
            .arg("destroy")
            .args(["--dept", &name])
            .arg("--purge")
            .arg("--purge-state");
        no_console(&mut cmd);
        cmd.output()
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| format!("javis_org destroy 실행 실패: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// ★기능2: 완전 삭제 확인 다이얼로그 프리뷰 — 격리될 state 디렉토리(대화기억)의 크기·최종 수정시각과
/// "이 부서가 마지막인가(→CEO 강등)"를 반환한다. 사용자가 무엇을 삭제하는지 읽고 결정하도록 하는 근거.
/// 읽기 전용(stat·registry 조회) — 부작용 없음.
#[tauri::command]
fn dept_purge_preview_by_socket(socket: String) -> Result<Value, String> {
    let name = dept_name_from_socket(&socket)
        .ok_or_else(|| format!("부서명 파생 실패(비표준 소켓): {socket}"))?;
    // state 디렉토리 = 부서 소켓의 부모(dept_socket_path 규약과 동일).
    let state_dir = dept_socket_path(&name)
        .parent()
        .map(std::path::Path::to_path_buf)
        .unwrap_or_else(|| dept_socket_path(&name));
    fn dir_size(p: &std::path::Path) -> u64 {
        let mut total = 0u64;
        if let Ok(rd) = std::fs::read_dir(p) {
            for e in rd.flatten() {
                match e.file_type() {
                    Ok(ft) if ft.is_dir() => total += dir_size(&e.path()),
                    Ok(_) => total += e.metadata().map(|m| m.len()).unwrap_or(0),
                    _ => {}
                }
            }
        }
        total
    }
    let (size_bytes, mtime_secs, exists) = match std::fs::metadata(&state_dir) {
        Ok(m) => {
            let mt = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            (dir_size(&state_dir), mt, true)
        }
        Err(_) => (0, 0, false),
    };
    // 부서 수(depts.json) — 1이면 이 삭제가 마지막 → CEO 강등 고지.
    let dept_count = list_depts()
        .ok()
        .and_then(|r| r.get("depts").and_then(|d| d.as_object()).map(|o| o.len()))
        .unwrap_or(0);
    Ok(json!({
        "name": name,
        "state_dir": state_dir.to_string_lossy(),
        "exists": exists,
        "size_bytes": size_bytes,
        "mtime_secs": mtime_secs,
        "dept_count": dept_count,
        "is_last": dept_count <= 1,
    }))
}

/// ★재설치 첫 기동 심문 — "앱을 지웠다 다시 깔았는데 이전 데이터가 그대로 남아 있다"를 감지해
/// 프런트에 알린다. 초보 사용자의 삭제·재설치 의식은 **깨끗해졌다는 기대**를 동반하는데, 데이터가
/// 앱 번들 밖(~/.cys·~/.local/state)에 있어 실제로는 전부 복원된다 — 그 어긋남을 여기서 닫는다.
/// Ask 판정은 쓰기 0 — 기록은 사용자가 고른 뒤 `fresh_start_ack` 이 한다(Seed 만 여기서 조용히 기록).
/// ★W-2 결정 A: 이 심문은 **묻기만** 한다. [깨끗하게 새로 시작]은 부팅이 끝난 뒤 기존 초기화 경로
/// (프런트 factoryResetFlow → `factory_reset_execute` — 부팅 관문·문구 확인)로 넘어간다.
#[tauri::command]
fn fresh_start_check() -> Value {
    let prior_data_exists = cys::pack::pack_dir().join(".pack-version").exists()
        || cys::home_dir().join(".cys/depts.json").exists();
    let recorded = std::fs::read_to_string(install_identity_path()).ok();
    let current = current_install_stamp();
    let verdict =
        decide_fresh_start_prompt(prior_data_exists, recorded.as_deref(), current.as_deref());
    // Seed 는 물어볼 일이 아니라 **조용히 기록만** 한다(이 기능 도입 전 설치본 소급 심문 금지).
    if verdict == FreshStartPrompt::Seed {
        if let Some(cur) = current.as_deref() {
            let _ = std::fs::write(install_identity_path(), cur);
        }
    }
    json!({ "ask": verdict == FreshStartPrompt::Ask })
}

/// 사용자가 선택을 마쳤다 — 현재 설치본을 "이 데이터를 본 설치본"으로 기록해 다음 기동에서 다시
/// 묻지 않게 한다. 두 선택 모두 고른 **즉시** 부른다. [깨끗하게 새로 시작]을 골라도 초기화는 부팅 뒤
/// 문구 확인을 거쳐야 실행되므로(W-2 결정 A) 먼저 기록해도 그 확인을 건너뛰지 않는다 — 초기화가
/// 성공하면 이 기록 파일도 함께 격리된다(src/factory_reset.rs CYS_BASE_EXACT `.install-identity`).
/// ★W-2 결정 C(reviewer-codex R-1 MAJOR 4): 기록하지 못했으면 **실패로** 돌려준다. 종전에는 스탬프
/// 판정 불능을 Ok 로 접고 프런트도 오류를 삼켜, 사용자가 골랐는데도 다음 기동에 같은 질문이 반복됐다.
#[tauri::command]
fn fresh_start_ack() -> Result<(), String> {
    record_install_identity(&install_identity_path(), current_install_stamp().as_deref())
}

// ───── AUTOINSTALL-A (0.15.3): CLI 자동 설치 동의 화면·엔진 (판정은 전부 `cys::agent_install` — 여기는 얇은 연결만) ─────
// 불변식: 이 명령들의 어떤 실패도 앱 기동·좌석 시작을 막지 않는다 — 화면은 기동이 끝난 뒤 따로(await 없이) 열리고,
// 설치는 별도 스레드에서 돌며, 실패는 결과 파일과 화면의 실패 상태로만 드러난다. 자격 증명은 읽지도 쓰지도 않는다.

/// 한 앱에 설치 실행은 하나 — 두 번째 시작은 거절된다(자식을 또 낳지 않는다).
static AGENT_INSTALL_GATE: cys::agent_install::RunGate = cys::agent_install::RunGate::new();

/// (홈 문자열, LOCALAPPDATA, SHELL). 빈 값은 없는 것으로 본다.
fn agent_install_env() -> (String, Option<String>, Option<String>) {
    let home = cys::home_dir().to_string_lossy().into_owned();
    let lad = std::env::var("LOCALAPPDATA").ok().filter(|s| !s.is_empty());
    let shell = std::env::var("SHELL").ok().filter(|s| !s.is_empty());
    (home, lad, shell)
}

/// 동의 화면이 그리는 전부 — 세 CLI 의 공급사·실행될 명령·약관, 지금 있는지(전체 경로 `--version`), 동의 기록, 진행 중 실행.
/// `--version` 확인이 몇 초 걸릴 수 있어 블로킹 풀에서 돈다(창이 굳지 않게).
#[tauri::command]
async fn agent_install_view() -> Result<Value, String> {
    tokio::task::spawn_blocking(|| {
        use cys::agent_install as ai;
        let (home, lad, _) = agent_install_env();
        let home_p = cys::home_dir();
        let consent = ai::read_consent(&home_p);
        let probes = ai::probe_all(ai::Os::current(), &home, lad.as_deref(), ai::PROBE_TIMEOUT);
        let result = std::fs::read_to_string(ai::result_path(&home_p)).ok();
        ai::view_json(ai::Os::current(), &consent, &probes, AGENT_INSTALL_GATE.is_active(), result.as_deref())
    })
    .await
    .map_err(|e| e.to_string())
}

/// 진행 상태(화면이 1초마다 묻는다 — 이벤트를 듣기 전에 끝나 버리는 경쟁이 없다). 결과 파일이 없으면 result null.
#[tauri::command]
fn agent_install_status() -> Value {
    use cys::agent_install as ai;
    let running = AGENT_INSTALL_GATE.is_active();
    let result = std::fs::read_to_string(ai::result_path(&cys::home_dir()))
        .ok()
        .map(|t| ai::normalize_stale_run(&t, running))
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .unwrap_or(Value::Null);
    json!({ "running": running, "result": result })
}

/// 사용자가 화면을 떠났다(선택 설치·지금은 아님·닫기). 기록을 쓰고, 선택 설치면 고른 CLI 의 설치를 시작한다.
/// 기록을 쓰지 못하면 아무것도 설치하지 않고 Err(화면이 알린다 — 앱은 그대로 쓸 수 있다).
#[tauri::command]
fn agent_install_consent(app: AppHandle, action: String, selected: Vec<String>) -> Result<Value, String> {
    use cys::agent_install as ai;
    let ticked = ai::parse_selected(&selected)?;
    let action = match action.as_str() {
        "install_selected" => ai::ConsentAction::InstallSelected,
        "not_now" => ai::ConsentAction::NotNow,
        "closed" => ai::ConsentAction::Closed,
        other => return Err(format!("unknown consent action: {other}")),
    };
    // FIX1 MAJOR-2: 앞선 "선택 설치" 동의를 지우지 않는다(합치거나 그대로 둔다) — 규칙은 lib 의 record_consent 한 곳.
    let (rec, to_install) = ai::record_consent(&cys::home_dir(), action, &ticked, &ai::utc_now())?;
    let started = !to_install.is_empty() && agent_install_start(app, to_install);
    Ok(json!({
        "decision": rec.decision.as_str(),
        "selected": rec.selected.iter().map(|c| c.key()).collect::<Vec<_>>(),
        "started": started,
    }))
}

/// 동의 화면의 약관 링크 — 화면이 보낸 것은 (CLI 키, 번호)뿐이고 주소는 고정 목록(`Cli::terms_urls`)에서 꺼낸다.
/// 그래서 이 명령으로는 그 목록 밖의 주소를 열 수 없다(`open_url` 의 허용 목록은 넓히지 않는다).
#[tauri::command]
fn agent_install_open_terms(cli: String, index: usize) -> Result<(), String> {
    let c = cys::agent_install::Cli::from_key(&cli).ok_or_else(|| format!("unknown CLI key: {cli}"))?;
    let url = c.terms_urls().get(index).ok_or_else(|| format!("no terms link {index} for {cli}"))?;
    system_open(url)
}

/// 실패한 CLI 다시 설치 — 이미 "선택 설치"로 동의한 CLI 만(동의 없이 설치기를 돌리는 길을 만들지 않는다).
#[tauri::command]
fn agent_install_retry(app: AppHandle, selected: Vec<String>) -> Result<Value, String> {
    use cys::agent_install as ai;
    let want = ai::parse_selected(&selected)?;
    let sel = ai::retry_selection(&ai::read_consent(&cys::home_dir()), &want)?;
    if !agent_install_start(app, sel.clone()) {
        return Err("an install is already running".to_string());
    }
    Ok(json!({ "started": true, "selected": sel.iter().map(|c| c.key()).collect::<Vec<_>>() }))
}

/// 설치 실행을 별도 스레드에서 시작한다. 이미 실행 중이거나 스레드를 못 만들면 false(자식 0).
/// 결과 파일은 상태가 바뀔 때마다 쓰고(SEAM.md §1), 끝 상태를 쓴 **뒤에** `agent-install-done` 을 보낸다.
fn agent_install_start(app: AppHandle, selected: Vec<cys::agent_install::Cli>) -> bool {
    use cys::agent_install as ai;
    let Some(guard) = AGENT_INSTALL_GATE.try_begin() else {
        return false;
    };
    let (home, lad, shell) = agent_install_env();
    let plan = ai::production_plan(&selected, ai::Os::current(), &home, lad.as_deref(), shell.as_deref(), &app_version());
    std::thread::Builder::new()
        .name("agent-install".into())
        .spawn(move || {
            let _guard = guard;
            let home_p = cys::home_dir();
            // G-WIN: Codex 의 Windows 설치기가 USER Path 값 형식을 REG_EXPAND_SZ → REG_SZ 로 바꾸는 것(RUNNER-3CLI.md X2)을
            // 실행 뒤 되돌린다. unix 에서는 읽기가 None 이라 아무것도 하지 않는다. 쓰기 실패는 설치 결과를 바꾸지 않는다.
            let (end, _path_kind_write) = ai::guard_user_path_kind(&ai::user_path_read, &ai::user_path_write, || {
                ai::run_plan_safely(&plan, &mut |s| {
                    let _ = ai::write_result(&home_p, s);
                })
            });
            let payload: Value = serde_json::from_str(&ai::run_state_json(&end)).unwrap_or(Value::Null);
            let _ = app.emit("agent-install-done", payload);
        })
        .is_ok()
}

/// `fresh_start_ack` 의 테스트 가능한 심장 — 기록 경로·스탬프를 주입받는다. 스탬프를 잴 수 없거나 쓰기가
/// 실패하면 Err(사유) — 기록하지 못한 것을 성공으로 위장하지 않는다.
fn record_install_identity(path: &std::path::Path, stamp: Option<&str>) -> Result<(), String> {
    let Some(stamp) = stamp else {
        return Err(
            "이 설치본의 신원을 잴 수 없어 선택을 기록하지 못했습니다(앱이 정규 설치 위치 밖에서 실행 중일 수 있습니다)"
                .into(),
        );
    };
    std::fs::write(path, stamp)
        .map_err(|e| format!("선택 기록 파일을 쓰지 못했습니다({}): {e}", path.display()))
}

/// ★W-2 결정 A(2026-09-11 · reviewer-codex R-1 BLOCKER 2): **파괴적 작업(완전 초기화)을 부팅 기계와 동시에
/// 돌리지 않는다.** 실사고 기제: GUI 온보딩의 init-pack 이 훅을 등록한 뒤 `.gui-onboarded` 를 쓰기 **전에**
/// 초기화가 팩·훅을 걷어내면, 늦게 재개된 온보딩이 마커=현재버전을 기록해 다음 기동이 온보딩을 건너뛴다 =
/// 훅 없는 영구 반쪽 상태. 업데이트 뒤 조직 복원(spawn_org_restore)도 초기화와 겹치면 방금 죽인 부서 데몬을
/// 되살린다. 그래서 부팅 태스크(setup 전체 — 데몬 기동·GUI 온보딩·업데이트 팩 반영)·업데이트 팩 반영
/// (maybe_apply_pending_update)·조직 복원이 도는 동안 이 카운터가 0 보다 크고, `factory_reset_execute` 는
/// 그동안 데몬을 건드리기 **전에** 거부한다. 프런트는 `reset_gate_status` 로 관문이 열리기를 기다렸다가 기존
/// 초기화 확인 창을 연다.
static BOOT_WORK_IN_FLIGHT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// 가장 최근 부팅 작업이 시작된 시각(`boot_clock_ms` 기준) — 아래 fail-open 상한의 기준점.
static BOOT_WORK_LAST_START_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// ★CEO 조건 (가)(2026-09-11) — 이 관문은 **반드시 언젠가 열린다(fail-open)**. 여는 길은 둘이다:
///   ① 부팅 작업이 끝나면(정상 종료·조기 return·에러·패닉 되감기) 가드 Drop 이 카운터를 내린다(RAII).
///   ② 끝나지 않는 부팅 작업(사이드카 무응답 등으로 멈춤)이 남아 있어도, **마지막 부팅 작업이 시작된 지 이
///      시간이 지나면** 카운터와 무관하게 연다.
/// 왜 fail-open 인가: 관문이 닫힌 채 굳으면 툴바 [완전 초기화]가 **영구 잠김**이 된다. 완전 초기화는 부팅이
/// 망가진 기계의 복구 수단이기도 해서, 영구 잠김은 이 관문이 막으려던 경쟁(부팅과 겹친 초기화)보다 나쁘다.
/// 10분 = 정상 부팅의 가장 긴 경로(setup 의 데몬 재시도 20회×15초 ≈ 5분 + 온보딩·팩 반영·조직 복원)에 여유를
/// 둔 값. 상한 뒤에 여는 초기화도 문구 타이핑 확인을 그대로 거친다. 그 틈에 늦게 끝난 온보딩이 초기화 뒤에
/// 완료 마커를 남겨도, 다음 기동의 `needs_gui_onboard` 가 훅 실재를 확인해 온보딩을 다시 돈다(W-3-a — 쓰는
/// 순서를 맞추는 대신 결과를 무해하게 만든다).
const BOOT_GATE_FAIL_OPEN: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// 프로세스 안 단조 시계(ms) — 벽시계 조정에 흔들리지 않는 fail-open 기준.
fn boot_clock_ms() -> u64 {
    static T0: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    T0.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64
}

/// 부팅 작업 1건의 수명 — 만들 때 +1, Drop(조기 return·패닉 되감기 포함)에 −1.
struct BootWorkGuard;

impl BootWorkGuard {
    fn enter() -> Self {
        // 시각을 먼저 적는다 — 카운터 증가를 본 쪽이 옛 시각으로 상한 경과를 오판하지 않게.
        BOOT_WORK_LAST_START_MS.store(boot_clock_ms(), std::sync::atomic::Ordering::SeqCst);
        BOOT_WORK_IN_FLIGHT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        BootWorkGuard
    }
}

impl Drop for BootWorkGuard {
    fn drop(&mut self) {
        BOOT_WORK_IN_FLIGHT.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// (진행 중인 부팅 작업 수, 마지막 부팅 작업이 시작된 뒤 지난 시간)
fn boot_gate_snapshot() -> (usize, std::time::Duration) {
    let n = BOOT_WORK_IN_FLIGHT.load(std::sync::atomic::Ordering::SeqCst);
    let since =
        boot_clock_ms().saturating_sub(BOOT_WORK_LAST_START_MS.load(std::sync::atomic::Ordering::SeqCst));
    (n, std::time::Duration::from_millis(since))
}

/// 거부 안내의 머리 문구 — ★CEO 조건 (나): 프런트(ui/src/resetconfirm.ts `BOOT_GATE_REFUSAL_LEAD`)가 이 머리로
/// 알아보고 '완전 초기화 실패'가 아니라 '잠시 후 다시' 안내로 띄운다(두 값은 배선 핀이 같은지 잰다).
const BOOT_GATE_REFUSAL_LEAD: &str = "앱 시작을 마무리하는 중입니다";

/// 순수 판정(단위테스트 대상) — 부팅 작업이 남아 있고 fail-open 상한 전이면 초기화를 시작하지 않는다(안내 문구).
fn reset_blocked_by_boot(in_flight: usize, since_last_start: std::time::Duration) -> Option<String> {
    (in_flight > 0 && since_last_start < BOOT_GATE_FAIL_OPEN).then(|| {
        format!(
            "{BOOT_GATE_REFUSAL_LEAD} — 레이아웃·조직 복원 같은 시작 작업이 끝나면 완전 초기화를 쓸 수 있습니다. 잠시 후 다시 시도해 주세요(아무것도 바뀌지 않았습니다)."
        )
    })
}

fn boot_gate_refusal() -> Option<String> {
    let (n, since) = boot_gate_snapshot();
    reset_blocked_by_boot(n, since)
}

/// 프런트 폴링용(쓰기 0) — 부팅 뒤로 미룬 [깨끗하게 새로 시작]과 툴바 초기화가 확인 창을 열어도 되는지 본다.
/// `boot_gate_closed` 는 fail-open 상한까지 반영한 판정이다(프런트는 이 값을 그대로 쓴다).
#[tauri::command]
fn reset_gate_status() -> Value {
    let (n, since) = boot_gate_snapshot();
    json!({
        "boot_work_in_flight": n,
        "boot_gate_closed": reset_blocked_by_boot(n, since).is_some(),
    })
}

/// ★완전 초기화(팩토리 리셋) 프리뷰 — 읽기 전용(쓰기 0). 코어·인벤토리는 CLI `cys factory-reset`
/// 과 동일한 `cys::factory_reset`(DESIGN-factory-reset.md) — GUI 는 표시·확인만 담당한다.
/// 라이선스·미등록 파일(오너 배치 *.env 등) 보존이 코어 계약이라 GUI 가 따로 지킬 것이 없다.
/// ★P0-2: 종전엔 집계 5개만 반환해 GUI 사용자가 **무엇이 사라지는지 볼 방법이 없었다**
/// (같은 기능의 CLI `--plan` 은 전 경로를 찍는다 — 정보 비대칭). 이제 전 항목·강조 표식·
/// report_only·사전점검·중단흔적·세션 수를 넘겨 모달이 승인 전에 다 보여준다.
/// 또 `fn` 이라 대용량 재귀 stat 동안 창이 굳었다 — 실행 커맨드와 같은 `spawn_blocking` 으로.
#[tauri::command]
async fn factory_reset_preview() -> Result<Value, String> {
    // ★W-1-b(2026-09-11): 조회 실패를 0 으로 접은 값만 넘기면 "없다"와 "못 셌다"가 구별되지 않는다 —
    // 재설치 심문 모달은 셀 수 없었으면 '확인하지 못했다'고 고지한다(ui/src/resetconfirm.ts
    // `freshStartLiveNotice`). 그래서 측정 성공 여부를 따로 넘긴다. 표시값은 종전과 같다.
    let live = live_session_count().await;
    let live_sessions_known = live.is_ok();
    let live_sessions = live.unwrap_or(0);
    let dept_count = list_depts()
        .ok()
        .and_then(|r| r.get("depts").and_then(|d| d.as_object()).map(|o| o.len()))
        .unwrap_or(0);
    tokio::task::spawn_blocking(move || {
        let roots =
            cys::factory_reset::ResetRoots::live().ok_or("홈 디렉토리를 해석할 수 없다")?;
        let plan = cys::factory_reset::build_plan(
            &roots,
            &cys::factory_reset::ResetOptions {
                purge_license: false,
                purge_local: false,
                purge_round: false,
            },
        );
        Ok(json!({
            "quarantine_count": plan.quarantine.len(),
            "total_bytes": plan.quarantine_total_bytes(),
            "trash_dir": plan.trash_dir.to_string_lossy(),
            "quarantine": plan.quarantine.iter().map(|i| json!({
                "path": i.path.to_string_lossy(),
                "label": i.label,
                "size_bytes": i.size_bytes,
                "outside_state": i.outside_state,
            })).collect::<Vec<_>>(),
            "kept": plan.keep.iter().map(|k| json!({
                "path": k.path.to_string_lossy(), "label": k.label,
            })).collect::<Vec<_>>(),
            "strip_profiles": plan.strip_settings.len(),
            "report_only": plan.report_only,
            "live_sessions": live_sessions,
            "live_sessions_known": live_sessions_known,
            "dept_count": dept_count,
            "trash_root_ready": plan.trash_root_ready.is_ok(),
            "trash_root_error": plan.trash_root_ready.as_ref().err(),
            "interrupted_prior": plan.interrupted_prior.iter()
                .map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>(),
        }))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// ★완전 초기화 실행 — 데몬 전멸(launchd 해제 우선·전멸 실측이 격리 하드 게이트) 후
/// cys-trash/factory-reset-<UTC>/ 로 격리 + manifest + 훅·statusLine·스킬 심링크 해제.
/// 진행은 `reset-progress` 이벤트({phase:"step",detail}), 결과는 반환 JSON(restore-progress 관례의
/// invoke-반환 변형 — 장시간 단계가 kill 대기 ~12s 뿐이라 3-phase emit 전부는 과함).
/// 실패는 Err 로 정직 표기(무음 삼킴 금지). 완료 후 앱 상태는 재시작 전까지 반쪽(데몬 없음)이므로
/// UI 는 곧장 종료 안내 모달로 이어야 한다(factory_reset_quit_app).
#[tauri::command]
async fn factory_reset_execute(
    app: AppHandle,
    purge_license: bool,
    purge_local: bool,
) -> Result<Value, String> {
    // ★가드 대칭(CLI 와 동일): pane 셸에서 앱을 띄웠다면 이 프로세스도 surface env 를 상속한다 —
    // 그 경우 리셋이 자기 세션을 끊으므로 거부한다(CLI run_factory_reset 과 같은 근거).
    if launched_inside_surface() {
        return Err(
            "cys surface 안에서 기동된 앱에서는 완전 초기화를 실행할 수 없다 — 앱을 독립 실행하라"
                .into(),
        );
    }
    // ★W-2 결정 A: 부팅 기계(데몬 기동·온보딩·업데이트 반영·조직 복원)가 도는 동안은 거부한다 — 데몬을
    // 건드리기 **전**에. 부팅과 겹친 초기화는 훅 없는 영구 반쪽 상태를 남긴다(BOOT_WORK_IN_FLIGHT 주석).
    // 거부는 '잠시 후 다시' 안내다(아무것도 바꾸지 않았다) · 관문은 fail-open 상한 뒤 반드시 열린다.
    if let Some(why) = boot_gate_refusal() {
        return Err(why);
    }
    tokio::task::spawn_blocking(move || {
        let roots =
            cys::factory_reset::ResetRoots::live().ok_or("홈 디렉토리를 해석할 수 없다")?;
        let plan = cys::factory_reset::build_plan(
            &roots,
            &cys::factory_reset::ResetOptions {
                purge_license,
                purge_local,
                purge_round: false,
            },
        );
        // ★P0-6: 격리 목적지를 못 쓰는 상태면 데몬을 건드리기 전에 거부한다.
        if let Err(e) = &plan.trash_root_ready {
            return Err(format!("격리 폴더를 쓸 수 없어 초기화를 시작하지 않는다: {e}"));
        }
        let mut progress = |phase: &str, detail: &str| {
            let _ = app.emit("reset-progress", json!({"phase": phase, "detail": detail}));
        };
        // ★P0-1: RAII 센티널 — 조기 return·패닉에도 Drop 이 해제한다(잔존 시 데몬 기동 불가).
        let _sentinel = cys::factory_reset::ResetSentinel::arm();
        cys::factory_reset::stop_daemons_and_unregister(&plan, &mut progress).map_err(|e| {
            // ★P0-6: 정지 단계가 이미 남긴 비가역 부수효과를 숨기지 않는다.
            format!("{e}\n{}", cys::factory_reset::stop_side_effects_note())
        })?;
        let rep = cys::factory_reset::execute_quarantine(
            &plan,
            &roots,
            &cys::factory_reset::live_pid_is_cysd,
            &cys::factory_reset::live_any_cysd_running,
            &mut progress,
        )?;
        Ok(json!({
            "ok": rep.ok(),
            "trash_dir": rep.trash_dir.to_string_lossy(),
            "moved": rep.moved.len(),
            "failed": rep.failed.iter().map(|(p, e)| json!({
                "path": p.to_string_lossy(), "error": e,
            })).collect::<Vec<_>>(),
            "kept": rep.kept.iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>(),
            "stripped": rep.stripped,
            "revived_warning": rep.revived_warning,
            "deferred": rep.deferred.iter().map(|(p, e)| json!({
                "path": p.to_string_lossy(), "error": e,
            })).collect::<Vec<_>>(),
            "skipped_absent": rep.skipped_absent,
            "manifest_written": rep.manifest_written,
            "report_path": rep.trash_dir.join("REPORT.txt").to_string_lossy(),
            "interrupted_prior": rep.interrupted_prior.iter()
                .map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>(),
        }))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// 완전 초기화 후 앱 종료 — `app.restart()` 는 single-instance 락 레이스(install_update 주석의
/// 재활성화 경고)가 있어 쓰지 않는다. 정직한 종료 + "다시 실행하면 온보딩" 안내가 계약.
#[tauri::command]
fn factory_reset_quit_app(app: AppHandle) {
    app.exit(0);
}

/// A안(2026-07-11 오너 승인): 교대·설치 게이트가 세는 "지킬 세션" = **role 또는 agent 가 붙은
/// 살아있는 surface**만. 맨 셸 pane(role·agent 모두 없음)은 drain+restore 가 되살리므로 무손실
/// 자동 교대를 막지 않는다 — 종전 '살아있는 pane 전부' 기준은 기본 pane 1개만으로 자동 교대가
/// 영영 보류돼, 사용자가 taskkill 로 데몬을 죽여야 업데이트되던 실사고(2026-07-10 Windows)의 근원.
/// 한계(명시): 맨 pane에서 role 미claim 프로그램을 수동 실행 중이면 그 포그라운드 상태는 교대 시
/// 복원되지 않는다(pane 자체는 복원됨).
fn session_blocks_rotation(s: &Value) -> bool {
    if s["exited"].as_bool().unwrap_or(true) {
        return false;
    }
    let has = |k: &str| s[k].as_str().map(|v| !v.is_empty()).unwrap_or(false);
    has("role") || has("agent")
}

/// 부서 소켓의 살아있는 세션 수 — live_session_count(메인 데몬 전용·기본 소켓 하드코딩)의 부서판.
/// rotate_dept_daemon force 가드용. 판정 규칙은 live_session_count와 동일(session_blocks_rotation)하되
/// 대상만 부서 소켓으로 파라미터화(rpc_on). 조회 실패는 호출부에서 0으로 접어 보수적으로 처리.
async fn dept_live_session_count(sock: &std::path::Path) -> Result<u64, String> {
    let r = rpc_on(sock, "surface.list", json!({})).await?;
    let n = r["surfaces"]
        .as_array()
        .map(|a| a.iter().filter(|s| session_blocks_rotation(s)).count() as u64)
        .unwrap_or(0);
    Ok(n)
}

/// ★(0.14.53 WP12 · P2 · DESIGN-R2 G1.2) rotation pre-probe H. Before any rotation drains, writes the restore marker
/// or stops a working daemon, the on-disk `cysd.exe` and `cys.exe` the next spawn would run (`resolve_sidecar`, the
/// spawner's path rule) must start and print the F3 grammar for this build. Smart App Control can block an unsigned
/// build; then nothing is drained or stopped and the caller gets `Err("new_daemon_blocked:<bin>:<reason>")` - the one
/// machine-readable prefix the UI latch classifies (codex R2-F3). Windows only; elsewhere `Ok(())`.
#[derive(Debug, PartialEq)]
enum BinProbeRun {
    Exited { code: i32, stdout: String },
    SpawnError(String),
    /// killed after the bound and confirmed gone
    Timeout,
    /// termination attempted but not confirmed within the cleanup bound (codex R2-F2)
    TimeoutUnconfirmed,
}

/// First line of a `--version` output (cut at CR or LF) - the same rule as the installer's CYS_FIRSTLINE.
fn binprobe_first_line(out: &str) -> &str {
    out.split(['\r', '\n']).next().unwrap_or("")
}

/// F3: exactly `cysd V (build ID)`, ID = non-empty printable ASCII 0x21-0x7E without `)`.
fn binprobe_cysd_line_ok(line: &str, v: &str) -> bool {
    let Some(rest) = line.strip_prefix(&format!("cysd {v} (build ")) else { return false };
    let Some(id) = rest.strip_suffix(')') else { return false };
    !id.is_empty() && id.bytes().all(|c| (0x21..=0x7e).contains(&c) && c != b')')
}

/// F3: exactly `cys V`.
fn binprobe_cys_line_ok(line: &str, v: &str) -> bool {
    line == format!("cys {v}")
}

/// H's decision for one binary (pure; tested on every OS over scripts/tests/fixtures/binprobe-vectors.json).
fn binprobe_decide(bin: &str, run: &BinProbeRun, v: &str) -> Result<(), String> {
    let reason = match run {
        BinProbeRun::Exited { code: 0, stdout } => {
            let line = binprobe_first_line(stdout);
            let ok = if bin == "cysd" { binprobe_cysd_line_ok(line, v) } else { binprobe_cys_line_ok(line, v) };
            if ok {
                return Ok(());
            }
            "grammar".to_string()
        }
        BinProbeRun::Exited { code, .. } => format!("rc:{code}"),
        BinProbeRun::SpawnError(e) => format!("error:{e}"),
        BinProbeRun::Timeout => "timeout".to_string(),
        BinProbeRun::TimeoutUnconfirmed => "cleanup-unconfirmed".to_string(),
    };
    Err(format!("new_daemon_blocked:{bin}:{reason}"))
}

// The operation seam keeps real handle ownership in binprobe_run and permits deterministic tests of OS errors.
#[derive(Debug, PartialEq)]
enum BinProbeOp { Poll, Kill }

fn binprobe_observe(
    mut op: impl FnMut(BinProbeOp) -> std::io::Result<Option<i32>>,
    limit: std::time::Duration,
    term: std::time::Duration,
) -> BinProbeRun {
    let poll = |op: &mut dyn FnMut(BinProbeOp) -> std::io::Result<Option<i32>>, until| loop {
        match op(BinProbeOp::Poll) {
            Ok(Some(code)) => return Some(Ok(code)),
            Ok(None) if std::time::Instant::now() < until => std::thread::sleep(std::time::Duration::from_millis(50)),
            Ok(None) => return None,
            Err(e) => return Some(Err(e)),
        }
    };
    let failure = match poll(&mut op, std::time::Instant::now() + limit) {
        Some(Ok(code)) => return BinProbeRun::Exited { code, stdout: String::new() },
        Some(Err(e)) => BinProbeRun::SpawnError(format!("wait:{}", e.raw_os_error().unwrap_or(-1))),
        None => BinProbeRun::Timeout,
    };
    // A failed wait does not prove death. A failed kill also does not prove survival: confirm in either case.
    let _ = op(BinProbeOp::Kill);
    match poll(&mut op, std::time::Instant::now() + term) {
        Some(Ok(_)) => failure,
        _ => BinProbeRun::TimeoutUnconfirmed,
    }
}

fn binprobe_read_line(reader: impl std::io::Read) -> std::io::Result<String> {
    binprobe_read_line_limit(reader, 4096)
}

fn binprobe_read_line_limit(reader: impl std::io::Read, limit: u64) -> std::io::Result<String> {
    use std::io::Read;
    // Only the first version line is used. Cap the read even if descendants retain the output handle.
    let mut bytes = Vec::new();
    reader.take(limit + 1).read_to_end(&mut bytes)?;
    if let Some(end) = bytes.iter().position(|b| *b == b'\r' || *b == b'\n') {
        bytes.truncate(end);
    }
    if bytes.len() as u64 > limit {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, format!("probe line exceeds {limit} bytes")));
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn binprobe_read_capture(reader: impl std::io::Read, limit: u64) -> std::io::Result<String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    reader.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "resolver output exceeds capture budget"));
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn binprobe_attach_output(run: BinProbeRun, read: impl FnOnce() -> std::io::Result<String>) -> BinProbeRun {
    match run {
        BinProbeRun::Exited { code: 0, .. } => match read() {
            Ok(stdout) => BinProbeRun::Exited { code: 0, stdout },
            Err(e) => BinProbeRun::SpawnError(format!("output:{e}")),
        },
        other => other,
    }
}

fn binprobe_join_result<T>(result: Result<Result<T, String>, tokio::task::JoinError>) -> Result<T, String> {
    result.map_err(|e| format!("new_daemon_blocked:probe:worker-error:{e}"))?
}

/// Run `<exe> --version` with a bound. stdout goes to a temp file (no pipe, so a grandchild holding it cannot block
/// us - the run_capture_with_timeout_in rule). On expiry the child's own handle is killed and its exit is polled for
/// `term` more; it is never waited on without a bound and never killed by name.
fn binprobe_run(exe: &std::path::Path, limit: std::time::Duration, term: std::time::Duration) -> BinProbeRun {
    let mut command = std::process::Command::new(exe);
    command.arg("--version");
    no_console(&mut command);
    binprobe_command_run(command, false, limit, term)
}

fn binprobe_command_run(mut command: std::process::Command, capture_stderr: bool,
                        limit: std::time::Duration, term: std::time::Duration) -> BinProbeRun {
    use std::sync::atomic::{AtomicU64, Ordering};
    static BINPROBE_SEQ: AtomicU64 = AtomicU64::new(0);
    let out_path = std::env::temp_dir().join(format!(
        "cys-binprobe-{}-{}.out",
        std::process::id(),
        BINPROBE_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let sink = match std::fs::OpenOptions::new().write(true).create_new(true).open(&out_path) {
        Ok(f) => f,
        Err(e) => return BinProbeRun::SpawnError(format!("tempfile:{}", e.raw_os_error().unwrap_or(-1))),
    };
    let stderr = if capture_stderr {
        match sink.try_clone() {
            Ok(file) => std::process::Stdio::from(file),
            Err(e) => { let _ = std::fs::remove_file(&out_path); return BinProbeRun::SpawnError(format!("tempfile:{e}")); }
        }
    } else { std::process::Stdio::null() };
    command.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::from(sink)).stderr(stderr);
    let mut child = match command.spawn() {
        Ok(c) => c,
        Err(e) => {
            let _ = std::fs::remove_file(&out_path);
            return BinProbeRun::SpawnError(e.raw_os_error().map(|c| c.to_string()).unwrap_or_else(|| format!("{:?}", e.kind())));
        }
    };
    let run = binprobe_observe(|op| match op {
        BinProbeOp::Poll => child.try_wait().map(|st| st.map(|st| st.code().unwrap_or(-1))),
        BinProbeOp::Kill => child.kill().map(|()| None),
    }, limit, term);
    // The resolver is a shell that can own an interpreter child. Confirming the
    // shell's exit alone cannot certify that whole tree; refuse without claiming it.
    let run = match (capture_stderr, run) {
        (true, BinProbeRun::Timeout | BinProbeRun::SpawnError(_)) => BinProbeRun::TimeoutUnconfirmed,
        (_, run) => run,
    };
    let run = if capture_stderr {
        match run {
            BinProbeRun::Exited { code, .. } => match std::fs::File::open(&out_path).and_then(|file| binprobe_read_capture(file, 262144)) {
                Ok(stdout) => BinProbeRun::Exited { code, stdout },
                Err(e) => BinProbeRun::SpawnError(format!("output:{e}")),
            },
            other => other,
        }
    } else { binprobe_attach_output(run, || std::fs::File::open(&out_path).and_then(binprobe_read_line)) };
    let _ = std::fs::remove_file(&out_path);
    run
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RotationPair { cysd: std::path::PathBuf, cys: std::path::PathBuf }

fn rotation_absolute_executable(path: std::path::PathBuf) -> Result<std::path::PathBuf, String> {
    let candidate = if path.is_absolute() || path.components().count() != 1 { path }
    else {
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .map(|dir| dir.join(&path)).find(|p| p.is_file())
            .ok_or_else(|| "new_daemon_blocked:pair:path-resolution-failed".to_string())?
    };
    candidate.canonicalize().map_err(|_| "new_daemon_blocked:pair:path-resolution-failed".to_string())
}

fn rotation_shell_script() -> Result<String, String> {
    // Resolve using the shipped selection rule, without a new installed-pack verb.
    let source = include_str!("../../cysjavis-pack/bin/cys-dept");
    let fragment = |begin: &str, end: &str| -> Result<&str, String> {
        source.split_once(begin).and_then(|(_, rest)| rest.split_once(end)).map(|(body, _)| body)
            .ok_or_else(|| "new_daemon_blocked:pair:resolver-fragment-missing".to_string())
    };
    Ok(format!("set -euo pipefail\n{}\n{}\nrotation_require_os app\nrotation_bind_bins\nprintf '\\ncys-rotation-pair\\t%s\\t%s\\n' \"$CYSD\" \"$CYS\"\n",
        fragment("# WP12-ROTATION-PRELUDE-BEGIN", "# WP12-ROTATION-PRELUDE-END")?,
        fragment("# WP12-ROTATION-BIND-BEGIN", "# WP12-ROTATION-BIND-END")?))
}

fn rotation_shell_command() -> Result<std::process::Command, String> {
    let mut cmd = std::process::Command::new("bash");
    inject_runtime_path(&mut cmd);
    cmd.arg("-c").arg(rotation_shell_script()?).arg("cys-rotation-preflight");
    no_console(&mut cmd);
    Ok(cmd)
}

fn rotation_pair_from_output(output: &str) -> Result<RotationPair, String> {
    let record = output.lines().rev().find(|line| line.starts_with("cys-rotation-pair\t"))
        .ok_or_else(|| "new_daemon_blocked:pair:resolver-output".to_string())?;
    let fields: Vec<_> = record.split('\t').collect();
    if fields.len() != 3 || fields[1..].iter().any(|s| s.is_empty() || s.contains(['\r', '\n']) || !std::path::Path::new(s).is_absolute()) {
        return Err("new_daemon_blocked:pair:resolver-output".to_string());
    }
    Ok(RotationPair { cysd: fields[1].into(), cys: fields[2].into() })
}

fn rotation_check_shell(command: std::process::Command) -> Result<RotationPair, String> {
    let run = binprobe_command_run(command, true, std::time::Duration::from_secs(10), std::time::Duration::from_secs(5));
    match &run {
        BinProbeRun::Exited { code: 0, stdout } => rotation_pair_from_output(stdout),
        BinProbeRun::Exited { stdout, .. } if stdout.lines().any(|line| line.starts_with("new_daemon_blocked:")) =>
            Err(stdout.lines().rev().find(|line| line.starts_with("new_daemon_blocked:")).unwrap().to_string()),
        _ => {
            binprobe_decide("probe", &run, env!("CARGO_PKG_VERSION"))?;
            Err("new_daemon_blocked:pair:resolver-output".to_string())
        }
    }
}

fn probe_rotation_pair(pair: &RotationPair, version: &str) -> Result<(), String> {
    for (bin, exe) in [("cysd", &pair.cysd), ("cys", &pair.cys)] {
        let run = binprobe_run(exe, std::time::Duration::from_secs(10), std::time::Duration::from_secs(5));
        binprobe_decide(bin, &run, version)?;
    }
    Ok(())
}

fn prepare_native_rotation_binaries_blocking() -> Result<Option<RotationPair>, String> {
    if !cfg!(windows) { return Ok(None); }
    let pair = RotationPair {
        cysd: rotation_absolute_executable(resolve_sidecar("cysd.exe"))?,
        cys: rotation_absolute_executable(resolve_sidecar("cys.exe"))?,
    };
    probe_rotation_pair(&pair, env!("CARGO_PKG_VERSION"))?;
    Ok(Some(pair))
}

fn prepare_department_rotation_pair(command: std::process::Command, version: &str) -> Result<RotationPair, String> {
    let pair = rotation_check_shell(command)?;
    // Different installations are allowed: probe the selected files, not siblings.
    probe_rotation_pair(&pair, version)?;
    Ok(pair)
}

fn prepare_department_rotation_binaries_blocking() -> Result<Option<RotationPair>, String> {
    if !cfg!(windows) { return Ok(None); }
    prepare_department_rotation_pair(rotation_shell_command()?, env!("CARGO_PKG_VERSION")).map(Some)
}

async fn prepare_native_rotation_binaries() -> Result<Option<RotationPair>, String> {
    binprobe_join_result(tokio::task::spawn_blocking(prepare_native_rotation_binaries_blocking).await)
}

async fn prepare_department_rotation_binaries() -> Result<Option<RotationPair>, String> {
    binprobe_join_result(tokio::task::spawn_blocking(prepare_department_rotation_binaries_blocking).await)
}

fn probe_rotation_targets(include_main: bool, include_departments: bool) -> Result<(), String> {
    if include_main { prepare_native_rotation_binaries_blocking()?; }
    if include_departments { prepare_department_rotation_binaries_blocking()?; }
    Ok(())
}

/// Manual preflight checks only the routes the UI is about to rotate.
#[tauri::command]
async fn probe_rotation_binaries(include_main: Option<bool>, include_departments: Option<bool>) -> Result<(), String> {
    binprobe_join_result(tokio::task::spawn_blocking(move ||
        probe_rotation_targets(include_main.unwrap_or(true), include_departments.unwrap_or(true))).await)
}

/// Windows rotation uses the native path just probed. Normal boot is unchanged.
fn spawn_rotation_cysd(program: &std::path::Path) -> Result<(), String> {
    let mut command = std::process::Command::new(program);
    command.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    no_console(&mut command);
    command.spawn().map_err(|e| format!("failed to start checked cysd: {e}"))?;
    Ok(())
}

/// Preserve script refusals byte-for-byte, including the one machine-readable
/// prefix consumed by the UI. Ordinary script failures remain ordinary errors.
fn rotation_script_output(out: std::process::Output) -> Result<std::process::Output, String> {
    if out.status.success() {
        Ok(out)
    } else {
        Err(String::from_utf8_lossy(&out.stderr).into_owned())
    }
}

/// 부서 데몬 버전 스큐 세대교체(재기동) — 메인 rotate_daemon의 부서판. `cys-dept rotate <name>`에 일임한다:
/// 데몬 프로세스만 정지→새 on-disk cysd로 재기동하고 **레지스트리·phoenix 묘비·CEO는 건드리지 않는다**
/// (down=폐기와 결정적 차이 — CSO 단일소유 부서 생성/폐기 권한 불침범·rotate=순수 재기동). force 가드는
/// rotate_daemon 동형이되 대상이 부서 소켓이라 세션 카운트를 dept_live_session_count(부서소켓 surface.list)로
/// 산출한다(live_session_count는 메인 전용이라 재사용 불가). 반환=새 데몬 identify(+rotate_log) — UI 스큐 해소 판정.
#[tauri::command]
async fn rotate_dept_daemon(app: AppHandle, name: String, force: bool, skip_drain: bool) -> Result<Value, String> {
    let sock = dept_socket_path(&name);
    // 세션 가드(rotate_daemon 동형). ★F1(리뷰): force=false는 카운트 실패를 0으로 접지 않고
    // Err("live_sessions:unknown")로 보류한다 — 세션 보유 부서를 무확인 교대할 위험 차단(UI가 held 분류·다음
    // tick 재시도). Ok(0)만 진행. force=true(사용자 확인 완료)는 카운트 건너뜀.
    if !force {
        match dept_live_session_count(&sock).await {
            Ok(0) => {}
            Ok(n) => return Err(format!("live_sessions:{n}")),
            Err(_) => return Err("live_sessions:unknown".to_string()),
        }
    }
    // ★(0.14.53 WP12 · P2 · DESIGN-R2 G1.2) the new on-disk pair must start before anything is drained or stopped.
    //   Blocked = Err("new_daemon_blocked:…"); the department daemon and its sessions stay untouched.
    let pair = prepare_department_rotation_binaries().await?;
    let restore_cys = pair.as_ref().map(|p| p.cys.clone()).unwrap_or_else(|| resolve_sidecar("cys"));
    // drain(best-effort): 교대 전 부서 노드에 저장 신호. 부서 소켓 대상(CYS_SOCKET)으로 cys drain 실행
    // (메인 rotate_daemon의 drain 동형·spawn_blocking 패턴 일치). cys drain 자체 watchdog로 hang 시에도 종료.
    // ★skip_drain: verified 재시작은 사전 `cys drain --verify`로 저장 확인됨 → 이중 drain 생략(회귀 0=false).
    if !skip_drain {
        let dsock = sock.to_string_lossy().into_owned();
        let cys = restore_cys.clone();
        let _ = tokio::task::spawn_blocking(move || {
            let mut cmd = std::process::Command::new(cys);
            cmd.env(cys::ENV_SOCKET, &dsock);
            cmd.arg("drain");
            no_console(&mut cmd);
            cmd.status()
        })
        .await;
    }
    // cys-dept rotate <name> — 프로세스 정지→새 바이너리 재기동(reg_upsert 메타보존·묘비 불변).
    // launch_dept_daemon의 bash+inject_runtime_path+no_console+spawn_blocking 패턴 동형.
    let tool = dept_tool();
    let n = name.clone();
    let out = tokio::task::spawn_blocking(move || {
        let mut cmd = gui_lifecycle_command("bash"); // 0.15.3: runtime PATH + seat identity scrub
        cmd.arg(&tool).arg("rotate").arg(&n);
        if let Some(pair) = pair {
            cmd.arg("--rotation-pair").arg(&pair.cysd).arg(&pair.cys);
        }
        no_console(&mut cmd);
        cmd.output()
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    let out = rotation_script_output(out)?;
    // 이벤트 포워더 재확립 + 새 데몬 identify(버전 확인·UI 스큐 해소 판정). launch_dept_daemon 반환 동형.
    spawn_event_forwarder(app.clone(), sock.clone());
    let mut info = rpc_on(&sock, "system.identify", json!({"caller": "ui"})).await?;
    if let Some(obj) = info.as_object_mut() {
        obj.insert("socket".into(), json!(sock.to_string_lossy()));
        obj.insert("socket_slug".into(), json!(sock_slug(&sock)));
        // rotate verb의 "rotated <name>: vX→vY" 확정 줄(검증 게이트) 전달 — 사람 로그·성공 판정 보조.
        if let Some(l) = String::from_utf8_lossy(&out.stdout)
            .lines()
            .rev()
            .find(|l| l.starts_with("rotated "))
        {
            obj.insert("rotate_log".into(), json!(l));
        }
    }
    // (T3) rotate는 graceful_kill로 노드 PTY를 동반 종료하고 새 데몬은 surface 0개로 뜬다. 콜드부트
    // auto-restore가 돌지만 실패할 수 있어(2026-07-12 dept-4 실사고: 콜드부트 복원 FAILED·미가시)
    // 사이드카 restore로 명시 복원한다(방금 rotate로 데몬은 살아있음·run_restore 멱등이라 이미 되살렸으면 no-op).
    // restore_ok를 반환 info에 실어 UI(manualRotateSkewed)가 복원 실패를 삼키지 않게 한다(dept-4 계열 가시화).
    let restore_ok = run_sidecar_restore_using(Some(sock.clone()), restore_cys).await;
    if let Some(obj) = info.as_object_mut() {
        obj.insert("restore_ok".into(), json!(restore_ok));
    }
    Ok(info)
}

/// 업데이트 체크·설치 공용 updater 핸들. CYS_UPDATE_MANIFEST_URL(테스트 전용 env)이 있으면 그
/// 엔드포인트로 오버라이드한다 — 패치 채널 E2E 실기기 검증용(Finder 런칭엔 env가 없어 프로덕션
/// 경로는 tauri.conf 기본 엔드포인트 그대로). ★서명 검증 불변: 설치는 baked pubkey로 .sig를
/// 검증하므로 엔드포인트 교체가 위조 패키지 설치를 허용하지 않는다.
fn build_updater(app: &AppHandle) -> Result<tauri_plugin_updater::Updater, String> {
    if let Some(u) = cys::env_compat("CYS_UPDATE_MANIFEST_URL") {
        let url: tauri::Url = u
            .parse()
            .map_err(|e| format!("CYS_UPDATE_MANIFEST_URL 파싱 실패: {e}"))?;
        return app
            .updater_builder()
            .endpoints(vec![url])
            .map_err(|e| e.to_string())?
            .build()
            .map_err(|e| e.to_string());
    }
    app.updater().map_err(|e| e.to_string())
}

/// 테스트 전용(패치 채널 E2E — 오너 2026-07-15): CYS_AUTOTEST_PATCH_INSTALL=1 env로 기동된
/// 경우에만 true — UI가 기동 직후 패치 설치를 무클릭 자동 발화한다(Finder 런칭엔 env 부재 →
/// 프로덕션 무영향).
#[tauri::command]
fn autotest_patch_install() -> bool {
    cys::env_compat("CYS_AUTOTEST_PATCH_INSTALL").as_deref() == Some("1")
}

/// 업데이트 확인: 새 버전이 있으면 (version, notes)를 반환, 없으면 null.
#[tauri::command]
async fn check_update(app: AppHandle) -> Result<Option<Value>, String> {
    let updater = build_updater(&app)?;
    match updater.check().await.map_err(|e| e.to_string())? {
        Some(update) => Ok(Some(json!({
            "version": update.version,
            "current": update.current_version,
            "notes": update.body,
        }))),
        None => Ok(None),
    }
}

/// 기본 원격 pack-manifest.json URL — tauri.conf updater endpoint(latest.json)와 같은
/// release 'latest' 자산에 동봉된다(release.yml이 함께 업로드, DESIGN §5 파일맵).
fn default_pack_manifest_url() -> String {
    // Phase 2 릴리스 통합(2026-07-03): 배포 원본 = 공개 소스 repo. 구 repo는 전환기 미러.
    "https://github.com/idoforgod/cys-terminal/releases/latest/download/pack-manifest.json"
        .to_string()
}

/// 무중단 팩 업데이트 가용성 확인(DESIGN §7-④ 3축 게이트) — 원격 pack-manifest.json만 경량
/// 페치(curl)해 디스크 `.pack-version`·`.pack-state.json` 및 실행 바이너리 버전과 비교한다.
/// ★pack.tar.gz·서명은 받지 않는다(폴링 비용 최소화) — 실제 다운로드·서명검증·원자적 반영·reinject는
/// install_pack_update(사이드카 cys pack-update)가 전담한다(불가침).
/// 반환(★U9 · 0.14.41 계약 확장 — 종전 3상태의 Ok(None)을 **타입 있는 status** 로 쪼갰다):
///   - Ok({status, pack_version, disk_version, min_binary_version, manifest_url, binary_too_old, reason?, detail?})
///       status = available | none | binary-too-old | channel-refused | manifest-unreadable | disk-unknown
///       · available      확인된 새 팩 · 무중단 가능(install_pack_update 경로)
///       · none           원격을 받아·해석해 비교했고 디스크보다 새것이 아님 = **유일한 '팩 최신'**
///       · binary-too-old min_binary_version > 실행 바이너리 = 무중단 거부, 본체 업데이트 안내
///       · channel-refused pro 설치에 공개(free) 번들 — CLI 가 [pack-channel-refused] 로 거부할 것
///       · manifest-unreadable 받았으나 해석 불가(필수 필드 부재·HTML 응답 등) — 설치 안 함(보안 경계
///                        불변)이되 **'최신'이라 말하지 않는다**. ★의도적 계약 변경: 종전 Ok(None)
///                        (codex R2 #1 "재시도해도 동일 = 확정 거부")은 '거부'로서는 옳았으나 UI 가 그것을
///                        '확인된 새 팩 없음'으로 읽어 "최신 버전입니다"를 띄웠다(U9 R4).
///       · disk-unknown   디스크 팩 상태 불명(reason: pack-version-missing | pack-version-unreadable |
///                        pack-state-corrupt | pack-state-mismatch) — CLI 는 no-op 또는 typed 거부.
///   - Err(..) → ★일시 fetch 장애(spawn/join·curl 실행·HTTP 비정상)만. UI 는 실패로 기록하고 직전 검증
///               상태를 '직전 확인 기준'으로만 보존한다('최신' 단정 금지).
/// 판정 순서는 CLI(cys.rs pack_update_from_dir)와 같다 — classify_pack_check 주석·파리티 테스트 참조.
#[tauri::command]
async fn check_pack_update(manifest_url: Option<String>) -> Result<Value, String> {
    let url = manifest_url.unwrap_or_else(default_pack_manifest_url);
    // 경량 페치: manifest JSON만 stdout으로. blocking 풀에서 실행(install_pack_update curl 패턴 동형).
    let fetch_url = url.clone();
    // ★transient 실패(spawn/join·curl 실행·HTTP 비정상)는 Err로 돌린다 — UI 가 '실패'로 기록.
    //   none 으로 접으면 '확인된 no-update'와 구분 불가 → 일시 장애에 '최신' 오표시(codex R2 #1).
    let joined = tokio::task::spawn_blocking(move || {
        let mut cmd = std::process::Command::new("curl");
        cmd.args(["-fsSL", &fetch_url]);
        // startup + 6시간 폴링마다 실행 — GUI(무콘솔)가 콘솔 자식(curl)을 그냥 스폰하면
        // Win11(기본터미널=WT)에서 검은 창이 깜빡인다. 첫 실행 flash의 단일 최우선 원인.
        no_console(&mut cmd);
        cmd.output()
    })
    .await;
    let out = match joined {
        Ok(Ok(out)) if out.status.success() => out,
        Ok(Ok(out)) => return Err(format!("pack-manifest HTTP 실패(code {:?})", out.status.code())),
        Ok(Err(e)) => return Err(format!("curl 실행 실패: {e}")),
        Err(e) => return Err(format!("curl join 실패: {e}")),
    };
    // 디스크 판독은 **읽기만** 한다(.pack-version · .pack-state.json) — 쓰기·자가치유는 CLI/부트 몫.
    let dir = cys::pack::pack_dir();
    let disk = std::fs::read_to_string(dir.join(".pack-version"));
    let state = cys::pack::read_pack_state(&dir);
    Ok(classify_pack_check(&out.stdout, disk, state, env!("CARGO_PKG_VERSION")).to_json(&url))
}

/// check_pack_update 의 판정 결과(fetch 이후 · 순수 · 단위테스트 대상).
#[derive(Debug, Clone, PartialEq)]
enum PackCheck {
    Available { version: String, disk: String, min_binary: String },
    None { version: String, disk: String },
    BinaryTooOld { version: String, disk: String, min_binary: String },
    ChannelRefused { version: String, disk: String },
    ManifestUnreadable { detail: String },
    DiskUnknown { reason: &'static str, detail: String, version: String },
}

impl PackCheck {
    fn to_json(&self, manifest_url: &str) -> Value {
        match self {
            PackCheck::Available { version, disk, min_binary } => json!({
                "status": "available", "pack_version": version, "disk_version": disk,
                "min_binary_version": min_binary, "manifest_url": manifest_url, "binary_too_old": false,
            }),
            PackCheck::None { version, disk } => json!({
                "status": "none", "pack_version": version, "disk_version": disk,
                "manifest_url": manifest_url,
            }),
            PackCheck::BinaryTooOld { version, disk, min_binary } => json!({
                "status": "binary-too-old", "pack_version": version, "disk_version": disk,
                "min_binary_version": min_binary, "manifest_url": manifest_url, "binary_too_old": true,
            }),
            PackCheck::ChannelRefused { version, disk } => json!({
                "status": "channel-refused", "pack_version": version, "disk_version": disk,
                "manifest_url": manifest_url, "reason": "pack-channel-refused",
            }),
            PackCheck::ManifestUnreadable { detail } => json!({
                "status": "manifest-unreadable", "detail": detail, "manifest_url": manifest_url,
            }),
            PackCheck::DiskUnknown { reason, detail, version } => json!({
                "status": "disk-unknown", "reason": reason, "detail": detail,
                "pack_version": version, "manifest_url": manifest_url,
            }),
        }
    }
}

/// 진단 문구 상한 — 원격 본문(HTML 등)이 그대로 창에 쏟아지지 않게 글자 수로 자른다(char 경계 안전).
fn clip_detail(s: &str, max_chars: usize) -> String {
    let mut out: String = s.chars().take(max_chars).collect();
    if s.chars().count() > max_chars {
        out.push('…');
    }
    out
}

/// check_pack_update 판정(순수). ★설치 경계(반영 순서)는 CLI `pack_update_from_dir`(cys.rs)와
/// 같다 — CLI 코드는 옮기지 않고(③ 자가치유 경로 리팩터 금지 · 반박 D2) lib 공개 부품
/// (read_pack_state·remote_is_newer_tuple·parse_semver)과 기존 pack_binary_too_old 로 같은
/// 순서를 밟는다:
///   ① 매니페스트 해석(PackManifest serde · fail-closed)      실패 → manifest-unreadable
///   ② .pack-state.json: 손상 → disk-unknown(pack-state-corrupt) · base≠.pack-version → (pack-state-mismatch)
///   ③ (표시 정직화 · GUI 전용) .pack-version 부재/해석 불가 → disk-unknown · remote pack_version 해석
///      불가 → manifest-unreadable. CLI 는 여기서 UpToDate(no-op)로 끝나므로 '설치 안 함'은 같고,
///      GUI 만 그것을 '최신'이라 부르지 않는다(U9 R4 · 반박 D3).
///   ④ (base semver, pro_revision) 튜플 strictly-newer 아님 → none
///   ⑤ 채널 전이: 디스크 pro ∧ 번들 free ∧ **공개 base 가 디스크 base 보다 strictly-newer** →
///      channel-refused(★GUI 전용 재배치 — 리뷰1 F1). CLI 는 버전을 보지 않고 항상 거부하지만
///      (③ 자가치유 리팩터 금지로 그 순서는 그대로 둔다 — 설치 경계 무변경, 눌러도 CLI 가 거부하는
///      점은 같다), GUI 의 '표시'만 여기로 옮긴다: 공개 팩이 디스크(pro) 보다 새것이 아니면 ④에서
///      이미 none 으로 끝나므로 pro 사용자에게 "업데이트가 있다"는 거짓 경보(오너 재현 증상)가 사라진다.
///   ⑥ min_binary_version > 실행 바이너리 → binary-too-old
///   ⑦ available
fn classify_pack_check(
    manifest_bytes: &[u8],
    disk: std::io::Result<String>,
    state: cys::pack::PackStateRead,
    running: &str,
) -> PackCheck {
    let manifest: cys::packsig::PackManifest = match serde_json::from_slice(manifest_bytes) {
        Ok(m) => m,
        Err(e) => {
            return PackCheck::ManifestUnreadable { detail: clip_detail(&e.to_string(), 160) };
        }
    };
    let (disk_version, disk_err) = match disk {
        Ok(s) => (s.trim().to_string(), None),
        Err(e) => (String::new(), Some(e.kind())),
    };
    let (disk_channel, disk_rev) = match state {
        cys::pack::PackStateRead::Absent => ("free".to_string(), 0u32),
        cys::pack::PackStateRead::Corrupt(e) => {
            return PackCheck::DiskUnknown {
                reason: "pack-state-corrupt",
                detail: clip_detail(&e, 160),
                version: manifest.pack_version,
            };
        }
        cys::pack::PackStateRead::Valid(st) => {
            if st.base_version != disk_version {
                return PackCheck::DiskUnknown {
                    reason: "pack-state-mismatch",
                    detail: clip_detail(
                        &format!("state.base {:?} ≠ .pack-version {:?}", st.base_version, disk_version),
                        160,
                    ),
                    version: manifest.pack_version,
                };
            }
            (st.channel, st.pro_revision)
        }
    };
    if cys::pack::parse_semver(&disk_version).is_none() {
        let reason = match disk_err {
            Some(std::io::ErrorKind::NotFound) => "pack-version-missing",
            _ => "pack-version-unreadable",
        };
        let detail = match disk_err {
            Some(k) if k != std::io::ErrorKind::NotFound => format!("{k:?}"),
            Some(_) => String::new(),
            None => clip_detail(&format!("{disk_version:?}"), 60),
        };
        return PackCheck::DiskUnknown { reason, detail, version: manifest.pack_version };
    }
    if cys::pack::parse_semver(&manifest.pack_version).is_none() {
        return PackCheck::ManifestUnreadable {
            detail: clip_detail(&format!("pack_version 해석 불가: {:?}", manifest.pack_version), 160),
        };
    }
    if !cys::pack::remote_is_newer_tuple(
        (&manifest.pack_version, manifest.pro_revision),
        (&disk_version, disk_rev),
    ) {
        // 공개 base 가 디스크(pro) base 보다 새것이 아니면 채널이 갈려도 '표시할 업데이트' 자체가
        // 없다(리뷰1 F1) — pro 사용자에게 거짓 경보를 만들지 않는다. 설치 경계는 원래 여기서도
        // none(설치 버튼 없음)이었으므로 행동은 무변경.
        return PackCheck::None { version: manifest.pack_version, disk: disk_version };
    }
    if disk_channel == "pro" && manifest.channel == "free" {
        return PackCheck::ChannelRefused { version: manifest.pack_version, disk: disk_version };
    }
    if pack_binary_too_old(&manifest.min_binary_version, running) {
        return PackCheck::BinaryTooOld {
            version: manifest.pack_version,
            disk: disk_version,
            min_binary: manifest.min_binary_version,
        };
    }
    PackCheck::Available {
        version: manifest.pack_version,
        disk: disk_version,
        min_binary: manifest.min_binary_version,
    }
}

/// 무중단 호환 게이트(DESIGN §7-④ 축2) 순수 판정 — min_binary_version > 실행 바이너리면 true(무중단
/// 거부=바이너리 경로). 빈 값=제약 없음(false), 어느 쪽이든 파싱 실패=거부(true, 보수적).
/// cys.rs version_gates의 호환 게이트와 동일 의미 — 단위테스트 대상.
fn pack_binary_too_old(min_binary: &str, running: &str) -> bool {
    let min = min_binary.trim();
    if min.is_empty() {
        return false;
    }
    match (cys::pack::parse_semver(min), cys::pack::parse_semver(running)) {
        (Some(m), Some(r)) => m > r,
        _ => true,
    }
}

/// 데몬 핸드오프 정책(오너 결정): 살아있는 세션 0개면 데몬 종료까지 자동,
/// 있으면 거부하고 세션 수를 알려 UI가 확인을 받게 한다(force=true면 강행).
/// 반환: 종료된 세션 수.
#[tauri::command]
async fn live_session_count() -> Result<u64, String> {
    let r = rpc("surface.list", json!({})).await?;
    let n = r["surfaces"]
        .as_array()
        .map(|a| a.iter().filter(|s| session_blocks_rotation(s)).count() as u64)
        .unwrap_or(0);
    Ok(n)
}

/// ★A1 (0.14.52 update repair, design rev9 section 0): the session guard of `install_update`. With `force` true the
/// count is not asked at all: its only use was `sessions > 0 && !force`, so with force true the value was discarded,
/// and on a hung daemon that rpc (pooled, no deadline) stopped the whole update. With `force` false the behaviour is
/// the base behaviour byte for byte: a live session refuses with `live_sessions:N`, a failed count folds to 0, and a
/// hung daemon still blocks here (bounding it would change the force:false contract; not approved, backlog).
async fn update_session_guard<F, Fut>(force: bool, count: F) -> Result<(), String>
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = Result<u64, String>>,
{
    if force {
        return Ok(());
    }
    let sessions = count().await.unwrap_or(0);
    if sessions > 0 {
        return Err(format!("live_sessions:{sessions}"));
    }
    Ok(())
}

// ★(0.15.0 · 「스스로 해결」 M16 · 설계 §4-16 · C12 12.8) 업데이트 직전 앱 안쪽(동봉 런타임) 수정 보관 — 아래 두 업데이트 처리부가 부른다.
mod bundle_edits;

/// ★(0.15.0 · M16 · RULINGS AG3) 지난 업데이트의 앱 안쪽 수정 보관 알림 pull — 윈도우 확인 실행 경로는 설치기를 띄우고 곧바로 닫혀 그 자리에서
/// 알릴 수 없어 보관소 안(`bundle-edits/.notices/`)에 기록만 남긴다. UI 가 `update-error` 리스너를 붙인 **뒤** 한 번 부르고 각 항목을 기존 토스트로
/// 보인다. 넘겨준 기록은 그 순간 '보인 것'으로 이름이 바뀐다(다시 오지 않는다 · 지우지 않는다). 판독 실패는 빈 목록 — 부팅에 영향 없음.
#[tauri::command]
async fn bundle_edits_pending_notices() -> Vec<Value> {
    tokio::task::spawn_blocking(bundle_edits::take_pending_notices_for_ui).await.unwrap_or_default()
}

/// 업데이트 다운로드·설치 후 데몬 핸드오프 + 재시작.
/// force=false: 살아있는 세션이 있으면 설치 전에 거부(UI가 확인 후 force=true로 재호출).
/// ★재배선(오너 2026-07-15): 본체 패치(인앱) 설치 경로 재활성화 — UI promptBinaryPatch가 호출한다
///   (구 T5 홈페이지 전용 정책의 실험적 개정 · 실기기 검증 대상). 아래 app.restart() 레이스 경고 참조.
#[tauri::command]
async fn install_update(app: AppHandle, force: bool) -> Result<(), String> {
    // 1) 세션 가드 (오너 정책: 없으면 자동·있으면 확인) — ★A1: force=true 면 묻지 않는다(update_session_guard).
    update_session_guard(force, live_session_count).await?;
    // 2) 업데이트 받아 설치 (.app 번들 교체 — 새 cysd/cys 동봉)
    let updater = build_updater(&app)?;
    let update = updater
        .check()
        .await
        .map_err(|e| e.to_string())?
        .ok_or("no update available")?;
    let _ = app.emit("update-progress", json!({"phase": "download"}));
    // ★(0.14.43 · J2) 설치 직전 시도 기록. 윈도우에서 `download_and_install` 은 설치기를 띄운 뒤 반환값을 버리고 프로세스를
    //   끝내므로(tauri-plugin-updater 2.10.1) 설치기가 차단돼도(스마트 앱 컨트롤 등) 이 아래 코드는 실행되지 않는다 —
    //   다시 뜬 앱의 `update_attempt_report` 가 이 기록으로 '설치되지 않았다'를 한 번 알린다. 최선 노력이다: 쓰기 실패는
    //   무시하고 설치를 계속한다(이 기록이 업데이트를 막아서는 안 된다). `CYS_UPDATE_VERIFY=0` 이면 쓰지 않는다.
    let attempt_path = update_attempt_path();
    let verify_on = update_verify_from_env(cys::env_compat("CYS_UPDATE_VERIFY").as_deref());
    if verify_on {
        let _ = write_update_attempt_at(
            &attempt_path,
            env!("CARGO_PKG_VERSION"),
            &update.version,
            unix_now_secs(),
        );
    }
    // ★(0.14.43 · WU) 윈도우: 설치기를 띄운 **결과를 본다**. 플러그인의 설치는 `ShellExecuteW` 반환값을 보지 않고 곧바로 프로세스를 끝내므로 앱 제어 정책
    //   (스마트 앱 컨트롤 등)이 서명 없는 설치 파일을 막으면 앱이 말없이 꺼지고 구버전이 남았다. 아래 분기는 같은 임시 경로·같은 인자·같은 호출로 설치기를
    //   띄우되, 막혔으면(반환값 32 이하) 앱을 닫지 않고 오류(`installer_launch_failed:<코드>:<반환값>`)를 돌려주고 시도 기록을 지운다(설치기가 뜨지 않았으니
    //   재시작 뒤 알림이 필요 없다). 성공하면 종전과 같이 곧바로 종료한다 — 그때 시도 기록은 남는다(기준 시각만 설치기가 뜬 직후로 다시 쓴다 · 설치기가 뜬 뒤의 실패는 재시작 뒤 판정이 맡는다).
    //   `CYS_UPDATE_CHECKED_LAUNCH=0` 이면 이 분기를 건너뛰고 종전 경로(바로 아래)를 그대로 쓴다. 맥·리눅스는 이 분기가 컴파일되지 않는다.
    #[cfg(windows)]
    if update_checked_launch_from_env(cys::env_compat("CYS_UPDATE_CHECKED_LAUNCH").as_deref()) {
        return install_update_checked_windows(&app, &update, &attempt_path, verify_on).await;
    }
    // ★(0.15.0 · M16 · 설계 §4-16 · C12 12.8) 맥은 내려받기와 설치가 아래 한 호출이므로 그 호출 **앞**에서, 앱 안쪽(동봉 런타임)의 바뀐 파일을
    //   `~/.cys/local/bundle-edits/` 로 복사해 둔다. 막지 않는다 — 결과가 무엇이든 다음 줄로 그대로 간다(실패는 한국어 알림 1건).
    //   윈도우에서 이 줄은 확인 실행을 끈 경로에서만 닿는데, 그 경로는 설계대로 덮지 않는다(`bundle_edits::site_applies`).
    //   프로세스를 띄우지도 멈추지도 않는다(RULINGS X4 — 감지는 Rust 안에서만).
    bundle_edits::capture_before_install(&app, &update.version, bundle_edits::Site::SingleCall).await;
    if let Err(e) = update
        .download_and_install(
            |chunk, total| {
                let _ = app.emit(
                    "update-progress",
                    json!({"phase": "download", "chunk": chunk, "total": total}),
                );
            },
            || {},
        )
        .await
    {
        // 다운로드·서명 검증 실패 등 — 설치기가 뜨지 않았다(오류는 아래로 돌려줘 화면에 이미 뜬다). 기록을 지운다.
        // Ok 면 그대로 둔다: 재시작(맥·리눅스) 또는 설치기 종료(윈도우) 뒤 다시 뜬 앱이 판정한다.
        if verify_on {
            clear_update_attempt_at(&attempt_path);
        }
        return Err(e.to_string());
    }
    // 2-b) ★설치 후 검증(ATOMIC-1 계약 ④의 대체 집행 · 2026-08-01 실사고).
    //   교체를 수행한 주체는 tauri-plugin-updater 이고 우리는 그 내부를 못 고친다. 실측된 결함:
    //   ⓐ `rename(현재 .app → TempDir)` 후 최종 rename 이 실패해도 **되돌리는 코드가 없다**
    //      (백업이 TempDir 이라 프로세스 종료와 함께 증발 → 앱 영구 소실),
    //   ⓑ 권한상승 폴백은 `rm -rf '<app>' && mv …` 로 **삭제가 먼저**다(이동 실패 = 앱 전소),
    //   ⓒ 교체 후 하는 일이 `touch` 뿐 — **검증이 0건**이다.
    //   우리가 덮을 수 있는 건 ⓒ다. 여기서 완본이 아니면 **재시작하지 않고 큰 소리로 실패**한다:
    //   깨진 번들로 재시작하면 다음 기동은 Gatekeeper 가 막아 사용자는 원인 없는 "손상되었기 때문에
    //   열 수 없습니다"만 보게 된다(무증상 성공 금지). 구 프로세스는 계속 살아 있으므로 사용자는
    //   최소한 안내를 읽고 재설치할 수 있다.
    #[cfg(target_os = "macos")]
    if let Some(msg) = bundle_integrity_guidance() {
        eprintln!("[cys-app] 업데이트 설치 후 검증 실패 — 재시작을 중단합니다\n{msg}");
        let _ = app.emit("bundle-damaged", msg.clone());
        return Err(msg);
    }
    // 3) 데몬 핸드오프: 구 데몬을 정상 종료(SIGTERM — scoped 정리·소켓 제거)해야
    //    재시작 후 새 번들의 cysd가 뜬다. 종료 안 하면 구 데몬이 계속 세션을 들고 돈다.
    // drain(best-effort): 재시작 전 살아있는 노드에 저장 신호 + 유예를 준다. 노드 LLM 협조 의존이라
    // 무손실 보장은 아니며(마지막 미저장분은 손실 가능), 주 복원 경로는 재시작 후 resume이다.
    // spawn_blocking으로 tokio 워커 점유를 막는다(파일 내 launch_dept_daemon 패턴과 일치). cys drain은
    // 자체 watchdog(12s)로 hang 시에도 종료되므로 별도 timeout 없이 await해도 업데이트가 멈추지 않는다.
    let _ = app.emit("update-progress", json!({"phase": "drain"}));
    let _ = tokio::task::spawn_blocking(|| {
        // ★W3(2026-08-29): drain 은 살아있는 데몬에 저장 신호를 주는 협조 경로다 — 소켓이
        //   이미 죽어 있으면 실패(best-effort)가 정답이지, 그 순간의 $INSTDIR 바이트(설치
        //   중이면 반쯤 추출된 cysd)를 autostart 로 되살리는 트리거가 아니다(봉인 조립점 경유).
        sealed_sidecar_cys(&["drain"]).status()
    })
    .await;
    let _ = app.emit("update-progress", json!({"phase": "handoff"}));
    // 재시작 후 자동복귀 예약 — 새 cys-app setup이 이 마커를 보고 cys restore로 노드를 resume 재런칭한다.
    let _ = std::fs::write(pending_restore_path(), "");
    stop_running_daemon().await;
    // 4) 앱 재시작 — setup의 ensure_daemon이 새 cysd를 자동 기동, maybe_restore_after_update가 노드 복원
    // ★재활성화 경고(현재 이 경로는 휴면 — 본체 업데이트는 홈페이지 전용 T5): single-instance 플러그인이
    // 등록돼 있어 restart()의 신 프로세스가 구 프로세스의 인스턴스 락과 레이스할 수 있다(신 인스턴스가
    // 죽어가는 구 인스턴스로 포워딩 후 종료 → 앱 미복귀). 이 경로를 되살릴 때 반드시 실기기 검증하라.
    app.restart();
}

/// ★(0.14.43 · WU) 윈도우 인앱 업데이트 — 설치기를 띄우고 **그 결과를 본다**(`install_update` 의 윈도우 분기 · `CYS_UPDATE_CHECKED_LAUNCH` 기본 켬).
///
/// 종전(업데이터 플러그인 2.10.1 의 `download_and_install`)은 `ShellExecuteW` 반환값을 버리고 곧바로 `std::process::exit(0)` 해서, 앱 제어 정책이 설치 파일
/// 실행을 막으면(오류 4551 · 반환값 5) 앱이 말없이 꺼지고 구버전이 남았다. 이 함수는 **같은 일**을 한다 — 받기·서명 검증(플러그인의 `download`) → 같은
/// 임시 경로·파일명에 쓰기 → 같은 인자 문자열 → 같은 `ShellExecuteW` 호출 → 성공하면 같은 시점에 종료 — 다만 **실행 실패(반환값 32 이하)를 보면 앱을 닫지
/// 않고** 임시 설치 파일과 시도 기록을 지운 뒤 `Err("installer_launch_failed:<코드>:<반환값>")` 을 돌려준다. 플러그인과의 대조표(`파일:줄`)는
/// `_evidence/impl-0.14.43-20261003/WU/WORKLOG.md`.
///  · 받은 바이트가 exe 가 아니면(zip·MSI 등 예상 밖 형식) 플러그인의 `install` 에 맡긴다(동작 불변).
///  · 성공한 **뒤에만** `cleanup_before_exit()` 를 부르고 종료한다. 플러그인 기본 훅은 설치기를 띄우기 **앞에** 불렀다 — 이 훅은 트레이 아이콘·리소스 표를 비우고
///    윈도우에서는 모든 창을 숨기므로, 실패했을 때 앱이 창만 숨은 채 남지 않게 순서만 옮겼다.
///  · 설치기가 뜨기 전에 실패하는 모든 갈래는 같은 일을 한다: 시도 기록을 지우고(`verify_on` 일 때) 오류를 돌려준다. 설치기가 **뜬 뒤**에는 기록을 지우지 않는다(기준 시각만 그 직후로 다시 쓴다).
#[cfg_attr(not(windows), allow(dead_code))]
async fn install_update_checked_windows(
    app: &AppHandle,
    update: &tauri_plugin_updater::Update,
    attempt_path: &std::path::Path,
    verify_on: bool,
) -> Result<(), String> {
    // 플랫폼 갈라짐은 **본문 안**에 둔다(BLOCK-B: 최상위 cfg 로 아이템을 지우지 않는다 — `no_console` 형태). 호출부(`install_update` 의 `#[cfg(windows)]` 분기)는
    // 윈도우에서만 컴파일되므로 맥·리눅스의 아래 갈래는 닿지 않는다.
    #[cfg(windows)]
    {
        let forget = || {
            if verify_on {
                clear_update_attempt_at(attempt_path);
            }
        };
        // 받기 + 서명 검증은 플러그인의 `download` 가 한다 — 실패는 종전과 같은 Err(시도 기록 삭제).
        let bytes = match update
            .download(
                |chunk, total| {
                    let _ = app.emit(
                        "update-progress",
                        json!({"phase": "download", "chunk": chunk, "total": total}),
                    );
                },
                || {},
            )
            .await
        {
            Ok(b) => b,
            Err(e) => {
                forget();
                return Err(e.to_string());
            }
        };
        if !cys::update_launch::looks_like_exe(&bytes) {
            // 예상 밖 형식(zip·MSI 등) — 종전 경로: 플러그인의 `install` 이 처리한다(성공하면 플러그인이 프로세스를 끝낸다).
            if let Err(e) = update.install(&bytes) {
                forget();
                return Err(e.to_string());
            }
            return Ok(());
        }
        // ★(0.15.0 · M16 · 설계 §4-16 · C12 12.8) 받은 뒤 · 설치 파일을 쓰고 띄우기 **전**: 앱 안쪽(동봉 런타임)의 바뀐 파일을 보관한다.
        //   막지 않는다 — 결과가 무엇이든 아래 쓰기·띄우기로 그대로 간다(실패는 한국어 알림 1건). 바로 위 '설치 파일이 아닌 꾸러미' 갈래는 설계대로 덮지 않는다.
        //   프로세스를 띄우지도 멈추지도 않는다(RULINGS X4).
        bundle_edits::capture_before_install(app, &update.version, bundle_edits::Site::CheckedLaunch).await;
        // exe — 플러그인과 같은 임시 경로·파일명(`%TEMP%\<앱>-<새버전>-updater-<난수>\<앱>-<새버전>-installer.exe`)에 쓴다. 앱 이름은 플러그인이 쓰는 값
        // 그대로(`package_info().name`)다.
        let file = match cys::update_launch::write_installer(&std::env::temp_dir(), &app.package_info().name, &update.version, &bytes) {
            Ok(f) => f,
            Err(e) => {
                forget();
                return Err(e.to_string());
            }
        };
        let current_args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
        let params = cys::update_launch::nsis_update_params(&current_args);
        settle_launch(cys::update_launch::launch_installer(&file, &params), || {
            cys::update_launch::remove_installer(&file);
            forget();
        })?;
        // ★(R1F-UA · S3 minor 2) 설치기가 떴다 — J2 판정 보류 창(90초)의 기준 시각을 지금(설치기가 뜬 시각)으로 다시 쓴다. 최선 노력이고(실패 무시) 이 한 줄 말고 성공 경로는 종전과 같다.
        restamp_update_attempt_at(verify_on, attempt_path, env!("CARGO_PKG_VERSION"), &update.version, unix_now_secs());
        // 여기부터는 설치기가 **떴을 때만** 도달한다 — 종전과 같은 시점에 종료한다.
        app.cleanup_before_exit();
        std::process::exit(0)
    }
    #[cfg(not(windows))]
    {
        let _ = (app, update, attempt_path, verify_on);
        Err("install_update_checked_windows 는 윈도우 전용이다(맥·리눅스는 종전 경로)".to_string())
    }
}

/// 데몬 세대교체(업데이트 없이) — Windows rename-swap 후 lame-duck 스큐(구 데몬 + 새 앱)의
/// 지연 핸드오프 완결(P2 스큐 배지의 짝). NSIS 경로는 install_update의 핸드오프 코드가 실행될 수
/// 없어(인스톨러가 앱을 죽임) 디스크만 새 버전·프로세스는 구 버전으로 남는다 — 이 command가
/// install_update 3~4단계를 업데이트 없이 재현한다: drain → 복귀 마커 → 구 데몬 종료 →
/// 디스크의 새 cysd 기동. app.restart()가 없어 setup이 다시 돌지 않으므로
/// maybe_apply_pending_update(팩 반영 + cys restore 노드 복원)를 여기서 직접 수행한다.
/// ★update-progress는 emit하지 않는다 — drain/handoff 페이즈가 UI "업데이트 설치" sticky 토스트를
/// 만드는데 이 경로엔 재시작이 없어 영구 잔류한다. 진행 표시는 UI(checkVersionSkew/manualRotateSkewed) 토스트 담당.
/// force=false: 살아있는 세션이 있으면 거부(UI가 확인 후 force=true로 재호출) — install_update 가드 동형.
#[tauri::command]
async fn rotate_daemon(app: AppHandle, force: bool, skip_drain: bool) -> Result<(), String> {
    // ★F1(리뷰): force=false는 UI checkVersionSkew(무손실 자동 교대)만 호출한다 — 세션 카운트 실패를 0으로
    // 접으면 세션 보유 노드를 무확인 교대할 위험 → Err("live_sessions:unknown")로 보류(UI가 "held" 분류·다음
    // tick 재시도). Ok(0)만 진행. force=true(사용자 확인 완료 수동 경로)는 카운트 자체를 건너뛴다(무영향).
    if !force {
        match live_session_count().await {
            Ok(0) => {}
            Ok(n) => return Err(format!("live_sessions:{n}")),
            Err(_) => return Err("live_sessions:unknown".to_string()),
        }
    }
    // ★(0.14.53 WP12 · P2 · DESIGN-R2 G1.2) the new on-disk pair must start before the drain, the restore marker and
    //   stop_running_daemon(). Blocked = Err("new_daemon_blocked:…"); the working daemon and its sessions stay.
    let pair = prepare_native_rotation_binaries().await?;
    // drain(best-effort): 교대 전 살아있는 노드에 저장 신호 + 유예 (install_update 3단계 동형).
    // ★skip_drain: verified 재시작 경로는 사전에 `cys drain --verify`로 저장을 확인했으므로 여기서
    // 이중 drain을 생략한다. 기존 무손실 자동교대·수동 '바로 재시작'은 skip_drain=false로 거동 불변(회귀 0).
    if !skip_drain {
        let cys = pair.as_ref().map(|p| p.cys.clone()).unwrap_or_else(|| resolve_sidecar("cys"));
        let _ = tokio::task::spawn_blocking(move || {
            let mut cmd = std::process::Command::new(cys);
            cmd.arg("drain");
            no_console(&mut cmd);
            cmd.status()
        })
        .await;
    }
    let _ = std::fs::write(pending_restore_path(), "");
    stop_running_daemon().await;
    if let Some(pair) = pair {
        ensure_daemon_on(&default_socket(), cys::factory_reset::reset_in_progress, || spawn_rotation_cysd(&pair.cysd)).await?;
    } else {
        ensure_daemon().await?;
    }
    // init-pack이 blocking Command::status()라 blocking 풀에서 실행(위 drain 패턴과 일치).
    let app2 = app.clone();
    let _ = tokio::task::spawn_blocking(move || maybe_apply_pending_update(&app2)).await;
    Ok(())
}

/// [F5] drain --verify JSON 부재 시 실패 원인 분류 — ①구버전 미지원(clap unknown-flag) vs ②크래시/하드캡
/// 백스톱을 구분해 UI가 정직한 문구를 고르게 한다(거동=plain drain 폴백은 양쪽 동일, 문구만 다름).
/// 반환 Err 문자열 접두: "unsupported:"(①) / "verify_failed:"(②).
/// - ① 판정: clap은 미지의 인자에 exit 2 + stderr에 "unexpected argument"/usage를 낸다(run_drain_verify는
///   정상=0/1·백스톱=3만 내므로 exit 2는 clap 파싱 에러=미지원의 강신호).
/// - ② 그 외(백스톱 exit 3·시그널 사망·부분 stdout 등): 실행은 됐으나 결과를 못 냄 = 검증 실패(원인 미상).
fn classify_drain_verify_failure(exit_code: Option<i32>, stderr: &str) -> String {
    let unsupported = exit_code == Some(2)
        || stderr.contains("unexpected argument")
        || stderr.contains("unrecognized")
        || (stderr.contains("Usage:") && stderr.contains("--verify"));
    if unsupported {
        format!(
            "unsupported: cys drain --verify 미지원(구버전 바이너리) (stderr: {})",
            stderr.trim()
        )
    } else {
        format!(
            "verify_failed: drain --verify 실행 실패(exit={exit_code:?}, 크래시/하드캡 백스톱 가능) (stderr: {})",
            stderr.trim()
        )
    }
}

/// GUI verified 재시작용 — `cys drain --verify`를 실행해 노드별 체크포인트(SESSION_STATE) 저장 검증
/// 결과 JSON을 반환한다(all_saved·summary·nodes·pending_loss_warning). JSON 부재 시 [F5] 원인을 분류해
/// Err("unsupported:…"=구버전 미지원 / "verify_failed:…"=크래시·하드캡)로 신호 → UI가 문구를 분기하고
/// 양쪽 모두 plain drain 폴백(거동 동일). ★재시작하지 않는다(저장 검증만) — 재시작은 UI가 결과를 보고
/// rotate_daemon(skip_drain=true)로 진행.
#[tauri::command]
async fn drain_verify(timeout: u64) -> Result<Value, String> {
    let out = tokio::task::spawn_blocking(move || {
        let mut cmd =
            std::process::Command::new(resolve_sidecar(if cfg!(windows) { "cys.exe" } else { "cys" }));
        cmd.arg("drain")
            .arg("--verify")
            .arg("--timeout")
            .arg(timeout.to_string());
        no_console(&mut cmd);
        cmd.output()
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    // 결과 JSON은 exit code(전원 saved=0/아니면 1)와 무관하게 stdout에 방출된다 — JSON 파싱 성공이 진실원천.
    let stdout = String::from_utf8_lossy(&out.stdout);
    if let Ok(v) = serde_json::from_str::<Value>(stdout.trim()) {
        return Ok(v);
    }
    // JSON 부재 = 구 바이너리 미지원(clap 에러) 또는 크래시/하드캡 → [F5] 원인 분류해 정직한 폴백 신호.
    let stderr = String::from_utf8_lossy(&out.stderr);
    Err(classify_drain_verify_failure(out.status.code(), &stderr))
}

/// P5: 무중단 팩 업데이트 UI 브리지(DESIGN-noshutdown-pack-update §2-②·§7-③/④).
/// UI "업데이트 버튼"이 호출 → `cys pack-update`(P4) 사이드카를 실행해 서명검증→디스크 반영→
/// 살아있는 노드 reinject를 시킨다. ★`app.restart()`를 **절대 호출하지 않는다** — cysd·cys-app·
/// 세션이 단 한 번도 죽지 않는 게 install_update(재시작)와의 핵심 차이(무중단).
/// 오케스트레이션은 cys(Rust)에 있고 cys CLI엔 AppHandle이 없으므로, **이 command가 사이드카를
/// 래핑**해(make_ticket/run_skill 패턴 동형) 성공 종료 후 자신이 `app.emit("pack-updated", …)`
/// 한다 — 프런트가 read_board_catalog 등 캐시 의존 호출을 재실행해 stale 캐시를 갱신(§2-② UI 브리지).
/// 인자: from(로컬 디렉터리) 우선, 없으면 manifest_url(원격) — cys pack-update의 --from/--manifest-url에 전달.
#[tauri::command]
async fn install_pack_update(
    app: AppHandle,
    manifest_url: Option<String>,
    from: Option<String>,
) -> Result<String, String> {
    let _ = app.emit("pack-progress", json!({"phase": "start"}));
    let cys = resolve_sidecar(if cfg!(windows) { "cys.exe" } else { "cys" });
    let mut cmd = std::process::Command::new(&cys);
    cmd.arg("pack-update");
    no_console(&mut cmd);
    match (&from, &manifest_url) {
        (Some(d), _) => {
            cmd.args(["--from", d]);
        }
        (None, Some(u)) => {
            cmd.args(["--manifest-url", u]);
        }
        (None, None) => return Err("from 또는 manifest_url 인자 필요".into()),
    }
    // 네트워크·디스크 작업이 길 수 있어 blocking 풀에서 실행(tokio 워커 점유 방지 — install_update drain 패턴).
    let out = tokio::task::spawn_blocking(move || cmd.output())
        .await
        .map_err(|e| format!("pack-update join 실패: {e}"))?
        .map_err(|e| format!("cys pack-update 실행 실패 ({}): {e}", cys.display()))?;
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    // ★(B-360 R2 revise) the user-facing words for `unknown > 0` (one definition, both warning sites use it)
    let reinject_unknown_message = |pack_version: &str, unknown: u64| {
        format!(
            "팩 {pack_version}: 노드 {unknown}개는 지침 주입의 도달 여부 미확인 — 다음 pack-update 에서 확인합니다\
             (중복 주입 없음 · 지금 확인하려면 `cys reinject --role <역할> --check`)."
        )
    };
    // Code 3 is command degradation, not proof of disk application. Code 4 remains B-492's
    // separate contract: do not infer that every other nonzero means the disk was untouched.
    let degraded = out.status.code() == Some(cys::pack::EXIT_REINJECT_DEGRADED);
    if !out.status.success() && !degraded {
        // ★실패 — "pack-updated"는 emit하지 않는다(구 캐시 유지가 stale 갱신보다 안전). update-error만.
        let _ = app.emit(
            "update-error",
            json!({"phase": "pack-update", "message": stderr.clone()}),
        );
        return Err(format!("pack-update 실패: {stderr}"));
    }
    let terminal = match required_pack_terminal(&stdout, out.status.code().unwrap_or(-1)) {
        Ok(t) => Some(t),
        Err(e) => {
            let message = format!("팩 처리 결과를 확인하지 못했습니다: {e}. 성공으로 간주하지 않습니다.");
            let _ = app.emit("update-error", message.clone());
            return Err(message);
        }
    };
    if let Some(record) = &terminal {
        if record.action == cys::pack_update_result::PackAction::Validated {
            return Err("검증-only 결과는 팩 설치 완료가 아닙니다".into());
        }
        if record.pending.incomplete() {
            // NEW GUI keeps actual disk action separate from incomplete pending work. OLD GUI
            // sees the producer's first-line conservative projection, with no legacy success proof.
            let _ = app.emit("pack-incomplete", pack_incomplete_payload(record));
            return Ok(record.disk.clone().unwrap_or_default());
        }
    }
    // ★U9(0.14.41): CLI 가 반영 없이 끝났으면(UpToDate · no-op · exit 0) "완료"라고 말하지 않는다.
    //   종전에는 exit 0 이면 무조건 pack-updated → "✅ 팩 업데이트 완료"였다(보고서 R5). CLI UpToDate 는
    //   디스크 판독 실패에서도 나오므로 uptodate_confirmed(disk_parse=ok ∧ disk ≥ remote)일 때만
    //   '이미 적용됨', 아니면 '상태 불명'으로 보낸다. 토큰이 없으면(구 사이드카) 종전 경로 그대로.
    if let Some(tok) = parse_pack_update_outcome(&stdout) {
        if tok.gate == "up-to-date" {
            // ★(B-360 R2 revise) no reinject ran, but the pending pass may have left nodes whose directive delivery is
            //   unknown (exit 3 + `PACK_UPDATE_RESULT … unknown=U`): say so instead of a clean "already applied".
            if let ReinjectResult::Measured { unknown, .. } = parse_reinject_result(&stdout) {
                if unknown > 0 {
                    let _ = app.emit(
                        "update-warning",
                        json!({
                            "phase": "pack-update",
                            "pack_version": tok.disk,
                            "reinject_unknown": unknown,
                            "message": reinject_unknown_message(&tok.disk, unknown),
                        }),
                    );
                }
            }
            let confirmed = uptodate_confirmed(&tok);
            let _ = app.emit(
                "pack-uptodate",
                json!({
                    "confirmed": confirmed,
                    "disk_version": tok.disk,
                    "remote_version": tok.remote,
                }),
            );
            return Ok(tok.disk);
        }
    }
    // A missing contract must not fall through to "applied" merely because an old sidecar exited 0.
    let Some(record) = &terminal else {
        return Err("구 CLI가 팩 반영 여부를 증명하는 종결 계약을 제공하지 않았습니다. 상태를 다시 확인하세요.".into());
    };
    if record.action != cys::pack_update_result::PackAction::Applied {
        return Err("팩 반영 결과와 종결 계약이 일치하지 않습니다".into());
    }
    let pack_version = record.remote.clone();
    // 사이드카 구조화 출력에서 reinject failed/deferred 집계 — 라이브 미각성을 사용자에게 경고.
    // ★U4-B2③ 3상 판독: 재주입 자체를 못 한 스킵을 (0,0)=완전 성공으로 읽지 않는다.
    let reinject = if record.pending.skipped {
        ReinjectResult::Skipped { reason: "daemon_rpc_failed".into() }
    } else {
        ReinjectResult::Measured {
            failed: record.pending.failed, deferred: record.pending.deferred, unknown: record.pending.node_unknown,
        }
    };
    // ★(B-360 R2 revise) + `unknown` (directive may still land — not re-sent; the next pack-update checks it)
    let (failed, deferred, unknown) = match &reinject {
        ReinjectResult::Measured { failed, deferred, unknown } => (*failed, *deferred, *unknown),
        ReinjectResult::Skipped { .. } | ReinjectResult::Absent => (0, 0, 0),
    };
    let reinject_skipped = matches!(reinject, ReinjectResult::Skipped { .. });
    if let ReinjectResult::Skipped { reason } = &reinject {
        let _ = app.emit(
            "update-warning",
            json!({
                "phase": "pack-update",
                "pack_version": pack_version,
                "reinject_skipped": true,
                "reinject_skip_reason": reason,
                // ★review1 m2 FIX: "다시 업데이트하면 재주입됩니다"는 사실과 다르다 — 같은 버전으로
                // 다시 pack-update 하면 UpToDate no-op(§7-①)이라 재주입 단계 자체에 오지 않고, 이
                // Err 팔은 pending 도 영속하지 않아(run_pack_update reinject 자체 실패 팔) "다음에
                // 자동 재시도"도 성립하지 않는다. 실제 회복 경로는 데몬 재기동(재기동 시 격리 config
                // 멱등 재병합) 또는 각 노드의 다음 /clear 때 최신 지침이 다시 주입되는 것뿐이다.
                "message": format!(
                    "디스크 팩은 {pack_version} 로 갱신됐으나 라이브 노드 재주입을 하지 못했습니다(데몬 응답 없음: \
                     {reason}) — 떠 있는 노드는 이전 지침으로 동작 중입니다(라이브 무중단 유지, 재시작 안 함). \
                     데몬 상태를 점검해 재기동하거나, 각 노드가 다음 /clear 때 새 지침을 받습니다."
                ),
            }),
        );
    } else if failed > 0 || deferred > 0 || unknown > 0 {
        // ★성공으로만 포장 금지 — 디스크는 갱신됐으나 라이브 노드 일부 미각성/보류를 경고한다.
        //   (app.restart는 여전히 미호출 — 무중단 불변식 유지.)
        let mut message = format!(
            "디스크 팩은 {pack_version} 로 갱신됐으나 reinject {failed} 실패·{deferred} 보류 — \
             일부 노드 미각성(라이브 무중단 유지, 재시작 안 함). 다음 pack-update에서 재시도됩니다."
        );
        if unknown > 0 {
            message = format!("{message} {}", reinject_unknown_message(&pack_version, unknown));
        }
        let _ = app.emit(
            "update-warning",
            json!({
                "phase": "pack-update",
                "pack_version": pack_version,
                "reinject_failed": failed,
                "reinject_deferred": deferred,
                "reinject_unknown": unknown,
                "message": message,
            }),
        );
    }
    let _ = app.emit(
        "pack-updated",
        json!({
            "pack_version": pack_version,
            "reinject_failed": failed,
            "reinject_deferred": deferred,
            "reinject_unknown": unknown,
            "reinject_skipped": reinject_skipped,
        }),
    );
    Ok(pack_version)
}

fn required_pack_terminal(stdout: &str, code: i32) -> Result<cys::pack_update_result::TerminalRecord, String> {
    cys::pack_update_result::parse(stdout, code)?
        .ok_or_else(|| "구 CLI가 필요한 팩 종결 계약을 제공하지 않았습니다; 반영·후속 처리 상태 미확인".into())
}

fn pack_incomplete_payload(record: &cys::pack_update_result::TerminalRecord) -> Value {
    json!({
        "pack_action": record.action.as_str(),
        "pack_version": record.remote,
        "disk_version": record.disk,
        "remote_version": record.remote,
        "disk_confirmed": record.freshness_confirmed(),
        "pending_persist_failed": record.pending.persist_failed,
        "intent_refused": record.pending.intent_refused,
        "pending_unknown": record.pending.unknown,
        "node_unknown": record.pending.node_unknown,
        "reinject_skipped": record.pending.skipped,
        "reinject_deferred": record.pending.deferred,
        "pending_kept": record.pending.pending_kept,
        "reinject_failed": record.pending.failed,
    })
}

/// `cys pack-update` 의 no-op 결과 줄(`PACK_UPDATE_OUTCOME …` · 계약 = cys::pack::PACK_UPDATE_OUTCOME_PREFIX).
#[derive(Debug, Clone, PartialEq)]
struct PackUpdateOutcomeToken {
    gate: String,
    remote: String,
    disk: String,
    disk_parse_ok: bool,
}

/// 사이드카 stdout 에서 결과 줄을 찾는다(줄마다 trim — CRLF 안전). 없으면 None(구 사이드카 = 종전 경로).
/// gate 가 비어 있으면 형식 불명으로 보고 None(보수적 — 종전 경로).
fn parse_pack_update_outcome(stdout: &str) -> Option<PackUpdateOutcomeToken> {
    for line in stdout.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix(cys::pack::PACK_UPDATE_OUTCOME_PREFIX) else { continue };
        if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
            continue; // 접두사만 같은 다른 토큰(PACK_UPDATE_OUTCOMEX…) 배제
        }
        let mut t = PackUpdateOutcomeToken {
            gate: String::new(),
            remote: String::new(),
            disk: String::new(),
            disk_parse_ok: false,
        };
        for kv in rest.split_whitespace() {
            match kv.split_once('=') {
                Some(("gate", v)) => t.gate = v.to_string(),
                Some(("remote", v)) => t.remote = v.to_string(),
                Some(("disk", v)) => t.disk = v.to_string(),
                Some(("disk_parse", v)) => t.disk_parse_ok = v == "ok",
                _ => {}
            }
        }
        return if t.gate.is_empty() { None } else { Some(t) };
    }
    None
}

/// "이미 적용됨"이라고 말해도 되는가 — disk_parse=ok ∧ 두 버전 모두 해석 ∧ disk ≥ remote.
/// 그 밖(디스크 판독 실패·원격 해석 불가)은 '팩 상태 불명'(반박 D3 — 같은 종류의 거짓 안심 차단).
fn uptodate_confirmed(t: &PackUpdateOutcomeToken) -> bool {
    if t.gate != "up-to-date" || !t.disk_parse_ok {
        return false;
    }
    match (cys::pack::parse_semver(&t.disk), cys::pack::parse_semver(&t.remote)) {
        (Some(d), Some(r)) => d >= r,
        _ => false,
    }
}

/// ★U4-B2③ 사이드카 결과 토큰의 3상 판독.
/// `Measured` = 재주입을 실제로 돌고 센 결과 · `Skipped` = 재주입 자체를 못 했다(데몬 RPC 실패 등 —
/// 디스크 팩만 바뀌고 라이브 노드는 옛 지침) · `Absent` = 토큰 없음(이미 최신 no-op 등 재주입 단계 미도달).
/// ★통합 시 정정(0.14.41 A4↔B2): WP-A4 는 이 함수의 구판(`parse_reinject_counts` 튜플 반환)을 그대로
/// 두고 있었지만, WP-B2(review1 m9 FIX)가 이미 이 함수를 3상 `ReinjectResult` 로 승격하고 프로덕션
/// 호출부(6732행대)를 옮겼다 — 그 판을 그대로 쓴다. 구 시그니처를 부르는 회귀 핀은 6683행대의
/// `#[cfg(test)] fn parse_reinject_counts`(B2 신설, `parse_reinject_result` 위임)가 대신한다.
/// ★(B-360 R2 revise) `Measured.unknown` = nodes whose reinject outcome is unknown (`unknown=`; the directive may still
/// land, it is not re-sent, the next pack-update checks it). A line from an older CLI without the token reads 0.
#[derive(Debug, PartialEq)]
enum ReinjectResult {
    Measured { failed: u64, deferred: u64, unknown: u64 },
    Skipped { reason: String },
    Absent,
}


/// 사람용 메시지와 독립한 안정 토큰(REINJECT_RESULT_PREFIX)만 신뢰한다. `reinject=skipped` 가
/// 있으면 수치와 무관하게 스킵이다(구 CLI 는 이 키를 찍지 않으므로 종전 판독과 충돌하지 않는다).
/// 노드 카운트 `skipped=N`(해시 동일로 건너뛴 노드 수)과 키가 다르다 — 혼동 금지.
fn parse_reinject_result(stdout: &str) -> ReinjectResult {
    for line in stdout.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix(cys::pack::REINJECT_RESULT_PREFIX) {
            let (mut failed, mut deferred, mut unknown) = (0u64, 0u64, 0u64);
            let mut skipped = false;
            let mut reason = String::from("unknown");
            for tok in rest.split_whitespace() {
                if let Some(v) = tok.strip_prefix("failed=") {
                    failed = v.parse().unwrap_or(0);
                } else if let Some(v) = tok.strip_prefix("deferred=") {
                    deferred = v.parse().unwrap_or(0);
                } else if let Some(v) = tok.strip_prefix("unknown=") {
                    unknown = v.parse().unwrap_or(0);
                } else if tok == "reinject=skipped" {
                    skipped = true;
                } else if let Some(v) = tok.strip_prefix("reason=") {
                    if !v.is_empty() {
                        // 표시용 — 길이 상한(외부 문자열 방어).
                        reason = v.chars().take(64).collect();
                    }
                }
            }
            if skipped {
                return ReinjectResult::Skipped { reason };
            }
            return ReinjectResult::Measured { failed, deferred, unknown };
        }
    }
    ReinjectResult::Absent
}

/// 사이드카(cys pack-update) stdout에서 `PACK_UPDATE_RESULT … failed=N deferred=N` 토큰을 파싱해
/// (failed, deferred)를 돌려준다. 토큰 부재(구버전 사이드카·reinject 스킵 등)면 (0,0) — 보수적.
/// 사람용 메시지와 독립한 안정 토큰(REINJECT_RESULT_PREFIX)만 신뢰한다.
/// (U4-B2③) 3상 판독의 수치 투영 — 스킵·부재는 수치가 아니므로 (0,0). 스킵 여부는
/// `parse_reinject_result` 가 따로 말한다(이 함수만 보고 '완전 성공'을 판정하지 마라).
/// ★review1 m9 FIX: U4-B2③ 이후 프로덕션 호출부는 `parse_reinject_result` 로 옮겨갔고, 이 함수는
/// 이제 회귀 핀(`parse_reinject_counts_reads_structured_token`)만 부른다 — 테스트 전용으로 이관해
/// (윈도우뿐 아니라) **모든 플랫폼**의 비테스트 빌드에서 나던 dead_code 경고를 없앤다(거동 무변경).
#[cfg(test)]
fn parse_reinject_counts(stdout: &str) -> (u64, u64) {
    match parse_reinject_result(stdout) {
        ReinjectResult::Measured { failed, deferred, .. } => (failed, deferred),
        ReinjectResult::Skipped { .. } | ReinjectResult::Absent => (0, 0),
    }
}

/// `ledger.list` 응답에서 scoped 프로세스 pid만 추린다.
/// windows 핸드오프(taskkill /F=TerminateProcess)는 데몬의 콘솔 이벤트 핸들러를
/// 못 깨워 shutdown_cleanup이 실행되지 않으므로, 데몬이 살아있는 동안 UI가
/// 직접 이 pid들을 ledger.kill로 회수해야 한다 (cysd shutdown_cleanup와 동일 선별).
/// (호출은 windows 경로 한정 — non-windows 빌드에선 테스트만 사용한다.)
#[cfg_attr(not(windows), allow(dead_code))]
fn scoped_pids_from_ledger_list(resp: &Value) -> Vec<u64> {
    resp["entries"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|e| e["scoped"].as_bool().unwrap_or(false))
                .filter_map(|e| e["pid"].as_u64())
                .collect()
        })
        .unwrap_or_default()
}

/// ★A2 (0.14.52 update repair, design rev9 section 0): whether to stop the old daemon. It only judges; the stop
/// itself stays where it was (the `Some(pid)` branch of `stop_running_daemon`, the normal update path).
#[cfg_attr(not(unix), allow(dead_code))]
#[derive(Debug, PartialEq)]
enum DaemonStopPlan {
    /// identify answered within 2 s and named `daemon_pid`: the old path, unchanged.
    Stop(u64),
    /// Do not stop. `timed_out` = identify did not answer within 2 s (hung). `lock_pid` = the pid written in the
    /// lock file at that moment, recorded for the log only: a lock-file pid is not an identity, so it is never a target.
    Skip { timed_out: bool, lock_pid: Option<u32> },
}

/// ★A2: identify within 2 s on a private connection (`identify_within`), then decide. Mac and Linux only (the caller
/// is `#[cfg(unix)]`); there is no fallback that acts on the lock-file pid.
#[cfg_attr(not(unix), allow(dead_code))]
async fn plan_daemon_stop(socket: &std::path::Path) -> DaemonStopPlan {
    match identify_within(socket, DAEMON_ANSWER_DEADLINE).await {
        Ok(r) => match r["daemon_pid"].as_u64() {
            Some(pid) => DaemonStopPlan::Stop(pid),
            None => DaemonStopPlan::Skip { timed_out: false, lock_pid: None },
        },
        Err(IdentifyMiss::TimedOut) => DaemonStopPlan::Skip { timed_out: true, lock_pid: lock_file_pid(socket) },
        Err(IdentifyMiss::Failed) => DaemonStopPlan::Skip { timed_out: false, lock_pid: None },
    }
}

/// The pid written in the lock file derived from `socket` (cysd: `socket_path.with_extension("lock")`, default
/// cys.lock). Read only, for the log. None when absent, unreadable, unparsable or 0 (Windows writes no lock file).
#[cfg_attr(not(unix), allow(dead_code))]
fn lock_file_pid(socket: &std::path::Path) -> Option<u32> {
    std::fs::read_to_string(socket.with_extension("lock"))
        .ok()?
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|p| *p != 0)
}

/// 구 데몬 정상 종료: system.identify로 pid를 받아 SIGTERM(unix)/taskkill(win).
/// ★A2 (Mac/Linux): identify now has a 2 s deadline. With no answer the old daemon is left running, the lock-file
/// pid goes to the log only, and `install_update` goes on to `app.restart()` (before: the pooled rpc had no deadline,
/// so a hung daemon left the new bundle on disk and the app never restarted into it). The Windows branch is the base
/// code unchanged (design rev9: A2 is Mac/Linux only; the default checked-launch route exits before this helper).
async fn stop_running_daemon() {
    #[cfg(unix)]
    let pid = match plan_daemon_stop(&default_socket()).await {
        DaemonStopPlan::Stop(pid) => Some(pid),
        DaemonStopPlan::Skip { timed_out, lock_pid } => {
            if timed_out {
                eprintln!(
                    "[cys-app] update handoff: cysd did not answer system.identify within {}s; old daemon left running, stop skipped (lock-file pid {lock_pid:?}, recorded for the log only)",
                    DAEMON_ANSWER_DEADLINE.as_secs()
                );
            }
            None
        }
    };
    #[cfg(not(unix))]
    let pid = rpc("system.identify", json!({}))
        .await
        .ok()
        .and_then(|r| r["daemon_pid"].as_u64());
    if let Some(pid) = pid {
        #[cfg(unix)]
        unsafe {
            libc::kill(pid as i32, libc::SIGTERM);
        }
        #[cfg(windows)]
        {
            // taskkill /F는 TerminateProcess라 데몬이 어떤 콘솔 이벤트도 못 받아
            // shutdown_cleanup이 실행되지 않는다 → ledger의 scoped 프로세스(=cys CLI의
            // 자식, 데몬 트리 밖이라 /T로도 닿지 않음)가 영구 고아로 남는다. 데몬이
            // 아직 살아있는 지금 직접 회수한 뒤 데몬을 종료한다 (unix SIGTERM 경로 대칭).
            if let Ok(r) = rpc("ledger.list", json!({})).await {
                for spid in scoped_pids_from_ledger_list(&r) {
                    let _ = rpc("ledger.kill", json!({ "pid": spid })).await;
                }
            }
            let mut kill = std::process::Command::new("taskkill");
            kill.args(["/PID", &pid.to_string(), "/F"]);
            no_console(&mut kill);
            let _ = kill.output();
        }
        // 종료·소켓 unlink 대기 (최대 3초)
        for _ in 0..30 {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            if connect().await.is_err() {
                break;
            }
        }
    }
}

/// ★(0.14.53 WP12 · P1 · DESIGN D2.3/F3) The installer's pre-swap run check runs `cys-app.exe --cys-probe <file>`
/// to prove that THIS binary can start on the PC (Smart App Control / App Control) before any old file is replaced.
/// Exactly `[exe, "--cys-probe", <file>]` takes the probe path; zero or two+ extra arguments keep normal startup.
fn cys_probe_target(argv: &[std::ffi::OsString]) -> Option<&std::ffi::OsStr> {
    match argv {
        [_, flag, file] if flag == "--cys-probe" => Some(file.as_os_str()),
        _ => None,
    }
}

/// Writes exactly `cys-app <version>` (no newline) to `target`; exit code 0, or 3 if the file cannot be written.
/// The installer compares the file content, never the exit code alone (a GUI exe that fell through to the
/// single-instance plugin would also exit 0 - review G2(3)).
fn cys_probe_write(target: &std::ffi::OsStr) -> i32 {
    match std::fs::write(target, format!("cys-app {}", env!("CARGO_PKG_VERSION"))) {
        Ok(()) => 0,
        Err(_) => 3,
    }
}

fn main() {
    // ★SEAL-1 층3: tauri 런타임(=스레드) 생성 전에 프로세스 env 봉인. GUI 는 이 앱의 **뿌리
    // 프로세스**라 여기서 심으면 cysd·pane·팩 python 까지 전부 상속으로 덮인다(lib.rs SOT).
    // `inject_runtime_path`(층1·2)는 그대로 둔다 — 그쪽은 명시 계약이라 회귀 핀이 걸린다.
    cys::seal_python_bytecode_in_process();
    // ★0.15.3 ROTATE-STALE-ROLE: the app is not a seat. An app started from a seat shell (or re-executed by an older
    // app at update) carries that seat's CYS_ROLE / CYS_SURFACE_ID / ...; strip them here, before any thread, and
    // keep the one fact the factory-reset guard needs.
    let inherited = cys::scrub_seat_identity_in_process();
    note_launch_identity(inherited);
    // ★(0.14.53 WP12 · P1) installer probe: answer and exit before tauri::Builder, so no window, no
    //   single-instance forwarding, no daemon. Any other argv is unchanged.
    if let Some(target) = cys_probe_target(&std::env::args_os().collect::<Vec<_>>()) {
        std::process::exit(cys_probe_write(target));
    }
    tauri::Builder::default()
        // ★최선두 등록 필수 — 두 번째 인스턴스는 다른 플러그인·setup이 돌기 전에 기존 창 포커스 후
        // 스스로 종료된다(Win11 cys-app.exe 프로세스 증식 이슈의 증상 차단 · 2026-07-12). 스폰 소스가
        // 무엇이든(설치기 재실행·바로가기 이중클릭·OS 재기동 복원) 단일 인스턴스가 보장된다.
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_notification::init())
        .manage(Attachments(Mutex::new(HashMap::new())))
        .invoke_handler(tauri::generate_handler![
            claude_autostart,
            dept_tombstone_by_socket,
            dept_tombstones,
            trash_list,
            trash_order,
            trash_preview_start,
            trash_preview_poll,
            trash_delete,
            start_master,
            start_dept_master,
            ceo_pending,
            ceo_promotion_drift,
            promote_pending_ceo,
            approve_ceo_promotion,
            daemon_status,
            list_surfaces,
            resolve_list_endpoints,
            org_status,
            org_fleet,
            ensure_dept_forwarders,
            control_analytics,
            control_skills,
            control_cost_baseline,
            control_alerts,
            control_weekly,
            control_sessions,
            control_session_detail,
            control_session_star,
            control_dashboard,
            control_hw,
            learn_status,
            create_surface,
            send_input,
            save_pasted_image,
            log_ime,
            ime_debug_enabled,
            app_mouse_enabled,
            win_wheel_guard_disabled,
            rename_surface,
            resize_surface,
            close_surface,
            attach_surface,
            start_surface_stream,
            feed_list,
            feed_list_all,
            approval_scope,
            feed_reply,
            office_health,
            repair_office_assets,
            list_dir,
            open_path,
            reveal_path,
            read_text_head,
            home_dir_path,
            open_url,
            send_key,
            read_board_catalog,
            make_ticket,
            run_skill,
            skill_runs,
            resource_gate_check,
            usage_accounts_all,
            skill_out_dir,
            check_update,
            check_pack_update,
            live_session_count,
            install_update,
            // ★(0.15.0 · M16 · RULINGS AG3) 지난 업데이트의 앱 안쪽 수정 보관 알림 pull — UI 가 update-error 리스너를 붙인 뒤 한 번.
            bundle_edits_pending_notices,
            // ★(0.14.43 · J2) 업데이트 미설치 알림 — 재시작 뒤 1회 판정 pull · 스마트 앱 컨트롤 상태 pull · 확인 실행 노브 pull(R1F-UA — 전부 읽기 전용).
            update_attempt_report,
            smart_app_control,
            update_checked_launch_enabled,
            autotest_patch_install,
            rotate_daemon,
            probe_rotation_binaries,
            drain_verify,
            install_pack_update,
            launch_dept_daemon,
            allocate_dept_daemon,
            stop_dept_daemon,
            stop_dept_daemon_by_socket,
            purge_dept_daemon_by_socket,
            dept_purge_preview_by_socket,
            fresh_start_check,
            fresh_start_ack,
            agent_install_view,
            agent_install_status,
            agent_install_consent,
            agent_install_retry,
            agent_install_open_terms,
            reset_gate_status,
            factory_reset_preview,
            factory_reset_execute,
            factory_reset_quit_app,
            rotate_dept_daemon,
            list_depts,
            read_dept_catalog,
            install_cli_to_path,
            uninstall_cli_from_path,
            cli_install_status,
            app_version,
            boot_verdict,
            // ATOMIC-1 짝: 설치본이 '반쪽 번들'인지 기동 시 스스로 확인해 복구 절차를 준다.
            bundle_integrity,
            onboard_notices,
            perm_warnings,
            open_privacy_settings,
            // INST-1(P4-4): claude CLI 미설치 온보딩 카드 pull(agent-detect 단일 오라클 소비).
            claude_missing_hint,
            // 「스스로 해결」(0.15.0 · TRACKS §6.4) — T0 골격 명령 셋(본문 T5b·T6).
            repair_approval_list,
            repair_approval_decide,
            repair_revert_last,
            p12rest::repair_registration_notice,
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            // ★W-2 결정 A: 부팅 태스크 수명 동안 초기화 관문(BOOT_WORK_IN_FLIGHT)을 닫는다. spawn **전에**
            // 무장해 프런트가 커맨드를 부를 수 있게 되기 전부터 닫혀 있게 한다 — 조기 return(안전모드·데몬
            // 기동 실패)도 Drop 이 연다.
            let boot_guard = BootWorkGuard::enter();
            tauri::async_runtime::spawn(async move {
                let _boot_guard = boot_guard;
                // ★T2 안전모드 게이트(translocation/비정규 경로 · 앱 자기삭제·"손상됨" 근본수리) —
                // 데몬 기동·launchd 등록·팩/hook 쓰기 등 **자기경로 부수효과 전체보다 먼저** 실행 번들
                // 위치를 판정한다. Canonical(정규 설치)이 아니면 부수효과를 전부 skip 하고 안내만 표시한
                // 뒤 조기 반환한다(자동 이동 없음 — 오탐 시 파괴 위험 회피, 안내 폴백이 항상 성립).
                // Canonical 이면 아래 기존 부트 흐름을 그대로 통과한다(정상 부트 무영향). 기존 설치본이
                // 실행 중이면 single-instance 플러그인이 새 인스턴스를 접고, 그와 별개로 이 게이트가
                // 비정규 인스턴스의 데몬 스폰 자체를 막는다(방어심층).
                #[cfg(target_os = "macos")]
                {
                    let verdict = current_boot_verdict();
                    if verdict != BootPathVerdict::Canonical {
                        let msg = translocation_guidance(verdict);
                        eprintln!(
                            "[cys-app] 안전모드: 비정규 실행 위치({verdict:?}) — 데몬·launchd·팩 등록 skip\n{msg}"
                        );
                        let _ = handle.emit("translocation-blocked", msg);
                        return;
                    }
                    // ★설치본 자기 무결성(ATOMIC-1 짝 · 2026-08-01 실사고): 정규 설치 위치인데도
                    // 구성요소가 빠진 '반쪽 번들'인지 확인한다. 위 안전모드와 달리 **부트를 멈추지
                    // 않는다** — 이유는 bundle_integrity_guidance 주석. 침묵만 깬다(사고의 실제 피해는
                    // 고장이 아니라 '아무도 말해주지 않은 것'이었다). stat 몇 번이라 부트 비용 무시 가능.
                    if let Some(msg) = bundle_integrity_guidance() {
                        eprintln!("[cys-app] 설치본 무결성 결손 — 재설치가 필요합니다\n{msg}");
                        let _ = handle.emit("bundle-damaged", msg);
                    }
                    // ★SEAL-DIAG(같은 사고의 다른 절반): 구조는 멀쩡한데 **봉인만** 깨진 사본을
                    // 스스로 발견해 알린다. 위 검사와 달리 codesign 이 초 단위라 별도 스레드로
                    // 내보낸다 — 이 호출은 즉시 반환하고 아래 부트 시퀀스는 조금도 기다리지 않는다
                    // (advisory 전용 · 어떤 판정도 기동을 막지 않는다). 버전당 1회 스로틀,
                    // 단 파손 확인 시에는 고쳐질 때까지 매 기동 다시 본다(spawn_seal_selfdiag).
                    spawn_seal_selfdiag(handle.clone());
                    // ★U15(0.14.41): 개발자 도구(CLT) 없는 맥 안내 — 버전당 1회 · onboard-notice 채널(pull 회수).
                    //   stat 몇 번(셔임 실행 0)이라 부트를 기다리게 하지 않는다. CLT 가 있으면 아무 말도 없다.
                    maybe_push_devtools_notice(&handle);
                }
                // ★온보딩 게이트(v4) — GUI 전용 완료 마커(.gui-onboarded) 기준. 팩 마커(.pack-version)
                // 기준이던 v3는 CLI autostart·잔존 schtasks 등으로 cysd가 GUI보다 먼저 돈 머신에서
                // 게이트가 선점돼 ~/.claude hook이 영구 미설치됐다(0.12.52 cys-neo 실사고 — "너는
                // 마스터다" 부트스트랩 무력화). 이 마커는 GUI 온보딩 성공 경로만 기록하므로 프로세스
                // 순서와 무관하게 신선 머신 온보딩이 보장된다. 평시 부트 비용 = 마커 read 1회 + 훅 실재 확인
                // (홈 목록·작은 JSON 읽기·stat — W-3-a).
                // ★W-4(R4-M1): 관측은 3상태 — 판정 불가(손상·읽기 불가·등재 없는 symlink 등)는 같은 버전·같은 사유 동안
                // GUI_ONBOARD_MAX_UNDETERMINABLE_ATTEMPTS 번까지만 실제로 돌리고(기록 = 마커 옆 .gui-onboard-attempts ·
                // 실제 시도 직전에 쓴다), 상한에서는 멈추되 설치됨으로 치지 않는다(마커 미기록 · 매 기동 재관측 · 안내).
                // ★W-5(R5-M1): 그 기록을 읽거나 남길 수 없으면 그 기동도 상한과 같다(Capped + 안내) — 기억할 수 없으면 반복하지
                // 않는다. 둘째 값 = 그 사유(읽기 실패는 여기서 · 쓰기 실패는 아래 실제 시도 직전의 기록에서).
                let onboard_marker = std::fs::read_to_string(gui_onboarded_path()).ok();
                let onboard_seen = observe_gui_hooks();
                #[allow(unused_variables)] // 온보딩 경로가 없는 OS(linux CI 등)에서만 미사용
                let (onboard_plan, onboard_unrecorded) = gui_onboard_plan_under(
                    &onboard_seen,
                    onboard_marker.as_deref(),
                    &gui_onboard_attempts_path(),
                    env!("CARGO_PKG_VERSION"),
                );
                #[cfg(target_os = "macos")]
                let launchd_owns = maybe_autoregister_launchd().await;
                #[cfg(not(target_os = "macos"))]
                let launchd_owns = false;
                // ★신선 머신 부트 수리(오너 2026-07-15 — "daemon: connecting…" 영구 고착 실사고):
                // 종전에는 launchd 소유 시 5초 무응답이면 부트 시퀀스 전체를 영구 포기했다(재시도·
                // 폴백 전무 — 온보딩·이벤트 파이프까지 미실행). 최신 macOS는 앱이 등록한 LaunchAgent를
                // '백그라운드 항목' 사용자 승인까지 보류할 수 있고, 첫 실행 Gatekeeper 검증은 5초를
                // 훌쩍 넘긴다. 수리: ①launchd 5초 무응답 → 형제 spawn 폴백(CLI cys와 대칭 — 중복
                // spawn은 cysd 시동 잠금(healthy-holder 거부)이 단일 인스턴스 보장) ②그래도 실패면
                // 15초 간격 백그라운드 재시도(최대 20회 ≈ 5분 — 승인 지연·느린 첫 기동 흡수)
                // ③4회째부터 로그인 항목 안내 이벤트(daemon-retry-hint) — 생초보 가이드.
                // ★C-LOUD (option ii, head 2026-10-19): rows 5/3 in one step. A daemon that accepts but does not answer
                // is announced (daemon-error + one stderr line) and the boot goes on as base did: no spawn, no retry
                // loop, daemon-ready below, then the UI's degraded mode (ui/src/main.ts "handler 가 먹통" block).
                let mut result = boot_first_daemon_step(
                    &default_socket(),
                    launchd_owns,
                    cys::factory_reset::reset_in_progress,
                    spawn_bundled_cysd,
                    |m| {
                        let _ = handle.emit("daemon-error", m);
                    },
                )
                .await;
                if result.is_err() {
                    for attempt in 1..=20u32 {
                        // ★P1-3: 완전 초기화가 진행 중이면 데몬은 **일부러** 없는 것이다.
                        // 이 루프가 그걸 모르고 "로그인 항목을 허용하세요"라는 엉뚱한 처방을
                        // 완료 모달과 나란히 띄웠다. 사유만 바로잡고 **재시도 루프만 접는다** —
                        // ★여기서 return 하면 아래 event-forwarder·온보딩까지 통째로 건너뛰어
                        // 그 앱 세션의 이벤트 파이프가 재실행 전까지 영구 사망한다(감사 확정).
                        if cys::factory_reset::reset_in_progress() {
                            let _ = handle.emit(
                                "daemon-error",
                                "완전 초기화가 진행 중입니다 — 끝난 뒤 앱을 종료했다가 다시 실행하세요.".to_string(),
                            );
                            break;
                        }
                        let _ = handle.emit(
                            "daemon-error",
                            format!("데몬 대기 중 — 재시도 {attempt}/20 (15초 간격)"),
                        );
                        if attempt == 4 {
                            let _ = handle.emit("daemon-retry-hint", ());
                        }
                        tokio::time::sleep(std::time::Duration::from_secs(15)).await;
                        match ensure_daemon().await {
                            Ok(()) => {
                                result = Ok(());
                                break;
                            }
                            // ★C-LOUD (option ii): accepts but does not answer -> announce and go on, as base did.
                            Err(e) if is_not_answering(&e) => {
                                announce_not_answering(e, |m| {
                                    let _ = handle.emit("daemon-error", m);
                                });
                                result = Ok(());
                                break;
                            }
                            Err(_) => {}
                        }
                    }
                }
                if let Err(e) = result {
                    // ★P1-3: 리셋 중이면 원인이 다르다 — 처방도 달라야 한다.
                    // ★리뷰1 m6: 로그인 항목·개발자 이름 서명자 줄은 macOS 「시스템 설정」 용어다 —
                    //   윈도우에는 그 화면도 그 이름도 없다. `cfg!(target_os="macos")` 로 문구만
                    //   가른다(윈도우 거동은 무변경 — 재시도 루프·이벤트 이름 동일).
                    let msg = if cys::factory_reset::reset_in_progress() {
                        "완전 초기화가 진행 중입니다 — 끝난 뒤 앱을 종료했다가 다시 실행하세요.".to_string()
                    } else if cfg!(target_os = "macos") {
                        format!("{e} — 데몬을 시작하지 못했습니다. 시스템 설정 → 일반 → 로그인 항목의 「백그라운드에서 허용」에서 「cys」와 개발자 이름 줄(「yoonsik choi」)을 모두 켠 뒤 앱을 다시 여세요.")
                    } else {
                        format!("{e} — 데몬을 시작하지 못했습니다. 앱을 다시 여세요.")
                    };
                    let _ = handle.emit("daemon-error", msg);
                    return;
                }
                let _ = handle.emit("daemon-ready", ());
                // event-forwarder를 먼저 띄워 init-pack 블로킹이 양방향 이벤트 파이프를 막지 않게 한다(반쪽 부팅 방지).
                spawn_event_forwarder(handle.clone(), default_socket());
                // RC-1: Windows 첫 기동 온보딩(팩+hook+autostart schtasks). 멱등.
                // 게이트(needs_onboard·위 캡처): 마커 부재(신선·직전 실패)·버전 불일치에만 실행 —
                // 평시 부트의 사이드카 스폰+전량 스윕+schtasks 재등록 비용 제거(Win11 이슈 실측).
                // 마커는 온보딩 **성공** 시에만 기록 — hook 등록 실패(init-pack rc=1)도 재시도로 수렴.
                // hook만 사후 유실된 상태(마커 무결)는 needs_gui_onboard 의 훅 실재 확인이 다음 부트에 온보딩을
                // 다시 돌려 치유한다(W-3-a · 종전엔 doctor --fix·버전 전이에 미뤘다).
                // ★W-4-b: 판정 불가 시도는 **실제로 돌기 직전에** 센다(데몬이 못 떠 여기까지 못 오면 시도가 아니다).
                // ★W-5-a: 이번 시도를 남기지 못하면 이 기동은 Capped 로 바뀐다 — 온보딩 여부는 반드시 기록 **뒤의** 계획으로 정한다.
                #[cfg(any(windows, target_os = "macos"))]
                let (onboard_plan, onboard_unrecorded) = record_gui_onboard_attempt(
                    &gui_onboard_attempts_path(),
                    env!("CARGO_PKG_VERSION"),
                    &onboard_seen,
                    onboard_plan,
                    onboard_unrecorded,
                );
                #[allow(unused_variables)] // 온보딩 경로가 없는 OS(linux CI 등)에서만 미사용
                let needs_onboard = matches!(onboard_plan, GuiOnboardPlan::Run | GuiOnboardPlan::RunCounted(_));
                #[cfg(windows)]
                let onboarded = needs_onboard && maybe_windows_onboard();
                #[cfg(windows)]
                if onboarded {
                    if let Err(e) = std::fs::write(gui_onboarded_path(), env!("CARGO_PKG_VERSION")) {
                        eprintln!("[cys-app] onboarding marker write failed (다음 부트 재시도): {e}");
                    }
                }
                // RC-17(T5): macOS 첫 기동 온보딩(팩+hook) — Windows 대칭(동일 게이트). autostart는 위 launchd.
                #[cfg(target_os = "macos")]
                let onboarded = needs_onboard && maybe_macos_onboard();
                #[cfg(target_os = "macos")]
                if onboarded {
                    if let Err(e) = std::fs::write(gui_onboarded_path(), env!("CARGO_PKG_VERSION")) {
                        eprintln!("[cys-app] onboarding marker write failed (다음 부트 재시도): {e}");
                    }
                }
                // ★W-4-c/d: 결과를 보이게 — 상한 안내(어느 파일·왜·무엇을) · 빠진 훅을 다시 넣었다는 안내.
                #[cfg(any(windows, target_os = "macos"))]
                {
                    let after = if needs_onboard { observe_gui_hooks() } else { onboard_seen.clone() };
                    for (kind, message) in gui_onboard_notices(
                        onboard_plan,
                        &onboard_seen,
                        &after,
                        onboard_marker.is_some(),
                        onboard_unrecorded.as_deref(),
                    ) {
                        push_onboard_notice(&handle, kind, message);
                    }
                }
                // ★S1 수정2(오너 2026-11-22): 걷어낸 기능이 사용자 홈에 남긴 폴더 하나를 지운다(그 경로 하나 · 멱등 · 없으면
                //   stat 한 번 — 규칙과 기록은 그 모듈 머리말). 이 자리인 이유: 안전 모드 반환(비정규 경로 기동) 뒤라 임시
                //   사본으로 뜬 앱은 지우지 않고, 이 태스크가 초기화 관문(BootWorkGuard)을 쥐고 있어 완전 초기화와 엇갈리지
                //   않으며, macOS 전용 블록 밖이라 전 OS 에서 돈다.
                retired_feedback::remove_retired_feedback_dir();
                // 업데이트 재시작 시: 새 팩(새 기능) 반영 + 노드 자동복귀(마커가 있을 때만).
                maybe_apply_pending_update(&handle);
                // ★TCC 처방(오너 2026-07-15): 폴더 권한 선제 트리거·거부 감지 안내.
                #[cfg(target_os = "macos")]
                nudge_folder_permissions(&handle);
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running aiterm");
}

#[cfg(test)]
mod close_surface_tests;

#[cfg(test)]
mod tests {
    mod b428_u9_legacy {
        include!("pack_update_legacy_tests.rs");
    }

    use super::*;

    #[test]
    fn row21_restore_sidecar_spawn_failure_is_failed() {
        // The current executable is a file, so a path beneath it cannot start a child.
        let missing = std::env::current_exe().unwrap().join("missing-restore-sidecar");
        let runtime = tokio::runtime::Runtime::new().unwrap();
        assert_eq!(
            runtime.block_on(restore_sidecar_attempt(None, missing)),
            RestoreAttempt::Failed,
        );
    }

    #[test]
    fn row21_restore_attempt_exit_classifies_unknown_separately() {
        assert_eq!(RestoreAttempt::from_exit(Some(0)), RestoreAttempt::CommandCompleted);
        assert_eq!(RestoreAttempt::from_exit(Some(1)), RestoreAttempt::Failed);
        assert_eq!(RestoreAttempt::from_exit(Some(90)), RestoreAttempt::Failed);
        assert_eq!(RestoreAttempt::from_exit(Some(91)), RestoreAttempt::Unverified);
        assert_eq!(RestoreAttempt::from_exit(None), RestoreAttempt::Unverified);
    }

    /// ★(0.14.53 WP12 · P1 · BAR B14) `--cys-probe` takes the probe path only with exactly one file argument.
    #[test]
    fn wp12_cys_probe_target_takes_exactly_one_file_argument() {
        let os = |v: &[&str]| v.iter().map(std::ffi::OsString::from).collect::<Vec<_>>();
        assert_eq!(cys_probe_target(&os(&["cys-app.exe", "--cys-probe", "C:\\p\\cys-app.ok"])), Some(std::ffi::OsStr::new("C:\\p\\cys-app.ok")));
        for argv in [
            os(&["cys-app.exe"]),
            os(&["cys-app.exe", "--cys-probe"]),
            os(&["cys-app.exe", "--cys-probe", "a", "b"]),
            os(&["cys-app.exe", "--other", "a"]),
            os(&["cys-app.exe", "a", "--cys-probe"]),
        ] {
            assert_eq!(cys_probe_target(&argv), None, "{argv:?} must keep normal startup");
        }
    }

    /// ★(0.14.53 WP12 · P1) the probe file holds exactly `cys-app <CARGO_PKG_VERSION>` - the string the NSIS probe compares.
    #[test]
    fn wp12_cys_probe_write_writes_the_exact_version_line() {
        let d = std::env::temp_dir().join(format!("cys-wp12-probe-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("cys-app.ok");
        assert_eq!(cys_probe_write(f.as_os_str()), 0);
        assert_eq!(std::fs::read_to_string(&f).unwrap(), format!("cys-app {}", env!("CARGO_PKG_VERSION")));
        assert_eq!(cys_probe_write(d.join("no-such-dir").join("x").as_os_str()), 3);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// ★(0.14.53 WP12 · P1) source order: in fn main() the probe branch sits after the bytecode seal and before
    /// tauri::Builder (so the single-instance plugin is never reached by a probe).
    #[test]
    fn wp12_cys_probe_branch_precedes_the_tauri_builder() {
        let src = include_str!("main.rs");
        let prod = &src[..src.find("#[cfg(test)]\nmod tests {").expect("test module boundary")];
        let main_at = prod.find("\nfn main() {").expect("fn main");
        let body = &prod[main_at..];
        let seal = body.find("cys::seal_python_bytecode_in_process();").expect("seal");
        let probe = body.find("if let Some(target) = cys_probe_target(").expect("probe branch");
        let builder = body.find("tauri::Builder::default()").expect("builder");
        assert!(seal < probe && probe < builder, "seal -> probe -> tauri::Builder");
    }

    #[cfg(unix)]
    fn wp12_r3_healthy_copy_control(department: bool) {
        use std::os::unix::fs::{PermissionsExt, MetadataExt};
        let root = std::env::temp_dir().join(format!("wp12-r3-copies-{}-{}", std::process::id(), department));
        let home = root.join("home with spaces 한글");
        let local = home.join(".local/bin");
        let siblings = root.join("siblings with spaces 한글");
        std::fs::create_dir_all(&local).unwrap();
        std::fs::create_dir_all(&siblings).unwrap();
        let version = env!("CARGO_PKG_VERSION");
        let pair = RotationPair { cysd: siblings.join("cysd"), cys: siblings.join("cys") };
        for (bin, path, line) in [
            ("cysd", &pair.cysd, format!("cysd {version} (build x)")),
            ("cys", &pair.cys, format!("cys {version}")),
        ] {
            std::fs::write(path, format!("#!/bin/sh\necho '{line}'\n")).unwrap();
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
            let copy = local.join(bin);
            std::fs::copy(path, &copy).unwrap();
            assert_eq!(std::fs::read(path).unwrap(), std::fs::read(&copy).unwrap(), "fixture must be byte-identical copies");
            assert_ne!(path.canonicalize().unwrap(), copy.canonicalize().unwrap(), "copies must have different realpaths");
            for candidate in [path, &copy] {
                assert_eq!(binprobe_decide(bin, &binprobe_run(candidate, std::time::Duration::from_secs(2), std::time::Duration::from_secs(1)), version), Ok(()),
                           "both copies must actually run and satisfy the version grammar");
            }
        }
        let startup = root.join("benign-startup.sh");
        std::fs::write(&startup, "echo benign-shell-startup\ntrap 'echo benign-shell-exit' EXIT\n").unwrap();
        let mut cmd = rotation_shell_command().unwrap();
        cmd.env("HOME", &home).env("PATH", format!("{}:/usr/bin:/bin", siblings.display())).env("BASH_ENV", &startup);
        let result = if department {
            prepare_department_rotation_pair(cmd, version)
        } else {
            probe_rotation_pair(&pair, version).map(|()| pair.clone())
        };
        assert!(result.is_ok(), "{} must accept healthy distinct copies: {result:?}", if department { "department" } else { "main-only" });
        let selected = result.unwrap();
        if department {
            for (selected_path, expected) in [(&selected.cysd, local.join("cysd")), (&selected.cys, local.join("cys"))] {
                let actual = std::fs::metadata(selected_path).unwrap();
                let expected = std::fs::metadata(expected).unwrap();
                assert_eq!((actual.dev(), actual.ino()), (expected.dev(), expected.ino()), "department must retain the shell-selected copy");
            }
            let command = || {
                let mut cmd = rotation_shell_command().unwrap();
                cmd.env("HOME", &home).env("PATH", format!("{}:/usr/bin:/bin", siblings.display())).env_remove("BASH_ENV");
                cmd
            };
            std::fs::write(local.join("cys"), "#!/bin/sh\nexit 126\n").unwrap();
            assert_eq!(prepare_department_rotation_pair(command(), version), Err("new_daemon_blocked:cys:rc:126".to_string()),
                       "selected CLI must be probed too, not the healthy sibling");
            std::fs::write(local.join("cysd"), "#!/bin/sh\necho 'cysd 0.0.0 (build old)'\n").unwrap();
            std::fs::write(local.join("cys"), "#!/bin/sh\necho 'cys 0.0.0'\n").unwrap();
            assert_eq!(prepare_department_rotation_pair(command(), version), Err("new_daemon_blocked:cysd:grammar".to_string()),
                       "selected pair must match the app version, not merely match each other");
        } else {
            assert_eq!(selected, pair, "main must keep its native siblings");
            std::fs::write(local.join("cysd"), "#!/bin/sh\nexit 126\n").unwrap();
            assert_eq!(probe_rotation_pair(&pair, version), Ok(()), "unrunnable department shadow must not affect main-only probe");
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn wp12_r3_path_records_have_their_own_bounded_budget() {
        let prefix = if cfg!(windows) { "C:/" } else { "/" };
        let record = format!("cys-rotation-pair\t{}{}\t{}{}", prefix, "a".repeat(5000), prefix, "b".repeat(5000));
        assert!(binprobe_read_line(record.as_bytes()).is_err(), "version output keeps its 4096-byte cap");
        let line = binprobe_read_line_limit(record.as_bytes(), 262144).unwrap();
        assert!(rotation_pair_from_output(&line).is_ok(), "two paths must not inherit the short version-line cap");
        assert!(rotation_pair_from_output(&format!("benign prelude\n{record}\nbenign exit\n")).is_ok(), "ordinary shell output is not path data");
        #[cfg(unix)]
        {
            let file = std::env::temp_dir().join(format!("wp12-r3-long-path-record-{}", std::process::id()));
            std::fs::write(&file, &record).unwrap();
            let mut cmd = std::process::Command::new("/bin/cat");
            cmd.arg(&file); no_console(&mut cmd);
            assert!(rotation_check_shell(cmd).is_ok(), "the real resolver capture must use the path-record budget");
            std::fs::remove_file(file).unwrap();
        }
        assert!(binprobe_read_line_limit(vec![b'x'; 262145].as_slice(), 262144).is_err(), "path output stays bounded");
        for invalid in ["ok", "cys-rotation-pair\trelative\t/absolute", "cys-rotation-pair\t/one\t", "cys-rotation-pair\t/one\t/two\t/three"] {
            assert!(rotation_pair_from_output(invalid).is_err(), "malformed path output must refuse: {invalid}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn wp12_r3_healthy_copies_main_only() { wp12_r3_healthy_copy_control(false); }

    #[cfg(unix)]
    #[test]
    fn wp12_r3_healthy_copies_department() { wp12_r3_healthy_copy_control(true); }

    #[cfg(unix)]
    #[test]
    fn wp12_r2_shell_shadow_refuses_before_drain_and_preserves_old_process() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        // ★The product binds the pair to the executables **actually used**: rotation_absolute_executable
        //   canonicalizes (`:7739`) and the shell resolver's realpath does the same (34a979f9). A macOS
        //   runner's TMPDIR is /var/folders/… — a symlink to /private/var — so a fixture root taken raw
        //   from temp_dir() can never equal the resolved pair, and `:9522` below compares paths. Resolve
        //   the root once, before anything derives from it; a canonical TMPDIR makes this a no-op.
        let root = std::env::temp_dir().join(format!("wp12-r2-path-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let home = root.join("home");
        let local = home.join(".local/bin");
        let siblings = root.join("siblings");
        std::fs::create_dir_all(&local).unwrap();
        std::fs::create_dir_all(&siblings).unwrap();
        let log = root.join("calls");
        let write_bin = |path: &std::path::Path, body: &str| {
            std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        let pair = RotationPair { cysd: siblings.join("cysd"), cys: siblings.join("cys") };
        write_bin(&pair.cysd, "echo 'cysd 0.14.53 (build x)'");
        write_bin(&pair.cys, &format!("echo \"$1\" >> '{}'; echo 'cys 0.14.53'", log.display()));
        write_bin(&local.join("cysd"), "exit 126");
        symlink(&pair.cys, local.join("cys")).unwrap();
        let socket = root.join("old.sock");
        std::fs::write(&socket, b"old-serving-socket").unwrap();
        let mut sleeper = std::process::Command::new("/bin/sleep");
        sleeper.arg("60");
        no_console(&mut sleeper);
        struct Reap(std::process::Child);
        impl Drop for Reap { fn drop(&mut self) { let _ = self.0.kill(); let _ = self.0.wait(); } }
        let mut old = Reap(sleeper.spawn().unwrap());
        let command = || {
            let mut cmd = rotation_shell_command().unwrap();
            cmd.env("HOME", &home).env("PATH", format!("{}:/usr/bin:/bin", siblings.display()));
            cmd.env_remove("BASH_ENV");
            cmd
        };
        let failed_os = root.join("failed-os.sh");
        std::fs::write(&failed_os, "echo benign-startup\ntrap 'echo benign-exit' EXIT\nuname(){ return 127; }\n").unwrap();
        let mut os_command = command();
        os_command.env("BASH_ENV", &failed_os);
        assert!(rotation_check_shell(os_command).unwrap_err().starts_with("new_daemon_blocked:probe:os-detection-failed"),
                "OS detection refusal must occur before any drain too");
        let result = prepare_department_rotation_pair(command(), "0.14.53");
        assert_eq!(result, Err("new_daemon_blocked:cysd:rc:126".to_string()), "selected shadow must be probed and refused before drain");
        if result.is_ok() {
            let mut drain = std::process::Command::new(&pair.cys);
            drain.arg("drain"); no_console(&mut drain); let _ = drain.status();
        }
        assert!(!log.exists(), "no candidate call or drain before resolution verdict");
        assert!(old.0.try_wait().unwrap().is_none(), "old daemon must remain alive");
        assert_eq!(std::fs::read(&socket).unwrap(), b"old-serving-socket");
        std::fs::remove_file(local.join("cysd")).unwrap();
        symlink(&pair.cysd, local.join("cysd")).unwrap();
        assert_eq!(prepare_department_rotation_pair(command(), "0.14.53"), Ok(pair.clone()), "healthy aliases resolve to the selected pair");
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "--version\n", "only the selected CLI version probe ran, not drain");
        drop(old);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn wp12_r2_resolver_result_and_cleanup_are_fail_closed() {
        let mut command = std::process::Command::new("/bin/sh");
        command.args(["-c", "printf 'cys 0.14.52'"]);
        no_console(&mut command);
        assert_eq!(rotation_check_shell(command), Err("new_daemon_blocked:pair:resolver-output".to_string()),
                   "only a valid absolute two-path record can pass");
        let mut command = std::process::Command::new("/bin/sh");
        command.args(["-c", "exec sleep 30"]);
        no_console(&mut command);
        assert_eq!(binprobe_command_run(command, true, std::time::Duration::from_millis(100), std::time::Duration::from_secs(2)),
                   BinProbeRun::TimeoutUnconfirmed, "shell exit is not proof about interpreter descendants");
    }

    #[cfg(unix)]
    #[test]
    fn wp12_r2_restore_executes_the_supplied_cli() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("wp12-r2-restore-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let cli = root.join("checked-cli");
        let log = root.join("calls");
        let socket = root.join("isolated.sock");
        std::fs::write(&cli, format!("#!/bin/sh\nprintf '%s|%s|%s' \"$*\" \"$CYS_NO_AUTOSTART\" \"$CYS_SOCKET\" > '{}'\n", log.display())).unwrap();
        std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o755)).unwrap();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        assert!(runtime.block_on(run_sidecar_restore_using(Some(socket.clone()), cli)), "checked restore CLI must run");
        assert_eq!(std::fs::read_to_string(log).unwrap(), format!("restore --include-master|1|{}", socket.display()));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn wp12_r2_pair_binding_and_preflight_are_on_the_production_path() {
        let source = include_str!("main.rs");
        let production = source.split("#[cfg(test)]\nmod tests {").next().unwrap();
        let body = |head: &str| {
            let at = production.find(head).unwrap();
            &production[at..at + production[at..].find("\n}\n").unwrap()]
        };
        let native = body("fn prepare_native_rotation_binaries_blocking(");
        assert!(native.contains("probe_rotation_pair(&pair,"), "native pair must be run-probed");
        assert!(!native.contains("rotation_shell") && !native.contains("department"), "native preparation must not inspect shell selection");
        let prepare = body("fn prepare_department_rotation_pair(");
        assert!(prepare.find("let pair = rotation_check_shell(command)?;").unwrap()
            < prepare.find("probe_rotation_pair(&pair, version)?;").unwrap(), "run the selected shell pair before returning it");
        assert!(body("fn prepare_department_rotation_binaries_blocking(").contains(
            "prepare_department_rotation_pair(rotation_shell_command()?, env!(\"CARGO_PKG_VERSION\")).map(Some)"),
            "department wrapper must use actual shell selection");
        assert!(body("async fn prepare_department_rotation_binaries(").contains("spawn_blocking(prepare_department_rotation_binaries_blocking)"));
        assert!(body("async fn prepare_native_rotation_binaries(").contains("spawn_blocking(prepare_native_rotation_binaries_blocking)"));
        let dept = body("async fn rotate_dept_daemon(");
        assert!(dept.find("let pair = prepare_department_rotation_binaries().await?;").unwrap()
            < dept.find(".arg(\"drain\")").unwrap(), "pair binding precedes department drain");
        assert!(dept.contains("pair.as_ref().map(|p| p.cys.clone())"), "drain uses bound CLI");
        assert!(dept.contains("let cys = restore_cys.clone();"), "drain clones the same retained CLI");
        assert!(dept.contains("run_sidecar_restore_using(Some(sock.clone()), restore_cys).await"),
                "post-rotation restore must keep the checked CLI too");
        assert!(!body("async fn run_sidecar_restore_using(").contains("resolve_sidecar"), "bound restore never resolves again");
        assert!(dept.contains("cmd.arg(\"--rotation-pair\").arg(&pair.cysd).arg(&pair.cys)"), "shell receives exactly the checked pair");
        let main = body("async fn rotate_daemon(");
        assert!(main.contains("let pair = prepare_native_rotation_binaries().await?;"), "main-only must use native preparation");
        assert!(main.contains("spawn_rotation_cysd(&pair.cysd)"), "main spawn uses the checked native daemon");
        assert!(main.contains("pair.as_ref().map(|p| p.cys.clone())"), "main drain uses checked native CLI");
        let targets = body("fn probe_rotation_targets(");
        assert!(targets.contains("if include_main { prepare_native_rotation_binaries_blocking()?; }"));
        assert!(targets.contains("if include_departments { prepare_department_rotation_binaries_blocking()?; }"));
    }

    #[test]
    fn wp12_binprobe_cleanup_transitions() {
        use std::collections::VecDeque;
        use std::io::{Error, ErrorKind};
        let z = std::time::Duration::ZERO;
        // First wait fails after spawn; cleanup must still kill and confirm before returning the wait error.
        for confirmed in [true, false] {
            let mut steps = VecDeque::from([
                (BinProbeOp::Poll, Err(Error::new(ErrorKind::Other, "poll failed"))),
                (BinProbeOp::Kill, Err(Error::new(ErrorKind::PermissionDenied, "kill failed"))),
                (BinProbeOp::Poll, Ok(if confirmed { Some(0) } else { None })),
            ]);
            let got = binprobe_observe(|op| {
                let (want, result) = steps.pop_front().expect("unexpected process operation");
                assert_eq!(op, want, "wait failure must kill then confirm");
                result
            }, z, z);
            let want = if confirmed { BinProbeRun::SpawnError("wait:-1".into()) } else { BinProbeRun::TimeoutUnconfirmed };
            assert_eq!(got, want, "wait-error cleanup confirmation controls the result");
            assert!(steps.is_empty(), "wait-error cleanup was skipped");
        }
        // Timeout plus failed kill still requires confirmation; its return code is never a probe success.
        for outcome in [Ok(Some(0)), Ok(None), Err(Error::new(ErrorKind::Other, "confirmation failed"))] {
            let confirmed = matches!(&outcome, Ok(Some(_)));
            let mut steps = VecDeque::from([
                (BinProbeOp::Poll, Ok(None)),
                (BinProbeOp::Kill, Err(Error::new(ErrorKind::PermissionDenied, "kill failed"))),
                (BinProbeOp::Poll, outcome),
            ]);
            let got = binprobe_observe(|op| {
                let (want, result) = steps.pop_front().expect("unexpected process operation");
                assert_eq!(op, want, "timeout must kill then confirm");
                result
            }, z, z);
            assert_eq!(got, if confirmed { BinProbeRun::Timeout } else { BinProbeRun::TimeoutUnconfirmed },
                       "unconfirmed termination must remain distinct");
            assert!(steps.is_empty(), "timeout cleanup was skipped");
        }
        let mut calls = 0;
        assert_eq!(binprobe_observe(|op| { calls += 1; assert_eq!(op, BinProbeOp::Poll); Ok(Some(7)) }, z, z),
                   BinProbeRun::Exited { code: 7, stdout: String::new() });
        assert_eq!(calls, 1, "exited child must not be killed");
    }

    #[test]
    fn wp12_binprobe_output_is_bounded_and_read_errors_refuse() {
        let large = vec![b'x'; 4097];
        assert!(binprobe_read_line(&large[..]).is_err(), "oversized first line must refuse");
        let mut good = b"cys 0.14.53\n".to_vec();
        good.extend(&large);
        assert_eq!(binprobe_read_line(&good[..]).unwrap(), "cys 0.14.53", "only first line matters");
        struct Broken;
        impl std::io::Read for Broken {
            fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
                Err(std::io::Error::new(std::io::ErrorKind::Other, "read failed"))
            }
        }
        assert!(binprobe_read_line(Broken).is_err(), "output read failure must refuse");
        let failed = binprobe_attach_output(BinProbeRun::Exited { code: 0, stdout: String::new() }, || {
            Err(std::io::Error::new(std::io::ErrorKind::Other, "read failed"))
        });
        assert_eq!(failed, BinProbeRun::SpawnError("output:read failed".into()), "runner must propagate output refusal");
        assert_eq!(binprobe_attach_output(BinProbeRun::TimeoutUnconfirmed, || panic!("unconfirmed child output read")),
                   BinProbeRun::TimeoutUnconfirmed);
        assert_eq!(binprobe_attach_output(BinProbeRun::Exited { code: 0, stdout: String::new() }, || Ok("cys 0.14.53".into())),
                   BinProbeRun::Exited { code: 0, stdout: "cys 0.14.53".into() });
    }

    #[test]
    fn wp12_binprobe_join_failure_keeps_refusal_prefix() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let failure = rt.block_on(async {
            tokio::task::spawn_blocking(|| -> Result<(), String> { panic!("probe worker failed") }).await
        });
        assert!(binprobe_join_result(failure).unwrap_err().starts_with("new_daemon_blocked:probe:worker-error:"),
                "worker failure must latch rather than retry");
        assert_eq!(binprobe_join_result(Ok(Ok(()))), Ok(()));
        let blocked = "new_daemon_blocked:cys:timeout".to_string();
        assert_eq!(binprobe_join_result::<()>(Ok(Err(blocked.clone()))), Err(blocked), "refusal text is unchanged");
    }

    /// ★(0.14.53 WP12 · P2 · DESIGN-R2 G1.5 T3) H's decision over the shared vector file (also read by the cys-dept
    /// shell twin's test), for this crate's version and a fixed one; every non-pass carries the one UI prefix.
    #[test]
    fn wp12_binprobe_decide_over_shared_vectors() {
        let vectors: Value =
            serde_json::from_str(include_str!("../../scripts/tests/fixtures/binprobe-vectors.json")).expect("vector file");
        let mut seen = 0;
        for v in [env!("CARGO_PKG_VERSION"), "0.14.53"] {
            let other = if v == "9.9.9" { "9.9.8" } else { "9.9.9" };
            for bin in ["cysd", "cys"] {
                for (kind, want_ok) in [("accept", true), ("reject", false)] {
                    for t in vectors[bin][kind].as_array().expect("vector list") {
                        let text = t.as_str().unwrap().replace("{V}", v).replace("{OTHER}", other);
                        let got = binprobe_decide(bin, &BinProbeRun::Exited { code: 0, stdout: text.clone() }, v);
                        if want_ok {
                            assert_eq!(got, Ok(()), "{bin} must accept {text:?}");
                        } else {
                            assert_eq!(got, Err(format!("new_daemon_blocked:{bin}:grammar")), "{bin} must reject {text:?}");
                        }
                        seen += 1;
                    }
                }
            }
        }
        assert!(seen >= 50, "the vector file looks truncated ({seen} cases)");
        let good = BinProbeRun::Exited { code: 3, stdout: "cys 0.14.53\n".into() };
        assert_eq!(binprobe_decide("cys", &good, "0.14.53"), Err("new_daemon_blocked:cys:rc:3".into()), "exit code is checked first");
        assert_eq!(binprobe_decide("cysd", &BinProbeRun::SpawnError("1260".into()), "0.14.53"), Err("new_daemon_blocked:cysd:error:1260".into()));
        assert_eq!(binprobe_decide("cysd", &BinProbeRun::Timeout, "0.14.53"), Err("new_daemon_blocked:cysd:timeout".into()));
        assert_eq!(
            binprobe_decide("cys", &BinProbeRun::TimeoutUnconfirmed, "0.14.53"),
            Err("new_daemon_blocked:cys:cleanup-unconfirmed".into())
        );
        // off Windows H changes nothing (the probe is the SAC/App Control guard)
        if !cfg!(windows) {
            assert_eq!(probe_rotation_targets(true, true), Ok(()));
        }
    }

    /// ★(0.14.53 WP12 · P2 · codex R2-F2) the runner's bound covers termination: a sleeper is killed after the limit and
    /// confirmed gone (Timeout) well inside limit + term; output, exit code and a missing file are classified.
    #[cfg(unix)]
    #[test]
    fn wp12_binprobe_run_bounds_kill_and_classifies() {
        use std::os::unix::fs::PermissionsExt;
        let d = std::env::temp_dir().join(format!("cys-wp12-binprobe-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let script = |name: &str, body: &str| {
            let p = d.join(name);
            std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            p
        };
        let ms = std::time::Duration::from_millis;
        let t0 = std::time::Instant::now();
        assert_eq!(binprobe_run(&script("sleeper", "exec sleep 30"), ms(300), ms(3000)), BinProbeRun::Timeout);
        assert!(t0.elapsed() < ms(3300), "kill + confirmation stayed inside limit + term ({:?})", t0.elapsed());
        assert_eq!(
            binprobe_run(&script("ok", "echo 'cysd 0.14.53 (build abc)'"), ms(5000), ms(1000)),
            BinProbeRun::Exited { code: 0, stdout: "cysd 0.14.53 (build abc)".into() }
        );
        assert!(matches!(binprobe_run(&script("rc", "exit 7"), ms(5000), ms(1000)), BinProbeRun::Exited { code: 7, .. }));
        assert!(matches!(binprobe_run(&d.join("missing"), ms(5000), ms(1000)), BinProbeRun::SpawnError(_)));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// ★(0.14.53 WP12 · P2 · DESIGN-R2 G1.2/G1.5) source order: in both rotate commands H runs after the session guard
    /// and before the drain, the restore marker and the stop (main) / the cys-dept rotate call (department).
    #[test]
    fn wp12_rotation_probe_precedes_drain_marker_and_stop() {
        let src = include_str!("main.rs");
        let prod = &src[..src.find("#[cfg(test)]\nmod tests {").expect("test module boundary")];
        let body = |head: &str| {
            let at = prod.find(head).unwrap_or_else(|| panic!("{head} missing"));
            &prod[at..at + prod[at..].find("\n}\n").expect("fn end")]
        };
        for (head, after_guard, laters) in [
            ("async fn rotate_daemon(", "live_sessions:unknown", &[".arg(\"drain\")", "pending_restore_path()", "stop_running_daemon().await"][..]),
            ("async fn rotate_dept_daemon(", "live_sessions:unknown", &[".arg(\"drain\")", ".arg(\"rotate\")"][..]),
        ] {
            let call = if head.contains("rotate_dept_daemon") { "prepare_department_rotation_binaries().await?;" } else { "prepare_native_rotation_binaries().await?;" };
            let b = body(head);
            assert_eq!(b.matches(call).count(), 1, "{head}: exactly one H call");
            let at = b.find(call).unwrap();
            assert!(b.find(after_guard).unwrap() < at, "{head}: H runs after the session guard");
            for later in laters {
                let l = b.find(later).unwrap_or_else(|| panic!("{head}: {later} missing"));
                assert!(at < l, "{head}: H must precede {later}");
            }
        }
        let registration = prod.find("tauri::generate_handler![").expect("command registration");
        let handlers = &prod[registration..];
        let handlers = &handlers[..handlers.find("])").expect("registration end")];
        assert!(handlers.split(|c: char| c == ',' || c.is_whitespace()).any(|word| word == "probe_rotation_binaries"),
                "manual pre-probe must be registered");

    }

    #[test]
    fn wp12_rotation_script_refusal_is_propagated_unchanged() {
        let stderr = include_bytes!("../../scripts/tests/fixtures/cys-dept-binprobe-stderr.txt");
        #[cfg(unix)]
        let failed = { use std::os::unix::process::ExitStatusExt; std::process::ExitStatus::from_raw(12 << 8) };
        #[cfg(windows)]
        let failed = { use std::os::windows::process::ExitStatusExt; std::process::ExitStatus::from_raw(12) };
        let output = |status, bytes: &[u8]| std::process::Output { status, stdout: Vec::new(), stderr: bytes.to_vec() };
        assert_eq!(rotation_script_output(output(failed, stderr)).unwrap_err(), String::from_utf8_lossy(stderr).into_owned(),
                   "actual shell exit-12 stderr must reach the UI unchanged");
        assert_eq!(rotation_script_output(output(failed, b"ordinary error")).unwrap_err(), "ordinary error");
        #[cfg(unix)]
        let passed = { use std::os::unix::process::ExitStatusExt; std::process::ExitStatus::from_raw(0) };
        #[cfg(windows)]
        let passed = { use std::os::windows::process::ExitStatusExt; std::process::ExitStatus::from_raw(0) };
        assert!(rotation_script_output(output(passed, b"")).is_ok());
        let source = include_str!("main.rs");
        let at = source.find("async fn rotate_dept_daemon(").unwrap();
        let body = &source[at..at + source[at..].find("\n}\n").unwrap()];
        assert!(body.contains("let out = rotation_script_output(out)?;"), "wrapper must consume the measured propagation helper");
    }

    #[test]
    fn wp12_binprobe_every_failure_uses_the_prefix_for_both_binaries() {
        for bin in ["cysd", "cys"] {
            for (run, reason) in [
                (BinProbeRun::Exited { code: 0, stdout: String::new() }, "grammar"),
                (BinProbeRun::Exited { code: 7, stdout: String::new() }, "rc:7"),
                (BinProbeRun::SpawnError("5".into()), "error:5"),
                (BinProbeRun::SpawnError("tempfile:13".into()), "error:tempfile:13"),
                (BinProbeRun::SpawnError("wait:-1".into()), "error:wait:-1"),
                (BinProbeRun::SpawnError("output:read failed".into()), "error:output:read failed"),
                (BinProbeRun::Timeout, "timeout"),
                (BinProbeRun::TimeoutUnconfirmed, "cleanup-unconfirmed"),
            ] {
                assert_eq!(binprobe_decide(bin, &run, "0.14.53"), Err(format!("new_daemon_blocked:{bin}:{reason}")),
                           "every refusal must reach the latch: {bin} {reason}");
            }
        }
    }

    /// ★K2-03(2026-09-17 한글 사용자명 감사) 회귀 핀: UTF-8 BOM 이 붙은 카탈로그/레지스트리를 판독한다.
    /// 한국어 Windows 편집기의 "UTF-8(BOM)" 저장이 `serde_json` 에서 문법 오류였다 — 벗기면 파싱되고,
    /// BOM 뒤의 바이트(한글 표시명 포함)와 값 안의 U+FEFF 는 건드리지 않는다.
    #[test]
    fn k2_03_bom_catalog_is_readable_and_bytes_after_bom_are_untouched() {
        let bom = "\u{FEFF}{\"departments\":{\"sales-kr\":{\"display\":\"영업부(한국)\"}}}";
        assert!(
            serde_json::from_str::<Value>(bom).is_err(),
            "serde 가 BOM 을 받아들인다면 이 핀의 전제가 바뀐 것이다 — 헬퍼 필요성을 재검토"
        );
        let v: Value = serde_json::from_str(strip_utf8_bom(bom)).expect("BOM 을 벗기면 파싱된다");
        assert_eq!(v["departments"]["sales-kr"]["display"], "영업부(한국)");
        assert_eq!(strip_utf8_bom("{}"), "{}", "BOM 없는 입력은 그대로");
        assert_eq!(strip_utf8_bom(""), "");
        assert_eq!(strip_utf8_bom("a\u{FEFF}b"), "a\u{FEFF}b", "값 안의 U+FEFF 는 보존");
        assert_eq!(strip_utf8_bom("\u{FEFF}\u{FEFF}x"), "\u{FEFF}x", "선두 1개만 벗긴다(그 뒤는 데이터)");
    }

    /// ★U16(0.14.41) 배선 핀: 팀 제안 생성은 ①lib 검증 ②기본 데몬 feed.list 대조(match_pending)를
    /// **스폰 전에** 끝내고 ③같은 `cys-dept allocate` 에 `--team-spec-b64` 하나만 더한다. 이 커맨드는
    /// feed 응답을 하지 않는다(allow 는 UI 가 생성 성공 뒤에만 — 실패 시 카드 pending 유지).
    #[test]
    fn u16_team_spec_allocate_verifies_before_spawn() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/main.rs");
        let src = std::fs::read_to_string(&path).expect("main.rs");
        let body = &src[..src.find("#[cfg(test)]\nmod tests {").expect("테스트 모듈 경계 소실")];
        let a = body.find("async fn allocate_dept_daemon(").expect("allocate_dept_daemon 소실");
        let end = a + body[a..].find("\n}\n").expect("함수 끝");
        let f = &body[a..end];
        let v = f.find("cys::team_spec::validate(").expect("lib 검증 부재");
        let m = f.find("cys::team_spec::match_pending(").expect("생성 직전 feed 대조 부재(TOCTOU)");
        let sp = f.find("spawn_blocking").expect("spawn 부재");
        assert!(v < sp && m < sp, "검증·대조가 스폰보다 뒤에 있다");
        assert!(f.contains("\"--team-spec-b64\""), "allocate 인자 부재");
        assert!(f.contains("cys::team_spec::to_b64("), "b64 인코더(lib SOT) 우회");
        assert!(!f.contains("feed.reply"), "생성 커맨드가 feed 응답까지 하면 실패 시 카드가 사라진다");
        assert!(f.contains("catalog_key.is_some() || team_spec.is_some()"), "팀 경로 실패 코드 형식(dept-create:) 누락");
    }

    /// ★REVIEW1 M-1(major): 팩 버전 어긋남 fail-open 수리 배선 핀. 스폰 **전** 능력 확인
    /// (`dept_tool_supports_team_spec`)과 스폰 **뒤** 사후 조건(`dept_team_proposal_id` ==
    /// spec.id)이 둘 다 있어야, 구버전 cys-dept 가 `--team-spec-b64` 를 무시하고 rc=0 으로
    /// "보통 팀"을 만들어도 이 함수가 성공으로 잘못 보고하지 않는다. 표시명 폴백도 사후 조건이
    /// 통과했을 때만 쓴다(폴백이 실패를 가리는 것을 반박 M-1 이 지적했다).
    #[test]
    fn u16_m1_pack_version_skew_checked_before_and_after_spawn() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/main.rs");
        let src = std::fs::read_to_string(&path).expect("main.rs");
        let body = &src[..src.find("#[cfg(test)]\nmod tests {").expect("테스트 모듈 경계 소실")];
        let a = body.find("async fn allocate_dept_daemon(").expect("allocate_dept_daemon 소실");
        let end = a + body[a..].find("\n}\n").expect("함수 끝");
        let f = &body[a..end];
        let sp = f.find("spawn_blocking").expect("spawn 부재");
        let cap = f
            .find("dept_tool_supports_team_spec(")
            .expect("스폰 전 능력 확인 부재(REVIEW1 M-1 ① — 팩이 구버전이면 여기서 막아야 한다)");
        assert!(cap < sp, "능력 확인이 스폰보다 뒤에 있다 — TOCTOU 로 무의미해진다");
        let post = f
            .find("dept_team_proposal_id(")
            .expect("사후 조건 확인 부재(REVIEW1 M-1 ② — 등재의 team_proposal_id 대조가 없다)");
        assert!(post > sp, "사후 조건은 스폰 **뒤** 등재를 봐야 하므로 스폰보다 앞이면 안 된다");
        let post_seg = &f[post..];
        assert!(post_seg.contains("tpid == spec.id"), "레지스트리 team_proposal_id 를 이 제안 id 와 대조하지 않는다");
        assert!(
            post_seg.find("dept_display_name(").map(|i| i < post_seg.find("_ =>").unwrap_or(usize::MAX)).unwrap_or(false),
            "표시명 판독이 사후 조건 성공 분기 밖(폴백이 실패를 가릴 수 있다)"
        );
        assert!(
            post_seg.contains("dept-create:2:"),
            "사후 조건 실패가 dept-create: 형식 오류로 UI 에 전달되지 않는다"
        );
    }

    // ───────── ★0.14.43(GU) 「팀 직접 만들기」 진행 표시 — 단계 표지 파서 · 표지 제거 · 스트리밍 실행기 검체 ─────────
    //
    // 규칙(티켓): 자식은 **임시 디렉터리의 셸 스크립트(`/bin/sh`)** 뿐이다 — 실제 cys-dept·cys·cysd 는 띄우지 않는다. 실행기 실측 검체는 unix 전용(`#[cfg(unix)]`)이고,
    // 파서·표지 제거·판독기(`pump_dept_stderr` — 메모리 리더 위에서)·소스 핀은 모든 플랫폼에서 돈다. 교착을 재는 검체는 감시 스레드(`gu_within`)로 감싼다 —
    // 멈추면 영원히 기다리지 않고 실패한다.

    /// 단계 표지 파서의 입력 벡터 — **ui/src/deptprogress.test.ts 의 표와 같은 표**다(그 검체가 이 표를 소스에서 읽어 자기 표와 대조하고 `parseDeptStageLine` 으로도 돌린다
    /// → 두 언어의 파서가 같은 입력에서 같은 답을 낸다). 형식 `[줄, 기대 키 | null]`(JSON). 표를 고치면 두 검체를 함께 고쳐야 한다.
    const GU_STAGE_VECTORS: &str = r##"[
 ["[cys-dept] @stage reserve", "reserve"],
 ["[cys-dept] @stage probe", "probe"],
 ["[cys-dept] @stage spawn", "spawn"],
 ["[cys-dept] @stage wait", "wait"],
 ["[cys-dept] @stage up", "up"],
 ["[cys-dept] @stage seat", "seat"],
 ["[cys-dept] @stage done", "done"],
 ["[cys-dept] @stage reserve\n", "reserve"],
 ["[cys-dept] @stage reserve\r\n", "reserve"],
 ["[cys-dept] @stage reserve\r", "reserve"],
 ["[cys-dept] @stage a1_b-2", "a1_b-2"],
 ["[cys-dept] @stage -", "-"],
 ["[cys-dept] @stage _", "_"],
 ["[cys-dept] @stage 7", "7"],
 ["[cys-dept] @stage abcdefghijklmnopqrstuvwxyz012345", "abcdefghijklmnopqrstuvwxyz012345"],
 ["[cys-dept] @stage abcdefghijklmnopqrstuvwxyz0123456", null],
 ["[cys-dept] @stage ", null],
 ["[cys-dept] @stage", null],
 ["[cys-dept] @stage reserve ", null],
 ["[cys-dept] @stage  reserve", null],
 ["[cys-dept] @stage re serve", null],
 ["[cys-dept] @stage Reserve", null],
 ["[cys-dept] @stage RESERVE", null],
 ["[cys-dept] @stage 예약", null],
 ["[cys-dept] @stage rés", null],
 ["[cys-dept] @stage a.b", null],
 ["[cys-dept] @stage a/b", null],
 ["[cys-dept] @stage a\u0000b", null],
 ["[cys-dept] @stage reserve\n\n", null],
 ["[cys-dept] @stage reserve\r\r\n", null],
 ["[cys-dept] @stage reserve extra", null],
 ["[cys-dept] @stage=reserve", null],
 ["[cys-dept] stage reserve", null],
 ["cys-dept @stage reserve", null],
 ["[cys-dept]  @stage reserve", null],
 [" [cys-dept] @stage reserve", null],
 ["x [cys-dept] @stage reserve", null],
 ["[CYS-DEPT] @stage reserve", null],
 ["[cys-dept] @STAGE reserve", null],
 ["[cys-dept] allocate 완료", null],
 ["", null],
 ["\n", null]
]"##;

    /// 단계 표지 파서 — ts 와 같은 벡터표(위)를 그대로 돌린다. 키는 영소문자·숫자·`_`·`-` 1~32자만, 줄 끝의 `\n`·`\r\n`·`\r` 은 한 번만 견딘다.
    #[test]
    fn gu_parse_dept_stage_line_vectors_match_ts() {
        let table: Vec<(String, Option<String>)> = serde_json::from_str::<Vec<(String, Option<String>)>>(GU_STAGE_VECTORS).expect("벡터표 JSON");
        assert!(table.len() >= 35, "벡터표가 줄었다({}) — 두 언어가 같은 표를 잰다는 전제가 약해진다", table.len());
        for (line, want) in &table {
            assert_eq!(parse_dept_stage_line(line), want.as_deref(), "입력 {line:?}");
        }
        // 팩이 내는 7키는 전부 (줄바꿈 유무 무관) 그대로 나온다.
        for key in ["reserve", "probe", "spawn", "wait", "up", "seat", "done"] {
            assert_eq!(parse_dept_stage_line(&format!("[cys-dept] @stage {key}\n")), Some(key));
        }
    }

    /// 표지 제거 — 표지 줄만 빠지고 나머지 바이트·순서·줄바꿈(CRLF 포함)은 그대로다. 마지막 줄이 줄바꿈 없는 표지여도 빠진다.
    #[test]
    fn gu_strip_stage_lines_removes_only_marker_lines_and_preserves_the_rest() {
        let cases: &[(&str, &str)] = &[
            ("", ""),
            ("[cys-dept] @stage reserve\n", ""),
            ("a\n[cys-dept] @stage reserve\nb\n", "a\nb\n"),
            ("a\r\n[cys-dept] @stage reserve\r\nb\r\n", "a\r\nb\r\n"),
            ("a\n[cys-dept] @stage done", "a\n"),
            ("x\ny", "x\ny"),
            ("no newline at all", "no newline at all"),
            ("ERROR [cys-dept] @stage reserve\n", "ERROR [cys-dept] @stage reserve\n"),
            (" [cys-dept] @stage reserve\n", " [cys-dept] @stage reserve\n"),
            ("[cys-dept] @stage a\n[cys-dept] @stage b\n", ""),
            ("\n\n[cys-dept] @stage x\n\n", "\n\n\n"),
            ("[cys-dept] 예약 완료\n[cys-dept] @stage seat\n끝", "[cys-dept] 예약 완료\n끝"),
            ("[cys-dept] @stage Reserve\n", "[cys-dept] @stage Reserve\n"),
            ("[cys-dept] @stage \n", "[cys-dept] @stage \n"),
            ("[cys-dept] @stage reserve\r\r\n", "[cys-dept] @stage reserve\r\r\n"),
        ];
        for (input, want) in cases {
            let got = strip_stage_lines(input);
            assert_eq!(&got, want, "입력 {input:?}");
            assert_eq!(strip_stage_lines(&got), got, "두 번 걸러도 같아야 한다(멱등): {input:?}");
        }
        // 풀 조합 — 표지 아닌 조각은 전부(순서 그대로) 남고 표지 조각만 빠진다.
        let pool = [
            "[cys-dept] @stage reserve",
            "[cys-dept] allocate 완료",
            "plain",
            "[cys-dept] @stage Done",
            "",
            "[cys-dept] ERROR: x 데몬 기동 실패 (대기 예산 12초 · 실제 약 13초)",
            "[cys-dept] @stage up",
        ];
        let mut seed: u32 = 0x1234_5678;
        for round in 0..200 {
            let mut input = String::new();
            let mut want = String::new();
            for _ in 0..(1 + round % 9) {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                let seg = pool[(seed as usize) % pool.len()];
                let end = if seed & 0x100 == 0 { "\n" } else { "\r\n" };
                let full = format!("{seg}{end}");
                if parse_dept_stage_line(&full).is_none() {
                    want.push_str(&full);
                }
                input.push_str(&full);
            }
            assert_eq!(strip_stage_lines(&input), want, "round {round}: {input:?}");
        }
    }

    /// ★실패 사유가 화면의 앞 300자 안에 온전히 들어온다 — 표지 6줄 + 실패 줄(팩이 실제로 내는 꼬리 포함)로 된 stderr 를 실행기에 통과시킨 결과로
    /// `dept-create:<code>:<stderr>`(allocate_dept_daemon 이 만드는 그 모양)를 짓고, 화면(ui/src/teamproposal.ts `teamCreateErrorText` — trim 한 뒤 **앞 300자**)이
    /// 보는 만큼을 잘라 본다. 통제: 표지를 안 걷었다면 같은 입력은 사유가 잘린다(이 검체에 이빨이 있다).
    #[cfg(unix)]
    #[test]
    fn gu_failure_reason_survives_the_first_300_chars_after_marker_strip() {
        let reason = "[cys-dept] ERROR: dept-3 데몬 기동 실패 (대기 예산 12초 · 실제 약 28초 · 로그: /Users/user/very-long-dirs-example/Library/Caches/cys/state/cys-dept-dept-3/cysd.log · \
                      느린 디스크라면 CYS_DEPT_READY_SECS=60 처럼 대기 예산을 늘릴 수 있다)";
        let units = |s: &str| s.encode_utf16().count();
        assert!(units(reason) <= 300, "전제: 사유 줄 자체는 300자 안이다({})", units(reason));
        let mut body = String::new();
        for k in ["reserve", "probe", "spawn", "wait", "up", "seat"] {
            body.push_str(&format!("printf '%s\\n' '[cys-dept] @stage {k}' >&2\n"));
        }
        body.push_str(&format!("printf '%s\\n' '{reason}' >&2\nexit 3\n"));
        let sc = GuScript::new(&body);
        let direct = sc.cmd().output().expect("직접 실행");
        let raw_msg = format!("dept-create:3:{}", String::from_utf8_lossy(&direct.stderr));
        let cmd = sc.cmd();
        let out = gu_within(30, move || run_dept_child(cmd, true, |_k: &str| {})).expect("실행");
        let msg = format!("dept-create:{}:{}", out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stderr));
        // 화면이 보는 만큼: 접두 `dept-create:<code>:` 뒤 본문을 trim → 앞 300 UTF-16 단위.
        let screen = |m: &str| -> String {
            let body = m.splitn(3, ':').nth(2).unwrap_or("").trim().to_string();
            let u: Vec<u16> = body.encode_utf16().take(300).collect();
            String::from_utf16_lossy(&u)
        };
        assert!(screen(&msg).contains(reason), "표지를 걷은 뒤에도 사유가 앞 300자에 온전히 안 들어온다: {:?}", screen(&msg));
        assert!(!screen(&raw_msg).contains(reason), "통제 실패 — 표지를 안 걷은 입력이 이미 사유를 온전히 보이면 이 검체는 아무것도 증명하지 못한다");
        assert!(!msg.contains("@stage"), "실패 메시지에 표지 줄이 남았다: {msg}");
        assert_eq!(out.status.code(), Some(3), "종료 코드는 그대로여야 한다(판정 코드의 입력)");
    }

    /// 노브 파서 — 앞뒤 공백을 걷은 값이 `0` 이면 종전 경로(false)이고 그 밖(미설정·빈 값·다른 값)은 스트리밍(true)이다.
    /// ★R2F-UI(A4 n1): 이 검체는 종전에 '정확히 `0` 만 끈다'(`" 0"`·`"0 "` 는 켬)를 핀했다 — 윈도우 cmd 의 `set X=0 && …` 는 값 끝에 공백을 붙여(`"0 "`) 되돌리기 손잡이가 듣지 않았다.
    /// 새 규칙(앞뒤 공백을 걷은 값이 `0`)으로 고쳤다(이름 그대로 · 공백 낀 0 은 끔 쪽으로 옮기고 `00`·`0.0`·`-0` 은 여전히 켬).
    #[test]
    fn gu_dept_create_stream_knob_parser() {
        assert!(dept_create_stream_from_env(None), "미설정 = 스트리밍(기본)");
        for v in ["0", " 0", "0 ", " 0 ", "\t0\r\n"] {
            assert!(!dept_create_stream_from_env(Some(v)), "{v:?} 는 종전 cmd.output() 경로(앞뒤 공백을 걷은 값이 `0`)");
        }
        for v in ["1", "", " ", "00", "0.0", "-0", "false", "off", "no", "true", "x"] {
            assert!(dept_create_stream_from_env(Some(v)), "{v:?} 는 노브를 끄지 않는다(공백을 걷은 값이 `0` 일 때만 끈다)");
        }
    }

    /// 한 바이트씩만 돌려주는 리더 — 줄이 여러 번의 읽기에 걸쳐 조립되는지 잰다.
    struct GuOneByteReader<R: std::io::Read>(R);
    impl<R: std::io::Read> std::io::Read for GuOneByteReader<R> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let n = buf.len().min(1);
            self.0.read(&mut buf[..n])
        }
    }

    /// 중간에 읽기 오류를 내는 리더(앞의 바이트는 돌려준 뒤) — 오류 전까지 모은 것은 잃지 않는다.
    struct GuFailingReader {
        data: Vec<u8>,
        pos: usize,
    }
    impl std::io::Read for GuFailingReader {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.pos >= self.data.len() {
                return Err(std::io::Error::new(std::io::ErrorKind::Other, "gu: 읽기 오류"));
            }
            let n = buf.len().min(self.data.len() - self.pos).min(7);
            buf[..n].copy_from_slice(&self.data[self.pos..self.pos + n]);
            self.pos += n;
            Ok(n)
        }
    }

    /// (b) 판독기 — UTF-8 이 아닌 바이트가 섞여도·줄이 여러 읽기에 걸쳐도·CRLF 여도·마지막 줄이 줄바꿈 없는 표지여도 **끝까지 읽고** 표지를 순서대로 알린다.
    /// 돌연변이 M1(첫 디코드 오류에서 중단)이면 뒤의 표지와 바이트가 사라져 이 검체가 적색이 된다.
    #[test]
    fn gu_pump_reads_to_eof_through_invalid_utf8_and_reports_stages_in_order() {
        let mut bytes: Vec<u8> = Vec::new();
        bytes.extend_from_slice(b"[cys-dept] @stage reserve\n");
        bytes.extend_from_slice(b"bad:\xff\xfe tail\n"); // UTF-8 아님
        bytes.extend_from_slice(b"[cys-dept] @stage probe\r\n");
        bytes.extend_from_slice("[cys-dept] 예약 완료(dept-7)\n".as_bytes());
        bytes.extend_from_slice(b"\xc3\x28 broken pair\n"); // 잘린 2바이트 열
        bytes.extend_from_slice(b"[cys-dept] @stage up\n");
        bytes.extend_from_slice(b"[cys-dept] @stage done"); // 줄바꿈 없는 마지막 표지
        let want_keys = vec!["reserve", "probe", "up", "done"];
        for one_byte in [false, true] {
            let keys = std::cell::RefCell::new(Vec::<String>::new());
            let got = if one_byte {
                pump_dept_stderr(GuOneByteReader(std::io::Cursor::new(bytes.clone())), |k: &str| keys.borrow_mut().push(k.to_string()))
            } else {
                pump_dept_stderr(std::io::Cursor::new(bytes.clone()), |k: &str| keys.borrow_mut().push(k.to_string()))
            };
            assert_eq!(got, bytes, "읽은 바이트가 입력과 다르다(one_byte={one_byte}) — 끝까지 읽지 못했거나 변형했다");
            assert_eq!(*keys.borrow(), want_keys, "표지 순서(one_byte={one_byte})");
        }
        // 64KiB 를 넘는 입력도 전량(파이프 용량과 무관한 판독기 수준의 확인).
        let mut big: Vec<u8> = Vec::new();
        for i in 0..4000u32 {
            big.extend_from_slice(format!("L{i:062}\n").as_bytes());
            if i % 1000 == 0 {
                big.extend_from_slice(b"[cys-dept] @stage wait\n");
            }
        }
        let n = std::cell::Cell::new(0usize);
        let got = pump_dept_stderr(std::io::Cursor::new(big.clone()), |_k: &str| n.set(n.get() + 1));
        assert_eq!(got.len(), big.len());
        assert_eq!(n.get(), 4);
    }

    /// 판독기 — 진짜 읽기 오류(EOF 가 아닌 Err)가 나도 그때까지 모은 바이트는 돌려준다(표지는 이미 알린 뒤다).
    #[test]
    fn gu_pump_returns_what_it_collected_when_the_reader_errors() {
        let data = b"[cys-dept] @stage reserve\nsome text\n[cys-dept] @stage probe\npartial-without-newline".to_vec();
        let keys = std::cell::RefCell::new(Vec::<String>::new());
        let got = pump_dept_stderr(GuFailingReader { data: data.clone(), pos: 0 }, |k: &str| keys.borrow_mut().push(k.to_string()));
        assert_eq!(got, data, "오류 전까지 읽은 바이트(미완 줄 포함)를 잃었다");
        assert_eq!(*keys.borrow(), vec!["reserve", "probe"]);
    }

    /// 콜백이 패닉해도 읽기는 멈추지 않는다(이벤트 전달 실패가 읽기를 끊으면 파이프가 차서 자식이 멈춘다).
    #[test]
    fn gu_pump_survives_a_panicking_callback() {
        let calls = std::cell::Cell::new(0usize);
        let data = b"[cys-dept] @stage reserve\nmid\n[cys-dept] @stage probe\nend\n".to_vec();
        let got = pump_dept_stderr(std::io::Cursor::new(data.clone()), |_k: &str| {
            calls.set(calls.get() + 1);
            panic!("gu: 콜백 패닉(검체)");
        });
        assert_eq!(got, data, "콜백 패닉 뒤에 읽기가 멈췄다");
        assert_eq!(calls.get(), 2, "두 번째 표지까지 콜백이 불려야 한다");
    }

    /// 임시 셸 스크립트 한 개 — `/bin/sh <스크립트>` 로만 실행한다(실행 비트 불필요). 드롭하면 디렉터리를 지운다.
    #[cfg(unix)]
    struct GuScript {
        dir: std::path::PathBuf,
        path: std::path::PathBuf,
    }
    #[cfg(unix)]
    impl GuScript {
        fn new(body: &str) -> GuScript {
            use std::sync::atomic::{AtomicU64, Ordering};
            static SEQ: AtomicU64 = AtomicU64::new(0);
            let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
            let dir = std::env::temp_dir().join(format!("cys-gu-{}-{}-{}", std::process::id(), nanos, SEQ.fetch_add(1, Ordering::Relaxed)));
            std::fs::create_dir_all(&dir).expect("임시 디렉터리");
            let path = dir.join("run.sh");
            std::fs::write(&path, body).expect("스크립트 쓰기");
            GuScript { dir, path }
        }
        fn cmd(&self) -> std::process::Command {
            let mut c = std::process::Command::new("/bin/sh");
            c.arg(&self.path);
            c
        }
    }
    #[cfg(unix)]
    impl Drop for GuScript {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// 감시 스레드 — `secs` 안에 안 끝나면 영원히 기다리지 않고 실패한다(교착 검체용).
    #[cfg(unix)]
    fn gu_within<T: Send + 'static>(secs: u64, f: impl FnOnce() -> T + Send + 'static) -> T {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(f());
        });
        match rx.recv_timeout(std::time::Duration::from_secs(secs)) {
            Ok(v) => v,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => panic!("{secs}초 안에 끝나지 않았다 — 교착 의심(스트리밍 실행기가 멈췄다)"),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => panic!("실행기 스레드가 패닉했다"),
        }
    }

    /// 표지 키를 모으는 콜백 — (모은 목록 핸들, 콜백).
    #[cfg(unix)]
    fn gu_collector() -> (std::sync::Arc<std::sync::Mutex<Vec<String>>>, impl FnMut(&str) + Send + 'static) {
        let keys = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let k2 = keys.clone();
        (keys, move |key: &str| k2.lock().unwrap().push(key.to_string()))
    }

    /// ★스트리밍 실행기 실측: stderr 에 표지 3줄 + 일반 줄, stdout 에 이름 1줄, 종료 코드 0/3 — `(status, stdout, stderr)` 가 `cmd.output()` 과 **같고**
    /// 표지 콜백이 순서대로 3번 불린다.
    #[cfg(unix)]
    #[test]
    fn gu_stream_matches_output_and_calls_back_in_order() {
        for code in [0, 3] {
            let sc = GuScript::new(&format!(
                "printf '%s\\n' '[cys-dept] @stage reserve' >&2\n\
                 echo '[cys-dept] 예약 완료(dept-7)' >&2\n\
                 printf '%s\\n' '[cys-dept] @stage spawn' >&2\n\
                 printf '%s\\n' '[cys-dept] @stage done' >&2\n\
                 echo dept-7\n\
                 exit {code}\n"
            ));
            let direct = sc.cmd().output().expect("직접 실행");
            let (keys, cb) = gu_collector();
            let cmd = sc.cmd();
            let streamed = gu_within(30, move || run_dept_child_streaming(cmd, cb)).expect("스트리밍 실행");
            assert_eq!(streamed.status, direct.status, "종료 상태(code={code})");
            assert_eq!(streamed.status.code(), Some(code));
            assert_eq!(streamed.stdout, direct.stdout, "stdout(code={code})");
            assert_eq!(streamed.stdout, b"dept-7\n".to_vec());
            assert_eq!(streamed.stderr, direct.stderr, "stderr(code={code}) — 표지 포함 원본이 output() 과 같아야 한다");
            assert_eq!(*keys.lock().unwrap(), vec!["reserve", "spawn", "done"], "표지 콜백 순서(code={code})");
        }
    }

    /// (c) stdout 과 stderr 를 **둘 다 파이프 용량(64KiB)보다 훨씬 많이** 쏟아도 멈추지 않는다 — 한 스레드가 두 파이프를 차례로 읽으면 여기서 교착한다.
    #[cfg(unix)]
    #[test]
    fn gu_stream_does_not_hang_when_both_pipes_exceed_the_pipe_capacity() {
        let sc = GuScript::new(
            "i=0\n\
             while [ $i -lt 3200 ]; do\n\
               printf 'E%062d\\n' $i >&2\n\
               printf 'O%062d\\n' $i\n\
               i=$((i+1))\n\
             done\n\
             printf '%s\\n' '[cys-dept] @stage done' >&2\n\
             echo dept-big\n\
             exit 0\n",
        );
        let (keys, cb) = gu_collector();
        let cmd = sc.cmd();
        let out = gu_within(60, move || run_dept_child_streaming(cmd, cb)).expect("실행");
        assert!(out.status.success());
        assert_eq!(out.stderr.len(), 3200 * 64 + "[cys-dept] @stage done\n".len(), "stderr 전량");
        assert_eq!(out.stdout.len(), 3200 * 64 + "dept-big\n".len(), "stdout 전량");
        assert!(out.stdout.ends_with(b"dept-big\n"));
        assert_eq!(*keys.lock().unwrap(), vec!["done"]);
        // 같은 입력이 종전 판(output())과 같은 바이트를 낸다.
        let direct = sc.cmd().output().expect("직접 실행");
        assert_eq!(out.stdout, direct.stdout);
        assert_eq!(out.stderr, direct.stderr);
    }

    /// (b) 실행기 수준 — UTF-8 이 아닌 바이트·여러 번에 걸쳐 쓴 줄·CRLF·줄바꿈 없는 마지막 표지가 섞여도 끝까지 읽고 `output()` 과 같은 바이트를 낸다.
    #[cfg(unix)]
    #[test]
    fn gu_stream_reads_to_eof_through_non_utf8_bytes_and_split_writes() {
        let sc = GuScript::new(
            r#"printf '[cys-dept] @stage reserve\n' >&2
printf 'bad:\377\376 tail\n' >&2
printf '[cys-dept] @sta' >&2
printf 'ge probe\n' >&2
printf '[cys-dept] @stage up\r\n' >&2
printf '[cys-dept] @stage done' >&2
echo dept-8
exit 0
"#,
        );
        let direct = sc.cmd().output().expect("직접 실행");
        let mut want: Vec<u8> = Vec::new();
        want.extend_from_slice(b"[cys-dept] @stage reserve\n");
        want.extend_from_slice(b"bad:\xff\xfe tail\n");
        want.extend_from_slice(b"[cys-dept] @stage probe\n");
        want.extend_from_slice(b"[cys-dept] @stage up\r\n");
        want.extend_from_slice(b"[cys-dept] @stage done");
        assert_eq!(direct.stderr, want, "전제: 스크립트가 낸 바이트");
        let (keys, cb) = gu_collector();
        let cmd = sc.cmd();
        let out = gu_within(30, move || run_dept_child_streaming(cmd, cb)).expect("실행");
        assert_eq!(out.stderr, want, "끝까지 읽지 못했다(디코드 오류에서 멈춘 것은 아닌가)");
        assert_eq!(out.stdout, b"dept-8\n".to_vec());
        assert_eq!(*keys.lock().unwrap(), vec!["reserve", "probe", "up", "done"]);
    }

    /// 콜백이 패닉해도 자식은 끝까지 쓰고 끝난다 — 읽기가 끊기지 않았다(전량 · 종료 상태 그대로).
    #[cfg(unix)]
    #[test]
    fn gu_stream_survives_a_panicking_callback_end_to_end() {
        let sc = GuScript::new(
            "printf '%s\\n' '[cys-dept] @stage reserve' >&2\n\
             printf '%s\\n' '[cys-dept] @stage probe' >&2\n\
             echo 'tail line' >&2\n\
             echo dept-9\n\
             exit 3\n",
        );
        let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let c2 = calls.clone();
        let cmd = sc.cmd();
        let out = gu_within(30, move || {
            run_dept_child_streaming(cmd, move |_k: &str| {
                c2.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                panic!("gu: 콜백 패닉(검체)");
            })
        })
        .expect("실행");
        assert_eq!(out.status.code(), Some(3), "종료 상태가 바뀌었다");
        assert_eq!(out.stdout, b"dept-9\n".to_vec());
        assert_eq!(out.stderr, b"[cys-dept] @stage reserve\n[cys-dept] @stage probe\ntail line\n".to_vec());
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 2);
    }

    /// (d) 스레드 join 이 패닉이면 빈 stderr 로 접고 **status·stdout 은 그대로**다 — 실패를 성공으로(성공을 실패로) 바꾸지 않는다.
    #[cfg(unix)]
    #[test]
    fn gu_stream_join_failure_folds_stderr_but_keeps_status_and_stdout() {
        for code in [0, 3] {
            let sc = GuScript::new(&format!("echo dept-9\nexit {code}\n"));
            let cmd = sc.cmd();
            let out = gu_within(30, move || {
                run_dept_child_streaming_with(cmd, |_pipe: std::process::ChildStderr| -> Vec<u8> { panic!("gu: 판독 스레드 패닉(검체)") })
            })
            .expect("판독 스레드가 죽어도 실행기는 결과를 돌려준다");
            assert_eq!(out.status.code(), Some(code), "join 실패가 종료 상태를 바꿨다");
            assert_eq!(out.stdout, b"dept-9\n".to_vec());
            assert!(out.stderr.is_empty(), "패닉한 판독 스레드의 stderr 는 빈 값으로 접어야 한다");
        }
    }

    /// 자식을 못 띄우면(없는 프로그램) `output()` 과 같은 종류의 오류를 돌려주고, 미리 만든 판독 스레드가 남아 영원히 기다리지 않는다(채널이 닫혀 곧바로 끝난다).
    #[cfg(unix)]
    #[test]
    fn gu_stream_spawn_failure_matches_output_and_does_not_leave_the_reader_waiting() {
        let direct = std::process::Command::new("/nonexistent/gu-missing-cmd").output().expect_err("없는 프로그램은 실패해야 한다");
        let (keys, cb) = gu_collector();
        let e = gu_within(30, move || run_dept_child_streaming(std::process::Command::new("/nonexistent/gu-missing-cmd"), cb))
            .expect_err("스트리밍 판도 실패해야 한다");
        assert_eq!(e.kind(), direct.kind());
        assert!(keys.lock().unwrap().is_empty());
        // 공용 실행기도 같다(두 판 모두).
        for stream in [true, false] {
            let e2 = gu_within(30, move || run_dept_child(std::process::Command::new("/nonexistent/gu-missing-cmd"), stream, |_k: &str| {}))
                .expect_err("실패해야 한다");
            assert_eq!(e2.kind(), direct.kind(), "stream={stream}");
        }
    }

    /// (a) stdin 은 null — 자식이 보는 표준 입력이 /dev/null 이다(상속이면 입력을 기다리며 매달릴 수 있다). ※ 하네스의 stdin 이 이미 /dev/null 이면
    /// 상속과 구별되지 않는다 — 돌연변이 실측은 stdin 을 열린 파이프로 두고 돌렸다(WORKLOG).
    #[cfg(unix)]
    #[test]
    fn gu_stream_child_stdin_is_null() {
        let sc = GuScript::new("if [ /dev/null -ef /dev/stdin ]; then echo STDIN_NULL; else echo STDIN_OTHER; fi\n");
        let cmd = sc.cmd();
        let out = gu_within(30, move || run_dept_child_streaming(cmd, |_k: &str| {})).expect("실행");
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "STDIN_NULL");
    }

    /// 공용 실행기 — 두 판 모두 stderr 에서 표지 줄을 걷고, 나머지 `(status, stdout, stderr)` 는 서로·`output()` 과 같다. 종전 판(노브 0)에서는 콜백이 불리지 않는다.
    /// (돌연변이 M2 — 노브를 무시하고 항상 스트리밍 — 이면 종전 판에서 콜백이 불려 적색.)
    #[cfg(unix)]
    #[test]
    fn gu_run_dept_child_strips_markers_in_both_paths_and_the_knob_off_path_makes_no_callbacks() {
        let sc = GuScript::new(
            "printf '%s\\n' '[cys-dept] @stage reserve' >&2\n\
             echo '[cys-dept] 예약 완료(dept-7)' >&2\n\
             printf '%s\\n' '[cys-dept] @stage spawn' >&2\n\
             echo '[cys-dept] ERROR: dept-7 데몬 기동 실패' >&2\n\
             printf '%s\\n' '[cys-dept] @stage done' >&2\n\
             echo dept-7\n\
             exit 3\n",
        );
        let direct = sc.cmd().output().expect("직접 실행");
        let want_stderr = strip_stage_lines(&String::from_utf8_lossy(&direct.stderr));
        assert_eq!(want_stderr, "[cys-dept] 예약 완료(dept-7)\n[cys-dept] ERROR: dept-7 데몬 기동 실패\n", "전제");
        let (keys_on, cb_on) = gu_collector();
        let cmd_on = sc.cmd();
        let on = gu_within(30, move || run_dept_child(cmd_on, true, cb_on)).expect("스트리밍");
        let (keys_off, cb_off) = gu_collector();
        let cmd_off = sc.cmd();
        let off = gu_within(30, move || run_dept_child(cmd_off, false, cb_off)).expect("종전");
        for (name, o) in [("스트리밍", &on), ("종전", &off)] {
            assert_eq!(o.status, direct.status, "{name} status");
            assert_eq!(o.stdout, direct.stdout, "{name} stdout");
            assert_eq!(String::from_utf8_lossy(&o.stderr), want_stderr, "{name} stderr — 표지 줄만 빠져야 한다");
        }
        assert_eq!(*keys_on.lock().unwrap(), vec!["reserve", "spawn", "done"]);
        assert!(keys_off.lock().unwrap().is_empty(), "종전 판(노브 0)에서 표지 콜백이 불렸다 — 노브가 무시되고 있다");
    }

    /// 코드 줄만 남긴다 — 주석 줄(`//`)·빈 줄을 뺀 소스 조각(소스 핀이 주석 속 낱말에 속지 않게).
    fn gu_code_only(src: &str) -> String {
        src.lines()
            .map(|l| l.trim_end())
            .filter(|l| !l.is_empty() && !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// 프로덕션 본문(테스트 모듈 앞)에서 `fn_head` 로 시작하는 최상위 함수의 소스(첫 `\n}\n` 까지).
    fn gu_prod_fn(fn_head: &str) -> String {
        let src = include_str!("main.rs");
        let body = &src[..src.find("#[cfg(test)]\nmod tests {").expect("테스트 모듈 경계 소실")];
        let a = body.find(fn_head).unwrap_or_else(|| panic!("`{fn_head}` 소실"));
        let end = a + body[a..].find("\n}\n").expect("함수 끝");
        body[a..end].to_string()
    }

    /// FNV-1a 64 — 판정 코드 구간의 지문(표준 라이브러리만).
    fn gu_fnv1a64(text: &str) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for b in text.as_bytes() {
            h ^= *b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        h
    }

    /// ★`allocate_dept_daemon` 의 **판정 코드는 한 글자도 바뀌지 않았다** — 종료 코드 해석(`dept-create:<code>:<stderr>`)·stdout 마지막 줄=부서 이름·레지스트리 사후 조건.
    /// 구간 = `if !out.status.success() {` 부터 함수 끝 직전까지의 **코드 줄**(주석·빈 줄 제외) 44줄의 FNV-1a-64 지문(원본 HEAD 4e839e4b 계열 f7f3dbf7 에서 잰 값).
    /// 이 구간을 일부러 고쳤다면 지문을 새로 잰 사유를 남기고 값을 갱신한다. 그리고 자식 실행은 `run_dept_child` 를 지나고(직접 `.output()` 없음) 표지 제거는 한 곳에서만 일어난다.
    #[test]
    fn gu_allocate_dept_daemon_judgement_code_is_untouched_and_the_child_runs_through_run_dept_child() {
        let f = gu_prod_fn("async fn allocate_dept_daemon(");
        let marker = "    if !out.status.success() {\n        let stderr = String::from_utf8_lossy(&out.stderr).to_string();";
        let at = f.find(marker).expect("판정 구간 시작 소실");
        let judged_all = gu_code_only(&f[at..]);
        // ★R2F-UI(A3 n1): 응답 객체에 가산 키 `spawned` 를 싣는 블록(함수 맨 끝 · 3줄)은 판정 코드가 아니다 — 그 블록을 **걷고** 종전 44줄·종전 지문을 그대로 잰다(지문을 새로 재서 값을 갈아 끼우지 않는다 —
        // 그러면 이 핀은 아무것도 지키지 않게 된다). 블록 자체는 r2fui_allocate_dept_daemon_wires_the_stage_memory_into_the_response_additively 가 따로 핀한다.
        let additive = "    if let (Some(obj), Some(spawned)) = (info.as_object_mut(), stage_seen.spawned()) {\n        obj.insert(\"spawned\".into(), json!(spawned));\n    }\n";
        assert_eq!(judged_all.matches(additive).count(), 1, "가산 블록(spawned)이 하나가 아니다 — 판정 구간 밖에서 가산이어야 한다:\n{judged_all}");
        let judged = judged_all.replacen(additive, "", 1);
        assert_eq!(judged.lines().count(), 44, "판정 구간의 코드 줄 수가 달라졌다 — 판정 코드를 건드렸다:\n{judged}");
        assert_eq!(
            gu_fnv1a64(&judged),
            0x2154_c645_6b63_5470,
            "allocate_dept_daemon 의 판정 코드(종료 코드 해석·stdout 마지막 줄·dept-create:<code>:<stderr>·레지스트리 사후 조건)가 바뀌었다 — 티켓은 이 구간을 한 줄도 바꾸지 않는다:\n{judged}"
        );
        // 판정 구간의 핵심 줄은 문자열로도 박아 둔다(실패 시 어느 줄이 사라졌는지 바로 보이게).
        for needle in [
            "let code = out.status.code().unwrap_or(-1);",
            "return Err(format!(\"dept-create:{code}:{stderr}\"));",
            "return Err(stderr);",
            ".filter(|l| !l.trim().is_empty())",
            ".last()",
            "return Err(\"allocate: empty name\".into());",
            "match dept_team_proposal_id(&name) {",
            "Some(tpid) if tpid == spec.id => {",
        ] {
            assert!(judged.contains(needle), "판정 코드 줄 소실: {needle}");
        }
        let code = gu_code_only(&f);
        // 새 인자 · 실행 경로
        assert!(code.contains("progress_id: Option<String>,"), "progress_id 인자 소실");
        assert!(code.contains("run_dept_child(cmd, streaming, move |key: &str| {"), "자식 실행이 run_dept_child 를 지나지 않는다");
        assert!(!code.contains(".output()"), "allocate_dept_daemon 이 직접 cmd.output() 을 부른다 — 종전 판 호출은 run_dept_child_plain 안에만 있어야 한다");
        assert!(!code.contains("strip_stage_lines("), "표지 제거가 호출부에서 한 번 더 일어난다 — 공통 실행기(run_dept_child) 뒤에서 한 번이어야 한다");
        assert!(code.contains("\"dept-create-progress\""), "진행 이벤트 이름 소실");
        assert!(code.contains("json!({\"id\": emit_id, \"stage\": key})"), "진행 이벤트 payload 모양({{id, stage}}) 소실");
        assert!(
            code.contains("dept_create_stream_from_env(std::env::var(\"CYS_DEPT_CREATE_STREAM\").ok().as_deref())"),
            "되돌리기 노브를 읽지 않는다"
        );
        assert!(code.contains("progress_id.is_some() &&"), "진행 id 가 없을 때 종전 경로로 가는 조건 소실");
        // 명령줄 조립은 종전 그대로 — 순서까지. (0.15.3 ROTATE-STALE-ROLE: 빌더 줄과 runtime PATH 주입은 조립 지점
        //   gui_lifecycle_command 한 줄로 옮겼다 — PATH 주입은 그 안에서 그대로 일어난다(stale_role_tests 가 핀한다).)
        let order = [
            "let mut cmd = gui_lifecycle_command(\"bash\");",
            "cmd.arg(&tool);",
            "cmd.arg(\"create\").arg(k);",
            "cmd.arg(\"allocate\");",
            "cmd.arg(\"--team-spec-b64\").arg(b);",
            "no_console(&mut cmd);",
            "run_dept_child(cmd, streaming,",
        ];
        let mut last = 0usize;
        for n in order {
            let i = code[last..].find(n).unwrap_or_else(|| panic!("명령줄 조립 줄이 없거나 순서가 바뀌었다: {n}")) + last;
            last = i + n.len();
        }
        // 표지 제거는 공통 실행기 안에서 정확히 한 번.
        let prod = {
            let src = include_str!("main.rs");
            gu_code_only(&src[..src.find("#[cfg(test)]\nmod tests {").expect("테스트 모듈 경계 소실")])
        };
        assert_eq!(prod.matches("out.stderr = strip_stage_lines(").count(), 1, "표지 제거 지점이 하나가 아니다");
        let rdc = gu_code_only(&gu_prod_fn("fn run_dept_child("));
        assert!(rdc.contains("out.stderr = strip_stage_lines(&String::from_utf8_lossy(&out.stderr)).into_bytes();"));
    }

    /// ★교착·행 방지 4항이 코드에 남아 있다(소스 핀 — 행동 검체가 못 보는 변형을 막는다): (a) stdin 명시 null (b) stderr 는 read_until + lossy 로 EOF 까지(lines() 금지 ·
    /// 엄격 디코드 금지 · EOF 에서만 break) (c) stderr 전용 스레드 · 판독은 자식 기동 전에 만든 스레드 안에서 · stdout 은 본 스레드의 wait_with_output (d) join 실패는 빈 stderr · status 보존.
    #[test]
    fn gu_streaming_runner_keeps_the_four_deadlock_guards() {
        let run = gu_code_only(&gu_prod_fn("fn run_dept_child_streaming_with"));
        // (a)
        assert!(run.contains(".stdin(std::process::Stdio::null())"), "(a) stdin 명시 null 소실");
        assert!(run.contains(".stdout(std::process::Stdio::piped())") && run.contains(".stderr(std::process::Stdio::piped())"), "두 파이프 설정 소실");
        // (c)
        let t = run.find("std::thread::Builder::new()").expect("(c) 전용 판독 스레드 소실");
        let p = run.find("pump(pipe)").expect("(c) 판독 호출 소실");
        let s = run.find("cmd.spawn()").expect("자식 기동 소실");
        assert!(t < p && p < s, "(c) 판독은 자식 기동 **전에** 만든 스레드 안에서 돌아야 한다(순서: 스레드 → 판독 호출 → 기동)");
        assert!(run.contains("child.wait_with_output()"), "(c) stdout 수집 + 종료 대기(본 스레드) 소실");
        assert!(run.contains("child.stderr.take()"), "(c) stderr 파이프를 전용 스레드로 넘기지 않는다 — wait_with_output 이 두 파이프를 한 스레드에서 읽게 된다");
        // (d)
        assert!(run.contains("reader.join().unwrap_or_default()"), "(d) join 실패 → 빈 stderr 소실");
        assert!(run.contains("status: done.status"), "(d) status 보존 소실");
        assert!(!run.contains("done.status.success()") && !run.contains("unwrap_or(true)"), "(d) join 실패를 성공으로 바꾸는 줄이 생겼다");
        // (b)
        let pump = gu_code_only(&gu_prod_fn("fn pump_dept_stderr"));
        assert!(pump.contains("read_until(b'\\n', &mut line)"), "(b) read_until 소실");
        assert!(pump.contains("String::from_utf8_lossy(&line)"), "(b) lossy 디코드 소실");
        assert!(!pump.replace("from_utf8_lossy", "").contains("from_utf8"), "(b) 엄격 디코드가 들어왔다 — 비 UTF-8 바이트에서 읽기가 끊긴다");
        assert!(!pump.contains(".lines()"), "(b) lines() 가 들어왔다 — UTF-8 이 아니면 Err 로 끊긴다");
        assert!(pump.contains("Ok(0) => break"), "(b) EOF 에서만 끝나야 한다");
        assert!(pump.contains("catch_unwind"), "(b) 콜백 패닉을 가두는 줄 소실");
        assert_eq!(pump.matches("break").count(), 2, "(b) break 는 EOF 와 진짜 읽기 오류 둘뿐이어야 한다(디코드·콜백 실패로 끊는 길 금지)");
    }

    /// ★REVIEW1 m4: feed_reply 재시도 조건 배선 핀. 팀 제안 해소는 operator token 전용(team_spec::
    /// reply_allowed)이라 토큰 회전 경합에서 `self_approval_denied` 대신 `owner_gui_required` 를
    /// 받는다 — 재시도 조건이 그 코드를 몰라 "팀은 만들었으나 제안 정리 실패"만 뜨던 결함의 수리.
    #[test]
    fn u16_m4_feed_reply_retries_owner_gui_required_too() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/main.rs");
        let src = std::fs::read_to_string(&path).expect("main.rs");
        let body = &src[..src.find("#[cfg(test)]\nmod tests {").expect("테스트 모듈 경계 소실")];
        let a = body.find("async fn feed_reply(").expect("feed_reply 소실");
        let end = a + body[a..].find("\n}\n").expect("함수 끝");
        let f = &body[a..end];
        assert!(f.contains(r#"Some("self_approval_denied")"#), "기존 재시도 사유 소실");
        assert!(f.contains(r#"Some("owner_gui_required")"#), "owner_gui_required 재시도 사유 부재(REVIEW1 m4)");
    }

    /// ★K2-03 배선 핀: 세 판독 지점(list_depts · dept_display_name · read_dept_catalog)이 전부 **단일 판독기**
    /// read_json_or_empty 를 지나고, 그 판독기가 lib 공용 strip_utf8_bom 을 부른다(★3라운드 C2/C3-c 로 갱신).
    /// 한 곳만 원시 `from_str(&s)`/`read_to_string(..).ok()?` 로 되돌아가면 같은 파일이 팝업에서는 보이고 복원에서는
    /// 안 보이거나, 판독 실패가 다시 '부서 0' 으로 둔갑한다.
    #[test]
    fn k2_03_every_registry_reader_strips_the_bom() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/main.rs");
        let src = std::fs::read_to_string(&path).expect("main.rs");
        let body = &src[..src.find("#[cfg(test)]\nmod tests {").expect("테스트 모듈 경계 소실")];
        for f in ["fn list_depts()", "fn dept_display_name(", "fn read_dept_catalog()"] {
            let s = body.find(f).unwrap_or_else(|| panic!("`{f}` 소실"));
            let seg: String = body[s..].chars().take(700).collect(); // 바이트 슬라이스 금지(한글 주석 경계 패닉)
            assert!(seg.contains("read_json_or_empty("), "{f}: 단일 판독기를 우회하는 원시 판독으로 되돌아갔다");
            assert!(!seg.contains("from_str"), "{f}: 원시 serde 판독이 되살아났다(BOM·Err 정책 이탈)");
        }
        let r = body.find("fn read_json_or_empty(").expect("read_json_or_empty 소실");
        let seg: String = body[r..].chars().take(900).collect();
        assert!(seg.contains("strip_utf8_bom("), "read_json_or_empty: BOM 을 벗기지 않는다");
        assert!(seg.contains("ErrorKind::NotFound"), "read_json_or_empty: 부재/실패 분기가 사라졌다(C2)");
        // 사본 금지: 이 파일에 strip_utf8_bom 의 **정의**가 다시 생기면 lib 와 갈린다.
        assert!(!body.contains("fn strip_utf8_bom("), "strip_utf8_bom 사본이 되살아났다 — lib 공용 함수를 쓴다");
        assert!(body.contains("use cys::strip_utf8_bom;"), "lib 공용 strip_utf8_bom 배선 소실");
    }

    /// ★C2(2026-09-17 3라운드 · 부트체인 must_fix) 판독 정책 경계 핀 — **부재만 빈 값**, 판독 실패는 Err.
    ///   NotFound → Ok(빈 값) · InvalidData(cp949 바이트 = 무효 UTF-8) → Err · 손상 JSON → Err · BOM → Ok(정상 파싱).
    /// 종전(전부 Ok(빈 값))이면 InvalidData 단언에서 red — UI 가 '못 읽음' 을 '부서 0' 으로 읽어 탭을 드롭하던 병인.
    #[test]
    fn k2_03_reader_policy_notfound_empty_invaliddata_err_bom_ok() {
        let td = std::env::temp_dir().join(format!("cys-k2-03-policy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&td);
        std::fs::create_dir_all(&td).unwrap();
        let empty = json!({ "depts": {} });

        // NotFound → Ok(빈 값)
        let missing = td.join("nope.json");
        assert_eq!(read_json_or_empty("depts.json", &missing, empty.clone()).unwrap(), empty);

        // InvalidData: cp949 로 저장된 한글(무효 UTF-8) → Err(빈 값 아님)
        let cp949 = td.join("cp949.json");
        std::fs::write(&cp949, b"{\"depts\":{\"dept-1\":{\"display_name\":\"\xc8\xab\xb1\xe6\xb5\xbf\"}}}").unwrap();
        let e = read_json_or_empty("depts.json", &cp949, empty.clone()).expect_err("cp949 파일이 빈 값으로 둔갑했다");
        assert!(e.contains("판독 실패"), "사유 문면: {e}");

        // 손상 JSON(절단) → Err
        let broken = td.join("broken.json");
        std::fs::write(&broken, "{\"depts\":{\"dept-1\":").unwrap();
        let e = read_json_or_empty("depts.json", &broken, empty.clone()).expect_err("손상 JSON 이 빈 값으로 둔갑했다");
        assert!(e.contains("JSON 형식 오류"), "사유 문면: {e}");

        // BOM → Ok(정상 · BOM 뒤 한글 보존)
        let bom = td.join("bom.json");
        std::fs::write(&bom, "\u{FEFF}{\"depts\":{\"dept-1\":{\"display_name\":\"영업부\",\"socket\":\"/x/cys-dept-dept-1/cys.sock\"}}}").unwrap();
        let v = read_json_or_empty("depts.json", &bom, empty.clone()).expect("BOM 파일이 거부됐다");
        assert_eq!(v["depts"]["dept-1"]["display_name"], "영업부");

        // 실제 커맨드 경계(env 경로 주입 · `--test-threads=1` 러너 전제): list_depts 도 같은 정책이다.
        std::env::set_var("CYS_DEPTS_JSON", &cp949);
        assert!(list_depts().is_err(), "list_depts: cp949 레지스트리가 Ok(부서 0) 으로 둔갑했다");
        assert!(dept_display_name("dept-1").is_none(), "dept_display_name: 반환 정책은 None 폴백 그대로");
        std::env::set_var("CYS_DEPTS_JSON", &missing);
        assert_eq!(list_depts().unwrap(), empty, "list_depts: 부재는 빈 값");
        std::env::set_var("CYS_DEPTS_JSON", &bom);
        assert_eq!(dept_display_name("dept-1").as_deref(), Some("영업부"), "BOM 레지스트리의 표시명");
        std::env::remove_var("CYS_DEPTS_JSON");
        let _ = std::fs::remove_dir_all(&td);
    }

    /// ★D1(2026-09-17 4라운드 · codex 2차 ③) 회귀 핀: `cys-dept down`/`down-sock` 의 비0 rc 는 **Err** 다.
    /// 목 cys-dept(rc 10 + stderr 1줄)를 CYS_PACK_DIR/bin 에 두고 실제 커맨드를 부른다 — 종전 `let _ = …; Ok(())` 로
    /// 되돌리면 첫 단언(expect_err)에서 red. rc 0 은 Ok, 도구 부재(bash 127)도 Err(spawn 실패 계열의 관측 가능 형태).
    /// `--test-threads=1` 러너 전제(CYS_PACK_DIR 주입 · 끝나면 원복).
    #[cfg(unix)]
    #[test]
    fn k2_03_d1_stop_dept_daemon_nonzero_rc_is_err_not_silent_ok() {
        let td = std::env::temp_dir().join(format!("cys-k2-03-d1-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&td);
        let bin = td.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let tool = bin.join("cys-dept");
        std::fs::write(
            &tool,
            "#!/bin/bash\necho \"[cys-dept] depts.json 판독 실패 — 원본 보존: mock ($1 $2)\" >&2\nexit 10\n",
        )
        .unwrap();
        let prev = std::env::var("CYS_PACK_DIR").ok();
        std::env::set_var("CYS_PACK_DIR", &td);
        assert_eq!(dept_tool(), tool, "테스트 전제: dept_tool 이 목 cys-dept 를 가리킨다");

        tauri::async_runtime::block_on(async {
            let e = stop_dept_daemon("dept-1".into())
                .await
                .expect_err("rc 10 이 Ok(()) 로 둔갑했다 — 무음 좀비(탭 소실·데몬 생존) 경로 부활");
            assert!(e.contains("cys-dept down rc=10"), "rc 가 문면에 없다: {e}");
            assert!(e.contains("판독 실패") && e.contains("down dept-1"), "stderr 가 문면에 없다: {e}");
            let e = stop_dept_daemon_by_socket("/x/cys-dept-dept-1/cys.sock".into())
                .await
                .expect_err("down-sock rc 10 이 Ok(()) 로 둔갑했다");
            assert!(e.contains("cys-dept down-sock rc=10"), "{e}");
            assert!(e.contains("down-sock /x/cys-dept-dept-1/cys.sock"), "{e}");

            // rc 0 → Ok(정상 teardown 은 종전과 같다)
            std::fs::write(&tool, "#!/bin/bash\nexit 0\n").unwrap();
            assert!(stop_dept_daemon("dept-1".into()).await.is_ok());
            assert!(stop_dept_daemon_by_socket("/x/cys-dept-dept-1/cys.sock".into()).await.is_ok());

            // 도구 부재 → bash 127 → Err(무음 Ok 아님)
            std::fs::remove_file(&tool).unwrap();
            let e = stop_dept_daemon("dept-1".into()).await.expect_err("도구 부재가 Ok 로 둔갑했다");
            assert!(e.contains("cys-dept down rc=127"), "{e}");
        });

        match prev {
            Some(v) => std::env::set_var("CYS_PACK_DIR", v),
            None => std::env::remove_var("CYS_PACK_DIR"),
        }
        let _ = std::fs::remove_dir_all(&td);
    }

    /// ★D1/D5-b 배선 핀: spawn_org_restore 는 (a) teardown 의 Err 를 버리지 않고 detail 에 싣고(`let _ =` 폐기 부활 금지),
    /// (b) list_depts Err 를 `if let Ok` 로 무음 skip 하지 않고 skip 이벤트로 emit 한다.
    #[test]
    fn k2_03_d1_d5b_org_restore_surfaces_teardown_err_and_registry_read_err() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/main.rs");
        let src = std::fs::read_to_string(&path).expect("main.rs");
        let body = &src[..src.find("#[cfg(test)]\nmod tests {").expect("테스트 모듈 경계 소실")];
        let s = body.find("fn spawn_org_restore(").expect("spawn_org_restore 소실");
        let seg = &body[s..s + body[s..].find("\n}\n").unwrap()];
        assert!(!seg.contains("let _ = stop_dept_daemon_by_socket("), "teardown 결과 폐기(`let _ =`)가 되살아났다");
        assert!(seg.contains("stop_dept_daemon_by_socket(") && seg.contains(".err();"), "teardown Err 수집 배선 소실");
        assert!(!seg.contains("if let Ok(reg) = list_depts()"), "list_depts Err 무음 skip 이 되살아났다");
        let m = seg.find("match list_depts()").expect("list_depts Err 분기 소실");
        let after = &seg[m..];
        assert!(after.contains("Err(e) =>") && after.contains("\"phase\": \"skip\"") && after.contains("전건 보류"),
            "list_depts Err 가 skip 이벤트로 emit 되지 않는다");
        // stop 두 커맨드는 단일 실행기를 지나고, 그 실행기는 join·spawn·status 세 실패를 모두 Err 로 만든다.
        for f in ["async fn stop_dept_daemon(", "async fn stop_dept_daemon_by_socket("] {
            let i = body.find(f).unwrap_or_else(|| panic!("`{f}` 소실"));
            let seg: String = body[i..].chars().take(300).collect();
            assert!(seg.contains("run_dept_teardown("), "{f}: 단일 실행기를 우회한다");
            assert!(!seg.contains("let _ ="), "{f}: 결과 폐기가 되살아났다");
        }
        let r = body.find("async fn run_dept_teardown(").expect("run_dept_teardown 소실");
        let seg: String = body[r..].chars().take(1200).collect();
        assert!(seg.contains("join:") && seg.contains("spawn:") && seg.contains("rc={rc}"), "세 실패 경로 중 하나가 Err 가 아니다");
    }

    /// ★D4(2026-09-17 4라운드 · codex 2차 ⑦) 회귀 핀: socket 필드가 없거나 빈 정상 등재에 list_depts 가 canonical
    /// `dept_socket_path(name)` 을 채운다 — `{depts:{"dept-1":{display_name:"영업부"}}}` 가 UI 에서 registered 비어 탭을
    /// 드롭하던 병인. 값이 있는 socket(레거시 파일경로형)은 건드리지 않고, 비객체 항목에서 패닉하지 않는다.
    /// `--test-threads=1` 러너 전제(CYS_DEPTS_JSON 주입).
    #[test]
    fn k2_03_d4_list_depts_fills_canonical_socket_only_where_missing() {
        let td = std::env::temp_dir().join(format!("cys-k2-03-d4-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&td);
        std::fs::create_dir_all(&td).unwrap();
        let reg = td.join("depts.json");
        std::fs::write(
            &reg,
            "{\"depts\":{\"dept-1\":{\"display_name\":\"영업부\"},\"dept-2\":{\"display_name\":\"x\",\"socket\":\"  \"},\
             \"dept-3\":{\"socket\":\"C:\\\\Users\\\\x\\\\.local\\\\state\\\\cys-dept-dept-3\\\\cys.sock\"},\"bad\":null}}",
        )
        .unwrap();
        let prev = std::env::var("CYS_DEPTS_JSON").ok();
        std::env::set_var("CYS_DEPTS_JSON", &reg);
        let v = list_depts().expect("정상 등재가 Err 로 둔갑했다");
        let want1 = dept_socket_path("dept-1").to_string_lossy().to_string();
        let want2 = dept_socket_path("dept-2").to_string_lossy().to_string();
        assert_eq!(v["depts"]["dept-1"]["socket"], want1, "socket 없는 등재에 canonical 이 채워지지 않았다");
        assert_eq!(v["depts"]["dept-1"]["display_name"], "영업부", "표시명은 보존");
        assert_eq!(v["depts"]["dept-2"]["socket"], want2, "빈 socket 도 채운다");
        assert_eq!(
            v["depts"]["dept-3"]["socket"],
            "C:\\Users\\x\\.local\\state\\cys-dept-dept-3\\cys.sock",
            "값이 있는 socket(레거시)은 덮지 않는다"
        );
        assert!(v["depts"]["bad"].is_null(), "비객체 항목은 그대로(패닉 없음)");
        assert!(want1.contains("cys-dept-dept-1"), "canonical 규약 확인: {want1}");
        // 부재는 여전히 빈 값(채울 항목 없음) · 판독 실패는 여전히 Err(채움이 정책을 바꾸지 않는다).
        std::env::set_var("CYS_DEPTS_JSON", td.join("nope.json"));
        assert_eq!(list_depts().unwrap(), json!({ "depts": {} }));
        std::fs::write(td.join("broken.json"), "{\"depts\":{").unwrap();
        std::env::set_var("CYS_DEPTS_JSON", td.join("broken.json"));
        assert!(list_depts().is_err());
        match prev {
            Some(p) => std::env::set_var("CYS_DEPTS_JSON", p),
            None => std::env::remove_var("CYS_DEPTS_JSON"),
        }
        let _ = std::fs::remove_dir_all(&td);
    }

    /// ★D5-a(2026-09-17 4라운드) 핀: 판독 실패 경고는 (경로, 사유) 당 1회 — 5초 폴링(usage_accounts_all → list_depts)에서
    /// 같은 경고가 반복되지 않는다. 사유가 바뀌면 다시 알리고, 정상 판독(reset)이 되면 같은 사유도 다시 알린다.
    #[test]
    fn k2_03_d5a_json_read_warn_dedupes_per_path_and_reason_until_recovery() {
        let p = std::env::temp_dir().join(format!("cys-k2-03-d5a-{}.json", std::process::id()));
        let q = std::env::temp_dir().join(format!("cys-k2-03-d5a-{}-other.json", std::process::id()));
        json_read_warn_reset(&p);
        json_read_warn_reset(&q);
        assert!(json_read_warn_first(&p, "invalid utf-8"), "첫 발생은 알린다");
        assert!(!json_read_warn_first(&p, "invalid utf-8"), "같은 (경로, 사유) 반복은 침묵");
        assert!(!json_read_warn_first(&p, "invalid utf-8"));
        assert!(json_read_warn_first(&p, "expected `,`"), "사유가 바뀌면 다시 알린다");
        assert!(json_read_warn_first(&q, "invalid utf-8"), "다른 경로는 별개");
        json_read_warn_reset(&p);
        assert!(json_read_warn_first(&p, "invalid utf-8"), "복구 뒤 같은 사유는 다시 알린다");
        assert!(!json_read_warn_first(&q, "invalid utf-8"), "다른 경로의 기억은 reset 대상이 아니다");
        // 실제 판독기 경계: 정상 파일을 한 번 읽으면 그 경로의 기억이 지워진다.
        std::fs::write(&p, "{}").unwrap();
        assert!(read_json_or_empty("x", &p, json!({})).is_ok());
        assert!(json_read_warn_first(&p, "expected `,`"), "정상 판독이 reset 을 부른다");
        json_read_warn_reset(&p);
        json_read_warn_reset(&q);
        let _ = std::fs::remove_file(&p);
    }

    /// ★SEAL-DIAG 스로틀 회귀 핀: **파손은 마커로 침묵시킬 수 없다.**
    /// 스로틀의 목적은 평시 `codesign --deep` 비용 절감이지 고장 은폐가 아니다 —
    /// 이 구분이 무너지면 첫 기동에 파손을 한 번 알리고 그 뒤로는 영원히 조용해진다.
    #[cfg(target_os = "macos")]
    #[test]
    fn seal_selfdiag_throttle_never_silences_a_broken_seal() {
        // 평시(무결·판정불가)는 버전당 1회로 접는다.
        assert!(seal_selfdiag_skips(Some("intact")));
        assert!(seal_selfdiag_skips(Some("undetermined")));
        assert!(seal_selfdiag_skips(Some("  intact\n")), "공백·개행 관용");

        // 마커 없음 = 아직 안 봤다 → 본다.
        assert!(!seal_selfdiag_skips(None));
        // ★파손 기록은 skip 대상이 아니다(애초에 기록하지 않지만, 손으로 심어도 다시 본다).
        assert!(!seal_selfdiag_skips(Some("broken")));
        // 미지의 값 = "모른다" → 건너뛰지 않고 다시 본다(fail-open toward checking).
        assert!(!seal_selfdiag_skips(Some("")));
        assert!(!seal_selfdiag_skips(Some("ok")));

        // 마커는 버전에 묶인다 — 업데이트되면 새 번들이므로 자동으로 다시 본다.
        assert!(seal_selfdiag_marker()
            .to_string_lossy()
            .ends_with(&format!("selfdiag-{}", env!("CARGO_PKG_VERSION"))));
    }

    /// ★SEAL-DIAG pull 캐시 회귀 핀 ①(F3 격차1): **Broken 만 적재 대상이고, 문구는
    /// push 가 쓰는 seal_broken_notice 산출물과 바이트 동일하다(이원화 0).**
    /// Intact/Undetermined 가 안내문을 만들면 정상 기동·개발 빌드에서 "재설치" 오보가
    /// pull 로 새고, 문구가 갈라지면 push 유실 기동에서 같은 고장이 두 얼굴을 갖는다.
    /// (전역 SEAL_BROKEN_CACHE 는 건드리지 않는다 — 병렬 테스트의
    ///  bundle_integrity_is_silent_outside_a_bundle… 가 빈 캐시를 전제하기 때문.)
    #[cfg(target_os = "macos")]
    #[test]
    fn seal_cache_stores_only_broken_and_speaks_the_canonical_notice() {
        use cys::app_bundle::SealVerdict;
        let bundle = std::path::Path::new("/Applications/cys.app");
        // 알릴 것 없는 판정 → 적재 없음(오보 차단).
        assert_eq!(seal_cache_payload(bundle, &SealVerdict::Intact), None);
        assert_eq!(
            seal_cache_payload(bundle, &SealVerdict::Undetermined("codesign 부재".into())),
            None
        );
        // Broken → 반드시 Some 이며, push 문구와 바이트 동일(이원화 금지 계약).
        let culprits = vec!["Contents/Resources/pack/__pycache__/x.pyc".to_string()];
        let got = seal_cache_payload(
            bundle,
            &SealVerdict::Broken {
                culprits: culprits.clone(),
                self_inflicted: true,
            },
        )
        .expect("Broken 판정은 항상 안내문을 산출해야 한다");
        assert_eq!(
            got,
            cys::app_bundle::seal_broken_notice(bundle, &culprits, true),
            "push(emit)와 pull(캐시) 문구가 갈라졌다 — 이원화 금지 계약 위반"
        );
    }

    /// ★U15(0.14.41) 개발자 도구(CLT) 없는 맥 안내의 **배선 3자 핀**(소스 대조 — 심볼 무의존).
    ///
    /// 새 알림 종류는 "백엔드가 쌓는다 → 프런트가 같은 문자열로 분기한다"가 **둘 다** 있어야 뜬다.
    /// 한쪽만 있으면 알림이 **조용히 사라진다**(이 파일 SEAL-DIAG 주석이 경고한 바로 그 형태).
    ///   ① 백엔드: 기존 `onboard-notice` 채널(push + `onboard_notices` pull)에 kind 로 싣는다 —
    ///      재설치 채널(bundle-damaged)과 섞지 않는다(고장이 아니다).
    ///   ② setup: macOS 블록에서 봉인 자가진단 뒤에 부른다(부트 무차단 · stat 만).
    ///   ③ 프런트: `showOnboardNotice` 가 같은 kind 를 토스트로 낸다.
    #[test]
    fn devtools_notice_is_wired_backend_setup_and_frontend() {
        let src = include_str!("main.rs");
        // ★(통합 0.14.41 D — 교차 WP 결합 수리): 종전 `src.split("#[cfg(test)]").next()` 는 파일 안
        //   **첫** "#[cfg(test)]" 에서 끊었다. WP-B2 가 독립 `#[cfg(test)] fn parse_reinject_counts`
        //   (review1 m9 FIX)를 이 테스트 모듈보다 앞에 추가하면서, 그 지점에서 잘려 아래 `setup()`
        //   호출부(6892행대)가 "프로덕션" 영역 밖으로 밀려나 이 핀이 거짓 FAIL 을 냈다. 이 파일의
        //   다른 모든 소스 핀(:7076·:7193·:7645·:12104)이 쓰는 안전한 경계
        //   `"#[cfg(test)]\nmod tests {"`(테스트 모듈 시작 그 자체)로 맞춘다 — 의미(=setup() 안의
        //   실제 배선을 본다)는 그대로, 파일 앞쪽에 독립 `#[cfg(test)]` 함수가 몇 개 더 늘어도
        //   깨지지 않는다.
        let prod = &src[..src.find("#[cfg(test)]\nmod tests {").expect("테스트 모듈 경계 소실")];
        let kind = concat!("\"devtools", "-missing\"");
        assert!(
            prod.contains(&format!("const DEVTOOLS_NOTICE_KIND: &str = {kind};")),
            "백엔드 kind 상수 부재 — 알림을 쌓는 쪽이 없다"
        );
        assert!(
            prod.contains("push_onboard_notice(handle, DEVTOOLS_NOTICE_KIND,"),
            "안내가 onboard-notice 채널(push + pull 회수)로 나가지 않는다"
        );
        let sd = prod.find("spawn_seal_selfdiag(handle.clone());").expect("setup 봉인 자가진단 호출 소실");
        let dn = prod.find("maybe_push_devtools_notice(&handle);").expect("setup 에서 CLT 안내를 부르지 않는다");
        assert!(sd < dn, "CLT 안내 호출이 macOS setup 블록(봉인 자가진단 뒤)에 있지 않다");
        let ui = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../ui/src/main.ts"),
        )
        .expect("ui/src/main.ts 를 읽지 못했다 — 측정 불능은 통과가 아니다");
        assert!(
            ui.contains(&format!("kind === {kind}")),
            "프런트 showOnboardNotice 가 {kind} 를 모른다 — 백엔드가 쌓아도 알림이 조용히 사라진다"
        );
    }

    /// ★S1 버그2(오너 2026-11-22 「"개발자 도구 없이 동작 중입니다" 안내가 사라져야 한다」) — 안내의 '있음'은
    /// CLT 에 있거나 **좌석이 받는 대역이 내주는 것**이다(lib `seat_tool_present` 한 판정). 대역을 받는 맥의 좌석에서는
    /// python3·git 이 앱에 든 것으로 풀리고 설치 창이 뜨지 않으므로, 종전 안내("설치 창이 뜰 수 있습니다")는 거짓이 된다.
    /// 이 핀은 setup 의 안내 판정이 CLT 만 세는 종전 호출로 되돌아가면 붉다(소스 대조 — 판정의 동작은 lib 시험이 잰다).
    #[test]
    fn devtools_notice_counts_the_standin_as_present() {
        let src = include_str!("main.rs");
        let prod = &src[..src.find("#[cfg(test)]\nmod tests {").expect("테스트 모듈 경계 소실")];
        let i = prod.find("fn maybe_push_devtools_notice(").expect("maybe_push_devtools_notice 소실");
        let body = &prod[i..prod[i..].find("\n}\n").map(|e| i + e).expect("함수 끝 소실")];
        for tool in ["python3", "git"] {
            assert!(
                body.contains(&format!("cys::macos_devtools::seat_tool_present(&exe_dir, \"{tool}\")")),
                "안내 판정이 {tool} 을 좌석 기준(CLT 또는 대역)으로 세지 않는다 — 대역이 도는 맥에도 안내가 뜬다"
            );
        }
        assert!(
            !body.contains("cys::macos_devtools::clt_tool_present("),
            "안내 판정이 CLT 만 세는 종전 호출을 아직 쓴다"
        );
    }

    /// ★U15 안내 판정 진리표 — macOS ∧ 이 버전 미고지 ∧ 도구 결손일 때만 · 문구는 lib 정본 그대로.
    #[test]
    fn devtools_notice_due_truth_table() {
        let full = devtools_notice_due("macos", false, false, false).expect("CLT 없는 맥에 안내가 없다");
        assert_eq!(
            Some(full.clone()),
            cys::macos_devtools::devtools_missing_notice(false, false),
            "GUI 안내가 lib 정본 문구와 갈라졌다(사본 금지)"
        );
        assert_eq!(devtools_notice_due("macos", true, false, false), None, "버전당 1회 스로틀이 없다");
        assert_eq!(devtools_notice_due("macos", false, true, true), None, "CLT 있는 맥에서 안내가 떴다");
        for os in ["windows", "linux", ""] {
            assert_eq!(devtools_notice_due(os, false, false, false), None, "{os} 에서 맥 안내가 떴다");
        }
        assert!(devtools_notice_marker()
            .to_string_lossy()
            .ends_with(&format!("devtools-notice-{}", env!("CARGO_PKG_VERSION"))));
    }

    /// ★SEAL-DIAG pull 캐시 회귀 핀 ②(F3 격차1): 합산은 **어느 파손 판정도 떨어뜨리지
    /// 않는다.** 둘 다 참이면 봉인 쪽을 돌려준다 — push 에서 codesign(초 단위)이 나중에
    /// 도착해 토스트를 덮는 순서의 pull 판 보존(덮어쓰기 의미론 계약 · 결론은 양쪽 다
    /// "재설치"라 안내 불일치 없음). 여기가 무너지면 push 유실 기동에서 봉인 파손이
    /// 구조 무결(None)에 가려 침묵한다.
    #[cfg(target_os = "macos")]
    #[test]
    fn bundle_integrity_merge_never_drops_a_damage_verdict() {
        let s = || Some("구조 결손 안내".to_string());
        let b = || Some("봉인 파손 안내".to_string());
        // 무고장 = 무음(오보 없음).
        assert_eq!(merge_integrity_pull(None, None), None);
        // 한쪽만 참 → 그 판정이 그대로 살아 나간다(어느 쪽도 소실 금지).
        assert_eq!(merge_integrity_pull(s(), None), s());
        assert_eq!(merge_integrity_pull(None, b()), b());
        // 둘 다 참 → 봉인(나중 도착)이 덮는다 — push 토스트 덮어쓰기 순서와 동일.
        assert_eq!(merge_integrity_pull(s(), b()), b());
    }

    /// ★D4 팔레트 노출 게이트 회귀 핀 → ★0.15.0 T8(조립 · C11 11.9): 드리프트 = 승격 상태인데 지침의 **머리말**이 현행
    /// 틀의 머리말과 다를 때**만**이다. 고정하는 것 — ⓐ 조립된 지침의 본문(사용자 본부 지침)을 고친 것은 드리프트가 아니다
    /// (종전 'md≠틀' 판정은 이것으로 늘 켜져 수정을 지우는 '재적용'을 권했다) ⓑ 틀 전진(머리말 변경)은 드리프트 ⓒ 구분선
    /// 없는 옛 승격본(.pre-ceo 실재)은 조립으로 다시 승격하라고 노출 ⓓ 판독 불가·구분선 없는 틀은 보수적 비노출(C03 관할).
    #[test]
    fn ceo_drift_verdict_gate_matrix() {
        let sep = CEO_SEPARATOR;
        let tmpl_v1 = format!("CEO 머리말 v1\n{sep}표준 MASTER\n");
        let tmpl_v2 = format!("CEO 머리말 v2\n{sep}표준 MASTER v2\n");
        let composed_v1 = format!("CEO 머리말 v1\n{sep}표준 MASTER\n");
        let composed_v1_edited =
            format!("CEO 머리말 v1\n{sep}표준 MASTER\nUSERFIX-사용자가 고친 줄\n");
        let (t1, t2) = (Some(tmpl_v1.as_bytes()), Some(tmpl_v2.as_bytes()));
        // ⓐ 현행 머리말로 조립 — 본문이 사용자 수정이든 아니든 비노출(.pre-ceo 유무와 무관).
        assert!(!ceo_drift_verdict(true, Some(composed_v1.as_bytes()), t1));
        assert!(!ceo_drift_verdict(
            true,
            Some(composed_v1_edited.as_bytes()),
            t1
        ));
        assert!(!ceo_drift_verdict(
            false,
            Some(composed_v1_edited.as_bytes()),
            t1
        ));
        // ⓑ 틀 전진(머리말 v1 → v2) — 노출(재실행 = 머리말만 다시 조립 · 본문 유지). 조립 자체가 승격이라 .pre-ceo 불요.
        assert!(ceo_drift_verdict(
            true,
            Some(composed_v1_edited.as_bytes()),
            t2
        ));
        assert!(ceo_drift_verdict(
            false,
            Some(composed_v1_edited.as_bytes()),
            t2
        ));
        // ⓒ 구분선 없는 옛 승격본(.pre-ceo 실재) → 노출 / 미승격 표준 MASTER(.pre-ceo 부재) → 비노출(주권 편집).
        assert!(ceo_drift_verdict(
            true,
            Some("구 6KB CEO 머리글만 있는 옛 사본\n".as_bytes()),
            t2
        ));
        assert!(!ceo_drift_verdict(
            false,
            Some("표준 MASTER\nUSERFIX\n".as_bytes()),
            t2
        ));
        // CRLF 로 바뀐 같은 구분선도 머리말로 읽는다(cys-dept 와 같은 규칙).
        let crlf = composed_v1_edited.replace('\n', "\r\n");
        let tmpl_crlf = tmpl_v1.replace('\n', "\r\n");
        assert!(!ceo_drift_verdict(
            true,
            Some(crlf.as_bytes()),
            Some(tmpl_crlf.as_bytes())
        ));
        // ⓓ 판독 불가(어느 쪽이든)·구분선 없는 틀 → 비노출(보수) — 틀 소실·스텁 시 재실행 권유 금지.
        assert!(!ceo_drift_verdict(true, None, t2));
        assert!(!ceo_drift_verdict(true, Some(composed_v1.as_bytes()), None));
        assert!(!ceo_drift_verdict(true, None, None));
        assert!(!ceo_drift_verdict(
            true,
            Some(composed_v1.as_bytes()),
            Some("CEO-STUB\n".as_bytes())
        ));
    }

    /// ★RULINGS CB1 파리티: 앱의 '승격' 술어가 A12·preflight·javis_org·cys-dept 와 같은 픽스처 한 벌에 같은 답을 낸다.
    #[test]
    fn ceo_promoted_matches_the_shared_fixture() {
        let fx: serde_json::Value = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../cysjavis-pack/bin/tests/fixtures/ceo-promoted-cases.json"
        )))
        .unwrap();
        assert_eq!(fx["separator"].as_str(), Some(CEO_SEPARATOR));
        let mut ran = 0;
        for (i, c) in fx["cases"].as_array().unwrap().iter().enumerate() {
            // ★CG2: 실제 항목으로 판정한다(디렉티브 폴더 하나 — 운영 경로와 같은 두 조각).
            let dir = std::env::temp_dir().join(format!("cys-app-cb1-{}-{i}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            if let Some(md) = c["md"].as_str() {
                std::fs::write(dir.join("MASTER_DIRECTIVE.md"), md).unwrap();
            }
            let pre = dir.join("MASTER_DIRECTIVE.md.pre-ceo");
            match c["pre_ceo"].as_str() {
                None => {}
                Some("file") => std::fs::write(&pre, "백업\n").unwrap(),
                Some("directory") => std::fs::create_dir(&pre).unwrap(),
                #[cfg(unix)]
                Some("dangling-link") => {
                    std::os::unix::fs::symlink(dir.join("nowhere"), &pre).unwrap()
                }
                #[cfg(unix)]
                Some("unreadable") => {
                    use std::os::unix::fs::PermissionsExt;
                    std::fs::write(&pre, "백업\n").unwrap();
                    std::fs::set_permissions(&pre, std::fs::Permissions::from_mode(0o000)).unwrap();
                }
                Some(_) => {
                    let _ = std::fs::remove_dir_all(&dir);
                    continue;
                }
            }
            assert_eq!(
                ceo_promoted_at(&dir),
                c["promoted"].as_bool().unwrap(),
                "앱 술어 ≠ 픽스처: {}",
                c["name"]
            );
            ran += 1;
            let _ = std::fs::remove_dir_all(&dir);
        }
        assert!(ran >= 12, "픽스처 행을 거의 못 돌렸다: {ran}");
    }

    /// ★T8: 앱의 조립 구분선은 생성기(`scripts/gen_ceo_template.py` SEPARATOR)와 같은 바이트이고, 출하 틀
    /// (`cysjavis-pack/directives/CEO_TEMPLATE.md`)에 정확히 한 번 있으며 그 뒤가 출하 MASTER 전문이다(조립 계약의 원천).
    #[test]
    fn ceo_separator_matches_generator() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap();
        let gen = std::fs::read_to_string(root.join("scripts/gen_ceo_template.py")).unwrap();
        let literal = CEO_SEPARATOR.replace('\n', "\\n");
        assert!(
            gen.contains(&format!("SEPARATOR = \"{literal}\".encode(\"utf-8\")")),
            "생성기의 SEPARATOR 리터럴이 앱 사본과 다르다(재조립 구분선 드리프트)"
        );
        let tmpl = std::fs::read(root.join("cysjavis-pack/directives/CEO_TEMPLATE.md")).unwrap();
        let master =
            std::fs::read(root.join("cysjavis-pack/directives/MASTER_DIRECTIVE.md")).unwrap();
        let header = ceo_header(&tmpl).expect("출하 틀에 조립 구분선이 없다");
        let sep = CEO_SEPARATOR.as_bytes();
        assert_eq!(&tmpl[header.len()..header.len() + sep.len()], sep);
        assert_eq!(
            &tmpl[header.len() + sep.len()..],
            &master[..],
            "구분선 뒤가 출하 MASTER 전문이 아니다"
        );
        assert_eq!(
            tmpl.windows(sep.len()).filter(|w| *w == sep).count(),
            1,
            "구분선은 틀에 한 번만"
        );
    }

    /// [F1] open_path 실행형 게이트 — 실행비트 파일은 force 없이 executable_confirm으로 거절(fail-closed),
    /// 비존재 경로는 metadata 게이트에서 거절(스폰 없음). force 경로는 실제 스폰이라 여기서 검사하지 않는다.
    #[test]
    fn open_path_gates_executable_and_missing() {
        let r = open_path("/definitely/not/a/real/path-xyz".into(), None);
        assert!(r.is_err() && !r.unwrap_err().contains("executable_confirm"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let dir = std::env::temp_dir().join("cys-openpath-test");
            std::fs::create_dir_all(&dir).unwrap();
            let p = dir.join("run.sh");
            std::fs::write(&p, "#!/bin/sh\n").unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            let r = open_path(p.to_string_lossy().into_owned(), None);
            assert_eq!(r, Err("executable_confirm".to_string()));
        }
    }

    /// [F5] drain --verify 실패 분류 — 구버전 미지원(clap unknown-flag)과 크래시/하드캡을 구분한다.
    /// UI 문구 정직성: ①→"미지원" ②→"검증 실패(원인 미상)". 거동(plain drain 폴백)은 양쪽 동일.
    #[test]
    fn drain_verify_failure_classification() {
        // ① 구버전: clap exit 2 + unexpected argument → unsupported
        let e1 = classify_drain_verify_failure(
            Some(2),
            "error: unexpected argument '--verify' found\n\nUsage: cys drain [OPTIONS]",
        );
        assert!(e1.starts_with("unsupported:"), "구버전 미지원은 unsupported: {e1}");
        // ① exit 코드 미상이어도 stderr usage+--verify 패턴이면 unsupported
        let e1b = classify_drain_verify_failure(None, "Usage: cys drain --verify ...");
        assert!(e1b.starts_with("unsupported:"), "usage+--verify는 unsupported: {e1b}");
        // ② 하드캡 백스톱(exit 3) → verify_failed
        let e2 = classify_drain_verify_failure(Some(3), "");
        assert!(e2.starts_with("verify_failed:"), "exit3 백스톱은 verify_failed: {e2}");
        // ② 시그널 사망(code=None)·usage 무관 stderr → verify_failed
        let e2b = classify_drain_verify_failure(None, "thread 'main' panicked at ...");
        assert!(e2b.starts_with("verify_failed:"), "크래시는 verify_failed: {e2b}");
        // 정상 exit 1(부분 실패)은 JSON 경로라 여기 안 오지만, 분류가 오면 verify_failed(안전)
        let e2c = classify_drain_verify_failure(Some(1), "");
        assert!(e2c.starts_with("verify_failed:"), "exit1 무JSON은 verify_failed: {e2c}");
    }

    /// A안 회귀 박제(2026-07-11 오너 승인): 교대 게이트는 role/agent 붙은 세션만 지킨다.
    /// 맨 셸 pane(role·agent 없음)이 다시 게이트에 잡히면 기본 pane 1개만으로 자동 교대가
    /// 영영 보류돼 "taskkill 없인 데몬이 안 바뀐다" 실사고가 재발한다 — 그 회귀를 여기서 잡는다.
    #[test]
    fn bare_pane_does_not_block_rotation_but_role_or_agent_does() {
        let bare = json!({"exited": false, "role": null, "agent": null});
        let exited_agent = json!({"exited": true, "role": "worker", "agent": "claude"});
        let roled = json!({"exited": false, "role": "master", "agent": null});
        let agented = json!({"exited": false, "role": null, "agent": "claude"});
        let empty_strings = json!({"exited": false, "role": "", "agent": ""});
        assert!(!session_blocks_rotation(&bare), "맨 pane은 자동 교대를 막지 않는다");
        assert!(!session_blocks_rotation(&exited_agent), "죽은 세션은 세지 않는다");
        assert!(session_blocks_rotation(&roled), "role claim 세션은 보호");
        assert!(session_blocks_rotation(&agented), "agent 세션은 보호");
        assert!(!session_blocks_rotation(&empty_strings), "빈 문자열은 미부착으로 취급");
    }

    /// ★v4 GUI 온보딩 게이트 회귀 핀(0.12.52 cys-neo 실사고) — 마커가 현재 버전과 정확히 일치할
    /// 때만 스킵. 부재(신선 머신·직전 실패)·구버전·손상 = 실행(fail-open 치유 방향). 이 판정이
    /// .pack-version 등 팩 상태를 일절 보지 않는 것이 요점 — cysd 선행이 게이트를 선점 못 한다.
    #[test]
    fn install_stamp_is_alive_on_the_real_install_path_and_closed_elsewhere() {
        use std::path::Path;
        let home = Path::new("/Users/x");
        // 실제 설치 경로는 **반드시** 통과해야 한다 — 여기가 막히면 기능이 조용히 죽는다.
        assert!(strict_install_bundle_ok(
            Path::new("/Applications/cys.app/Contents/MacOS"),
            home
        ));
        assert!(strict_install_bundle_ok(
            Path::new("/Users/x/Applications/cys.app/Contents/MacOS"),
            home
        ));
        // 개발 빌드·App Translocation — 매 실행 경로가 달라지므로 반드시 막혀야 한다.
        assert!(!strict_install_bundle_ok(
            Path::new("/Users/x/dev/cys-t1/target/debug"),
            home
        ));
        assert!(!strict_install_bundle_ok(
            Path::new("/private/var/folders/ab/AppTranslocation/XYZ/d/cys.app/Contents/MacOS"),
            home
        ));
        // 막힌 경로에서는 스탬프가 없다(= 묻지 않음).
        assert_eq!(
            install_stamp_for(Path::new("/tmp/cys-app"), home, "0.14.34"),
            None
        );
        // 실제 디스크의 번들 모양 디렉터리로 dev:ino|버전 형식을 확인한다.
        let tmp = std::env::temp_dir().join(format!("cys-stamp-{}", std::process::id()));
        let macos = tmp.join("Applications/cys.app/Contents/MacOS");
        std::fs::create_dir_all(&macos).unwrap();
        let got = install_stamp_for(&macos.join("cys-app"), &tmp, "0.14.34");
        std::fs::remove_dir_all(&tmp).ok();
        // ★W-1: 플랫폼별 계약을 둘 다 고정한다 — 유닉스는 번들 신원을 재고, 그 밖은 번들 모양이어도
        // 판정하지 않는다(= 묻지 않음). 한쪽만 고정하면 다른 쪽이 조용히 바뀌어도 초록이다.
        #[cfg(unix)]
        {
            let got = got.expect("유닉스에서 번들 모양 경로는 스탬프가 나와야 한다");
            let (ident, ver) = split_install_stamp(&got);
            assert_eq!(ver, Some("0.14.34"));
            assert!(ident.contains(':') && ident.split(':').all(|p| p.parse::<u64>().is_ok()));
        }
        #[cfg(not(unix))]
        {
            assert_eq!(got, None, "유닉스 밖은 판정 불능 = 묻지 않음");
        }
    }

    #[test]
    fn fresh_start_asks_on_reinstall_but_never_on_a_plain_upgrade() {
        use FreshStartPrompt::*;
        let a1 = "16777232:100|0.14.33"; // 설치본 A, 버전 1
        let b1 = "16777232:200|0.14.33"; // 설치본 B(다른 inode), 같은 버전 = 재설치(또는 같은 버전 덮어쓰기)
        let b2 = "16777232:200|0.14.34"; // 설치본 B, 버전 2 = 업그레이드
        // 물을 것이 없거나 판정 불능(개발 빌드·translocation) — 묻지 않는다
        assert_eq!(decide_fresh_start_prompt(false, None, Some(a1)), Skip);
        assert_eq!(decide_fresh_start_prompt(true, Some(a1), None), Skip);
        // 도입 전 설치본 — 소급 심문 금지(기록만)
        assert_eq!(decide_fresh_start_prompt(true, None, Some(a1)), Seed);
        // 같은 설치본 계속 사용 — 매 기동 묻지 않는다
        assert_eq!(decide_fresh_start_prompt(true, Some(a1), Some(a1)), Skip);
        // ★핵심 경로 — 지웠다 같은 버전을 다시 깔았다. 같은 버전 '수리용 덮어쓰기'도 여기로 온다(결정 B 가
        //   수용한 안전한 쪽 오탐: 기본 선택이 '이어서 사용하기'이고 [새로 시작]도 부팅 뒤 문구 확인을 거친다).
        assert_eq!(decide_fresh_start_prompt(true, Some(a1), Some(b1)), Ask);
        // ★업그레이드는 **언제나** 묻지 않는다 — 판정 입력에 휴지통·mtime 같은 외부 신호가 없으므로
        //   reviewer-codex R-1 재현(무관한 cys-*.app 사본을 휴지통에 넣으면 업그레이드가 Ask)이 설 자리가 없다.
        //   지우고 새 버전을 받은 경우도 여기로 온다 — 결정 B 의 의도된 미탐(= 종전 동작).
        assert_eq!(decide_fresh_start_prompt(true, Some(a1), Some(b2)), Seed);
        // 손상·구형식 기록은 업그레이드 여부를 알 수 없다 → 안전한 쪽
        assert_eq!(decide_fresh_start_prompt(true, Some(" \n"), Some(a1)), Seed);
        assert_eq!(decide_fresh_start_prompt(true, Some("16777232:100"), Some(b2)), Seed);
    }

    /// ★W-2 결정 C 회귀 핀(reviewer-codex R-1 MAJOR 4): 기록하지 못한 선택을 성공으로 보고하지 않는다.
    #[test]
    fn fresh_start_ack_never_reports_an_unrecorded_choice_as_success() {
        let dir = std::env::temp_dir().join(format!("cys-ack-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(".install-identity");
        // 스탬프를 잴 수 없으면 기록하지 못한 것이다 — 종전처럼 Ok 로 접으면 질문이 매 기동 반복된다.
        assert!(record_install_identity(&path, None).is_err());
        assert!(!path.exists(), "실패 경로가 파일을 남기면 안 된다");
        // 쓰기 실패(부모 디렉터리 부재)도 실패로 돌려준다.
        assert!(record_install_identity(&dir.join("no-such-dir/.install-identity"), Some("1:2|0.14.34")).is_err());
        // 성공은 실제로 기록됐을 때만.
        record_install_identity(&path, Some("1:2|0.14.34")).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "1:2|0.14.34");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// ★W-2 결정 A 회귀 핀(reviewer-codex R-1 BLOCKER 2): 부팅 작업이 하나라도 살아 있으면 초기화는 거부된다 —
    /// 가드 수명이 곧 관문이다(중첩·조기 return·패닉 되감기 모두 Drop 으로 닫힌다).
    #[test]
    fn factory_reset_is_refused_while_boot_work_is_in_flight() {
        use std::time::Duration;
        assert_eq!(reset_blocked_by_boot(0, Duration::ZERO), None);
        let why = reset_blocked_by_boot(1, Duration::ZERO).expect("부팅 작업이 남아 있으면 거부");
        // CEO 조건 (나): 거부는 '고장'이 아니라 '잠시 후 다시' 안내다 — 프런트는 이 머리로 안내 토스트를 고른다.
        assert!(why.starts_with(BOOT_GATE_REFUSAL_LEAD) && why.contains("잠시 후 다시"), "{why}");
        // 같은 전역을 만지는 다른 테스트가 없더라도 **증감**만 본다(병렬 실행에 강건).
        let base = boot_gate_snapshot().0;
        {
            let _setup = BootWorkGuard::enter();
            let (n, since) = boot_gate_snapshot();
            assert_eq!(n, base + 1);
            assert!(since < BOOT_GATE_FAIL_OPEN, "방금 시작한 부팅 작업은 상한 안이다");
            assert!(boot_gate_refusal().is_some());
            {
                // setup 안에서 업데이트 팩 반영·조직 복원이 겹친다
                let _restore = BootWorkGuard::enter();
                assert_eq!(boot_gate_snapshot().0, base + 2);
            }
            assert_eq!(boot_gate_snapshot().0, base + 1);
        }
        assert_eq!(boot_gate_snapshot().0, base);
        // 패닉으로 끝난 부팅 작업도 관문을 영구히 닫아 두지 않는다(되감기 Drop).
        let r = std::panic::catch_unwind(|| {
            let _g = BootWorkGuard::enter();
            panic!("W-2 결정 A 가드 되감기 검체 — 의도된 패닉");
        });
        assert!(r.is_err());
        assert_eq!(boot_gate_snapshot().0, base);
    }

    /// ★CEO 조건 (가) 회귀 핀: 끝나지 않는 부팅 작업이 있어도 관문은 상한 뒤 **반드시** 열린다(fail-open) —
    /// 닫힌 채 굳으면 툴바 [완전 초기화]가 영구 잠김이 된다.
    #[test]
    fn boot_gate_fails_open_after_the_cap_even_if_a_boot_task_never_ends() {
        use std::time::Duration;
        let cap = BOOT_GATE_FAIL_OPEN;
        assert!(reset_blocked_by_boot(1, cap - Duration::from_millis(1)).is_some(), "상한 직전까지는 닫혀 있다");
        assert_eq!(reset_blocked_by_boot(1, cap), None, "상한에서 연다");
        assert_eq!(reset_blocked_by_boot(7, cap * 3), None, "멈춘 작업이 여럿이어도 연다");
        // 상한은 정상 부팅의 가장 긴 경로(setup 데몬 재시도 20회×15초)보다 길어야 정상 부팅 중에 열리지 않는다.
        assert!(cap > Duration::from_secs(20 * 15));
    }

    /// ★W-2 결정 A 배선 핀: 관문은 **실제 부팅 기계**에 무장돼 있어야 뜻이 있다(배선이 빠지면 관문은 늘 열려
    /// 있고 위 가드 테스트는 초록인 채로 무의미해진다). 같은 파일의 factory_reset_execute 트립와이어와 같은
    /// 방식으로 소스 구조를 잰다: setup·조직 복원은 spawn **전에**, 업데이트 팩 반영은 init-pack **전에** 가드를
    /// 잡고, 초기화 실행은 데몬 정지 **전에** 관문을 본다. ★W-3-a: setup 의 온보딩 판정에는 훅 실재 확인이
    /// 배선돼 있어야 한다(마커만 믿는 판정으로의 회귀 차단).
    #[test]
    fn boot_work_gate_is_armed_on_every_boot_task_and_checked_before_reset() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/main.rs");
        let src = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("main.rs 를 읽지 못했다({}): {e}", path.display()));
        // 이 테스트 자신의 문자열에 걸리지 않도록 테스트 모듈 앞(본문)만 본다.
        let body = &src[..src.find("#[cfg(test)]\nmod tests {").expect("테스트 모듈 경계 소실")];
        let seg = |start: &str, end: &str| -> &str {
            let s = body.find(start).unwrap_or_else(|| panic!("`{start}` 소실 — 배선 핀 재배선 필요"));
            let rest = &body[s..];
            &rest[..rest.find(end).unwrap_or(rest.len())]
        };
        let before = |seg: &str, first: &str, then: &str, what: &str| {
            let a = seg.find(first).unwrap_or_else(|| panic!("{what}: `{first}` 없음"));
            let b = seg.find(then).unwrap_or_else(|| panic!("{what}: `{then}` 없음"));
            assert!(a < b, "{what}: `{first}` 가 `{then}` 보다 먼저 와야 한다");
        };
        let setup = seg(".setup(|app| {", ".run(tauri::generate_context!())");
        before(setup, "BootWorkGuard::enter()", "tauri::async_runtime::spawn(", "setup 부팅 태스크");
        let restore = seg("fn spawn_org_restore(", "\n}\n");
        before(restore, "BootWorkGuard::enter()", "tauri::async_runtime::spawn(", "조직 복원");
        let apply = seg("fn maybe_apply_pending_update(", "\n}\n");
        before(apply, "BootWorkGuard::enter()", "sealed_sidecar_cys(", "업데이트 팩 반영");
        let exec = seg("async fn factory_reset_execute(", "\n#[tauri::command]");
        let gate = "boot_gate_refusal()";
        before(exec, gate, "stop_daemons_and_unregister", "초기화 실행");
        before(exec, gate, "spawn_blocking", "초기화 실행");
        // ★W-3-a(R3-B1) + W-4-a: 온보딩 계획은 마커만이 아니라 실제 홈·팩의 훅 관측(3상태)을 입력으로 받는다.
        assert!(
            seg("let onboard_seen = ", ";").contains("observe_gui_hooks()")
                && seg("let (onboard_plan, onboard_unrecorded) = gui_onboard_plan_under(", ");").contains("&onboard_seen")
                && seg("fn observe_gui_hooks()", "\n}\n")
                    .contains("observe_gui_hooks_under(&cys::home_dir(), &cys::pack::pack_dir())"),
            "setup 의 온보딩 계획에 실제 홈·팩의 훅 관측이 빠졌다 — 마커만 믿는 판정으로 회귀(R3-B1)"
        );
        // ★W-4-b: 판정 불가 시도 기록은 실제 온보딩 직전에 쓴다(맥·윈도우 둘 다).
        before(setup, "record_gui_onboard_attempt(", "maybe_macos_onboard()", "시도 기록 → macOS 온보딩");
        before(setup, "record_gui_onboard_attempt(", "maybe_windows_onboard()", "시도 기록 → Windows 온보딩");
        // ★W-5-a: 온보딩 여부는 시도 기록 **뒤의** 계획으로 정한다 — 기록을 남기지 못한 기동은 Capped 로 바뀌어 시도하지 않는다.
        before(setup, "record_gui_onboard_attempt(", "let needs_onboard", "시도 기록 결과 → 온보딩 여부");
        // ★W-4-c: 안내는 저장소에 먼저 쌓고 emit 한다 — 프런트의 listen 직후 pull 이 emit-before-listen 유실을 회수하는 전제.
        before(seg("fn push_onboard_notice(", "\n}\n"), "v.push((kind", "app.emit(\"onboard-notice\"", "안내 저장 → emit");
        // CEO 조건 (나): 프런트가 거부를 '잠시 후 다시'로 알아보는 머리 문구가 두 언어에서 같다.
        let ui = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../ui/src/resetconfirm.ts");
        let ui_src = std::fs::read_to_string(&ui)
            .unwrap_or_else(|e| panic!("resetconfirm.ts 를 읽지 못했다({}): {e}", ui.display()));
        let want = format!("export const BOOT_GATE_REFUSAL_LEAD = \"{BOOT_GATE_REFUSAL_LEAD}\";");
        assert!(ui_src.contains(&want), "프런트 거부 머리 문구가 백엔드와 다르다 — 기대: {want}");
    }

    #[test]
    fn needs_gui_onboard_only_skips_on_exact_version_match() {
        let (yes, no) = (&HookPresence::Installed, &HookPresence::Missing);
        assert!(needs_gui_onboard(None, "0.12.53", yes), "마커 부재 = 온보딩(신선·직전 실패)");
        assert!(!needs_gui_onboard(Some("0.12.53"), "0.12.53", yes), "정확 일치 = 스킵");
        assert!(!needs_gui_onboard(Some("0.12.53\n"), "0.12.53", yes), "개행 trim 후 일치 = 스킵");
        assert!(needs_gui_onboard(Some("0.12.52"), "0.12.53", yes), "구버전 = 온보딩(업그레이드)");
        assert!(needs_gui_onboard(Some("garbage"), "0.12.53", yes), "손상 = 온보딩(fail-open)");
        // ★W-3-a: 마커가 맞아도 훅이 실제로 없으면 온보딩한다(마커 ≠ 실재).
        assert!(needs_gui_onboard(Some("0.12.53"), "0.12.53", no), "마커 일치 + 훅 부재 = 온보딩(자가 치유)");
        // ★W-4-a: 판정 불가도 설치됨이 아니다(몇 번 돌릴지는 plan_gui_onboard — 상한 뒤에도 '설치됨'으로 바뀌지 않는다).
        let undet = HookPresence::Undeterminable("x".into());
        assert!(needs_gui_onboard(Some("0.12.53"), "0.12.53", &undet), "마커 일치 + 판정 불가 = 설치됨 아님");
    }

    /// ★W-3-a: 온보딩 결과(각성 훅)의 실재 확인은 `cys init-pack` 이 등록하는 대상·명령과 같아야 한다 — 정상 설치는
    /// '설치됨'(평시 부트에 온보딩이 돌지 않는다), 완전 초기화의 실제 훅 해제 뒤에는 '없음'.
    #[test]
    fn gui_hooks_installed_follows_what_init_pack_registers() {
        let home = std::env::temp_dir().join(format!("cys-w3-hooks-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let pack = home.join(".cys/pack");
        assert!(!hooks_installed(&home, &pack), "팩 훅 스크립트 부재 = 설치 안 됨");
        std::fs::create_dir_all(pack.join("hooks")).unwrap();
        for h in cys::pack::AWAKENING_HOOKS.iter() {
            std::fs::write(pack.join("hooks").join(h.script), "#!/bin/sh\n").unwrap();
        }
        // 프로필이 없으면 init-pack 이 만드는 ~/.claude/settings.json 이 대상이다 — 아직 없다.
        assert!(!hooks_installed(&home, &pack), "등록 대상 settings.json 부재 = 설치 안 됨");
        let main_settings = home.join(".claude/settings.json");
        std::fs::create_dir_all(main_settings.parent().unwrap()).unwrap();
        cys::pack::merge_desired_hooks(&main_settings, &pack, &cys::pack::AWAKENING_HOOKS).unwrap();
        assert!(hooks_installed(&home, &pack), "init-pack 과 같은 등록 = 설치됨");
        let cur = env!("CARGO_PKG_VERSION");
        assert!(
            !needs_gui_onboard(Some(cur), cur, &observe_gui_hooks_under(&home, &pack).presence()),
            "정상 설치 + 현재 버전 마커 = 온보딩 안 함(평시 부트 비용 회귀 금지)"
        );
        // 프로필이 하나 더 생기면 init-pack 은 거기에도 등록한다 — 거기 없으면 설치 미완.
        std::fs::create_dir_all(home.join(".claude-2")).unwrap();
        assert!(!hooks_installed(&home, &pack), "새 프로필에 훅 없음 = 설치 미완");
        cys::pack::merge_desired_hooks(&home.join(".claude-2/settings.json"), &pack, &cys::pack::AWAKENING_HOOKS)
            .unwrap();
        assert!(hooks_installed(&home, &pack));
        // 완전 초기화가 쓰는 실제 훅 해제 함수가 걷어내면 '없음'.
        cys::factory_reset::strip_cys_from_settings(&main_settings, &home.join(".cys")).unwrap();
        assert!(!hooks_installed(&home, &pack), "초기화의 훅 해제 뒤 = 설치 안 됨");
        // 부서 팩은 init-pack 이 개인 프로필에 훅을 쓰지 않는다 — 판정 대상 아님.
        assert!(hooks_installed(&home, &home.join(".cys/pack-dept-x")));
        std::fs::remove_dir_all(&home).ok();
    }

    /// ★W-3 게이트 9 — reviewer-codex R3-B1 검체의 동형 픽스처: 온보딩이 init-pack 을 마쳐 훅이 등록된 상태.
    fn b1_fixture(tag: &str) -> (std::path::PathBuf, std::path::PathBuf, std::path::PathBuf, std::path::PathBuf) {
        let home = std::env::temp_dir().join(format!("cys-w3-b1{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let pack = home.join(".cys/pack");
        std::fs::create_dir_all(pack.join("hooks")).unwrap();
        for h in cys::pack::AWAKENING_HOOKS.iter() {
            std::fs::write(pack.join("hooks").join(h.script), "#!/bin/sh\n").unwrap();
        }
        let settings = home.join(".claude/settings.json");
        std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
        cys::pack::merge_desired_hooks(&settings, &pack, &cys::pack::AWAKENING_HOOKS).unwrap();
        assert!(hooks_installed(&home, &pack), "검체 전제: 온보딩이 훅 등록까지 마쳤다");
        let marker = home.join(".cys/.gui-onboarded");
        (home, pack, settings, marker)
    }

    /// 두 검체의 끝 상태 판정 — '마커는 현재 버전 · 훅은 없음'. 마커만 믿던 판정(7f1cf1f 까지의 needs_gui_onboard)은
    /// 다음 기동 온보딩을 건너뛴다(= 훅 없는 영구 반쪽 · 위험 ③). W-3-a 판정은 온보딩을 다시 돌린다(= 자가 치유).
    fn b1_assert_end_state_heals(home: &std::path::Path, pack: &std::path::Path, marker: &std::path::Path, tag: &str) {
        let cur = env!("CARGO_PKG_VERSION");
        let value = std::fs::read_to_string(marker).unwrap();
        assert_eq!(value.trim(), cur, "B1({tag}) 끝 상태: 현재 버전 마커");
        assert!(!hooks_installed(home, pack), "B1({tag}) 끝 상태: 훅 없음");
        let marker_only_would_skip = value.trim() == cur;
        assert!(marker_only_would_skip, "B1({tag}) 반사실이 서지 않는다 — 검체가 위험 상태를 만들지 못했다");
        assert!(
            needs_gui_onboard(Some(&value), cur, &observe_gui_hooks_under(home, pack).presence()),
            "B1({tag}) 끝 상태가 다음 기동에 치유되지 않는다"
        );
        println!(
            "B1({tag}) 끝 상태: 마커={} · 훅 없음 · 마커만 믿던 판정=온보딩 건너뜀(위험 ③) · W-3-a 판정=온보딩(자가 치유)",
            value.trim()
        );
        std::fs::remove_dir_all(home).ok();
    }

    /// ★게이트 9-(a) R3-B1 (a) 동형: 온보딩이 init-pack 을 마치고 마커를 쓰기 직전에 멈춘 사이 완전 초기화가 마커를
    /// 격리하고 훅을 걷어내고 팩을 격리한다 → 온보딩이 재개돼 현재 버전 마커를 다시 쓴다(A4 를 제거했으므로 가로막는
    /// 래치가 없다). 초기화의 훅 해제는 실제 함수(strip_cys_from_settings), 격리는 rename 모형.
    #[test]
    fn b1_race_a_marker_rewritten_after_reset_heals_on_next_boot() {
        let (home, pack, settings, marker) = b1_fixture("a");
        std::fs::write(&marker, "0.14.33").unwrap(); // 업그레이드 온보딩 진행 중(옛 버전 마커)
        let q = home.join("quarantine");
        std::fs::create_dir_all(&q).unwrap();
        std::fs::rename(&marker, q.join(".gui-onboarded")).unwrap();
        cys::factory_reset::strip_cys_from_settings(&settings, &home.join(".cys")).unwrap();
        std::fs::rename(&pack, q.join("pack")).unwrap();
        std::fs::write(&marker, env!("CARGO_PKG_VERSION")).unwrap(); // setup 의 마커 기록과 같은 동작
        b1_assert_end_state_heals(&home, &pack, &marker, "a");
    }

    /// ★게이트 9-(b) R3-B1 (b) 동형: 첫 온보딩 중(마커 없음) 초기화가 목록을 뽑아 계획을 세운 뒤 온보딩이 마커를 쓴다
    /// → 초기화는 계획에 있는 것만 격리하고 훅을 걷어낸다 → 계획 밖 마커가 남는다.
    #[test]
    fn b1_race_b_marker_outside_reset_plan_heals_on_next_boot() {
        let (home, pack, settings, marker) = b1_fixture("b");
        let plan: Vec<std::path::PathBuf> = std::fs::read_dir(home.join(".cys"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        assert!(!plan.contains(&marker), "계획 수립 시점에는 마커가 없다");
        std::fs::write(&marker, env!("CARGO_PKG_VERSION")).unwrap(); // 계획 수립 뒤 온보딩이 마커를 쓴다
        let q = home.join("quarantine");
        std::fs::create_dir_all(&q).unwrap();
        for item in &plan {
            std::fs::rename(item, q.join(item.file_name().unwrap())).unwrap();
        }
        cys::factory_reset::strip_cys_from_settings(&settings, &home.join(".cys")).unwrap();
        assert!(marker.exists(), "계획 밖이라 격리되지 않은 마커");
        b1_assert_end_state_heals(&home, &pack, &marker, "b");
    }

    /// ★W-4 공용 — 관측 집계가 `Installed` 인가(W-3 테스트의 '설치됨' 단언을 3상태 위에서 그대로 읽는다).
    fn hooks_installed(home: &std::path::Path, pack: &std::path::Path) -> bool {
        observe_gui_hooks_under(home, pack).presence() == HookPresence::Installed
    }

    fn w4_kind(p: &HookPresence) -> &'static str {
        match p {
            HookPresence::Installed => "Installed",
            HookPresence::Missing => "Missing",
            HookPresence::Undeterminable(_) => "Undeterminable",
        }
    }

    /// ★W-4 공용 픽스처 — 팩 훅 스크립트만 갖춘 빈 홈(프로필·마커 없음 = 신선 머신).
    fn w4_home(tag: &str) -> (std::path::PathBuf, std::path::PathBuf) {
        let home = std::env::temp_dir().join(format!("cys-w4-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let pack = home.join(".cys/pack");
        std::fs::create_dir_all(pack.join("hooks")).unwrap();
        for h in cys::pack::AWAKENING_HOOKS.iter() {
            std::fs::write(pack.join("hooks").join(h.script), "#!/bin/sh\n").unwrap();
        }
        (home, pack)
    }

    /// init-pack 의 훅 단계와 같은 일(src/bin/cys.rs run_init_pack — 대상 = 개인 프로필 전부 · 없으면 ~/.claude/settings.json ·
    /// 대상마다 부모 폴더를 만들고 merge_desired_hooks · 하나라도 실패하면 rc=1). 팩 반영(install_staged)은 픽스처가 갖췄다.
    fn w4_init_pack_hooks(home: &std::path::Path, pack: &std::path::Path) -> Result<(), String> {
        let mut dirs = cys::pack::personal_profile_dirs_under(home);
        if dirs.is_empty() {
            dirs.push(home.join(".claude"));
        }
        let mut errs = Vec::new();
        for d in dirs {
            let _ = std::fs::create_dir_all(&d);
            if let Err(e) = cys::pack::merge_desired_hooks(&d.join("settings.json"), pack, &cys::pack::AWAKENING_HOOKS) {
                errs.push(e);
            }
        }
        if errs.is_empty() {
            Ok(())
        } else {
            Err(errs.join(" | "))
        }
    }

    /// GUI 기동 한 번을 setup 과 같은 순서로 돈다: 마커 읽기 → 관측 → 계획 → (실제 시도 직전) 시도 기록(★W-5-a: 남기지 못하면 그
    /// 기동은 Capped) → 기록 뒤의 계획으로 온보딩(= init-pack 훅 단계) → 성공이면 마커 → 재관측 → 안내. 반환 = (최종 계획, 기동 시
    /// 관측 집계, 안내, 온보딩 결과(돌았을 때만)).
    fn w4_boot(
        home: &std::path::Path,
        pack: &std::path::Path,
    ) -> (GuiOnboardPlan, HookPresence, Vec<(&'static str, String)>, Option<Result<(), String>>) {
        let cur = env!("CARGO_PKG_VERSION");
        let marker_path = home.join(".cys/.gui-onboarded");
        let attempts_path = home.join(".cys/.gui-onboard-attempts");
        let marker = std::fs::read_to_string(&marker_path).ok();
        let seen = observe_gui_hooks_under(home, pack);
        let (plan, unrecorded) = gui_onboard_plan_under(&seen, marker.as_deref(), &attempts_path, cur);
        let (plan, unrecorded) = record_gui_onboard_attempt(&attempts_path, cur, &seen, plan, unrecorded);
        let needs = matches!(plan, GuiOnboardPlan::Run | GuiOnboardPlan::RunCounted(_));
        let result = needs.then(|| w4_init_pack_hooks(home, pack));
        if result == Some(Ok(())) {
            std::fs::write(&marker_path, cur).unwrap();
        }
        let after = if needs { observe_gui_hooks_under(home, pack) } else { seen.clone() };
        let notices = gui_onboard_notices(plan, &seen, &after, marker.is_some(), unrecorded.as_deref());
        (plan, seen.presence(), notices, result)
    }

    /// ★W-4-b: 계획 진리표 + 시도 기록의 '같은 상태' 규칙(버전·사유가 같을 때만 이어 센다 · 손상·부재 = 0).
    #[test]
    fn w4_plan_and_attempt_record_rules() {
        let undet = HookPresence::Undeterminable("a — b".into());
        let max = GUI_ONBOARD_MAX_UNDETERMINABLE_ATTEMPTS;
        assert_eq!(plan_gui_onboard(false, &HookPresence::Installed, 0), GuiOnboardPlan::Skip);
        assert_eq!(plan_gui_onboard(true, &HookPresence::Installed, 9), GuiOnboardPlan::Run, "업그레이드는 상한과 무관");
        assert_eq!(plan_gui_onboard(true, &HookPresence::Missing, 9), GuiOnboardPlan::Run, "고칠 수 있는 부재는 상한과 무관");
        assert_eq!(plan_gui_onboard(true, &undet, 0), GuiOnboardPlan::RunCounted(1));
        assert_eq!(plan_gui_onboard(true, &undet, max - 1), GuiOnboardPlan::RunCounted(max));
        assert_eq!(plan_gui_onboard(true, &undet, max), GuiOnboardPlan::Capped, "상한 = 멈춤");
        assert_eq!(plan_gui_onboard(true, &undet, max + 7), GuiOnboardPlan::Capped);
        let rec = r#"{"version":"1.0.0","reason":"a — b","attempts":2}"#;
        assert_eq!(prior_gui_onboard_attempts(Some(rec), "1.0.0", "a — b"), 2);
        assert_eq!(prior_gui_onboard_attempts(Some(rec), "1.0.1", "a — b"), 0, "버전이 바뀌면 초기화");
        assert_eq!(prior_gui_onboard_attempts(Some(rec), "1.0.0", "a — c"), 0, "사유가 바뀌면 초기화");
        assert_eq!(prior_gui_onboard_attempts(Some("{bad"), "1.0.0", "a — b"), 0, "손상 기록 = 0");
        assert_eq!(prior_gui_onboard_attempts(None, "1.0.0", "a — b"), 0, "기록 없음 = 0");
    }

    /// ★W-4-a: 분류는 init-pack 의 병합기가 **실제로 하는 일**과 같다 — 표의 각 줄을 실제 `merge_desired_hooks` 로 확인한다:
    /// `Missing` 이면 병합이 성공해 설치됨이 되고, `Undeterminable` 이면 병합이 거부한다(= 온보딩이 고칠 수 없는 상태).
    #[cfg(unix)]
    #[test]
    fn w4_classification_matches_what_the_installer_does() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let (home, pack) = w4_home("classify");
        let reg = home.join("registered.json");
        cys::pack::merge_desired_hooks(&reg, &pack, &cys::pack::AWAKENING_HOOKS).unwrap();
        let write = |p: &std::path::Path, body: &str| std::fs::write(p, body).unwrap();
        type Make<'a> = Box<dyn Fn(&std::path::Path) + 'a>;
        let cases: Vec<(&str, Make<'_>, &str)> = vec![
            ("파일 없음", Box::new(|_| {}), "Missing"),
            ("빈 파일", Box::new(|p| write(p, "  \n")), "Missing"),
            ("빈 객체", Box::new(|p| write(p, "{}")), "Missing"),
            (
                "다른 훅만",
                Box::new(|p| write(p, r#"{"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"x"}]}]}}"#)),
                "Missing",
            ),
            ("등록됨", Box::new(|p| {
                std::fs::copy(&reg, p).unwrap();
            }), "Installed"),
            ("손상 JSON", Box::new(|p| write(p, "{bad")), "Undeterminable"),
            ("루트가 배열", Box::new(|p| write(p, "[]")), "Undeterminable"),
            ("hooks 가 배열", Box::new(|p| write(p, r#"{"hooks":[]}"#)), "Undeterminable"),
            ("hooks.SessionStart 가 객체", Box::new(|p| write(p, r#"{"hooks":{"SessionStart":{}}}"#)), "Undeterminable"),
            ("읽기 불가", Box::new(|p| {
                write(p, "{}");
                std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o000)).unwrap();
            }), "Undeterminable"),
            ("등재 없는 symlink", Box::new(|p| {
                let d = p.with_extension("dest");
                write(&d, "{}");
                symlink(&d, p).unwrap();
            }), "Undeterminable"),
            ("대상 없는 symlink", Box::new(|p| symlink(p.with_extension("nowhere"), p).unwrap()), "Undeterminable"),
            ("등재된 symlink", Box::new(|p| symlink(&reg, p).unwrap()), "Installed"),
        ];
        for (i, (name, make, want)) in cases.iter().enumerate() {
            let dir = home.join(format!("case{i}"));
            std::fs::create_dir_all(&dir).unwrap();
            let p = dir.join("settings.json");
            make(&p);
            if *name == "읽기 불가" && std::fs::read_to_string(&p).is_ok() {
                println!("w4 분류 {name}: 권한 000 이 읽기를 막지 못한다(root 실행) — 건너뜀");
                continue;
            }
            let got = classify_hook_settings(&p, &pack);
            assert_eq!(w4_kind(&got), *want, "{name}: {got:?}");
            let merged = cys::pack::merge_desired_hooks(&p, &pack, &cys::pack::AWAKENING_HOOKS);
            match *want {
                "Missing" => {
                    assert!(merged.is_ok(), "{name}: Missing 은 병합기가 고친다 — {merged:?}");
                    assert_eq!(classify_hook_settings(&p, &pack), HookPresence::Installed, "{name}: 병합 뒤 설치됨");
                }
                "Undeterminable" => assert!(merged.is_err(), "{name}: Undeterminable 은 병합기가 거부한다 — {merged:?}"),
                _ => {}
            }
            println!(
                "w4 분류 {name}: {got:?} · 병합기 {}",
                match &merged {
                    Ok(_) => "성공".to_string(),
                    Err(e) => format!("거부({e})"),
                }
            );
            let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600));
        }
        std::fs::remove_dir_all(&home).ok();
    }

    /// ★W-4-a 집계: 판정 불가 프로필 하나가 **다른 프로필의 복구를 막지 않는다** — 고칠 수 있는 부재가 있으면 그 기동은 세지
    /// 않고 돌려서 고친다(Missing 우선). 고칠 것이 없어진 뒤부터 판정 불가 상한이 센다. 상한 뒤에 새 프로필이 생겨도 복구된다.
    #[test]
    fn w4_undeterminable_profile_does_not_block_repair_of_others() {
        let (home, pack) = w4_home("mixed");
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        std::fs::write(home.join(".claude/settings.json"), "{bad").unwrap();
        std::fs::create_dir_all(home.join(".claude-2")).unwrap();
        let (p1, pr1, _, r1) = w4_boot(&home, &pack);
        assert_eq!((p1, w4_kind(&pr1)), (GuiOnboardPlan::Run, "Missing"), "고칠 수 있는 부재가 있으면 세지 않고 돈다");
        assert!(matches!(r1, Some(Err(_))), "손상 프로필은 여전히 거부 — {r1:?}");
        assert_eq!(classify_hook_settings(&home.join(".claude-2/settings.json"), &pack), HookPresence::Installed, "다른 프로필은 이번 기동에 복구");
        assert_eq!(w4_boot(&home, &pack).0, GuiOnboardPlan::RunCounted(1));
        let (p3, _, n3, _) = w4_boot(&home, &pack);
        assert_eq!(p3, GuiOnboardPlan::RunCounted(GUI_ONBOARD_MAX_UNDETERMINABLE_ATTEMPTS));
        assert!(n3.iter().any(|(k, _)| *k == "capped"), "상한 기동에 안내");
        assert_eq!(w4_boot(&home, &pack).0, GuiOnboardPlan::Capped);
        std::fs::create_dir_all(home.join(".claude-3")).unwrap();
        assert_eq!(w4_boot(&home, &pack).0, GuiOnboardPlan::Run, "상한이어도 새로 생긴 부재는 고친다");
        assert_eq!(classify_hook_settings(&home.join(".claude-3/settings.json"), &pack), HookPresence::Installed);
        assert_eq!(w4_boot(&home, &pack).0, GuiOnboardPlan::Capped, "같은 사유는 다시 상한(시도 기록 유지)");
        std::fs::remove_dir_all(&home).ok();
    }

    /// ★게이트 12 — reviewer-codex R4-M1 검체(hooks-probe 동형): 온보딩을 마친 홈(마커 = 현재 버전 · 훅 등록)에서 개인 프로필
    /// settings 를 ① 손상 JSON ② 읽기 불가 ③ 등재 없는 symlink 로 만든 뒤 5번 기동한다. 상한 없는 판정(22b59ff)이었다면 5번
    /// 모두 온보딩한다(반사실 — 같은 관측으로 센다 · 리뷰어 hooks-probe.log 3/3 과 같은 기제). 이제: 실제 시도 = 상한 · 매 기동
    /// 관측은 판정 불가(설치됨으로 뭉개지지 않음) · 상한 기동부터 매 기동 안내(문제 파일 경로 포함) · 파일을 고치면 기록이
    /// 초기화돼 한 번 복구(등록이 살아 있으면 0회) 뒤 안정.
    #[cfg(unix)]
    #[test]
    fn gate12_r4_m1_undeterminable_stops_within_cap_and_is_never_installed() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let cur = env!("CARGO_PKG_VERSION");
        let max = GUI_ONBOARD_MAX_UNDETERMINABLE_ATTEMPTS;
        for scenario in ["corrupt", "unreadable", "symlink"] {
            let (home, pack) = w4_home(&format!("g12-{scenario}"));
            let (p0, _, n0, r0) = w4_boot(&home, &pack);
            assert_eq!((p0, r0, n0.len()), (GuiOnboardPlan::Run, Some(Ok(())), 0), "{scenario}: 전제 — 신선 온보딩 성공·안내 없음");
            assert_eq!(w4_boot(&home, &pack).0, GuiOnboardPlan::Skip, "{scenario}: 전제 — 평시 기동은 온보딩 안 함");
            let settings = home.join(".claude/settings.json");
            match scenario {
                "corrupt" => std::fs::write(&settings, "{bad").unwrap(),
                "unreadable" => std::fs::set_permissions(&settings, std::fs::Permissions::from_mode(0o000)).unwrap(),
                _ => {
                    let dest = home.join("dotfile.json");
                    std::fs::write(&dest, "{}").unwrap();
                    std::fs::remove_file(&settings).unwrap();
                    symlink(&dest, &settings).unwrap();
                }
            }
            if scenario == "unreadable" && std::fs::read_to_string(&settings).is_ok() {
                println!("gate12 unreadable: 권한 000 이 읽기를 막지 못한다(root 실행) — 이 검체는 판정 불가를 만들 수 없어 건너뜀");
                std::fs::remove_dir_all(&home).ok();
                continue;
            }
            let (mut attempts, mut old_attempts) = (0u32, 0u32);
            for boot in 1..=5u32 {
                let marker = std::fs::read_to_string(home.join(".cys/.gui-onboarded")).ok();
                let (plan, presence, notices, result) = w4_boot(&home, &pack);
                assert_eq!(w4_kind(&presence), "Undeterminable", "{scenario} boot={boot}: 판정 불가여야 한다 — {presence:?}");
                assert_eq!(marker.as_deref().map(str::trim), Some(cur), "{scenario}: 마커는 현재 버전 그대로(= R4-M1 전제)");
                old_attempts += u32::from(needs_gui_onboard(marker.as_deref(), cur, &presence));
                if let Some(r) = &result {
                    attempts += 1;
                    assert!(r.is_err(), "{scenario} boot={boot}: 병합기가 거부해야 한다(검체가 고칠 수 없는 상태) — {r:?}");
                }
                let capped = notices.iter().find(|(k, _)| *k == "capped").map(|(_, m)| m.clone());
                assert_eq!(capped.is_some(), boot >= max, "{scenario} boot={boot}: 상한 안내는 상한 기동부터 매 기동");
                if let Some(m) = &capped {
                    assert!(m.contains(&settings.display().to_string()), "{scenario}: 안내에 문제 파일 경로 — {m}");
                }
                println!(
                    "gate12 {scenario} boot={boot} 관측={} 계획={plan:?} 시도={} installer={} 안내={}",
                    w4_kind(&presence),
                    if result.is_some() { "예" } else { "아니오" },
                    result.as_ref().map_or("-".to_string(), |r| format!("{r:?}")),
                    capped.as_deref().unwrap_or("-")
                );
            }
            assert_eq!(attempts, max, "{scenario}: 5기동 중 실제 시도 = 상한 {max}");
            assert_eq!(old_attempts, 5, "{scenario}: 반사실 — 상한 없는 판정(22b59ff)은 5기동 모두 온보딩");
            println!("gate12 {scenario}: 실제 시도 {attempts}/5 (상한 {max}) · 상한 없는 판정(22b59ff 기제) {old_attempts}/5");
            match scenario {
                "corrupt" => std::fs::write(&settings, "{}").unwrap(),
                "unreadable" => std::fs::set_permissions(&settings, std::fs::Permissions::from_mode(0o600)).unwrap(),
                _ => std::fs::remove_file(&settings).unwrap(),
            }
            let (pf, _, nf, rf) = w4_boot(&home, &pack);
            let want = if scenario == "unreadable" { GuiOnboardPlan::Skip } else { GuiOnboardPlan::Run };
            assert_eq!(pf, want, "{scenario}: 고친 뒤 첫 기동 — 기록 초기화(등록이 살아 있으면 0회)");
            assert!(rf.is_none() || rf == Some(Ok(())), "{scenario}: 고친 뒤 복구 성공 — {rf:?}");
            assert!(!home.join(".cys/.gui-onboard-attempts").exists(), "{scenario}: 판정 불가가 사라지면 시도 기록 삭제");
            assert!(hooks_installed(&home, &pack), "{scenario}: 고친 뒤 설치됨");
            for _ in 0..2 {
                assert_eq!(w4_boot(&home, &pack).0, GuiOnboardPlan::Skip, "{scenario}: 복구 뒤 안정");
            }
            println!(
                "gate12 {scenario} 고친 뒤: 계획={pf:?} installer={rf:?} 안내={:?} → 이후 2기동 Skip",
                nf.iter().map(|(k, _)| *k).collect::<Vec<_>>()
            );
            std::fs::remove_dir_all(&home).ok();
        }
    }

    /// ★게이트 13 — 정상 경로 회귀 0(hooks-probe 동형): 온보딩을 마친 홈에서 ① settings 삭제 ② 초기화의 실제 훅 해제 함수로
    /// 등재 제거(수동 삭제와 같은 끝 상태) → 다음 기동 1회 복구 + 복구 안내(W-4-d) 뒤 안정 ③ timeout 만 바뀐 등록 → 0회.
    /// 정상 경로에는 시도 기록·상한 안내가 생기지 않는다.
    #[test]
    fn gate13_missing_and_manual_delete_recover_once_then_stable() {
        for scenario in ["missing", "manual-delete", "timeout"] {
            let (home, pack) = w4_home(&format!("g13-{scenario}"));
            let (p0, _, n0, r0) = w4_boot(&home, &pack);
            assert_eq!((p0, r0, n0.len()), (GuiOnboardPlan::Run, Some(Ok(())), 0), "{scenario}: 전제 — 신선 온보딩 성공·안내 없음");
            let settings = home.join(".claude/settings.json");
            match scenario {
                "missing" => std::fs::remove_file(&settings).unwrap(),
                "manual-delete" => {
                    cys::factory_reset::strip_cys_from_settings(&settings, &home.join(".cys")).unwrap();
                }
                _ => {
                    let mut v: serde_json::Value =
                        serde_json::from_str(&std::fs::read_to_string(&settings).unwrap()).unwrap();
                    for (_, e) in v["hooks"].as_object_mut().unwrap() {
                        for m in e.as_array_mut().unwrap() {
                            for h in m["hooks"].as_array_mut().unwrap() {
                                h["timeout"] = serde_json::json!(1);
                            }
                        }
                    }
                    std::fs::write(&settings, v.to_string()).unwrap();
                }
            }
            let mut attempts = 0;
            for boot in 1..=4u32 {
                let (plan, presence, notices, result) = w4_boot(&home, &pack);
                if let Some(r) = &result {
                    attempts += 1;
                    assert!(r.is_ok(), "{scenario} boot={boot}: 복구 성공 — {r:?}");
                }
                let restored = notices.iter().find(|(k, _)| *k == "restored").map(|(_, m)| m.clone());
                assert_eq!(restored.is_some(), boot == 1 && scenario != "timeout", "{scenario} boot={boot}: 복구 안내는 복구한 기동에만");
                if let Some(m) = &restored {
                    assert!(m.contains(&settings.display().to_string()), "{scenario}: 복구 안내에 파일 경로 — {m}");
                }
                assert!(notices.iter().all(|(k, _)| *k != "capped"), "{scenario}: 정상 경로에 상한 안내 없음");
                println!(
                    "gate13 {scenario} boot={boot} 관측={} 계획={plan:?} installer={} 안내={}",
                    w4_kind(&presence),
                    result.as_ref().map_or("-".to_string(), |r| format!("{r:?}")),
                    restored.as_deref().unwrap_or("-")
                );
            }
            let want = if scenario == "timeout" { 0 } else { 1 };
            assert_eq!(attempts, want, "{scenario}: 실제 시도 수");
            assert!(!home.join(".cys/.gui-onboard-attempts").exists(), "{scenario}: 정상 경로에 시도 기록 없음");
            println!("gate13 {scenario}: 실제 시도 {attempts}회 → 이후 안정(Skip)");
            std::fs::remove_dir_all(&home).ok();
        }
    }

    // ── ★W-5(R5-M1): 시도 기록을 기억할 수 없으면 반복하지 않는다 — 게이트 14·15·16 ──

    /// ★W-5 공용 — 온보딩을 마친 홈(마커 = 현재 버전 · 훅 등록)에서 개인 프로필 settings 를 손상(`{bad`)시킨다 = R4-M1·R5-M1 전제.
    fn w5_corrupt_home(tag: &str) -> (std::path::PathBuf, std::path::PathBuf, std::path::PathBuf) {
        let (home, pack) = w4_home(tag);
        let (p0, _, n0, r0) = w4_boot(&home, &pack);
        assert_eq!((p0, r0, n0.len()), (GuiOnboardPlan::Run, Some(Ok(())), 0), "{tag}: 전제 — 신선 온보딩 성공·안내 없음");
        let settings = home.join(".claude/settings.json");
        std::fs::write(&settings, "{bad").unwrap();
        (home, pack, settings)
    }

    /// ★W-5 공용 — `n` 번 기동하며 기동마다 한 줄씩 찍고 (계획, 관측, 실제 시도 여부, 상한 안내) 를 돌려준다. 단언은 부른 쪽이 전 기동을
    /// 다 돈 **뒤에** 한다 — 수정 전 트리(음성 대조)에서도 전 기동이 로그에 남는다.
    fn w5_boots(
        tag: &str,
        home: &std::path::Path,
        pack: &std::path::Path,
        n: u32,
    ) -> Vec<(GuiOnboardPlan, HookPresence, bool, Option<String>)> {
        (1..=n)
            .map(|boot| {
                let (plan, presence, notices, result) = w4_boot(home, pack);
                let capped = notices.iter().find(|(k, _)| *k == "capped").map(|(_, m)| m.clone());
                println!(
                    "{tag} boot={boot} 관측={} 계획={plan:?} 시도={} installer={} 안내={}",
                    w4_kind(&presence),
                    if result.is_some() { "예" } else { "아니오" },
                    result.as_ref().map_or("-".to_string(), |r| format!("{r:?}")),
                    capped.as_deref().unwrap_or("-")
                );
                (plan, presence, result.is_some(), capped)
            })
            .collect()
    }

    /// ★W-5 공용 — 기록을 기억할 수 없던 기동들의 단언: 매 기동 관측 = 판정 불가(설치됨으로 뭉개지 않음) · 계획 = `Capped`(`Skip` 아님 ·
    /// 시도 안 함) · 매 기동 안내(그 사실 `fact` + 기록 파일 경로 + 문제 파일 경로).
    #[cfg(unix)]
    fn w5_assert_stopped_with_notice(
        tag: &str,
        boots: &[(GuiOnboardPlan, HookPresence, bool, Option<String>)],
        fact: &str,
        rec: &std::path::Path,
        settings: &std::path::Path,
    ) {
        for (i, (plan, presence, attempted, capped)) in boots.iter().enumerate() {
            let boot = i + 1;
            assert_eq!(w4_kind(presence), "Undeterminable", "{tag} boot={boot}: 설치됨으로 뭉개지 않는다 — {presence:?}");
            assert_eq!(*plan, GuiOnboardPlan::Capped, "{tag} boot={boot}: 기억할 수 없으면 그 기동에서 멈춘다(Skip 아님)");
            assert!(!attempted, "{tag} boot={boot}: 기억할 수 없으면 반복하지 않는다");
            let m = capped.as_deref().unwrap_or_else(|| panic!("{tag} boot={boot}: 매 기동 안내가 있어야 한다"));
            assert!(m.contains(fact), "{tag} boot={boot}: 안내에 '{fact}' — {m}");
            assert!(m.contains(&rec.display().to_string()), "{tag}: 안내에 기록 파일 경로 — {m}");
            assert!(m.contains(&settings.display().to_string()), "{tag}: 안내에 문제 파일 경로 — {m}");
        }
    }

    /// ★W-5 공용 — 기록을 다시 읽고 쓸 수 있게 된 뒤: 기록된 수 `prior` 부터 이어 세어 상한에서 멈춘다(종전 안내 — 시도 기록 사유 없음).
    /// 그다음 settings 를 고치면 1회 복구 뒤 안정 · 기록 삭제.
    #[cfg(unix)]
    fn w5_assert_recovers(tag: &str, home: &std::path::Path, pack: &std::path::Path, settings: &std::path::Path, prior: u32) {
        let max = GUI_ONBOARD_MAX_UNDETERMINABLE_ATTEMPTS;
        let resumed = w5_boots(&format!("{tag} 기록 복구 뒤"), home, pack, max - prior + 1);
        for (i, (plan, _, attempted, capped)) in resumed.iter().enumerate() {
            let n = prior + i as u32 + 1;
            let want = if n <= max { GuiOnboardPlan::RunCounted(n) } else { GuiOnboardPlan::Capped };
            assert_eq!((*plan, *attempted), (want, n <= max), "{tag}: 기록 복구 뒤 {n}번째 — 기록된 수부터 이어 센다");
            assert_eq!(capped.is_some(), n >= max, "{tag}: 상한 안내는 상한 기동부터");
            if let Some(m) = capped {
                assert!(!m.contains("시도 기록을"), "{tag}: 기록이 되면 종전 안내 — {m}");
            }
        }
        std::fs::write(settings, "{}").unwrap();
        let (pf, _, nf, rf) = w4_boot(home, pack);
        assert_eq!((pf, rf), (GuiOnboardPlan::Run, Some(Ok(()))), "{tag}: settings 를 고치면 1회 복구");
        assert!(nf.iter().all(|(k, _)| *k != "capped"), "{tag}: 복구 기동에 상한 안내 없음");
        assert_eq!(w4_boot(home, pack).0, GuiOnboardPlan::Skip, "{tag}: 복구 뒤 안정");
        assert!(!home.join(".cys/.gui-onboard-attempts").exists(), "{tag}: 판정 불가가 사라지면 기록 삭제");
        println!("{tag}: 기록 복구 뒤 {}번 더 시도하고 상한 · settings 복구 1회 → Skip", max - prior);
    }

    /// ★게이트 14 — R5-M1: 시도 기록을 **쓸 수 없으면**(0400) — 상한이 기록 쓰기 성공에 기대던 de6ef66 은 같은 버전·같은 사유인데
    /// 5기동 모두 `RunCounted(1)` · 실제 시도 5/5 · 안내 0 이었다(쓰기 실패를 stderr 에만 쓰고 온보딩을 계속). 이제 쓰지 못한 기동은
    /// 그 자리에서 `Capped`(시도 안 함) + 안내("시도 기록을 남길 수 없어…") · 관측 = 판정 불가(설치됨 아님).
    /// 고친 뒤: 기록을 쓸 수 있게 되돌리면 기록된 수부터 이어 세어 상한에서 멈추고, settings 를 고치면 1회 복구 뒤 안정.
    #[cfg(unix)]
    fn gate14_case(scenario: &str, prior: u32) {
        use std::os::unix::fs::PermissionsExt;
        let tag = format!("gate14 {scenario}");
        let (home, pack, settings) = w5_corrupt_home(&format!("g14-{scenario}"));
        let rec = home.join(".cys/.gui-onboard-attempts");
        if prior == 0 {
            std::fs::write(&rec, "{}").unwrap();
        } else {
            let (p, _, _, r) = w4_boot(&home, &pack);
            assert_eq!(p, GuiOnboardPlan::RunCounted(1), "{tag}: 전제 — 첫 판정 불가 기동은 기록을 남기고 시도");
            assert!(matches!(r, Some(Err(_))), "{tag}: 전제 — 병합기 거부 {r:?}");
        }
        std::fs::set_permissions(&rec, std::fs::Permissions::from_mode(0o400)).unwrap();
        if std::fs::OpenOptions::new().write(true).open(&rec).is_ok() {
            println!("{tag}: 0400 이 쓰기를 막지 못한다(root 실행) — 쓰기 실패를 만들 수 없어 건너뜀");
            std::fs::remove_dir_all(&home).ok();
            return;
        }
        let boots = w5_boots(&tag, &home, &pack, 5);
        let tried = boots.iter().filter(|b| b.2).count() as u32;
        println!(
            "{tag}: 0400 × 5기동 — 실제 시도 {tried}/5 · 누적 실제 시도 {} · 안내 {}/5",
            prior + tried,
            boots.iter().filter(|b| b.3.is_some()).count()
        );
        w5_assert_stopped_with_notice(&tag, &boots, "시도 기록을 남길 수 없어", &rec, &settings);
        assert!(!hooks_installed(&home, &pack), "{tag}: 설치됨 아님");
        std::fs::set_permissions(&rec, std::fs::Permissions::from_mode(0o600)).unwrap();
        w5_assert_recovers(&tag, &home, &pack, &settings, prior);
        std::fs::remove_dir_all(&home).ok();
    }

    /// 게이트 14 ① 리뷰어 원형(R5-M1 재현 그대로): 처음부터 `{}` · 0400. 기록은 실제 시도 **직전에** 쓰므로(W-4 순서) 첫 기동부터 시도 0.
    #[cfg(unix)]
    #[test]
    fn gate14_unwritable_record_reviewer_r5m1() {
        gate14_case("reviewer-r5m1", 0);
    }

    /// 게이트 14 ② 첫 판정 불가 기동은 기록을 정상으로 남기고 시도 → 그 뒤 0400 × 5기동: 실제 시도 1회에서 멈춘다.
    #[cfg(unix)]
    #[test]
    fn gate14_unwritable_record_after_first_attempt() {
        gate14_case("after-first", 1);
    }

    /// ★게이트 15 — 회귀 0(W-5-b): 기록 **부재**는 실패가 아니다 — 신선 기계·첫 판정 불가는 0 부터 센다. 부재를 실패로 읽어 첫 기동부터
    /// `Capped` 가 되면 한 번도 고쳐 보지 못한다. 판정 불가 공용: 기록 없이 5기동 → 0 부터 세어 상한까지 시도하고 멈춘다 · 안내는
    /// 상한 기동부터 종전 문구(시도 기록 사유 없음) · 기록이 생긴다.
    fn gate15_counts_from_zero(tag: &str, home: &std::path::Path, pack: &std::path::Path, settings: &std::path::Path) {
        let max = GUI_ONBOARD_MAX_UNDETERMINABLE_ATTEMPTS;
        let rec = home.join(".cys/.gui-onboard-attempts");
        assert!(!rec.exists(), "{tag}: 전제 — 기록 부재");
        let boots = w5_boots(tag, home, pack, 5);
        let tried = boots.iter().filter(|b| b.2).count() as u32;
        println!("{tag}: 5기동 실제 시도 {tried}/5 (상한 {max}) · 안내 {}/5", boots.iter().filter(|b| b.3.is_some()).count());
        for (i, (plan, presence, attempted, capped)) in boots.iter().enumerate() {
            let n = i as u32 + 1;
            let want = if n <= max { GuiOnboardPlan::RunCounted(n) } else { GuiOnboardPlan::Capped };
            assert_eq!(w4_kind(presence), "Undeterminable", "{tag} boot={n}: {presence:?}");
            assert_eq!((*plan, *attempted), (want, n <= max), "{tag} boot={n}: 부재는 0 부터 — 상한까지 시도");
            assert_eq!(capped.is_some(), n >= max, "{tag} boot={n}: 상한 안내는 상한 기동부터");
            if let Some(m) = capped {
                assert!(!m.contains("시도 기록을") && m.contains(&settings.display().to_string()), "{tag}: 종전 안내 — {m}");
            }
        }
        assert_eq!(tried, max, "{tag}: 실제 시도 = 상한");
        assert!(rec.is_file(), "{tag}: 시도 기록이 생겼다");
        std::fs::remove_dir_all(home).ok();
    }

    /// 게이트 15 ① 신선 머신(마커·프로필·기록 없음): 1회 온보딩 성공 · 안내·기록 없음 → 이후 `Skip`.
    #[test]
    fn gate15_absent_record_fresh_machine() {
        let (home, pack) = w4_home("g15-fresh");
        let fresh = w5_boots("gate15 fresh", &home, &pack, 3);
        let plans: Vec<GuiOnboardPlan> = fresh.iter().map(|b| b.0).collect();
        assert_eq!(plans, [GuiOnboardPlan::Run, GuiOnboardPlan::Skip, GuiOnboardPlan::Skip], "gate15 fresh: 1회 온보딩 뒤 안정");
        assert!(fresh.iter().all(|b| b.3.is_none()), "gate15 fresh: 상한 안내 없음");
        assert!(hooks_installed(&home, &pack), "gate15 fresh: 설치됨");
        assert!(!home.join(".cys/.gui-onboard-attempts").exists(), "gate15 fresh: 시도 기록 없음");
        println!("gate15 fresh: 1회 온보딩 → Skip · 안내·시도 기록 없음");
        std::fs::remove_dir_all(&home).ok();
    }

    /// 게이트 15 ② 판정 불가 + 기록 부재(= 게이트 12 손상 검체): 종전 그대로 상한까지 시도 · 안내는 종전 문구.
    #[test]
    fn gate15_absent_record_undeterminable() {
        let (home, pack, settings) = w5_corrupt_home("g15-absent");
        gate15_counts_from_zero("gate15 absent", &home, &pack, &settings);
    }

    /// 게이트 15 ③ 판정 불가 + 기록의 부모 폴더(~/.cys)까지 부재(팩이 ~/.cys 밖 — CYS_PACK_DIR): 폴더를 만들어 세고 상한까지.
    #[test]
    fn gate15_absent_record_no_parent_dir() {
        let home = std::env::temp_dir().join(format!("cys-w5-g15-no-parent-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let pack = home.join("alt-pack");
        std::fs::create_dir_all(pack.join("hooks")).unwrap();
        for h in cys::pack::AWAKENING_HOOKS.iter() {
            std::fs::write(pack.join("hooks").join(h.script), "#!/bin/sh\n").unwrap();
        }
        let settings = home.join(".claude/settings.json");
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        std::fs::write(&settings, "{bad").unwrap();
        assert!(!home.join(".cys").exists(), "gate15 no-parent: 전제 — 부모 폴더 부재");
        gate15_counts_from_zero("gate15 no-parent", &home, &pack, &settings);
    }

    /// ★게이트 16 — 시도 기록을 **읽을 수 없으면**(부재 아님) 몇 번 시도했는지 모른다. de6ef66 은 이것을 0 으로 읽어(`.ok()`) 매 기동을
    /// 첫 시도로 셌다 — 쓰기는 되는 0200 이면 기록을 매번 1 로 덮어 영영 상한에 못 닿는다. 이제 그 기동은 `Capped`(시도 안 함) +
    /// 안내("시도 기록을 읽을 수 없어…") · 관측 = 판정 불가(설치됨 아님). 첫 판정 불가 기동은 기록을 정상으로 남기고 시도 → 그 뒤
    /// 읽기 불가 × 5기동: 실제 시도 1회에서 멈춘다. 고친 뒤: 읽을 수 있게 되돌리면 기록된 수부터 이어 세어 상한에서 멈춘다.
    #[cfg(unix)]
    fn gate16_case(scenario: &str) {
        use std::os::unix::fs::PermissionsExt;
        let tag = format!("gate16 {scenario}");
        let (home, pack, settings) = w5_corrupt_home(&format!("g16-{scenario}"));
        let rec = home.join(".cys/.gui-onboard-attempts");
        let (p, _, _, r) = w4_boot(&home, &pack);
        assert_eq!(p, GuiOnboardPlan::RunCounted(1), "{tag}: 전제 — 첫 판정 불가 기동은 기록을 남기고 시도");
        assert!(matches!(r, Some(Err(_))), "{tag}: 전제 — 병합기 거부 {r:?}");
        match scenario {
            "write-only" => std::fs::set_permissions(&rec, std::fs::Permissions::from_mode(0o200)).unwrap(),
            "no-access" => std::fs::set_permissions(&rec, std::fs::Permissions::from_mode(0o000)).unwrap(),
            _ => {
                std::fs::remove_file(&rec).unwrap();
                std::fs::create_dir(&rec).unwrap();
            }
        }
        if std::fs::read_to_string(&rec).is_ok() {
            println!("{tag}: 권한이 읽기를 막지 못한다(root 실행) — 읽기 실패를 만들 수 없어 건너뜀");
            std::fs::remove_dir_all(&home).ok();
            return;
        }
        let boots = w5_boots(&tag, &home, &pack, 5);
        let tried = boots.iter().filter(|b| b.2).count();
        println!(
            "{tag}: 읽기 불가 × 5기동 — 실제 시도 {tried}/5 · 누적 실제 시도 {} · 안내 {}/5",
            1 + tried,
            boots.iter().filter(|b| b.3.is_some()).count()
        );
        w5_assert_stopped_with_notice(&tag, &boots, "시도 기록을 읽을 수 없어", &rec, &settings);
        assert!(!hooks_installed(&home, &pack), "{tag}: 설치됨 아님");
        let prior = if scenario == "is-dir" {
            std::fs::remove_dir(&rec).unwrap();
            0
        } else {
            std::fs::set_permissions(&rec, std::fs::Permissions::from_mode(0o600)).unwrap();
            1
        };
        w5_assert_recovers(&tag, &home, &pack, &settings, prior);
        std::fs::remove_dir_all(&home).ok();
    }

    /// 게이트 16 ① 0200 — 쓰기는 된다(읽기 실패만 떼어 본다: de6ef66 은 매번 1 로 덮어쓰며 영영 센다).
    #[cfg(unix)]
    #[test]
    fn gate16_unreadable_record_write_only() {
        gate16_case("write-only");
    }

    /// 게이트 16 ② 0000 — 읽기·쓰기 모두 막힘.
    #[cfg(unix)]
    #[test]
    fn gate16_unreadable_record_no_access() {
        gate16_case("no-access");
    }

    /// 게이트 16 ③ 기록 자리가 폴더 — 권한과 무관한 읽기 오류(폴더를 치우면 부재 = 0 부터).
    #[cfg(unix)]
    #[test]
    fn gate16_unreadable_record_is_dir() {
        gate16_case("is-dir");
    }

    /// 게이트 16 ④ 읽기 실패여도 **고칠 수 있는 부재**의 복구는 막지 않는다 — W-4 집계(고칠 수 있는 부재 우선)를 그대로 둔다: 기록은
    /// 집계가 판정 불가일 때만 읽는다. 손상 프로필 + 새 프로필 + 읽기 불가 기록(0000) → 그 기동은 세지 않고 돌아 새 프로필을 고치고,
    /// 고칠 것이 없어진 다음 기동부터 `Capped` + 안내(반복 안 함).
    #[cfg(unix)]
    #[test]
    fn gate16_unreadable_record_does_not_block_repair_of_missing_profile() {
        use std::os::unix::fs::PermissionsExt;
        let (home, pack, _) = w5_corrupt_home("g16-mixed");
        let rec = home.join(".cys/.gui-onboard-attempts");
        std::fs::write(&rec, "{}").unwrap();
        std::fs::set_permissions(&rec, std::fs::Permissions::from_mode(0o000)).unwrap();
        if std::fs::read_to_string(&rec).is_ok() {
            println!("gate16 mixed: 권한이 읽기를 막지 못한다(root 실행) — 건너뜀");
            std::fs::remove_dir_all(&home).ok();
            return;
        }
        std::fs::create_dir_all(home.join(".claude-2")).unwrap();
        let first = w5_boots("gate16 mixed", &home, &pack, 1);
        let (plan, presence, attempted, capped) = &first[0];
        assert_eq!(
            (w4_kind(presence), *plan, *attempted),
            ("Missing", GuiOnboardPlan::Run, true),
            "gate16 mixed: 고칠 수 있는 부재가 있으면 기록과 무관하게 세지 않고 돈다"
        );
        assert!(capped.is_none(), "gate16 mixed: 복구 기동에 상한 안내 없음");
        let fixed = classify_hook_settings(&home.join(".claude-2/settings.json"), &pack);
        assert_eq!(fixed, HookPresence::Installed, "gate16 mixed: 새 프로필은 이번 기동에 복구");
        let next = w5_boots("gate16 mixed 다음 기동", &home, &pack, 1);
        assert_eq!((next[0].0, next[0].2), (GuiOnboardPlan::Capped, false), "gate16 mixed: 고칠 것이 없어지면 반복하지 않는다");
        let m = next[0].3.as_deref().unwrap_or_default();
        assert!(m.contains("시도 기록을 읽을 수 없어"), "gate16 mixed: 안내 — {m}");
        std::fs::set_permissions(&rec, std::fs::Permissions::from_mode(0o600)).unwrap();
        std::fs::remove_dir_all(&home).ok();
    }

    #[test]
    fn decide_pending_update_marker_or_version_change() {
        use PendingUpdatePlan::*;
        // 마커 최우선 — 스탬프·prior_state와 무관하게 Apply(구버전이 이 릴리스로 올라올 때 남긴 마커).
        assert_eq!(decide_pending_update(true, None, "0.12.51", false), Apply, "마커=Apply(스탬프 부재)");
        assert_eq!(decide_pending_update(true, Some("0.12.51"), "0.12.51", false), Apply, "마커=Apply(스탬프 동일해도)");
        // ★결함2: 스탬프 부재 × prior_state — 기존 설치 증거로 전환기 홈페이지 설치 vs 진짜 최초 설치를 가른다.
        assert_eq!(decide_pending_update(false, None, "0.12.51", true), Apply, "스탬프 부재+기존설치=전환기 홈페이지설치=Apply");
        assert_eq!(decide_pending_update(false, None, "0.12.51", false), RecordStampOnly, "스탬프 부재+기존설치 없음=진짜 최초설치");
        // 버전변경/동일은 prior_state와 무관(회귀 핀 — Some(stamp)이면 prior_state를 보지 않는다).
        assert_eq!(decide_pending_update(false, Some("0.12.50"), "0.12.51", false), Apply, "버전변경(홈페이지 수동설치)=Apply");
        assert_eq!(decide_pending_update(false, Some("0.12.50"), "0.12.51", true), Apply, "버전변경=Apply(prior_state 무관)");
        assert_eq!(decide_pending_update(false, Some("0.12.51"), "0.12.51", false), Skip, "동일 버전·마커 없음=Skip");
        assert_eq!(decide_pending_update(false, Some("0.12.51"), "0.12.51", true), Skip, "동일 버전=Skip(prior_state 무관)");
    }

    /// ★(0.15.0 · S5-PINS 6/9) appendix A-1 #19 / A-2 #13 "업데이트 뒤 팩 반영 실패 시 표지 유지·좌석 복원 보류"
    /// (H-09-A2-13-01 · H-10-A1-19-01 · RULINGS HN3 · stage-5 map H2 "Nothing pins the app's `!pack_ok` withholding
    /// branch"): when `cys init-pack` did not succeed after an update — a non-zero exit, or the sidecar could not be
    /// started at all (`unwrap_or(false)`) — the app shows the existing notice and RETURNS: no seat restore, the
    /// pending-restore marker and the version stamp kept (the next start retries). Only after a successful init-pack are
    /// the marker removed, the stamp advanced and the seats restored, in that order. `maybe_apply_pending_update` takes
    /// the AppHandle (no unit seam), so this is a source pin in the form of its neighbours (`prod` before the test module,
    /// the fn cut at its closing brace) — this test's own needles are outside `prod`.
    #[test]
    fn pending_update_withholds_seat_restore_and_keeps_marker_when_init_pack_fails() {
        let src = include_str!("main.rs");
        let prod = &src[..src.find("#[cfg(test)]\nmod tests {").expect("테스트 모듈 경계 소실")];
        let s = prod.find("fn maybe_apply_pending_update(").expect("maybe_apply_pending_update 소실");
        let f = &prod[s..s + prod[s..].find("\n}\n").expect("fn 끝")];
        // ① the verdict is init-pack's exit status; a sidecar that cannot be started counts as failed (fail-closed)
        let call = f.find("sealed_sidecar_cys(&[\"init-pack\", \"--no-install-hook\"])").expect("업데이트 팩 반영(init-pack) 호출 소실");
        let ok = f.find("let pack_ok = init_cmd").expect("init-pack 성공 판정 소실");
        assert!(call < ok, "판정은 init-pack 호출 뒤");
        let verdict = &f[ok..ok + f[ok..].find(';').expect("판정 끝")];
        for want in [".status()", ".map(|s| s.success())", ".unwrap_or(false)"] {
            assert!(verdict.contains(want), "init-pack 판정이 바뀌었다(`{want}` 없음): {verdict}");
        }
        // ② the withholding branch: the existing notice, then return — nothing restored, nothing cleared, nothing written
        let b = f.find("if !pack_ok {").expect("팩 반영 실패 시 보류 분기 소실");
        let end = b + f[b..].find("\n        return;\n    }\n").expect("보류 분기가 return 으로 끝나지 않는다 — 실패해도 복원으로 흘러간다");
        let branch = &f[b..end];
        assert!(branch.contains("app.emit(") && branch.contains("\"update-error\""), "보류 분기가 기존 알림을 내지 않는다");
        for forbidden in ["spawn_org_restore(", "run_sidecar_restore", "run_restore(", "remove_file(", "std::fs::write(", "fs::rename("] {
            assert!(!branch.contains(forbidden), "팩 반영 실패 분기에 `{forbidden}` — 좌석 복원 보류·표지 유지가 깨진다");
        }
        // ③ only after the branch: marker removed → stamp advanced → seats restored; nowhere else in the fn
        let after = &f[end..];
        let rm = after.find("std::fs::remove_file(&marker)").expect("성공 뒤 마커 제거 소실");
        let st = after.find("std::fs::write(&stamp_path, current)").expect("성공 뒤 스탬프 전진 소실");
        let rs = after.find("spawn_org_restore(app.clone())").expect("성공 뒤 조직 복원 소실");
        assert!(rm < st && st < rs, "성공 뒤 순서: 마커 제거 → 스탬프 전진 → 복원");
        assert_eq!(f.matches("spawn_org_restore(").count(), 1, "복원 호출은 성공 경로 한 곳");
        assert_eq!(f.matches("remove_file(").count(), 1, "마커 제거는 성공 경로 한 곳");
    }

    // ── ★(0.14.43 · J2) 업데이트 미설치 알림 — 시도 기록 · 재시작 뒤 1회 판정 · 스마트 앱 컨트롤 ──────────────────
    //
    // 윈도우에서 설치기가 스마트 앱 컨트롤에 막혀도 인앱 업데이트는 침묵했다(플러그인이 설치기를 띄운 뒤 곧바로 앱을 끝낸다).
    // 설치 직전에 남긴 기록을 다시 뜬 앱이 한 번 읽어 '설치되지 않았다'를 알린다. 아래 검체는 전부 임시 디렉터리 위에서 돈다
    // (경로를 인자로 받는 내부 함수 — 실제 ~/.cys 는 읽지도 쓰지도 않는다).

    fn j2_attempt(from: &str, to: &str, at: u64) -> UpdateAttempt {
        UpdateAttempt {
            from: from.into(),
            to: to.into(),
            at,
        }
    }

    /// 검체마다 고유한 빈 임시 디렉터리(프로세스 번호 + 꼬리표) — 단언이 실패해 일찍 끝나도 Drop 이 지운다(임시 폴더에 쌓이지 않는다).
    struct J2Tmp(std::path::PathBuf);
    impl J2Tmp {
        fn new(tag: &str) -> Self {
            let d = std::env::temp_dir().join(format!("cys-j2-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            J2Tmp(d)
        }
    }
    impl std::ops::Deref for J2Tmp {
        type Target = std::path::PathBuf;
        fn deref(&self) -> &Self::Target {
            &self.0
        }
    }
    impl Drop for J2Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// SAC 조회 대역 — 불린 횟수를 센다(레지스트리 읽기가 Failed 에서만, 정확히 1회임을 잰다).
    fn j2_sac<'a>(
        calls: &'a std::cell::Cell<u32>,
        v: Option<&'static str>,
    ) -> impl FnOnce() -> Option<&'static str> + 'a {
        move || {
            calls.set(calls.get() + 1);
            v
        }
    }

    #[test]
    fn j2_decide_update_attempt_truth_table() {
        let a = j2_attempt("0.14.42", "0.14.43", 1_000_000);
        let none = AttemptVerdict::None;
        // 기록 없음 → None(현재 버전·시각과 무관)
        assert_eq!(decide_update_attempt(Option::None, "0.14.42", 1_000_100), none, "기록 없음");
        // 새 버전이 깔렸다(current == to) → Moot — 알릴 것이 없다
        assert_eq!(decide_update_attempt(Some(&a), "0.14.43", 1_000_100), AttemptVerdict::Moot, "current == to");
        // 그 사이 제3의 버전을 손으로 깔았다 → Moot(위·아래 어느 쪽이든)
        assert_eq!(decide_update_attempt(Some(&a), "0.14.41", 1_000_100), AttemptVerdict::Moot, "제3 버전(아래)");
        assert_eq!(decide_update_attempt(Some(&a), "0.15.0", 1_000_100), AttemptVerdict::Moot, "제3 버전(위)");
        // Moot 은 나이와 무관 — 아주 오래된 기록도 현재 ≠ from 이면 알릴 것이 없다(오보 금지)
        assert_eq!(decide_update_attempt(Some(&a), "0.14.43", 1_000_000 + 100_000), AttemptVerdict::Moot, "오래돼도 Moot");
        assert_eq!(decide_update_attempt(Some(&a), "0.14.43", 1_000_000), AttemptVerdict::Moot, "나이 0 이어도 Moot");
        // current == from · 나이 10초 → 설치기가 아직 도는 중일 수 있다 → TooYoung{80}
        assert_eq!(
            decide_update_attempt(Some(&a), "0.14.42", 1_000_010),
            AttemptVerdict::TooYoung { wait_secs: 80 },
            "나이 10초"
        );
        assert_eq!(
            decide_update_attempt(Some(&a), "0.14.42", 1_000_000),
            AttemptVerdict::TooYoung { wait_secs: 90 },
            "나이 0초"
        );
        // 경계: 89초는 아직 젊고(남은 1초) · 90초부터 Failed
        assert_eq!(
            decide_update_attempt(Some(&a), "0.14.42", 1_000_089),
            AttemptVerdict::TooYoung { wait_secs: 1 },
            "나이 89초"
        );
        let failed = AttemptVerdict::Failed {
            from: "0.14.42".into(),
            to: "0.14.43".into(),
            at: 1_000_000,
        };
        assert_eq!(decide_update_attempt(Some(&a), "0.14.42", 1_000_090), failed, "나이 90초");
        assert_eq!(decide_update_attempt(Some(&a), "0.14.42", 1_000_000 + 100_000), failed, "나이 10만 초");
        // at 이 미래(시계 역행)는 나이 0 으로 본다 → TooYoung{90}
        let future = j2_attempt("0.14.42", "0.14.43", 2_000_000);
        assert_eq!(
            decide_update_attempt(Some(&future), "0.14.42", 1_000_000),
            AttemptVerdict::TooYoung { wait_secs: 90 },
            "at 이 미래"
        );
        assert_eq!(UPDATE_ATTEMPT_MIN_AGE_SECS, 90, "판정 보류 창은 90초(문서·알림 문구와 같은 값)");
    }

    #[test]
    fn j2_update_attempt_record_roundtrip_and_broken_records_are_dropped() {
        let dir = J2Tmp::new("roundtrip");
        let p = dir.join(".update-attempt.json");
        assert_eq!(read_update_attempt_at(&p), Option::None, "파일 없음 = None");
        write_update_attempt_at(&p, "0.14.42", "0.14.43", 1_760_000_000).unwrap();
        assert_eq!(
            read_update_attempt_at(&p),
            Some(j2_attempt("0.14.42", "0.14.43", 1_760_000_000)),
            "쓴 값을 그대로 읽는다"
        );
        assert!(p.exists(), "정상 기록은 읽어도 지우지 않는다(지우는 것은 판정 결과를 보는 보고 함수의 몫)");
        let on_disk: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        assert_eq!(
            on_disk,
            json!({"from": "0.14.42", "to": "0.14.43", "at": 1_760_000_000u64}),
            "파일 모양은 {{from,to,at}} 세 키"
        );
        // 판독 실패는 기록을 지우고 None — 침묵(오보 금지) · 같은 깨진 파일을 다음 기동에 되풀이해 읽지 않는다
        let broken: [(&str, Vec<u8>); 7] = [
            ("깨진 JSON", b"{not json".to_vec()),
            ("빈 파일", Vec::new()),
            ("필드 누락", br#"{"from":"0.14.42","to":"0.14.43"}"#.to_vec()),
            ("at 타입 틀림", br#"{"from":"a","to":"b","at":"x"}"#.to_vec()),
            ("at 음수", br#"{"from":"a","to":"b","at":-5}"#.to_vec()),
            ("UTF-8 아님", vec![0xff, 0xfe, 0x00, 0x80]),
            ("객체가 아님", b"[]".to_vec()),
        ];
        for (label, bytes) in broken {
            std::fs::write(&p, &bytes).unwrap();
            assert_eq!(read_update_attempt_at(&p), Option::None, "{label}: None");
            assert!(!p.exists(), "{label}: 판독 실패 기록은 지운다");
        }
        // 내용이 아니라 읽기 자체가 실패하면(권한·잠금) 멀쩡한 기록을 지우지 않는다 — None 만 돌려주고 다음 기동에 다시 본다
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            write_update_attempt_at(&p, "0.14.42", "0.14.43", 7).unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o000)).unwrap();
            // 이 프로세스가 권한을 무시하는 사용자(root)면 읽혀 버리므로 그때는 이 대목을 건너뛴다(정상 기록 읽기와 같다)
            if std::fs::read_to_string(&p).is_err() {
                assert_eq!(read_update_attempt_at(&p), Option::None, "읽기 오류 = None");
                assert!(p.exists(), "일시적 읽기 오류가 기록을 지웠다 — 멀쩡한 기록을 잃는다");
            }
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600)).unwrap();
            assert_eq!(read_update_attempt_at(&p), Some(j2_attempt("0.14.42", "0.14.43", 7)), "권한을 돌려주면 같은 기록을 읽는다");
        }
        // 지울 파일이 없어도 무해
        clear_update_attempt_at(&p);
        // 쓰기 실패(상위 디렉터리 없음)는 오류로 돌려줄 뿐 패닉하지 않는다 — 호출부가 무시하고 설치를 계속한다
        assert!(write_update_attempt_at(&dir.join("no-such-dir").join("x.json"), "a", "b", 1).is_err());
    }

    #[test]
    fn j2_update_attempt_report_tells_once_and_keeps_young_records() {
        let dir = J2Tmp::new("report");
        let p = dir.join(".update-attempt.json");
        let calls = std::cell::Cell::new(0u32);

        // (a) 기록 없음 → null · SAC 조회 0회
        assert_eq!(update_attempt_report_at(&p, "0.14.42", 1_000_500, "windows", j2_sac(&calls, Some("on"))), Option::None);
        assert_eq!(calls.get(), 0, "기록 없음에서 레지스트리를 읽었다");

        // (b) Failed → 보고 + 기록 삭제 — 1회만 알린다(두 번째 호출은 null)
        write_update_attempt_at(&p, "0.14.42", "0.14.43", 1_000_000).unwrap();
        let r = update_attempt_report_at(&p, "0.14.42", 1_000_120, "windows", j2_sac(&calls, Some("on"))).expect("Failed 보고");
        assert_eq!(
            r,
            json!({"failed": true, "from": "0.14.42", "to": "0.14.43", "at": 1_000_000u64, "os": "windows", "sac": "on"}),
            "Failed 보고의 키·값"
        );
        assert_eq!(r.as_object().unwrap().len(), 6, "키 집합은 정확히 6개");
        assert_eq!(calls.get(), 1, "SAC 조회는 Failed 에서 정확히 1회");
        assert!(!p.exists(), "Failed 보고 뒤 기록이 남아 있다 — 반복 알림");
        assert_eq!(
            update_attempt_report_at(&p, "0.14.42", 1_000_500, "windows", j2_sac(&calls, Some("on"))),
            Option::None,
            "두 번째 호출은 알릴 것이 없다(1회만)"
        );
        assert_eq!(calls.get(), 1, "두 번째 호출이 레지스트리를 또 읽었다");

        // (c) SAC 를 읽지 못하면(None) 키는 있되 값은 null · os 는 그대로 싣는다
        write_update_attempt_at(&p, "0.14.42", "0.14.43", 1_000_000).unwrap();
        let r = update_attempt_report_at(&p, "0.14.42", 1_000_090, "macos", || Option::None).expect("Failed 보고");
        assert_eq!(r["sac"], Value::Null);
        assert_eq!(r["os"], "macos");
        assert_eq!(r["failed"], true);
        assert!(!p.exists());

        // (d) TooYoung → 기록 **유지** · pending 보고 · SAC 조회 0회 — 시간이 지나 90초가 되면 그때 Failed
        write_update_attempt_at(&p, "0.14.42", "0.14.43", 1_000_000).unwrap();
        let before = std::fs::read_to_string(&p).unwrap();
        let calls_before = calls.get();
        let r = update_attempt_report_at(&p, "0.14.42", 1_000_010, "windows", j2_sac(&calls, Some("on"))).expect("pending 보고");
        assert_eq!(r, json!({"pending": true, "wait_secs": 80u64}), "pending 보고의 키·값");
        assert_eq!(r.as_object().unwrap().len(), 2, "pending 키 집합은 정확히 2개");
        assert!(p.exists(), "TooYoung 에서 기록을 지웠다 — 곧 알려야 할 실패를 잃는다");
        assert_eq!(std::fs::read_to_string(&p).unwrap(), before, "TooYoung 은 기록을 건드리지 않는다");
        assert_eq!(calls.get(), calls_before, "TooYoung 에서 레지스트리를 읽었다");
        // 같은 시각에 또 불러도 같은 보고(멱등) — 그 사이 기록은 그대로
        assert_eq!(
            update_attempt_report_at(&p, "0.14.42", 1_000_010, "windows", j2_sac(&calls, Some("on"))),
            Some(json!({"pending": true, "wait_secs": 80u64}))
        );
        // 나이가 90초가 되면 같은 기록이 Failed 로 보고되고 지워진다
        let r = update_attempt_report_at(&p, "0.14.42", 1_000_090, "windows", j2_sac(&calls, Some("eval"))).expect("Failed 보고");
        assert_eq!(r["failed"], true);
        assert_eq!(r["sac"], "eval");
        assert!(!p.exists());

        // (e) Moot → 기록 삭제 후 null · SAC 조회 0회(새 버전이 깔렸다)
        write_update_attempt_at(&p, "0.14.42", "0.14.43", 1_000_000).unwrap();
        let calls_before = calls.get();
        assert_eq!(update_attempt_report_at(&p, "0.14.43", 1_000_500, "windows", j2_sac(&calls, Some("on"))), Option::None);
        assert!(!p.exists(), "Moot 기록이 남아 있다");
        assert_eq!(calls.get(), calls_before, "Moot 에서 레지스트리를 읽었다");

        // (f) 깨진 기록 → null + 삭제(침묵)
        std::fs::write(&p, b"{broken").unwrap();
        assert_eq!(update_attempt_report_at(&p, "0.14.42", 1_000_500, "windows", j2_sac(&calls, Some("on"))), Option::None);
        assert!(!p.exists());
    }

    #[test]
    fn j2_parse_sac_state_reads_reg_query_output() {
        // 실제 `reg query` 출력의 모양 — 빈 줄 · 머리줄(키 경로) · 들여쓴 값 줄 · CRLF.
        let head = "\r\nHKEY_LOCAL_MACHINE\\SYSTEM\\CurrentControlSet\\Control\\CI\\Policy\r\n";
        let sample = |hex: &str| format!("{head}    VerifiedAndReputablePolicyState    REG_DWORD    {hex}\r\n\r\n");
        assert_eq!(parse_sac_state(&sample("0x0")), Some("off"));
        assert_eq!(parse_sac_state(&sample("0x1")), Some("on"));
        assert_eq!(parse_sac_state(&sample("0x2")), Some("eval"));
        // LF 만 있는 출력 · 값 이름 대소문자 무시 · 칸 사이 공백 가변(탭 포함)
        assert_eq!(
            parse_sac_state("HKEY_LOCAL_MACHINE\\X\n    verifiedandreputablepolicystate\treg_dword\t0x1\n"),
            Some("on")
        );
        assert_eq!(parse_sac_state("VERIFIEDANDREPUTABLEPOLICYSTATE REG_DWORD 0x2"), Some("eval"));
        // 값 없음 · 빈 문자열 · 공백뿐
        assert_eq!(
            parse_sac_state("\r\nERROR: The system was unable to find the specified registry key or value.\r\n"),
            Option::None
        );
        assert_eq!(parse_sac_state(""), Option::None);
        assert_eq!(parse_sac_state("   \r\n\r\n"), Option::None);
        // 엉뚱한 값 → None(모르는 값을 on/off 로 추측하지 않는다)
        assert_eq!(parse_sac_state(&sample("0x7")), Option::None);
        assert_eq!(parse_sac_state(&sample("0x")), Option::None);
        assert_eq!(parse_sac_state(&sample("1")), Option::None, "0x 접두 없는 값은 읽지 않는다");
        assert_eq!(
            parse_sac_state("    VerifiedAndReputablePolicyState    REG_SZ    0x1\r\n"),
            Option::None,
            "REG_DWORD 가 아니면 읽지 않는다"
        );
        // 다른 값 이름의 줄은 무시한다(이름이 비슷해도 정확히 같아야 한다)
        assert_eq!(
            parse_sac_state("    VerifiedAndReputablePolicyStateX    REG_DWORD    0x1\r\n"),
            Option::None
        );
        assert_eq!(parse_sac_state("    SomethingElse    REG_DWORD    0x1\r\n"), Option::None);
        // 다른 줄이 앞에 있어도 해당 줄을 찾는다
        assert_eq!(
            parse_sac_state(&format!("{head}    Other    REG_DWORD    0x0\r\n    VerifiedAndReputablePolicyState    REG_DWORD    0x1\r\n")),
            Some("on")
        );
    }

    /// ★R2F-UI(A4 n1): 종전에는 '정확히 `"0"` 만 끈다'(`" 0"`·`"0 "` 는 켬)를 핀했다 — 윈도우 cmd 의 `set X=0 && …` 가 붙이는 값 끝 공백(`"0 "`)에 되돌리기 손잡이가 듣지 않았다.
    /// 이제 앞뒤 공백을 걷은 값이 `"0"` 이면 끈다(이름 그대로 — 0 만 끈다는 뜻은 같다 · 공백 낀 0 은 끔 쪽으로 옮겼다).
    #[test]
    fn j2_update_verify_knob_only_zero_turns_it_off() {
        assert!(update_verify_from_env(Option::None), "미설정 = 켬");
        assert!(update_verify_from_env(Some("1")), "\"1\" = 켬");
        assert!(!update_verify_from_env(Some("0")), "\"0\" = 끔");
        assert!(update_verify_from_env(Some("")), "빈 값 = 켬");
        for off in [" 0", "0 ", " 0 ", "\t0\r\n"] {
            assert!(!update_verify_from_env(Some(off)), "{off:?} 는 앞뒤 공백을 걷으면 \"0\" 이므로 끔(윈도우 cmd `set X=0 && …`)");
        }
        for other in ["false", "off", "00", "no", " ", "0.0", "-0"] {
            assert!(update_verify_from_env(Some(other)), "{other:?} 는 공백을 걷어도 \"0\" 이 아니므로 켬");
        }
    }

    #[test]
    fn j2_attempt_record_lives_beside_the_restore_marker() {
        let p = update_attempt_path();
        assert!(p.ends_with(".cys/.update-attempt.json"), "경로: {}", p.display());
        assert_eq!(p.parent(), pending_restore_path().parent(), "복귀 마커와 같은 ~/.cys 아래(두 프로세스 공유)");
    }

    /// ★J2 배선 핀: 시도 기록은 `download_and_install` **앞**에 쓰이고(윈도우에서는 그 호출이 돌아오지 않는다), 지우는 곳은
    /// `Err` 경로 한 곳뿐이다(`Ok` 면 그대로 둔다 — 재시작 뒤 판정). 쓰기 결과는 버린다(기록이 업데이트를 막아서는 안 된다).
    #[test]
    fn j2_install_update_records_before_download_and_clears_only_on_err() {
        let src = include_str!("main.rs");
        let prod = &src[..src.find("#[cfg(test)]\nmod tests {").expect("테스트 모듈 경계 소실")];
        let at = prod.find("async fn install_update(").expect("install_update 소실");
        let end = at + prod[at..].find("\n}\n").expect("fn 끝");
        let body = &prod[at..end];
        let write = body.find("write_update_attempt_at(").expect("시도 기록 쓰기가 install_update 에 없다");
        let download = body.find(".download_and_install(").expect("download_and_install 소실");
        assert!(write < download, "시도 기록 쓰기가 download_and_install 보다 앞이어야 한다(윈도우에서는 그 호출이 돌아오지 않는다)");
        assert!(
            body.contains("let _ = write_update_attempt_at("),
            "기록 쓰기 결과를 버려야 한다 — 쓰기 실패가 업데이트를 막으면 안 된다"
        );
        // 기록 인자: from = 지금 실행 중인 버전 · to = 받을 버전 · at = 지금 — 순서가 바뀌면 재시작 뒤 판정이 거꾸로 읽힌다
        let call = &body[write..write + body[write..].find(");").expect("기록 호출 끝")];
        let (cur, new_v, now) = (
            call.find("env!(\"CARGO_PKG_VERSION\")").expect("from 인자(현재 버전) 소실"),
            call.find("&update.version").expect("to 인자(받을 버전) 소실"),
            call.find("unix_now_secs()").expect("at 인자(지금) 소실"),
        );
        assert!(cur < new_v && new_v < now, "기록 인자 순서는 (경로, from=현재 버전, to=받을 버전, at=지금) 이어야 한다: {call}");
        assert!(call.contains("&attempt_path"), "기록 경로는 update_attempt_path() 에서 온 값이어야 한다: {call}");
        assert!(body.contains("update_verify_from_env("), "CYS_UPDATE_VERIFY 노브가 설치 경로에 없다");
        // 노브가 꺼지면 쓰기도 삭제도 건너뛴다 — 두 곳 모두 `if verify_on {` 바로 안쪽이어야 한다
        assert!(
            body.contains("if verify_on {\n        let _ = write_update_attempt_at("),
            "기록 쓰기가 노브(verify_on) 분기 안에 있지 않다 — CYS_UPDATE_VERIFY=0 이 쓰기를 끄지 못한다"
        );
        assert!(
            body.contains("if verify_on {\n            clear_update_attempt_at(&attempt_path);"),
            "기록 삭제가 노브(verify_on) 분기 안에 있지 않다"
        );
        let err = body.find("if let Err(e) = update").expect("download_and_install 의 Err 분기 소실");
        let clear = body.find("clear_update_attempt_at(").expect("Err 경로에 기록 삭제가 없다");
        assert!(download < clear && err < clear, "기록 삭제는 download_and_install 의 Err 분기 안에 있어야 한다");
        assert_eq!(
            body.matches("clear_update_attempt_at(").count(),
            1,
            "삭제는 Err 경로 한 곳뿐이다 — Ok 면 기록을 그대로 둔다(재시작 뒤 판정)"
        );
        // Err 분기는 종전처럼 오류 문자열을 돌려준다(화면의 '패치 설치 실패' 토스트 경로 불변)
        let tail = &body[clear..];
        assert!(tail.contains("return Err(e.to_string());"), "Err 분기가 오류를 돌려주지 않는다");
    }

    // ───────── ★(0.14.43 · WU) 윈도우 인앱 업데이트 — 설치기를 띄운 결과를 본다(막히면 앱을 닫지 않고 알린다) ─────────

    /// WU 소스 핀 공용 — 테스트 모듈 앞의 제품 코드(`#[cfg(windows)]` 몸통도 소스로는 보인다 — 맥에서 컴파일되지는 않으므로 실제 컴파일은 win-typecheck·윈도우 CI 가 본다).
    fn wu_prod() -> &'static str {
        let src = include_str!("main.rs");
        &src[..src.find("#[cfg(test)]\nmod tests {").expect("테스트 모듈 경계 소실")]
    }

    /// 함수 하나(시작 문구부터 그 함수의 끝 `\n}\n` 앞까지).
    fn wu_seg(start: &str) -> &'static str {
        let prod = wu_prod();
        let at = prod.find(start).unwrap_or_else(|| panic!("`{start}` 소실"));
        &prod[at..at + prod[at..].find("\n}\n").expect("fn 끝")]
    }

    /// 한 줄 전체가 `//` 주석인 줄을 걷는다 — 주석에만 적힌 낱말로 핀이 통과·적발되지 않게.
    fn wu_code(s: &str) -> String {
        s.lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n")
    }

    /// ★R2F-UI(A4 n1): 종전에는 '정확히 `"0"` 만 끈다'(`" 0"`·`"0 "` 는 켬)를 핀했다 — 윈도우 전용 되돌리기 손잡이인데 윈도우 cmd 의 `set X=0 && …` 가 붙이는 값 끝 공백(`"0 "`)에 듣지 않았다.
    /// 이제 앞뒤 공백을 걷은 값이 `"0"` 이면 끈다(이름 그대로 · 공백 낀 0 은 끔 쪽으로 옮겼다).
    #[test]
    fn wu_checked_launch_knob_only_zero_turns_it_off() {
        assert!(update_checked_launch_from_env(Option::None), "미설정 = 켬");
        assert!(update_checked_launch_from_env(Some("1")), "\"1\" = 켬");
        assert!(!update_checked_launch_from_env(Some("0")), "\"0\" = 끔(종전 경로)");
        assert!(update_checked_launch_from_env(Some("")), "빈 값 = 켬");
        for off in [" 0", "0 ", " 0 ", "\t0\r\n"] {
            assert!(!update_checked_launch_from_env(Some(off)), "{off:?} 는 앞뒤 공백을 걷으면 \"0\" 이므로 끔(윈도우 cmd `set X=0 && …`)");
        }
        for other in ["false", "off", "00", "no", "2", "true", " ", "0.0", "-0"] {
            assert!(update_checked_launch_from_env(Some(other)), "{other:?} 는 공백을 걷어도 \"0\" 이 아니므로 켬");
        }
    }

    /// 실행 결과 정책: 띄웠으면(Ok) 정리도 오류도 없고 · 막혔으면(Err) 정리를 정확히 한 번 하고 UI 가 파싱하는 꼴의 오류를 돌려준다.
    /// (이 함수는 어느 쪽에서도 프로세스를 끝내지 않는다 — 끝낸다면 이 검체 자체가 죽는다.)
    #[test]
    fn wu_settle_launch_cleans_up_only_when_the_launch_failed() {
        use cys::update_launch::LaunchError;
        // ★행동 검체보다 **먼저** 소스를 본다 — 누가 `settle_launch` 안에서 프로세스를 끝내게 바꾸면 아래 호출이 이 검체 프로세스째 끝내 버려
        //   (종료 코드 0 — `cargo test` 가 초록으로 읽는 조용한 조기 종료) 아무 검체도 보고하지 못한다. 그 호출에 닿기 전에 같은 핀을 여기서 먼저 건다.
        let policy_src = wu_code(wu_seg("fn settle_launch("));
        assert!(
            !policy_src.contains("process::exit") && !policy_src.contains("cleanup_before_exit"),
            "settle_launch 가 프로세스를 끝낸다 — 호출하면 이 검체 프로세스째 죽는다(조용한 조기 종료)"
        );
        let cleaned = std::cell::Cell::new(0u32);
        assert_eq!(settle_launch(Ok(()), || cleaned.set(cleaned.get() + 1)), Ok(()));
        assert_eq!(cleaned.get(), 0, "설치기가 떴는데 정리했다 — 뜬 설치기가 쓰는 파일을 지운다");
        // 스마트 앱 컨트롤 실측값: 반환 5 · 오류 4551
        let blocked = settle_launch(Err(LaunchError { shell_ret: 5, os_code: 4551 }), || cleaned.set(cleaned.get() + 1));
        assert_eq!(blocked, Err("installer_launch_failed:4551:5".to_string()));
        assert_eq!(cleaned.get(), 1, "막혔는데 정리를 하지 않았거나 두 번 했다");
        let missing = settle_launch(Err(LaunchError { shell_ret: 2, os_code: 2 }), || cleaned.set(cleaned.get() + 1));
        assert_eq!(missing, Err("installer_launch_failed:2:2".to_string()));
        assert_eq!(cleaned.get(), 2);
    }

    /// ★WU 배선 핀(install_update): 윈도우 분기는 시도 기록 쓰기 **뒤** · 종전 경로(`download_and_install`) **앞**에 있고, 노브가 켜졌을 때만 들어가 곧바로 돌려준다.
    /// 종전 경로(노브 `0`)와 맥·리눅스 꼬리(번들 무결성 검사·drain·핸드오프·재시작)는 그대로다 — 설치기 실행·종료 호출은 `install_update` 에 없다(전부 윈도우 분기 함수 안).
    #[test]
    fn wu_install_update_has_a_checked_windows_branch_and_keeps_the_old_path() {
        let body = wu_seg("async fn install_update(");
        let code = wu_code(body);
        let branch = "    #[cfg(windows)]\n    if update_checked_launch_from_env(cys::env_compat(\"CYS_UPDATE_CHECKED_LAUNCH\").as_deref()) {\n        return install_update_checked_windows(&app, &update, &attempt_path, verify_on).await;\n    }\n";
        let b = code.find(branch).expect("윈도우 분기(노브 → install_update_checked_windows 호출 → 곧바로 돌려줌)가 소실됐거나 모양이 바뀌었다");
        let write = code.find("write_update_attempt_at(").expect("시도 기록 쓰기");
        let old = code.find(".download_and_install(").expect("종전 경로(download_and_install) 소실 — 노브 0 이 돌아갈 곳이 없다");
        assert!(write < b && b < old, "순서: 시도 기록 쓰기 < 윈도우 분기 < 종전 경로");
        // 윈도우 분기는 정확히 한 곳 — 다른 cfg(windows) 갈래가 끼어들지 않았다
        assert_eq!(code.matches("#[cfg(windows)]").count(), 1);
        // 설치기 실행·종료·종료 준비는 이 함수에 없다(윈도우 분기 함수 안에만)
        for banned in ["launch_installer", "process::exit", "cleanup_before_exit", "write_installer", "settle_launch"] {
            assert!(!code.contains(banned), "install_update 본문에 `{banned}` — 윈도우 분기 함수 밖으로 새면 맥·리눅스 경로가 바뀐다");
        }
        // 노브는 정확히 두 곳에서만 읽는다(제품 코드 전체에서) — 실제 선택(이 함수의 윈도우 분기)과 화면에 알리는 보고(R1F-UA `update_checked_launch_enabled`).
        // 두 식이 글자 그대로 같다는 핀은 `r1fua_checked_launch_command_reads_the_same_knob_as_the_windows_branch` 가 맡는다(종전 단언은 "한 곳" 이었다).
        assert_eq!(wu_code(wu_prod()).matches("cys::env_compat(\"CYS_UPDATE_CHECKED_LAUNCH\")").count(), 2, "노브를 읽는 곳이 둘(실제 선택 · 화면 보고)이 아니다");
        assert_eq!(code.matches("cys::env_compat(\"CYS_UPDATE_CHECKED_LAUNCH\")").count(), 1, "실제 선택은 이 함수의 윈도우 분기 한 곳이다");
        // 종전 꼬리(맥·리눅스 경로 — 이 티켓은 한 글자도 바꾸지 않는다): 종전 경로 머리부터 순서와 핵심 호출이 그대로다
        let start = code.find("    if let Err(e) = update\n        .download_and_install(").expect("종전 경로 머리 소실");
        let tail = &code[start..];
        let mut pos = 0usize;
        for token in [
            ".download_and_install(",
            "return Err(e.to_string());",
            "#[cfg(target_os = \"macos\")]\n    if let Some(msg) = bundle_integrity_guidance() {",
            "return Err(msg);",
            "sealed_sidecar_cys(&[\"drain\"]).status()",
            "std::fs::write(pending_restore_path(), \"\")",
            "stop_running_daemon().await;",
            "app.restart();",
        ] {
            let at = tail[pos..].find(token).unwrap_or_else(|| panic!("종전 꼬리 토큰 소실 또는 순서 변경: {token}")) + pos;
            pos = at + token.len();
        }
        assert!(!tail.contains("update_checked_launch_from_env"), "종전 경로 안에 윈도우 분기 노브가 섞였다");
    }

    /// ★WU 배선 핀(윈도우 분기 함수): 받기(`download`) → exe 판정 → 같은 임시 경로 쓰기 → 같은 인자 → 띄우기 → (성공한 뒤에만) 종료 준비·종료.
    /// 종료 준비·종료는 `settle_launch(...)?;` **뒤에 한 번씩**만 있고 실패 쪽(정리 클로저)에는 없다 · 실패하는 모든 갈래는 시도 기록을 지운다.
    #[test]
    fn wu_windows_branch_exits_only_after_a_successful_launch() {
        let prod = wu_prod();
        let at = prod.find("async fn install_update_checked_windows(").expect("윈도우 분기 함수 소실");
        // BLOCK-B: 최상위 cfg 로 아이템을 지우지 않는다 — 함수는 모든 플랫폼에 존재하고 갈라짐은 본문 안이다(`blockb_no_new_file_level_cfg_gated_items` 와 같은 규율)
        assert!(prod[..at].ends_with("#[cfg_attr(not(windows), allow(dead_code))]\n"), "윈도우 분기 함수 앞에는 dead_code 허용 속성만 있어야 한다(최상위 cfg 금지)");
        let code = wu_code(wu_seg("async fn install_update_checked_windows("));
        assert!(code.contains("    #[cfg(windows)]\n    {\n"), "본문 안의 윈도우 갈래 소실");
        let stub = &code[code.find("    #[cfg(not(windows))]\n    {\n").expect("본문 안의 비윈도우 갈래 소실")..];
        for banned in ["launch_installer", "process::exit", "cleanup_before_exit", "write_installer", "download"] {
            assert!(!stub.contains(banned), "비윈도우 갈래에 `{banned}` — 맥·리눅스는 설치기를 띄우지 않는다");
        }
        assert!(stub.contains("Err("), "비윈도우 갈래는 오류를 돌려준다(닿지 않는 갈래)");
        let norm = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
        let idx = |t: &str| code.find(t).unwrap_or_else(|| panic!("`{t}` 소실"));
        let (dl, exe, wr, params, launch, settle, cleanup, exit) = (
            idx(".download("),
            idx("looks_like_exe(&bytes)"),
            idx("write_installer("),
            idx("nsis_update_params("),
            idx("launch_installer(&file, &params)"),
            idx("settle_launch("),
            idx("app.cleanup_before_exit();"),
            idx("std::process::exit(0)"),
        );
        assert!(dl < exe && exe < wr && wr < params && params < settle && settle < launch && launch < cleanup && cleanup < exit, "순서가 어긋났다: 받기 < exe 판정 < 쓰기 < 인자 < 띄우기 < 종료 준비 < 종료");
        // 종료 준비·종료는 한 번씩, 둘 다 `settle_launch(...)?;` 문장 **뒤**에 있다 — 실패하면 `?` 가 먼저 돌려준다
        assert_eq!(code.matches("cleanup_before_exit").count(), 1);
        assert_eq!(code.matches("process::exit").count(), 1);
        let end = settle + code[settle..].find("})?;").expect("settle_launch 문장 끝") + "})?;".len();
        assert!(cleanup > end && exit > end, "종료 준비·종료가 `settle_launch(...)?;` 앞에 있다 — 실패해도 앱이 닫힌다");
        let stmt = &code[settle..end];
        for banned in ["cleanup_before_exit", "exit(", "return Ok"] {
            assert!(!stmt.contains(banned), "실패 처리 클로저에 `{banned}` — 막혔을 때 종료하면 침묵 종료가 되살아난다");
        }
        assert!(stmt.contains("remove_installer(&file);") && stmt.contains("forget();"), "실패 처리는 임시 설치 파일 정리 + 시도 기록 삭제여야 한다");
        // 플러그인과 같은 입력: 앱 이름 = package_info().name · 임시 루트 = temp_dir() · 인자 = 현재 실행 인자 [1..] · 새 버전 = update.version
        assert!(code.contains("write_installer(&std::env::temp_dir(), &app.package_info().name, &update.version, &bytes)"), "임시 설치 파일 입력이 플러그인과 다르다");
        assert!(!code.contains("\"cys\""), "앱 이름을 리터럴로 박았다 — 플러그인이 쓰는 package_info().name 이어야 한다");
        assert!(code.contains("std::env::args_os().skip(1).collect()"), "현재 실행 인자 [1..] 가 아니다");
        // 받기·서명 검증은 플러그인의 download — 진행 이벤트 모양은 종전과 같다
        assert!(!code.contains("download_and_install"), "download_and_install 은 종전 경로(노브 0)에만 있다");
        assert!(code.contains("json!({\"phase\": \"download\", \"chunk\": chunk, \"total\": total})"), "진행 이벤트 모양이 종전과 다르다");
        assert!(code.contains("\"update-progress\""));
        // 예상 밖 형식(zip·MSI)은 플러그인의 install 에 맡긴다(동작 불변)
        assert!(code[exe..wr].contains("update.install(&bytes)"), "exe 가 아닌 형식(zip·MSI)은 플러그인의 install 에 맡겨야 한다");
        assert!(code[..exe].ends_with("if !cys::update_launch::"), "exe 판정은 `if !…looks_like_exe(&bytes)` 로 비 exe 갈래를 열어야 한다");
        // 설치기가 뜨기 전에 실패하는 모든 갈래(받기 · 설치 · 쓰기 · 실행)는 시도 기록을 지운다: forget 정의 1(노브 가드) + 호출 4
        assert_eq!(code.matches("clear_update_attempt_at(").count(), 1, "시도 기록 삭제는 forget 클로저 한 곳이다");
        assert!(norm(&code).contains("if verify_on { clear_update_attempt_at(attempt_path); }"), "삭제가 노브(verify_on) 분기 안에 있지 않다");
        assert_eq!(code.matches("forget();").count(), 4, "실패 갈래(받기·비 exe 설치·쓰기·실행)마다 forget 이 있어야 한다");
        assert_eq!(code.matches("return Err(e.to_string());").count(), 3, "설치기 실행 전 실패 갈래는 오류를 그대로 돌려준다(실행 실패는 settle_launch 의 `?`)");
        // 핸드오프(drain·재시작)는 이 분기에 없다 — 윈도우에서는 설치기가 앱을 교체하고 그 뒤는 새 앱이 맡는다(종전과 같다)
        for banned in ["drain", "restart", "stop_running_daemon", "pending_restore_path"] {
            assert!(!code.contains(banned), "윈도우 분기에 `{banned}` — 종전 윈도우 경로에는 없던 동작이다");
        }
    }

    /// ★WU: 순수 정책 함수(`settle_launch`)도 종료·종료 준비를 모른다 — 종료는 윈도우 분기 함수의 한 곳뿐이다.
    #[test]
    fn wu_settle_launch_never_exits() {
        let code = wu_code(wu_seg("fn settle_launch("));
        for banned in ["process::exit", "cleanup_before_exit", "restart", "app."] {
            assert!(!code.contains(banned), "settle_launch 에 `{banned}`");
        }
        assert!(code.contains("on_failed();") && code.contains("Err(e.to_string())"));
    }

    /// ★WU: 새 모듈 `src/update_launch.rs` 는 std 만 쓰는 독립 파일이다(진짜 스마트 앱 컨트롤 러너에서 이 파일 하나를 단독 rustc 로 시험한다):
    /// 외부 크레이트·`crate::`·windows-sys 0 · `use` 는 전부 `std` · 윈도우 API 는 `extern "system"` 직접 선언.
    /// 그리고 이 변경이 기대는 사실 둘: 플러그인 2.10.1(대조표의 기준)에 고정돼 있다 · 앱 이름(`package_info().name`)은 productName `cys` 다.
    #[test]
    fn wu_update_launch_module_is_standalone_and_pinned_to_the_audited_plugin() {
        let src = include_str!("../../src/update_launch.rs");
        let prod = &src[..src.find("#[cfg(test)]\nmod tests {").expect("모듈 테스트 경계 소실")];
        let code = wu_code(prod);
        for banned in ["crate::", "super::", "extern crate", "windows_sys", "windows-sys", "serde", "tokio", "libc::", "tauri"] {
            assert!(!code.contains(banned), "update_launch.rs 가 `{banned}` 에 기댄다 — std 만 쓰는 독립 모듈이어야 한다");
        }
        for line in code.lines().filter(|l| l.trim_start().starts_with("use ")) {
            assert!(line.trim_start().starts_with("use std::"), "std 밖 import: {line}");
        }
        assert!(code.contains("extern \"system\"") && code.contains("#[link(name = \"shell32\")]"), "윈도우 API 직접 선언이 없다");
        assert!(code.contains("#[cfg(windows)]\npub fn launch_installer("), "launch_installer 는 윈도우 전용이다");
        // launch_installer: 호출 직전에 마지막 오류를 비우고 · ShellExecuteW 를 한 번 부르고 · **직후** 마지막 오류를 읽어 · `shell_result` 로 판정한다.
        // 반환값을 버리고 Ok 를 돌려주면(상류 2.10.1 의 결함) 막힌 실행이 다시 침묵한다 — 맥에서 컴파일되지 않는 몸통이라 소스로 박는다.
        let li = &code[code.find("pub fn launch_installer(").expect("launch_installer 소실")..];
        let li = &li[..li.find("\n}\n").expect("launch_installer 끝")];
        assert_eq!(li.matches("ShellExecuteW(").count(), 1, "ShellExecuteW 호출은 한 번이다");
        let (set0, call, get, res) = (
            li.find("sys::SetLastError(0)").expect("호출 전 마지막 오류 비우기 소실"),
            li.find("sys::ShellExecuteW(").expect("ShellExecuteW 호출 소실"),
            li.find("sys::GetLastError()").expect("호출 직후 마지막 오류 읽기 소실"),
            li.find("shell_result(ret, last_error)").expect("판정(shell_result) 소실 — 반환값을 버리면 막힌 실행이 침묵한다"),
        );
        assert!(set0 < call && call < get && get < res, "순서: 오류 비우기 < 호출 < 직후 읽기 < 판정");
        assert!(li.trim_end().ends_with("shell_result(ret, last_error)"), "launch_installer 의 값은 판정 결과여야 한다");
        assert!(!li.contains("Ok(())"), "launch_installer 가 판정을 건너뛰고 Ok 를 돌려준다");
        for banned in ["exit", "TerminateProcess", "ExitProcess"] {
            assert!(!li.contains(banned), "launch_installer 에 `{banned}` — 이 함수는 프로세스를 끝내지 않는다(끝내는 것은 호출부)");
        }
        assert!(!code.contains("process::exit"), "update_launch.rs 에 프로세스 종료가 있다 — 종료는 호출부(윈도우 분기 함수) 한 곳뿐이다");
        // 설치 파일 쓰기는 플러그인과 같은 열기 방식(새로 만들기 + 임시 속성)이다
        assert!(code.contains("FILE_ATTRIBUTE_TEMPORARY: u32 = 0x0000_0100"), "임시 속성 상수 소실");
        assert!(code.contains("o.custom_flags(FILE_ATTRIBUTE_TEMPORARY);"), "설치 파일을 임시 속성으로 만들지 않는다(플러그인의 tempfile 과 다르다)");
        // 플러그인 버전 고정 — 올리면 이 검체가 붉어져 대조표(와 이 분기의 존속 여부)를 다시 보게 한다
        let lock = include_str!("../../Cargo.lock");
        assert!(
            lock.contains("name = \"tauri-plugin-updater\"\nversion = \"2.10.1\"\n"),
            "tauri-plugin-updater 가 2.10.1 이 아니다 — WU 의 플러그인 대조표(임시 경로·인자·호출)를 새 버전 소스로 다시 맞춰 보라(티켓 WU 의 조사로는 2.11.0 부터 상류가 반환값을 직접 본다)"
        );
        let conf = include_str!("../tauri.conf.json");
        assert!(conf.contains("\"productName\": \"cys\""), "productName 이 cys 가 아니다 — 임시 설치 폴더·파일 이름이 달라진다(플러그인도 같은 이름을 쓴다)");
    }

    // ───────── ★(0.14.43 · R1F-UA) 성찰 1회차 수정 — 확인 실행 노브를 화면이 알게 한다 · J2 보류 창의 기준 시각 · 플러그인 설정 가정 ─────────

    /// ★R1F-UA(S3 minor 4): 화면이 묻는 값. 윈도우만 노브(`CYS_UPDATE_CHECKED_LAUNCH`)를 본다 — 앞뒤 공백을 걷은 값이 `"0"` 이면 끈다(`update_checked_launch_from_env` 와 같은 규칙).
    /// 맥·리눅스는 그 노브를 보지 않으므로(분기가 컴파일되지 않는다) 늘 `true`(기본값)다.
    /// ★R2F-UI(A4 n1): 종전 단언은 '정확히 `"0"` 만 끈다'(`" 0"`·`"0 "` 는 켬)였다 — 실제 선택(`update_checked_launch_from_env`)이 공백 낀 0 을 끄게 바뀌었으니 화면에 알리는 값도 같은 해석이어야 한다(식 공유 — 아래 모든 값 대조).
    #[test]
    fn r1fua_checked_launch_enabled_reports_the_knob_on_windows_and_true_elsewhere() {
        assert!(update_checked_launch_enabled_for(true, Option::None), "윈도우 미설정 = 켬");
        assert!(update_checked_launch_enabled_for(true, Some("1")), "\"1\" = 켬");
        assert!(update_checked_launch_enabled_for(true, Some("")), "빈 값 = 켬");
        assert!(!update_checked_launch_enabled_for(true, Some("0")), "윈도우 \"0\" = 끔(종전 경로)");
        for off in [" 0", "0 ", " 0 ", "\t0\r\n"] {
            assert!(!update_checked_launch_enabled_for(true, Some(off)), "{off:?} 는 앞뒤 공백을 걷으면 \"0\" 이므로 끔(실제 선택과 같은 해석)");
        }
        for other in ["false", "off", "00", "no", "2", "true", " ", "0.0", "-0"] {
            assert!(update_checked_launch_enabled_for(true, Some(other)), "{other:?} 는 공백을 걷어도 \"0\" 이 아니므로 켬");
        }
        for v in [Option::None, Some("0"), Some("1"), Some(""), Some("x"), Some(" 0"), Some("0 "), Some("\t0\r\n"), Some(" ")] {
            assert!(update_checked_launch_enabled_for(false, v), "윈도우가 아니면 노브를 보지 않는다 — 늘 true: {v:?}");
            assert_eq!(
                update_checked_launch_enabled_for(true, v),
                update_checked_launch_from_env(v),
                "윈도우 판정은 노브 해석 함수와 모든 값에서 같다: {v:?}"
            );
        }
    }

    /// ★R1F-UA 배선 핀: 명령은 `#[tauri::command] async fn`(`smart_app_control` 과 같은 꼴)이고, 노브를 읽는 식이 `install_update` 윈도우 분기의 것과 **글자 그대로 같다** —
    /// 화면에 알리는 값과 실제 선택이 갈라지지 않게. 노브를 읽는 곳은 정확히 둘(실제 선택 · 화면 보고)이다. 읽기 전용(쓰기·프로세스 생성·종료 없음).
    /// (등재는 `j2_commands_are_registered_in_invoke_handler` 가 본다. 권한 파일에는 적지 않는다 — `capabilities/default.json` 에는 플러그인 권한 세트뿐이고 `smart_app_control` 도 거기 없다.)
    #[test]
    fn r1fua_checked_launch_command_reads_the_same_knob_as_the_windows_branch() {
        let knob = "cys::env_compat(\"CYS_UPDATE_CHECKED_LAUNCH\").as_deref()";
        assert_eq!(wu_code(wu_prod()).matches(knob).count(), 2, "노브를 읽는 곳이 둘(install_update 의 윈도우 분기 · update_checked_launch_enabled)이 아니다");
        let install = wu_code(wu_seg("async fn install_update("));
        assert_eq!(install.matches(knob).count(), 1, "실제 선택(install_update)이 노브를 읽지 않는다");
        assert!(
            install.contains(&format!("if update_checked_launch_from_env({knob}) {{")),
            "실제 선택의 식이 바뀌었다 — 화면 보고와 같은 식이어야 한다"
        );
        assert!(
            wu_prod().contains("#[tauri::command]\nasync fn update_checked_launch_enabled() -> bool {"),
            "명령 정의가 `#[tauri::command]` + `async fn` 꼴이 아니다(smart_app_control 과 같은 꼴)"
        );
        let cmd = wu_code(wu_seg("async fn update_checked_launch_enabled("));
        assert_eq!(cmd.matches(knob).count(), 1, "명령이 노브를 읽지 않는다");
        assert!(
            cmd.contains(&format!("update_checked_launch_enabled_for(cfg!(windows), {knob})")),
            "명령이 (윈도우 여부, 노브 값)을 순수 판정에 넘기지 않는다: {cmd}"
        );
        for banned in ["set_var", "remove_var", "Command::new", "process::exit", "spawn", "write(", "cleanup_before_exit"] {
            assert!(!cmd.contains(banned), "노브 보고 명령에 `{banned}` — 읽기 전용이어야 한다");
        }
        let pure = wu_code(wu_seg("fn update_checked_launch_enabled_for("));
        assert!(
            pure.contains("!is_windows || update_checked_launch_from_env(v)"),
            "순수 판정이 (윈도우가 아니면 true · 윈도우면 노브 해석)이 아니다: {pure}"
        );
    }

    /// ★R1F-UA(S3 minor 2): 설치기가 뜬 직후 기록을 다시 쓰면 판정 보류 창의 기준이 '받기 전'에서 '설치기가 뜬 시각'으로 옮겨진다 — 느린 회선(받는 데 200초)에서
    /// 설치기가 도는 동안 구 앱을 다시 열어도 헛 알림이 뜨지 않는다. 같은 입력에서 다시 쓰지 않은 기록(수정 전 거동)은 이미 Failed 로 보고된다는 대조를 함께 건다.
    #[test]
    fn r1fua_restamp_moves_the_pending_window_to_the_installer_launch_time() {
        let dir = J2Tmp::new("restamp");
        let calls = std::cell::Cell::new(0u32);
        let t0 = 1_000_000u64; // 처음 기록(받기 전)
        let launched = t0 + 200; // 받는 데 200초가 걸린 뒤 설치기가 떴다
        let reopened = launched + 50; // 설치기가 도는 중에 구 앱을 다시 열었다
        // 대조(수정 전): 다시 쓰지 않으면 기록 나이가 250초라 이미 Failed — 설치가 진행 중인데도 헛 알림
        let old = dir.join("old.json");
        write_update_attempt_at(&old, "0.14.42", "0.14.43", t0).unwrap();
        let r = update_attempt_report_at(&old, "0.14.42", reopened, "windows", j2_sac(&calls, Some("on"))).expect("보고");
        assert_eq!(r["failed"], true, "대조 실패 — 다시 쓰기 전 기록은 헛 알림을 내는 결함 그대로여야 이 검체가 의미가 있다");
        // 수정 후: 설치기가 뜬 직후 다시 쓴다 → 같은 시각에 열어도 아직 보류(남은 40초) · 기록 유지
        let p = dir.join(".update-attempt.json");
        write_update_attempt_at(&p, "0.14.42", "0.14.43", t0).unwrap();
        restamp_update_attempt_at(true, &p, "0.14.42", "0.14.43", launched);
        assert_eq!(
            read_update_attempt_at(&p),
            Some(j2_attempt("0.14.42", "0.14.43", launched)),
            "from·to 는 그대로, at 만 설치기가 뜬 시각이어야 한다"
        );
        let calls_before = calls.get();
        let r = update_attempt_report_at(&p, "0.14.42", reopened, "windows", j2_sac(&calls, Some("on"))).expect("pending 보고");
        assert_eq!(r, json!({"pending": true, "wait_secs": 40u64}), "설치기가 뜬 지 50초 — 창(90초)의 남은 40초");
        assert_eq!(calls.get(), calls_before, "보류 중에는 레지스트리를 읽지 않는다");
        assert!(p.exists(), "보류 중에 기록을 지웠다 — 곧 알려야 할 실패를 잃는다");
        // 경계: 89초는 아직 보류 · 90초부터 종전처럼 Failed(실패를 영영 숨기지 않는다) · 1회 보고 뒤 기록 삭제
        assert_eq!(
            update_attempt_report_at(&p, "0.14.42", launched + 89, "windows", j2_sac(&calls, Some("on"))),
            Some(json!({"pending": true, "wait_secs": 1u64})),
            "설치기가 뜬 지 89초"
        );
        let r = update_attempt_report_at(&p, "0.14.42", launched + 90, "windows", j2_sac(&calls, Some("on"))).expect("Failed 보고");
        assert_eq!(r["failed"], true, "설치기가 뜬 지 90초가 지나면 종전처럼 Failed 로 보고된다");
        assert_eq!(r["at"], launched, "보고의 at 은 다시 쓴 시각이다");
        assert!(!p.exists(), "Failed 보고 뒤 기록이 남아 있다 — 반복 알림");
    }

    /// ★R1F-UA: 다시 쓰기는 노브(`CYS_UPDATE_VERIFY=0`)를 지키고(꺼지면 아무것도 쓰지 않는다) · 실패해도 설치를 막지 않는다(반환값이 없고 패닉하지 않는다).
    #[test]
    fn r1fua_restamp_respects_the_verify_knob_and_never_fails_the_install() {
        let dir = J2Tmp::new("restamp-knob");
        let p = dir.join(".update-attempt.json");
        // 노브 꺼짐: 기록이 없으면 만들지 않고 · 있으면 건드리지 않는다
        restamp_update_attempt_at(false, &p, "0.14.42", "0.14.43", 1_000_200);
        assert!(!p.exists(), "노브가 꺼졌는데 기록을 만들었다 — CYS_UPDATE_VERIFY=0 이 기록을 되살린다");
        write_update_attempt_at(&p, "0.14.42", "0.14.43", 1_000_000).unwrap();
        let before = std::fs::read_to_string(&p).unwrap();
        restamp_update_attempt_at(false, &p, "0.14.42", "0.14.43", 1_000_200);
        assert_eq!(std::fs::read_to_string(&p).unwrap(), before, "노브가 꺼졌는데 기록을 고쳐 썼다");
        // 노브 켜짐: 기록이 없어도(처음 쓰기가 실패했던 경우) 지금 시각으로 쓴다 — 설치기가 뜬 뒤의 실패를 알릴 단서가 남는다
        clear_update_attempt_at(&p);
        restamp_update_attempt_at(true, &p, "0.14.42", "0.14.43", 1_000_200);
        assert_eq!(read_update_attempt_at(&p), Some(j2_attempt("0.14.42", "0.14.43", 1_000_200)));
        // 파일 모양은 처음 기록과 같다 — {from,to,at} 세 키
        let on_disk: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        assert_eq!(on_disk, json!({"from": "0.14.42", "to": "0.14.43", "at": 1_000_200u64}));
        // 쓰기 실패(상위 폴더 없음)는 패닉도 오류 전파도 없다 — 반환값이 없는 함수라 설치(종료)를 막을 방법이 없다
        restamp_update_attempt_at(true, &dir.join("no-such-dir").join("x.json"), "a", "b", 1);
        assert_eq!(read_update_attempt_at(&p), Some(j2_attempt("0.14.42", "0.14.43", 1_000_200)), "실패한 다시 쓰기가 다른 기록을 건드렸다");
    }

    /// ★R1F-UA 배선 핀(윈도우 분기 함수): 다시 쓰기는 `settle_launch(...)?;` **뒤** · `cleanup_before_exit` **앞**에 정확히 한 번이고, 둘 사이에는 이 한 줄뿐이다 —
    /// 성공 경로의 순서·부작용은 이 한 줄 말고 바뀌지 않는다. 실패 처리 클로저·맥/리눅스 경로(`install_update`)에는 없다(막혔을 때 기록을 되살리면 안 된다).
    #[test]
    fn r1fua_windows_branch_restamps_exactly_once_after_a_successful_launch() {
        let code = wu_code(wu_seg("async fn install_update_checked_windows("));
        let call = "restamp_update_attempt_at(verify_on, attempt_path, env!(\"CARGO_PKG_VERSION\"), &update.version, unix_now_secs());";
        assert_eq!(code.matches("restamp_update_attempt_at(").count(), 1, "윈도우 분기에서 기록을 다시 쓰는 곳이 정확히 한 곳이 아니다");
        assert!(code.contains(call), "다시 쓰기 호출의 모양이 바뀌었다(노브 · 경로 · 현재 버전 · 받은 버전 · 지금 시각): 기대 `{call}`");
        let settle = code.find("settle_launch(").expect("settle_launch 소실");
        let end = settle + code[settle..].find("})?;").expect("settle_launch 문장 끝") + "})?;".len();
        let cleanup = code.find("app.cleanup_before_exit();").expect("종료 준비 소실");
        let at = code.find(call).unwrap();
        assert!(end <= at && at < cleanup, "다시 쓰기가 `settle_launch(...)?;` 뒤 · 종료 준비 앞에 있지 않다");
        assert_eq!(
            code[end..cleanup].trim(),
            call,
            "settle_launch 와 종료 준비 사이에 이 한 줄 말고 다른 것이 끼었다 — 성공 경로의 순서·부작용이 바뀐다"
        );
        assert!(!code[settle..end].contains("restamp_update_attempt_at"), "막혔을 때의 정리 클로저에 다시 쓰기가 있다 — 막힌 실행의 기록을 되살린다");
        // 처음 기록과 같은 from·to 식을 쓴다(현재 버전 = CARGO_PKG_VERSION · 받은 버전 = update.version) · 맥/리눅스 경로는 이 기능을 모른다
        let base = wu_code(wu_seg("async fn install_update("));
        assert!(base.contains("env!(\"CARGO_PKG_VERSION\"),") && base.contains("&update.version,"), "처음 기록의 from·to 식이 바뀌었다");
        assert!(!base.contains("restamp_update_attempt_at"), "install_update(맥·리눅스 · 노브 0 의 종전 경로)에 다시 쓰기가 섞였다");
        // 제품 코드 전체에서 정의 1 + 호출 1
        assert_eq!(wu_code(wu_prod()).matches("restamp_update_attempt_at(").count(), 2, "다시 쓰기 함수의 정의·호출이 각각 하나가 아니다");
    }

    /// ★R1F-UA(S3 minor 6): 윈도우 확인 실행 경로(`update_launch.rs`)는 플러그인 설정이 **기본**이라고 가정한다 — 설치 방식 `/P /R`(Passive) · '추가 인자 없음'. 누가
    /// `plugins.updater.windows`(`installMode`·`installerArgs`)를 설정에 넣거나 플러그인 `Builder::installer_arg(s)` 를 쓰면 플러그인 경로는 그 설정을 따르지만 새 경로는 조용히 무시한다 —
    /// 이 검체가 붉어져 새 경로(`nsis_update_params`)도 함께 고치게 한다. 바로 위 검체(플러그인 버전·productName)와 같은 장르다.
    #[test]
    fn r1fua_updater_plugin_settings_assumed_by_the_checked_launch_path_are_pinned() {
        // (1) 설정 파일 — `plugins.updater` 에 `windows` 키가 없다. 기본 설정에 updater 항목이 실제로 있어야(구조가 옮겨져 핀이 공허해지지 않게) 한다.
        let base: Value = serde_json::from_str(include_str!("../tauri.conf.json")).expect("tauri.conf.json 판독");
        let win: Value = serde_json::from_str(include_str!("../tauri.windows.conf.json")).expect("tauri.windows.conf.json 판독");
        assert!(
            base.pointer("/plugins/updater/pubkey").is_some() && base.pointer("/plugins/updater/endpoints").is_some(),
            "tauri.conf.json 의 plugins.updater(pubkey·endpoints)가 보이지 않는다 — 구조가 옮겨졌으면 이 핀도 따라가야 한다"
        );
        // 양성 대조 — 같은 판정이 `windows` 키가 있는 설정을 실제로 잡아낸다(핀이 공허하지 않다는 증거)
        let has_windows_key = |c: &Value| c.pointer("/plugins/updater/windows").is_some();
        assert!(has_windows_key(&json!({"plugins": {"updater": {"windows": {"installMode": "quiet"}}}})), "양성 대조 실패 — 판정이 `windows` 키를 못 본다");
        assert!(has_windows_key(&json!({"plugins": {"updater": {"windows": {"installerArgs": ["/S"]}}}})), "양성 대조 실패 — installerArgs 도 `windows` 아래에 있다");
        assert!(!has_windows_key(&json!({"plugins": {"updater": {"pubkey": "x", "endpoints": []}}})), "음성 대조 실패 — `windows` 키가 없는 설정을 있다고 한다");
        for (name, conf) in [("tauri.conf.json", &base), ("tauri.windows.conf.json", &win)] {
            assert!(
                !has_windows_key(conf),
                "{name} 의 plugins.updater 에 `windows`(installMode·installerArgs) 키가 생겼다 — 플러그인 경로는 따르지만 새 경로(update_launch.rs 의 `/P /R` · 추가 인자 없음)는 무시한다. nsis_update_params 를 함께 고쳐라"
            );
        }
        // (2) 코드 — 플러그인 등록은 `Builder::new().build()` 꼴이고 설치 인자를 더하는 호출(`installer_arg`·`installer_args`·`clear_installer_args`)이 없다.
        let prod = wu_code(wu_prod());
        assert_eq!(
            prod.matches("tauri_plugin_updater::Builder::new().build()").count(),
            1,
            "업데이터 플러그인 등록이 `Builder::new().build()` 꼴이 아니다 — 플러그인 설정이 바뀌면 새 경로(update_launch.rs)도 함께 고쳐라"
        );
        for (name, code) in [("main.rs", &prod)] {
            assert!(
                !code.contains("installer_arg"),
                "{name} 에 `installer_arg*` 호출이 생겼다 — 플러그인 경로는 따르지만 새 경로는 무시한다. nsis_update_params 를 함께 고쳐라"
            );
        }
        // (3) 새 경로가 가정하는 값 그대로 — 설정이 없을 때의 인자 문자열(현재 실행 인자 없음)
        assert_eq!(cys::update_launch::nsis_update_params(&[]), "/P /R /UPDATE /ARGS");
    }

    /// ★J2 배선 핀: 세 명령(J2 의 둘 + R1F-UA 가 더한 확인 실행 노브 pull)이 invoke_handler 에 등재돼 있다(누락 = 런타임 'command not found' — UI 의 pull 은 조용히 실패한다).
    #[test]
    fn j2_commands_are_registered_in_invoke_handler() {
        let src = include_str!("main.rs");
        let prod = &src[..src.find("#[cfg(test)]\nmod tests {").expect("테스트 모듈 경계 소실")];
        let i = prod.find("tauri::generate_handler![").expect("invoke_handler 소실");
        let reg = &prod[i..i + prod[i..].find("\n        ])").expect("핸들러 목록 끝")];
        for name in ["update_attempt_report", "smart_app_control", "update_checked_launch_enabled"] {
            assert!(
                reg.lines().any(|l| l.trim() == format!("{name},")),
                "{name} 이 invoke_handler 에 등재되지 않았다"
            );
        }
    }

    /// ★J2 경계 핀: 설치 후 핸드오프·재시작 후 판정 함수(`decide_pending_update`·`maybe_apply_pending_update`)는 이 기능을 모른다
    /// (동작 한 줄도 바꾸지 않는다) · 명령 두 개는 모두 노브·읽기 전용 · `reg` 는 query 만, 콘솔 창은 억제.
    #[test]
    fn j2_boundaries_untouched_and_registry_access_is_read_only() {
        let src = include_str!("main.rs");
        let prod = &src[..src.find("#[cfg(test)]\nmod tests {").expect("테스트 모듈 경계 소실")];
        let seg = |start: &str| -> &str {
            let s = prod.find(start).unwrap_or_else(|| panic!("`{start}` 소실"));
            &prod[s..s + prod[s..].find("\n}\n").expect("fn 끝")]
        };
        for f in ["fn decide_pending_update(", "fn maybe_apply_pending_update("] {
            let b = seg(f);
            assert!(
                !b.contains("update_attempt") && !b.contains("smart_app_control"),
                "{f} 에 J2 가 섞였다 — 설치 후 판정 동작은 바뀌면 안 된다"
            );
        }
        let report = seg("async fn update_attempt_report(");
        let knob = report.find("update_verify_from_env(").expect("update_attempt_report 에 노브가 없다");
        let spawn = report.find("spawn_blocking(").expect("blocking 풀 경유 소실");
        assert!(knob < spawn, "노브가 꺼졌으면 어떤 작업도 하기 전에 null 이어야 한다");
        // 보고 명령의 입력: 경로·현재 버전·지금·OS·SAC 조회 — 하나라도 다른 값으로 바뀌면 판정이 엉뚱한 곳을 본다
        for want in [
            "&update_attempt_path()",
            "env!(\"CARGO_PKG_VERSION\")",
            "unix_now_secs()",
            "std::env::consts::OS",
            "smart_app_control_state",
        ] {
            assert!(report.contains(want), "update_attempt_report 가 `{want}` 를 쓰지 않는다 — 판정 입력이 바뀌었다");
        }
        let app_cmd = seg("async fn smart_app_control(");
        assert!(app_cmd.contains("smart_app_control_state"), "smart_app_control 이 상태 판독 함수를 쓰지 않는다");
        let sac = seg("fn smart_app_control_state(");
        assert!(sac.contains("VerifiedAndReputablePolicyState") && sac.contains("\"query\""), "reg query 대상 소실");
        assert!(
            sac.contains("r\"HKLM\\SYSTEM\\CurrentControlSet\\Control\\CI\\Policy\"") && sac.contains("\"/v\""),
            "조회 대상 키 경로·값 지정(/v) 이 바뀌었다 — 스마트 앱 컨트롤 정책 키(CI\\Policy · VerifiedAndReputablePolicyState)"
        );
        assert!(sac.contains("no_console(&mut cmd)"), "reg.exe 호출에 no_console 이 없다 — 윈도우 콘솔 창이 번쩍인다");
        for write_verb in ["\"add\"", "\"delete\"", "\"import\"", "\"save\"", "\"copy\"", "\"restore\""] {
            assert!(!sac.contains(write_verb), "레지스트리 쓰기 동사 {write_verb} — 이 조회는 읽기 전용이다");
        }
        let cfg_at = sac.find("#[cfg(windows)]").expect("윈도우 분기(본문 안 cfg 블록) 소실");
        let call_at = sac.find("Command::new(").expect("reg 호출 소실");
        assert!(cfg_at < call_at, "reg 호출이 #[cfg(windows)] 블록 밖에 있다");
    }

    // HUD-2: open_url 화이트리스트 — https·허용 도메인만 통과, 위장 host(userinfo/서브도메인 사칭) 차단.
    #[test]
    fn open_url_whitelist_blocks_spoofed_and_nonhttps() {
        assert!(url_host_allowed("https://notebooklm.google.com/notebook/abc").is_ok());
        assert!(url_host_allowed("https://github.com/cys/repo").is_ok());
        assert!(url_host_allowed("https://www.cysinsight.com/").is_ok(), "홈페이지(본체 다운로드) 허용");
        assert!(url_host_allowed("https://cysinsight.com/download").is_ok(), "홈페이지 apex 허용");
        assert!(url_host_allowed("http://notebooklm.google.com/").is_err(), "http 차단");
        assert!(url_host_allowed("https://evil.com/notebooklm.google.com").is_err(), "경로 사칭 차단");
        assert!(url_host_allowed("https://notebooklm.google.com.evil.com/").is_err(), "서브도메인 사칭 차단");
        assert!(url_host_allowed("https://notebooklm.google.com@evil.example.com/").is_err(), "userinfo 사칭 차단");
        assert!(url_host_allowed("https://evil.com#.github.com/").is_err(), "fragment 사칭 차단");
        assert!(url_host_allowed("https://evil.com?.github.com").is_err(), "query 사칭 차단");
        assert!(url_host_allowed("https://evil.com?x=.github.com").is_err(), "query 파라미터 사칭 차단");
    }

    // 사용자 확장 allowlist(순수 판정) — 정확일치·서브도메인 허용, 사칭·빈 항목 차단.
    #[test]
    fn host_allowlist_user_extension() {
        let extras = vec!["example-inst.org".to_string()];
        assert!(host_in_allowlist("example-inst.org", &extras));
        assert!(host_in_allowlist("docs.example-inst.org", &extras), "확장 도메인 서브도메인 허용");
        assert!(!host_in_allowlist("example-inst.org.evil.com", &extras), "사칭 차단");
        assert!(!host_in_allowlist("evil.com", &extras));
        assert!(!host_in_allowlist("anything.com", &vec!["".to_string()]), "빈 확장 항목 무시");
    }

    // #3: 사이드카 stdout의 PACK_UPDATE_RESULT 토큰에서 reinject failed/deferred를 파싱해
    // update-warning 발화 판단에 쓴다. 토큰 부재(구버전·reinject 스킵)는 (0,0)으로 보수적 처리.
    #[test]
    fn parse_reinject_counts_reads_structured_token() {
        let out = "[pack-update] 팩 2.0.0 반영 완료 (3 written, 1 preserved). 노드 reinject 점검…\n\
                   [pack-update] reinject: 2 injected, 1 skipped, 3 deferred, 4 failed.\n\
                   PACK_UPDATE_RESULT pack_version=2.0.0 injected=2 skipped=1 deferred=3 failed=4\n";
        assert_eq!(parse_reinject_counts(out), (4, 3), "failed=4 deferred=3 파싱");

        // 토큰 부재 → (0,0) 보수적(경고 미발화).
        assert_eq!(parse_reinject_counts("아무 의미 없는 출력\n"), (0, 0));
        assert_eq!(parse_reinject_counts(""), (0, 0));

        // failed=0 deferred=0 → (0,0)(완전 성공, 경고 없음).
        assert_eq!(
            parse_reinject_counts("PACK_UPDATE_RESULT pack_version=2.0.0 injected=5 skipped=0 deferred=0 failed=0"),
            (0, 0)
        );
        // deferred만 있는 경우(busy 노드) — 경고 발화 대상.
        assert_eq!(
            parse_reinject_counts("PACK_UPDATE_RESULT pack_version=1.2.3 injected=0 skipped=0 deferred=2 failed=0"),
            (0, 2)
        );
    }

    /// ★U4-B2③ 핀: 사이드카가 재주입을 **못 했다**고 적으면(`reinject=skipped`) 브리지는 그것을
    /// 수치 (0,0) = '완전 성공'으로 읽지 않는다 — 3상 판독. 토큰 부재(이미 최신 no-op)는 종전대로 무경고.
    #[test]
    fn parse_reinject_result_distinguishes_skipped_from_success() {
        assert_eq!(
            parse_reinject_result(
                "[pack-update] 팩 2.0.0 반영 완료\nPACK_UPDATE_RESULT pack_version=2.0.0 reinject=skipped reason=daemon_rpc_failed\n"
            ),
            ReinjectResult::Skipped { reason: "daemon_rpc_failed".into() }
        );
        assert_eq!(
            parse_reinject_result("PACK_UPDATE_RESULT pack_version=2.0.0 injected=2 skipped=1 deferred=3 failed=4"),
            ReinjectResult::Measured { failed: 4, deferred: 3, unknown: 0 },
            "노드 카운트 skipped=N 을 재주입 스킵으로 오독하면 안 된다"
        );
        assert_eq!(parse_reinject_result("[pack-update] 이미 최신 — 반영 0. no-op.\n"), ReinjectResult::Absent);
        assert_eq!(parse_reinject_result(""), ReinjectResult::Absent);
        // 사유 누락도 스킵이다(사유는 표시용일 뿐 판정 축이 아니다).
        assert_eq!(
            parse_reinject_result("PACK_UPDATE_RESULT pack_version=2.0.0 reinject=skipped"),
            ReinjectResult::Skipped { reason: "unknown".into() }
        );
        // 기존 수치 판독기는 무회귀 — 스킵은 수치가 아니다(0,0).
        assert_eq!(
            parse_reinject_counts("PACK_UPDATE_RESULT pack_version=2.0.0 reinject=skipped reason=daemon_rpc_failed"),
            (0, 0)
        );
    }

    /// ★(B-360 R2 revise · area P) `cys pack-update` now prints `unknown=U` (nodes whose reinject outcome is unknown: the
    /// directive may still land, it is not re-sent, the next pack-update checks it). The reader must carry it, not ignore
    /// it: an ignored token reads an unknown node as success. Read through Debug so this compiles on 11717c44, whose
    /// `Measured` has no `unknown` field. RED on 11717c44: the token is dropped. The old line without `unknown=` keeps
    /// parsing as before (positive control, also green on 11717c44).
    #[test]
    fn parse_reinject_result_reads_the_unknown_count_and_old_lines_still_parse() {
        let r = parse_reinject_result(
            "PACK_UPDATE_RESULT pack_version=2.0.0 injected=0 skipped=0 deferred=0 failed=0 unknown=2",
        );
        assert!(format!("{r:?}").contains("unknown: 2"), "unknown= not read: {r:?}");
        assert_eq!(
            parse_reinject_counts("PACK_UPDATE_RESULT pack_version=2.0.0 injected=2 skipped=1 deferred=3 failed=4"),
            (4, 3),
            "a line without unknown= must parse as before"
        );
    }

    /// ★(B-360 R2 revise · area P) source pin (the function needs a live AppHandle): `install_pack_update` warns when
    /// `unknown > 0` with the "도달 여부 미확인" message and carries `reinject_unknown` in both events. RED on 11717c44.
    #[test]
    fn install_pack_update_warns_on_reinject_unknown_source_pin() {
        let src = include_str!("main.rs");
        let at = src.find("async fn install_pack_update(").expect("install_pack_update");
        let body = &src[at..at + src[at..].find("\n}\n").expect("fn end")];
        assert!(body.contains("도달 여부 미확인 — 다음 pack-update 에서 확인"), "no unknown warning text");
        assert!(body.matches("\"reinject_unknown\"").count() >= 2, "reinject_unknown not in both events");
    }

    /// ★U4-B2③ 소스 핀: 스킵이면 `update-warning` 을 띄우고 `pack-updated` 에 `reinject_skipped` 를
    /// 실어 완료 토스트가 '재주입 완료'로 단정하지 않게 한다. 종료코드 판정(degraded/실패)은 무변경.
    ///
    /// ★review1 M2 FIX #4(blocking): 종전 핀은 문자열 **존재**만 봤다 — `reinject_skipped` 필드명·
    /// `ReinjectResult::Skipped` 변형명은 다른 줄(예: 6441행 `match &reinject { ... }`)에도 나타나므로,
    /// 격리 사본 뮤테이션(review1 G4b)으로 ⓐ `reinject_skipped` 판정을 `matches!` 실계산 대신 고정값
    /// `false` 로, ⓑ 스킵 갈래의 `update-warning` 이벤트명을 바꿔도 이 핀은 여전히 초록이었다(cys-app
    /// 137/137 통과 — 공허 검체). 아래는 ⓐ `let reinject_skipped = matches!(...)` 가 고정값으로
    /// 치환되지 않았는지, ⓑ `if let ReinjectResult::Skipped` 블록 **안에서** `update-warning` 이
    /// 실제로 발화하는지를 블록 범위로 좁혀 확인한다.
    #[test]
    fn install_pack_update_warns_on_reinject_skip_source_pin() {
        let src = include_str!("main.rs");
        let at = src.find("async fn install_pack_update(").expect("install_pack_update 소실");
        let end = at + src[at..].find("\n}\n").expect("fn 끝");
        let body = &src[at..end];
        assert!(body.contains("parse_reinject_result(&stdout)"), "3상 판독을 쓰지 않는다");
        assert!(body.contains("ReinjectResult::Skipped"), "스킵 갈래가 없다");
        assert!(body.contains("\"reinject_skipped\""), "pack-updated 에 스킵 표식이 없다");
        assert!(
            body.contains("out.status.code() == Some(cys::pack::EXIT_REINJECT_DEGRADED)"),
            "종료코드 판정이 바뀌었다(범위 밖)"
        );
        // ⓐ reinject_skipped 판정이 실계산(matches!)이다 — 고정값으로 위장되지 않았는지.
        assert!(
            body.contains("let reinject_skipped = matches!(reinject, ReinjectResult::Skipped { .. });"),
            "reinject_skipped 판정이 matches! 실계산이 아니게 됐다(고정값 회귀 — review1 G4b)"
        );
        // ⓑ if let Skipped 블록 범위로 좁혀 update-warning 발화를 확인(review1 G4b 재현 방지).
        let skip_at = body
            .find("if let ReinjectResult::Skipped { reason } = &reinject {")
            .expect("스킵 갈래 조건 소실");
        let skip_end = body[skip_at..]
            .find("} else if failed > 0")
            .map(|i| skip_at + i)
            .expect("스킵 갈래 끝(else if failed) 경계 소실");
        let skip_block = &body[skip_at..skip_end];
        assert!(
            skip_block.contains("\"update-warning\""),
            "스킵 갈래 블록 안에서 update-warning 이벤트가 사라졌다(review1 G4b 회귀)"
        );
        assert!(
            skip_block.contains("\"reinject_skipped\": true"),
            "스킵 갈래의 reinject_skipped 표식이 상수 true 가 아니게 바뀌었다"
        );
    }

    // check_pack_update 호환 게이트(DESIGN §7-④ 축2): min_binary_version > 실행 바이너리 = 무중단 거부.
    #[test]
    fn pack_binary_too_old_gate() {
        // 빈 값 = 제약 없음 → 무중단 허용.
        assert!(!pack_binary_too_old("", "0.4.2"));
        assert!(!pack_binary_too_old("   ", "0.4.2"));
        // min ≤ running → 허용.
        assert!(!pack_binary_too_old("0.4.2", "0.4.2"), "동일 버전 허용");
        assert!(!pack_binary_too_old("0.4.1", "0.4.2"), "min < running 허용");
        // min > running → 거부(바이너리 경로).
        assert!(pack_binary_too_old("0.5.0", "0.4.2"), "min > running 거부");
        assert!(pack_binary_too_old("1.0.0", "0.4.2"));
        // 파싱 실패 = 거부(보수적).
        assert!(pack_binary_too_old("not-a-version", "0.4.2"));
        assert!(pack_binary_too_old("0.5.0", "garbage"));
    }

    // ── U9(0.14.41) check_pack_update 타입 있는 판정 — '최신'은 확인이 실제로 성공했을 때만 ──
    // 종전: 매니페스트 해석 실패·.pack-version 부재/손상을 전부 Ok(None)='새 팩 없음'으로 접어
    // UI 가 '0'·"최신 버전입니다"를 띄웠다(보고서 R4). CLI 와 판정 순서도 달랐다(R7 — GUI 는 semver 만).
    // 이 표들은 CLI(cys.rs pack_update_from_dir·version_gates)와 같은 순서·같은 결과를 요구한다.

    fn u9_manifest(ver: &str, rev: u32, channel: &str, min: &str) -> Vec<u8> {
        serde_json::to_vec(&json!({
            "pack_version": ver, "pro_revision": rev, "channel": channel,
            "min_binary_version": min, "key_id": "TESTKEY", "signed_at": 1, "expires_at": 2,
            "digest": "", "files": {},
        }))
        .unwrap()
    }

    fn u9_disk(v: &str) -> std::io::Result<String> {
        Ok(v.to_string())
    }

    fn u9_state(channel: &str, base: &str, rev: u32) -> cys::pack::PackStateRead {
        cys::pack::PackStateRead::Valid(cys::pack::PackState {
            channel: channel.to_string(),
            base_version: base.to_string(),
            pro_revision: rev,
        })
    }

    #[test]
    fn u9_classify_basic_three_outcomes_unchanged() {
        use cys::pack::PackStateRead::Absent;
        let m = u9_manifest("0.14.41", 0, "free", "0.14.31");
        assert!(matches!(
            classify_pack_check(&m, u9_disk("0.14.40\n"), Absent, "0.14.40"),
            PackCheck::Available { .. }
        ));
        let same = u9_manifest("0.14.40", 0, "free", "0.14.31");
        assert!(matches!(
            classify_pack_check(&same, u9_disk("0.14.40"), Absent, "0.14.40"),
            PackCheck::None { .. }
        ));
        let too_new = u9_manifest("0.14.41", 0, "free", "0.99.0");
        assert!(matches!(
            classify_pack_check(&too_new, u9_disk("0.14.40"), Absent, "0.14.40"),
            PackCheck::BinaryTooOld { .. }
        ));
    }

    #[test]
    fn u9_classify_manifest_unreadable_is_not_latest() {
        use cys::pack::PackStateRead::Absent;
        // 캡티브 포털·사내 프록시가 HTTP 200 으로 HTML 을 돌려주는 경우(반박 R4 ⓑ) — '최신' 금지.
        for body in [&b"<html>captive portal</html>"[..], &b"{}"[..], &b""[..]] {
            let c = classify_pack_check(body, u9_disk("0.14.40"), Absent, "0.14.40");
            assert!(matches!(c, PackCheck::ManifestUnreadable { .. }), "{body:?} → {c:?}");
        }
        // pack_version 자체가 해석 불가 — CLI 는 UpToDate(no-op)지만 GUI 는 '최신'이라 말하지 않는다.
        let g = u9_manifest("garbage", 0, "free", "");
        let c = classify_pack_check(&g, u9_disk("0.14.40"), Absent, "0.14.40");
        assert!(matches!(c, PackCheck::ManifestUnreadable { .. }), "{c:?}");
    }

    #[test]
    fn u9_classify_disk_unknown_is_not_latest() {
        use cys::pack::PackStateRead::Absent;
        let m = u9_manifest("0.14.40", 0, "free", "0.14.31");
        let missing = classify_pack_check(
            &m,
            Err(std::io::Error::from(std::io::ErrorKind::NotFound)),
            Absent,
            "0.14.40",
        );
        assert_eq!(
            missing,
            PackCheck::DiskUnknown {
                reason: "pack-version-missing",
                detail: String::new(),
                version: "0.14.40".into()
            }
        );
        let unreadable = classify_pack_check(
            &m,
            Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied)),
            Absent,
            "0.14.40",
        );
        assert!(
            matches!(unreadable, PackCheck::DiskUnknown { reason: "pack-version-unreadable", .. }),
            "{unreadable:?}"
        );
        for junk in ["", "  \n", "not-a-version"] {
            let c = classify_pack_check(&m, u9_disk(junk), Absent, "0.14.40");
            assert!(
                matches!(c, PackCheck::DiskUnknown { reason: "pack-version-unreadable", .. }),
                "{junk:?} → {c:?}"
            );
        }
    }

    #[test]
    fn u9_classify_follows_cli_state_and_channel_order() {
        // GUI 표시 순서(classify_pack_check): state 손상 → base 불일치 → 튜플 → (튜플이 newer 일 때만)
        // pro→free 거부 → min_binary. CLI(cys.rs pack_update_from_dir)는 튜플을 보지 않고 pro→free 를
        // 항상 먼저 거부한다(그 순서는 리팩터하지 않는다 — 반박 D2 · 설치 경계 무변경). GUI 만 '표시'를
        // 튜플 뒤로 옮긴다(리뷰1 F1 — 그렇지 않으면 pro 사용자가 늘 거짓 경보를 본다).
        // 사유 이름은 CLI 의 typed 오류 태그와 같다(아래 소스 핀이 CLI 쪽 실존을 고정).
        let newer = u9_manifest("0.14.41", 0, "free", "0.14.31");
        let c = classify_pack_check(
            &newer,
            u9_disk("0.14.40"),
            cys::pack::PackStateRead::Corrupt("파싱 실패".into()),
            "0.14.40",
        );
        assert!(matches!(c, PackCheck::DiskUnknown { reason: "pack-state-corrupt", .. }), "{c:?}");
        let c = classify_pack_check(&newer, u9_disk("0.14.40"), u9_state("free", "0.14.39", 0), "0.14.40");
        assert!(matches!(c, PackCheck::DiskUnknown { reason: "pack-state-mismatch", .. }), "{c:?}");
        // pro 설치 + 공개(free) 번들 + 공개 base 가 pro base 보다 strictly-newer → 채널 거부
        // (설치 버튼을 띄우지 않는다 — 누르면 CLI 가 거부).
        let c = classify_pack_check(&newer, u9_disk("0.14.40"), u9_state("pro", "0.14.40", 2), "0.14.40");
        assert!(matches!(c, PackCheck::ChannelRefused { .. }), "{c:?}");
        // 정상 free state(base 일치)는 종전처럼 판정된다.
        let c = classify_pack_check(&newer, u9_disk("0.14.40"), u9_state("free", "0.14.40", 0), "0.14.40");
        assert!(matches!(c, PackCheck::Available { .. }), "{c:?}");
        // CLI 쪽 typed 태그 실존 — 이름이 갈라지면 여기서 red.
        let cli = include_str!("../../src/bin/cys.rs");
        for tag in ["[pack-state-corrupt]", "[pack-state-mismatch]", "[pack-channel-refused]"] {
            assert!(cli.contains(tag), "CLI typed 태그 부재: {tag}");
        }
    }

    /// ★리뷰1 F1 회귀 핀: pro 설치 + 공개(free) base 가 **같거나 더 낮음** → 채널 거부(빨간 !) 금지.
    /// 되돌리면(채널 거부를 튜플 앞으로 되돌리거나, 튜플 결과를 무시) RED — pro 사용자에게
    /// v0.14.40 에서 있던 중립 표시가 사라지고 오너가 신고한 증상(경보만 뜨고 설치할 게 없음)이
    /// 재현된다는 뜻이다.
    #[test]
    fn u9_channel_refused_only_when_public_base_strictly_newer_than_pro_disk() {
        let running = "0.14.40";
        // pro base 0.14.40 rev2 × 공개 0.14.40(같음) → None(경보 없음), ChannelRefused 아님.
        let same = u9_manifest("0.14.40", 0, "free", "");
        let c = classify_pack_check(&same, u9_disk("0.14.40"), u9_state("pro", "0.14.40", 2), running);
        assert!(matches!(c, PackCheck::None { .. }), "same-base 인데 채널 거부로 경보: {c:?}");
        // pro base 0.14.40 rev2 × 공개 0.14.39(더 낮음) → None.
        let older = u9_manifest("0.14.39", 0, "free", "");
        let c = classify_pack_check(&older, u9_disk("0.14.40"), u9_state("pro", "0.14.40", 2), running);
        assert!(matches!(c, PackCheck::None { .. }), "older 공개인데 채널 거부로 경보: {c:?}");
        // pro base 0.14.40 rev0(free→pro 갓 전환) × 공개 0.14.40(같음) → 그래도 None.
        let c = classify_pack_check(&same, u9_disk("0.14.40"), u9_state("pro", "0.14.40", 0), running);
        assert!(matches!(c, PackCheck::None { .. }), "rev0 pro 인데 채널 거부로 경보: {c:?}");
        // 대조군: 공개가 진짜 더 새것(0.14.41)이면 여전히 채널 거부(설치 버튼 없음 — 설치 경계 무변경).
        let strictly_newer = u9_manifest("0.14.41", 0, "free", "");
        let c = classify_pack_check(&strictly_newer, u9_disk("0.14.40"), u9_state("pro", "0.14.40", 2), running);
        assert!(matches!(c, PackCheck::ChannelRefused { .. }), "진짜 newer 인데 경보가 사라짐: {c:?}");
    }

    /// cys.rs 의 version_gates 단위테스트 행(assert_eq!(version_gates(…), VersionGate::X))을 소스에서
    /// 그대로 읽는다 — CLI 표가 바뀌면 이 파리티도 자동으로 따라간다(CLI 코드는 건드리지 않는다).
    fn u9_cli_version_gate_rows() -> Vec<(String, u32, String, u32, String, String, String)> {
        let src = include_str!("../../src/bin/cys.rs");
        let mut rows = Vec::new();
        for l in src.lines() {
            let Some(rest) = l.trim().strip_prefix("assert_eq!(version_gates(") else { continue };
            let p: Vec<&str> = rest.split('"').collect();
            if p.len() < 9 {
                continue;
            }
            let num = |s: &str| s.chars().filter(|c| c.is_ascii_digit()).collect::<String>().parse::<u32>();
            let gate = p[8].split("VersionGate::").nth(1).unwrap_or("").trim_end_matches(|c: char| !c.is_alphanumeric());
            rows.push((
                p[1].to_string(),
                num(p[2]).expect("remote rev"),
                p[3].to_string(),
                num(p[4]).expect("disk rev"),
                p[5].to_string(),
                p[7].to_string(),
                gate.to_string(),
            ));
        }
        rows
    }

    #[test]
    fn u9_classify_parity_with_cli_version_gates_table() {
        let rows = u9_cli_version_gate_rows();
        // 공허 방지: version_gates_three_axes(8) + pro_revision_tuple_transitions(5).
        assert!(rows.len() >= 13, "CLI 표 파싱 행 수 부족: {}", rows.len());
        for (rv, rrev, dv, drev, min, running, gate) in rows {
            let pro = rrev > 0 || drev > 0;
            let m = u9_manifest(&rv, rrev, if pro { "pro" } else { "free" }, &min);
            let state = if drev > 0 {
                u9_state("pro", &dv, drev)
            } else {
                cys::pack::PackStateRead::Absent
            };
            let c = classify_pack_check(&m, u9_disk(&dv), state, &running);
            let ok = match gate.as_str() {
                "Apply" => matches!(c, PackCheck::Available { .. }),
                "BinaryTooOld" => matches!(c, PackCheck::BinaryTooOld { .. }),
                // CLI UpToDate = 반영 없음. GUI 는 같은 '설치 안 함'이되, 해석 불가면 '최신'이라 말하지 않는다.
                "UpToDate" if cys::pack::parse_semver(&rv).is_none() => {
                    matches!(c, PackCheck::ManifestUnreadable { .. })
                }
                "UpToDate" => matches!(c, PackCheck::None { .. }),
                other => panic!("모르는 CLI gate: {other}"),
            };
            assert!(ok, "파리티 불일치: remote=({rv},{rrev}) disk=({dv},{drev}) min={min:?} running={running} CLI={gate} GUI={c:?}");
        }
    }

    #[test]
    fn u9_install_pack_update_reports_uptodate_honestly() {
        // 이미 적용된 팩(CLI UpToDate · exit 0)을 "✅ 팩 업데이트 완료"로 말하던 결함(R5)의 배선 핀:
        // CLI 가 UpToDate 분기에서 안정 토큰 한 줄을 내고, 브리지가 그것을 읽어 pack-uptodate 로 보낸다.
        let src = include_str!("main.rs");
        let a = src.find("async fn install_pack_update(").expect("install_pack_update 부재");
        let b = src[a..].find("\n}\n").map(|i| a + i).expect("함수 끝");
        let body = &src[a..b];
        assert!(body.contains("parse_pack_update_outcome("), "토큰 파싱 배선 부재");
        assert!(body.contains("\"pack-uptodate\""), "pack-uptodate emit 부재");
        // 리뷰1 F2(MR1 공허): "pack-uptodate" emit 실재만으로는 `let confirmed = uptodate_confirmed(&tok)`
        // 를 `let confirmed = true`로 고정해도(디스크 판독 실패에서도 '이미 적용됨'이라는 거짓 안심 —
        // D3 무력화) 살아남는다. 계산식과, 그 결과가 실제로 confirmed 필드로 들어가는지 둘 다 핀.
        assert!(body.contains("let confirmed = uptodate_confirmed(&tok)"), "confirmed 계산 배선 부재");
        assert!(body.contains("\"confirmed\": confirmed"), "confirmed 필드 배선 부재");
        let cli = include_str!("../../src/bin/cys.rs");
        let u = cli.find("VersionGate::UpToDate => {\n                println!(").expect("CLI UpToDate 분기");
        let e = cli[u..].find("VersionGate::BinaryTooOld =>").map(|i| u + i).expect("CLI BinaryTooOld 분기");
        let arm = &cli[u..e];
        assert!(arm.contains("pack_update_uptodate_line("), "CLI UpToDate 분기에 결과 토큰 줄 부재");
        assert!(arm.contains("return Ok(0);"), "CLI UpToDate 종료코드가 바뀌었다(0 유지 계약)");
    }

    #[test]
    fn b428_u9_original_slice_anchors_select_the_real_command_once() {
        let cli = include_str!("../../src/bin/cys.rs");
        let command = cli.find("\nfn run_pack_update(").unwrap();
        let end = command + 1 + cli[command + 1..].find("\nfn ").unwrap();
        let opening = ["VersionGate::UpToDate => {", "\n                println!("].concat();
        let starts: Vec<_> = cli.match_indices(&opening).map(|(at, _)| at).collect();
        assert_eq!(starts.len(), 1, "U9 opening anchor is ambiguous or missing");
        assert!(starts[0] > command && starts[0] < end, "U9 selected a decoy outside the command");
        let body = &cli[command..end];
        assert_eq!(body.matches("VersionGate::BinaryTooOld =>").count(), 1, "U9 closing anchor is ambiguous or missing");
        let closing = command + body.find("VersionGate::BinaryTooOld =>").unwrap();
        assert!(closing > starts[0], "U9 slice closes before its real terminal");
    }

    #[test]
    fn b428_u9_new_gui_incomplete_payload_keeps_actual_disk_action() {
        use cys::pack_update_result::{PackAction, PendingFacts, TerminalRecord};
        for action in [PackAction::NoOp, PackAction::Applied] {
            let record = TerminalRecord { action, code: 3, remote: "2.0.0".into(), disk: Some("2.0.0".into()),
                pending: PendingFacts { persist_failed: true, ..Default::default() }, accepted_degraded: false };
            let parsed = cys::pack_update_result::parse(&record.line().unwrap(), 3).unwrap().unwrap();
            let payload = pack_incomplete_payload(&parsed);
            assert_eq!(payload["pack_action"], action.as_str());
            assert_eq!(payload["pending_persist_failed"], true);
            assert_eq!(payload["disk_confirmed"], true, "disk fact does not erase incomplete command fact");
            assert_eq!(payload["pending_unknown"], 0, "no fabricated unknown count to force an old warning");
        }
    }

    #[test]
    fn b428_u9_new_gui_rejects_missing_legacy_and_contradictory_sidecar_contracts() {
        use cys::pack_update_result::{PackAction, PendingFacts, TerminalRecord};
        let clean = TerminalRecord { action: PackAction::NoOp, code: 0, remote: "2.0.0".into(), disk: Some("2.0.0".into()), pending: PendingFacts::default(), accepted_degraded: false };
        let degraded = TerminalRecord { code: 3, pending: PendingFacts { persist_failed: true, ..Default::default() }, ..clean.clone() };
        let unknown = TerminalRecord { disk: None, ..clean.clone() };
        for r in [&clean, &degraded, &unknown] {
            assert_eq!(required_pack_terminal(&r.line().unwrap(), r.code).unwrap(), *r);
        }
        for old in ["", "PACK_UPDATE_RESULT failed=0 deferred=0", "PACK_UPDATE_OUTCOME gate=up-to-date remote=2.0.0 disk=2.0.0 disk_parse=ok"] {
            assert!(required_pack_terminal(old, 0).is_err(), "old producer cannot establish schema2: {old}");
            assert!(required_pack_terminal(old, 3).is_err());
        }
        assert!(required_pack_terminal(&clean.line().unwrap(), 3).is_err());
        assert!(required_pack_terminal(&degraded.line().unwrap(), 0).is_err());
        assert!(required_pack_terminal(&unknown.line().unwrap(), 3).is_err());
    }

    #[test]
    fn u9_parse_pack_update_outcome_token() {
        // lib 가 만든 줄을 그대로 되읽는다(계약 왕복) — CRLF·앞뒤 사람용 줄 사이에서도.
        let line = cys::pack::format_pack_update_outcome("up-to-date", "0.14.40", Some("0.14.40"));
        let out = format!("[pack-update] 이미 최신 — 반영 0 (remote 0.14.40 ≤ 디스크). no-op.\r\n{line}\r\n");
        let t = parse_pack_update_outcome(&out).expect("토큰");
        assert_eq!(
            t,
            PackUpdateOutcomeToken {
                gate: "up-to-date".into(),
                remote: "0.14.40".into(),
                disk: "0.14.40".into(),
                disk_parse_ok: true
            }
        );
        assert!(uptodate_confirmed(&t), "disk == remote · parse ok → 이미 적용됨");
        // 디스크가 원격보다 앞섬(무중단으로 먼저 전진) → 이미 적용됨.
        let ahead = cys::pack::format_pack_update_outcome("up-to-date", "0.14.40", Some("0.14.41"));
        assert!(uptodate_confirmed(&parse_pack_update_outcome(&ahead).unwrap()));
        // 디스크 판독 실패 → CLI 는 UpToDate 지만 '이미 적용됨' 금지(반박 D3).
        for disk in [None, Some("garbage"), Some("")] {
            let l = cys::pack::format_pack_update_outcome("up-to-date", "0.14.40", disk);
            let t = parse_pack_update_outcome(&l).expect("토큰");
            assert!(!uptodate_confirmed(&t), "{disk:?} → 거짓 안심");
        }
        // 원격 해석 불가(garbage) → '이미 적용됨' 금지.
        let g = cys::pack::format_pack_update_outcome("up-to-date", "garbage", Some("0.14.40"));
        assert!(!uptodate_confirmed(&parse_pack_update_outcome(&g).unwrap()));
        // 토큰 부재(구 사이드카)·반영 경로의 RESULT 토큰만 있음 → None = 종전 pack-updated 경로.
        assert_eq!(parse_pack_update_outcome("[pack-update] 팩 2.0.0 반영 완료\n"), None);
        assert_eq!(
            parse_pack_update_outcome("PACK_UPDATE_RESULT pack_version=2.0.0 injected=1 skipped=0 deferred=0 failed=0"),
            None
        );
        assert_eq!(parse_pack_update_outcome("PACK_UPDATE_OUTCOMEX gate=up-to-date"), None);
        assert_eq!(parse_pack_update_outcome("PACK_UPDATE_OUTCOME remote=1.0.0"), None, "gate 없음 = 형식 불명");
    }

    #[test]
    fn u9_pack_check_json_status_contract() {
        // UI(updatestate.ts packFromBackend)가 읽는 status 문자열 — 여기서 바뀌면 UI 는 '응답 형식 불명'이 된다.
        let url = "https://example.invalid/pack-manifest.json";
        let cases = [
            (PackCheck::Available { version: "2".into(), disk: "1".into(), min_binary: "".into() }, "available"),
            (PackCheck::None { version: "1".into(), disk: "1".into() }, "none"),
            (PackCheck::BinaryTooOld { version: "2".into(), disk: "1".into(), min_binary: "9".into() }, "binary-too-old"),
            (PackCheck::ChannelRefused { version: "2".into(), disk: "1".into() }, "channel-refused"),
            (PackCheck::ManifestUnreadable { detail: "x".into() }, "manifest-unreadable"),
            (
                PackCheck::DiskUnknown { reason: "pack-version-missing", detail: "".into(), version: "1".into() },
                "disk-unknown",
            ),
        ];
        for (c, st) in cases {
            let v = c.to_json(url);
            assert_eq!(v["status"], st, "{c:?}");
            assert_eq!(v["manifest_url"], url);
        }
        // UI 파서가 기대하는 핵심 필드.
        let a = PackCheck::Available { version: "2".into(), disk: "1".into(), min_binary: "0.1".into() }.to_json(url);
        assert_eq!(a["pack_version"], "2");
        assert_eq!(a["disk_version"], "1");
        assert_eq!(a["binary_too_old"], false);
        let d = PackCheck::DiskUnknown { reason: "pack-state-corrupt", detail: "d".into(), version: "1".into() }
            .to_json(url);
        assert_eq!(d["reason"], "pack-state-corrupt");
        // 진단 문구 상한(원격 HTML 이 창에 쏟아지지 않게) — 한글 char 경계 안전.
        let long = "가".repeat(500);
        let clipped = clip_detail(&long, 160);
        assert_eq!(clipped.chars().count(), 161);
        assert!(clipped.ends_with('…'));
    }

    // 회귀: windows 업데이트 핸드오프가 데몬을 taskkill /F로 하드킬하면 cysd의
    // shutdown_cleanup이 실행되지 않아 scoped 자식(cys CLI의 자식)이 영구 고아로
    // 남는다. 그 누수를 막으려면 데몬이 살아있을 때 UI가 ledger.list에서 scoped pid를
    // 정확히 추려 ledger.kill로 회수해야 한다 — 그 선별 로직을 고정한다.
    #[test]
    fn scoped_pids_from_ledger_list_picks_only_scoped_pids() {
        let resp = json!({
            "entries": [
                {"pid": 100, "scoped": true},
                {"pid": 200, "scoped": false}, // 비-scoped → 데몬이 생명주기 보장 안 함, 회수 제외
                {"pid": 300, "scoped": true},
            ]
        });
        let mut pids = scoped_pids_from_ledger_list(&resp);
        pids.sort_unstable();
        assert_eq!(
            pids,
            vec![100, 300],
            "scoped 항목만 회수 대상이어야 하고 비-scoped는 제외돼야 한다"
        );
    }

    // scoped 플래그가 없으면(기본값 누락) 보수적으로 회수 대상에서 빼 외부 프로세스
    // 오인 킬을 막는다. entries가 비었거나 누락돼도 패닉 없이 빈 목록을 돌려준다.
    #[test]
    fn scoped_pids_from_ledger_list_empty_and_missing_fields_are_safe() {
        assert!(scoped_pids_from_ledger_list(&json!({"entries": []})).is_empty());
        assert!(scoped_pids_from_ledger_list(&json!({})).is_empty());
        // scoped 키 누락 = false 취급, pid 누락 항목은 건너뛴다
        let resp = json!({"entries": [{"pid": 100}, {"scoped": true}]});
        assert!(scoped_pids_from_ledger_list(&resp).is_empty());
    }

    // 적대검증 R-1 회귀: org_fleet fan-out은 풀 비경유 rpc_oneshot을 쓴다. (a) 정상 소켓은 응답을
    // 파싱해 반환하고, (b) 무응답(hung) 소켓은 timeout으로 깨끗이 Err를 준다 — 일회성 연결이라
    // 취소가 공유 풀(conn_cell)을 오염시키지 않는다(같은 부서 send_key/org_status 응답 귀속 보호).
    #[cfg(unix)]
    #[test]
    fn rpc_oneshot_parses_response_and_times_out_on_hung_socket() {
        use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _};
        use tokio::net::UnixListener;
        let dir = std::env::temp_dir().join(format!("cys-rpc-oneshot-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let ok_sock = dir.join("ok.sock");
        let hang_sock = dir.join("hang.sock");
        let _ = std::fs::remove_file(&ok_sock);
        let _ = std::fs::remove_file(&hang_sock);

        tauri::async_runtime::block_on(async {
            // (a) 응답 소켓 — 요청 1줄 소비 후 valid 프레임 반환
            let ok = UnixListener::bind(&ok_sock).unwrap();
            tauri::async_runtime::spawn(async move {
                if let Ok((mut s, _)) = ok.accept().await {
                    let (r, mut w) = s.split();
                    let mut br = BufReader::new(r);
                    let mut l = String::new();
                    let _ = br.read_line(&mut l).await;
                    let _ = w.write_all(b"{\"ok\":true,\"result\":{\"surfaces\":[]}}\n").await;
                    let _ = w.flush().await;
                    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                }
            });
            // (b) hung 소켓 — accept만 하고 응답 없이 hold
            let hang = UnixListener::bind(&hang_sock).unwrap();
            tauri::async_runtime::spawn(async move {
                if let Ok((_s, _)) = hang.accept().await {
                    tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                }
            });
            tokio::time::sleep(std::time::Duration::from_millis(50)).await; // bind 안정화

            // (a) 정상 응답 파싱
            let ok_res = rpc_oneshot(&ok_sock, "org.status", json!({})).await;
            assert!(ok_res.is_ok(), "정상 소켓 응답을 파싱해야 한다: {ok_res:?}");
            assert!(ok_res.unwrap()["surfaces"].is_array());

            // (b) hung 소켓은 timeout으로 Err — 취소가 깨끗이 일어난다(풀 비경유)
            let hung = tokio::time::timeout(
                std::time::Duration::from_millis(300),
                rpc_oneshot(&hang_sock, "org.status", json!({})),
            )
            .await;
            assert!(hung.is_err(), "무응답 소켓은 timeout(Elapsed)이어야 한다");
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ───────── ★0.14.52 update repair A1 / A2 / C (design rev9 section 0) — rig daemons, never the live one ─────────

    /// The shape of a rig daemon. `Responsive` answers like cysd (`system.identify` result fields as in handlers.rs;
    /// `pid: None` leaves `daemon_pid` out; `live` = surfaces that block rotation in `surface.list`). `Hung` accepts and
    /// reads, never answers (the design's HUNG shape). `DeadAbsent` = no socket file; `DeadStale` = a socket file
    /// nobody listens on (connect refused).
    #[cfg(unix)]
    #[derive(Clone, Copy)]
    enum RigMode {
        Responsive { pid: Option<u64>, live: usize },
        Hung,
        DeadAbsent,
        DeadStale,
        /// ★C-LOUD-STICKY: a listener that never accepts, its backlog cut to 1 (`listen(fd, 1)` again; measured on Darwin
        /// 27.0.0 to take effect). The first connect lands in the backlog and gets no answer; a never-accepted connection
        /// keeps its slot after the client closes it (measured), so the next connects are refused: the "hung, then
        /// refused" sequence of a wedged accept loop, produced by the probes' own connections. Used by a macOS-only test.
        #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
        Wedged,
    }

    /// A rig daemon on its own temp socket. `accepts` counts connections it accepted; `client_closed` counts
    /// connections the client closed (EOF), which shows a timed-out probe dropped its private connection.
    #[cfg(unix)]
    struct RigDaemon {
        dir: std::path::PathBuf,
        sock: std::path::PathBuf,
        accepts: std::sync::Arc<std::sync::atomic::AtomicUsize>,
        client_closed: std::sync::Arc<std::sync::atomic::AtomicUsize>,
        _wedged: Option<std::os::unix::net::UnixListener>,
    }

    #[cfg(unix)]
    fn rig_dir(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("cys-ur-{}-{name}", std::process::id()))
    }

    #[cfg(unix)]
    impl RigDaemon {
        /// Call inside `tauri::async_runtime::block_on` (the listener needs the runtime).
        fn start(name: &str, mode: RigMode) -> RigDaemon {
            use std::sync::atomic::{AtomicUsize, Ordering};
            use std::sync::Arc;
            use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _};
            let dir = rig_dir(name);
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let sock = dir.join("d.sock");
            let accepts = Arc::new(AtomicUsize::new(0));
            let client_closed = Arc::new(AtomicUsize::new(0));
            let mut wedged = None;
            match mode {
                RigMode::DeadAbsent => {}
                RigMode::DeadStale => drop(std::os::unix::net::UnixListener::bind(&sock).unwrap()),
                RigMode::Wedged => {
                    use std::os::unix::io::AsRawFd as _;
                    let listener = std::os::unix::net::UnixListener::bind(&sock).unwrap();
                    assert_eq!(unsafe { libc::listen(listener.as_raw_fd(), 1) }, 0, "listen(fd, 1)");
                    wedged = Some(listener);
                }
                RigMode::Hung | RigMode::Responsive { .. } => {
                    let listener = tokio::net::UnixListener::bind(&sock).unwrap();
                    let (accepts, closed) = (accepts.clone(), client_closed.clone());
                    tauri::async_runtime::spawn(async move {
                        while let Ok((stream, _)) = listener.accept().await {
                            accepts.fetch_add(1, Ordering::SeqCst);
                            let closed = closed.clone();
                            tauri::async_runtime::spawn(async move {
                                let (r, mut w) = tokio::io::split(stream);
                                let mut reader = BufReader::new(r);
                                loop {
                                    let mut line = String::new();
                                    match reader.read_line(&mut line).await {
                                        Ok(0) | Err(_) => {
                                            closed.fetch_add(1, Ordering::SeqCst);
                                            return;
                                        }
                                        Ok(_) => {}
                                    }
                                    // Hung: read the request, never answer.
                                    let RigMode::Responsive { pid, live } = mode else { continue };
                                    let req: Value = serde_json::from_str(line.trim()).unwrap_or(Value::Null);
                                    let result = match req["method"].as_str() {
                                        Some("system.identify") => {
                                            let mut r = json!({"socket_path": "rig", "version": "0.0.0-rig", "started_at": 0,
                                                               "latest_seq": 0, "surface_count": live, "caller": req["params"]["caller"].clone()});
                                            if let Some(p) = pid {
                                                r["daemon_pid"] = json!(p);
                                            }
                                            r
                                        }
                                        Some("surface.list") => json!({"surfaces": (0..live)
                                            .map(|i| json!({"id": i + 1, "exited": false, "role": format!("worker-{i}")}))
                                            .collect::<Vec<_>>()}),
                                        _ => json!({}),
                                    };
                                    let mut out = serde_json::to_vec(&json!({"id": req["id"].clone(), "ok": true, "result": result})).unwrap();
                                    out.push(b'\n');
                                    if w.write_all(&out).await.is_err() {
                                        return;
                                    }
                                    let _ = w.flush().await;
                                }
                            });
                        }
                    });
                }
            }
            RigDaemon { dir, sock, accepts, client_closed, _wedged: wedged }
        }

        fn accepted(&self) -> usize {
            self.accepts.load(std::sync::atomic::Ordering::SeqCst)
        }
    }

    /// ★R2-15: a hung-shape specimen must FAIL, not hang, when the deadline under test is gone. Every await that a
    /// missing deadline would leave blocked runs under this 10 s watchdog (5x the 2 s deadline, 2.5x the 4 s budget).
    #[cfg(unix)]
    async fn must_end<T>(what: &str, f: impl std::future::Future<Output = T>) -> T {
        match tokio::time::timeout(std::time::Duration::from_secs(10), f).await {
            Ok(v) => v,
            Err(_) => panic!("{what} did not end within 10 s: the deadline it relies on is missing"),
        }
    }

    #[cfg(unix)]
    impl Drop for RigDaemon {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// ★C purpose test (design rev9 sections 0 and 4, three daemon shapes) for both probes. A2's `identify_within`
    /// answers a responsive rig at once, fails fast on both dead shapes, and gives up on a hung rig at the 2 s deadline.
    /// C-LOUD's `probe_readiness` says `Answers` / `Unreachable` (both dead shapes, fast) / `NotAnswering` (hung, at the
    /// 2 s deadline). Each timed-out probe closes its own private connection (the rig sees EOF) and the shared rpc pool
    /// never gets a cell for that socket.
    #[cfg(unix)]
    #[test]
    fn c_identify_probe_against_responsive_dead_and_hung_rigs() {
        use std::sync::atomic::Ordering;
        use std::time::{Duration, Instant};
        tauri::async_runtime::block_on(async {
            let ok = RigDaemon::start("c-ok", RigMode::Responsive { pid: Some(4242), live: 0 });
            let absent = RigDaemon::start("c-absent", RigMode::DeadAbsent);
            let stale = RigDaemon::start("c-stale", RigMode::DeadStale);
            let hung = RigDaemon::start("c-hung", RigMode::Hung);
            tokio::time::sleep(Duration::from_millis(50)).await;

            let t = Instant::now();
            let r = identify_within(&ok.sock, DAEMON_ANSWER_DEADLINE).await;
            assert_eq!(r.as_ref().map(|v| v["daemon_pid"].as_u64()), Ok(Some(4242)), "responsive rig: {r:?}");
            assert_eq!(probe_readiness(&ok.sock, DAEMON_ANSWER_DEADLINE).await, Readiness::Answers, "responsive rig must count as ready");
            assert!(t.elapsed() < Duration::from_millis(1900), "responsive took {:?}", t.elapsed());

            for d in [&absent, &stale] {
                let t = Instant::now();
                assert_eq!(identify_within(&d.sock, DAEMON_ANSWER_DEADLINE).await, Err(IdentifyMiss::Failed));
                assert_eq!(probe_readiness(&d.sock, DAEMON_ANSWER_DEADLINE).await, Readiness::Unreachable, "a dead rig is unreachable");
                assert!(t.elapsed() < Duration::from_millis(1900), "dead rig {} took {:?}", d.sock.display(), t.elapsed());
            }

            let t = Instant::now();
            assert_eq!(must_end("identify on a hung rig", identify_within(&hung.sock, DAEMON_ANSWER_DEADLINE)).await, Err(IdentifyMiss::TimedOut));
            let took = t.elapsed();
            assert!(
                took >= Duration::from_millis(1900) && took < Duration::from_millis(3000),
                "hung probe took {took:?}; the deadline is 2 s"
            );
            assert_eq!(hung.accepted(), 1, "the hung rig saw the probe connect");
            let t = Instant::now();
            while hung.client_closed.load(Ordering::SeqCst) < 1 && t.elapsed() < Duration::from_millis(1900) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            assert_eq!(hung.client_closed.load(Ordering::SeqCst), 1, "the timed-out probe left its connection open");

            let t = Instant::now();
            let r = must_end("probe_readiness on a hung rig", probe_readiness(&hung.sock, DAEMON_ANSWER_DEADLINE)).await;
            let took = t.elapsed();
            assert_eq!(r, Readiness::NotAnswering("확인 요청(system.identify)에 답이 없음".into()), "a hung rig accepts and does not answer");
            assert!(took >= Duration::from_millis(1900) && took < Duration::from_millis(3000), "hung readiness probe took {took:?}");
            assert_eq!(hung.accepted(), 2, "the readiness probe connected once");
            let t = Instant::now();
            while hung.client_closed.load(Ordering::SeqCst) < 2 && t.elapsed() < Duration::from_millis(1900) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            assert_eq!(hung.client_closed.load(Ordering::SeqCst), 2, "the timed-out readiness probe left its connection open");
            let pooled = RPC_POOL.get().map(|p| p.lock().unwrap().contains_key(&hung.sock)).unwrap_or(false);
            assert!(!pooled, "the probes must not use the shared rpc pool");
        });
    }

    /// ★C rows 4 and 5: `wait_for_readiness` keeps the removed `wait_for_connect` budget (`attempts` x 100 ms) on every
    /// shape and returns what the last try saw: responsive `Answers` at once, a daemon that binds late is still found,
    /// dead ends `Unreachable` and hung ends `NotAnswering` inside the budget (hung at the production row-4 value 40 =
    /// 4 s: one 2 s try, then one try on the time left).
    #[cfg(unix)]
    #[test]
    fn c_wait_for_readiness_keeps_the_old_budget_on_every_daemon_shape() {
        use std::time::{Duration, Instant};
        tauri::async_runtime::block_on(async {
            let ok = RigDaemon::start("w-ok", RigMode::Responsive { pid: Some(7), live: 0 });
            let absent = RigDaemon::start("w-absent", RigMode::DeadAbsent);
            let hung = RigDaemon::start("w-hung", RigMode::Hung);
            tokio::time::sleep(Duration::from_millis(50)).await;

            let t = Instant::now();
            assert_eq!(wait_for_readiness(&ok.sock, 40).await, Readiness::Answers);
            assert!(t.elapsed() < Duration::from_millis(1900), "responsive took {:?}", t.elapsed());

            let t = Instant::now();
            assert_eq!(wait_for_readiness(&absent.sock, 10).await, Readiness::Unreachable);
            let took = t.elapsed();
            assert!(took >= Duration::from_millis(950) && took < Duration::from_millis(2000), "dead, budget 1 s: {took:?}");

            let t = Instant::now();
            let r = must_end("wait_for_readiness on a hung rig", wait_for_readiness(&hung.sock, 40)).await;
            assert_eq!(r, Readiness::NotAnswering("확인 요청(system.identify)에 답이 없음".into()), "hung");
            let took = t.elapsed();
            assert!(took >= Duration::from_millis(3900) && took < Duration::from_millis(5000), "hung, budget 4 s: {took:?}");

            // A daemon that binds 300 ms after the wait starts (the post-spawn case of row 4).
            let late_sock = rig_dir("w-late").join("d.sock");
            let _ = std::fs::remove_dir_all(rig_dir("w-late"));
            let late = tauri::async_runtime::spawn(async {
                tokio::time::sleep(Duration::from_millis(300)).await;
                RigDaemon::start("w-late", RigMode::Responsive { pid: Some(8), live: 0 })
            });
            let t = Instant::now();
            assert_eq!(wait_for_readiness(&late_sock, 20).await, Readiness::Answers, "a daemon that binds late inside the budget is found");
            assert!(t.elapsed() >= Duration::from_millis(300));
            let _late = late.await.unwrap();
        });
    }

    /// ★C-LOUD test spawner: counts its calls and, when `brings` is Some, brings a rig up on the socket path of rig `name`
    /// (the stand-in for the cysd a real spawn starts; kept alive here). It starts no process.
    #[cfg(unix)]
    #[derive(Default)]
    struct SpawnLog {
        calls: std::sync::atomic::AtomicUsize,
        rigs: std::sync::Mutex<Vec<RigDaemon>>,
    }

    #[cfg(unix)]
    impl SpawnLog {
        fn spawner<'a>(&'a self, name: &'a str, brings: Option<RigMode>) -> impl FnOnce() -> Result<(), String> + 'a {
            move || {
                self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                if let Some(mode) = brings {
                    self.rigs.lock().unwrap().push(RigDaemon::start(name, mode));
                }
                Ok(())
            }
        }

        fn calls(&self) -> usize {
            self.calls.load(std::sync::atomic::Ordering::SeqCst)
        }
    }

    /// ★C-LOUD "no signal" specimen: a real process whose pid is written where cysd keeps its own (`<socket>.lock`, the
    /// file A2 reads), so a stop or signal aimed at the lock-file pid by the path under test would end it early. It ends by
    /// itself after `secs`; `assert_ended_by_itself` then checks exit status 0 and no signal. Nothing here stops a process.
    #[cfg(unix)]
    fn lock_holder(rig: &RigDaemon, secs: u32) -> std::process::Child {
        let child = std::process::Command::new("sleep").arg(secs.to_string()).spawn().expect("start sleep");
        std::fs::write(rig.sock.with_extension("lock"), child.id().to_string()).unwrap();
        child
    }

    #[cfg(unix)]
    fn assert_ended_by_itself(mut child: std::process::Child, what: &str) {
        use std::os::unix::process::ExitStatusExt as _;
        let status = child.wait().expect("wait for the lock-file holder");
        assert!(
            status.success() && status.signal().is_none(),
            "{what}: the lock-file holder was stopped or signalled: {status:?}"
        );
    }

    /// ★C-LOUD purpose test (CEO ruling 2026-10-19 option B; rows 3 and 4), `ensure_daemon_on` with a counting spawner and
    /// a counting reset check (never the live ones): responsive -> Ok, nothing asked. HUNG -> the specific not-answering
    /// error at the 2 s probe, the spawner NEVER called, the reset check not reached, and the lock-file holder ends by
    /// itself (no signal). Dead (absent / stale socket file) -> the base spawn path: one spawner call, then Ok when the
    /// stand-in daemon answers, or the base "did not come up within 4s" when nothing comes up. Dead + reset in progress
    /// -> the base refusal, no spawn. Dead + the stand-in accepts but does not answer -> the row-4 not-answering error.
    #[cfg(unix)]
    #[test]
    fn c_loud_ensure_daemon_spawns_only_when_connect_fails() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::time::{Duration, Instant};
        let holder = tauri::async_runtime::block_on(async {
            let ok = RigDaemon::start("e-ok", RigMode::Responsive { pid: Some(1), live: 0 });
            let hung = RigDaemon::start("e-hung", RigMode::Hung);
            let _absent = RigDaemon::start("e-absent", RigMode::DeadAbsent);
            let _stale = RigDaemon::start("e-stale", RigMode::DeadStale);
            let reset = RigDaemon::start("e-reset", RigMode::DeadAbsent);
            let _spawned_hung = RigDaemon::start("e-spawned-hung", RigMode::DeadAbsent);
            tokio::time::sleep(Duration::from_millis(50)).await;
            let holder = lock_holder(&hung, 4);
            let hung_responsive = RigMode::Responsive { pid: Some(9), live: 0 };

            let (log, resets) = (SpawnLog::default(), AtomicUsize::new(0));
            let r = ensure_daemon_on(&ok.sock, || resets.fetch_add(1, Ordering::SeqCst) > usize::MAX, log.spawner("e-ok", None)).await;
            assert_eq!((r, log.calls(), resets.load(Ordering::SeqCst)), (Ok(()), 0, 0), "responsive");

            let cell = |name: &'static str, brings: Option<RigMode>, reset_now: bool| async move {
                let (log, resets) = (SpawnLog::default(), AtomicUsize::new(0));
                let t = Instant::now();
                let r = must_end(
                    name,
                    ensure_daemon_on(
                        &rig_dir(name).join("d.sock"),
                        || {
                            resets.fetch_add(1, Ordering::SeqCst);
                            reset_now
                        },
                        log.spawner(name, brings),
                    ),
                )
                .await;
                let took = t.elapsed();
                let rigs = std::mem::take(&mut *log.rigs.lock().unwrap());
                (r, log.calls(), resets.load(Ordering::SeqCst), took, rigs)
            };
            let (h, a, st, rs, sh) = tokio::join!(
                cell("e-hung", Some(hung_responsive), false),
                cell("e-absent", Some(RigMode::Responsive { pid: Some(2), live: 0 }), false),
                cell("e-stale", None, false),
                cell("e-reset", Some(RigMode::Responsive { pid: Some(3), live: 0 }), true),
                cell("e-spawned-hung", Some(RigMode::Hung), false),
            );

            assert_eq!(
                h.0,
                Err("cysd 가 연결은 받지만 응답하지 않습니다 (확인 요청(system.identify)에 답이 없음, 확인 시간 2초) — 새 cysd 를 띄우지 않았고, 떠 있는 cysd 를 멈추지도 않았습니다".to_string()),
                "hung: the specific not-answering error, exactly as the user reads it"
            );
            assert_eq!((h.1, h.2), (0, 0), "hung: the spawner must never be called (and the reset check is not reached)");
            assert!(h.3 >= Duration::from_millis(1900) && h.3 < Duration::from_millis(3000), "hung took {:?}", h.3);
            assert_eq!(hung.accepted(), 1, "hung: one probe connection, no second daemon in front of it");

            assert_eq!((a.0.clone(), a.1, a.2), (Ok(()), 1, 1), "dead (absent): the base spawn path, then the stand-in answers");
            assert!(a.3 < Duration::from_millis(1900), "dead (absent) took {:?}", a.3);
            assert_eq!((st.0.clone(), st.1, st.2), (Err("cysd did not come up within 4s".to_string()), 1, 1), "dead (stale): base");
            assert!(st.3 >= Duration::from_millis(3900) && st.3 < Duration::from_millis(5000), "dead (stale) took {:?}", st.3);
            assert_eq!(
                (rs.0.clone(), rs.1, rs.2),
                (Err("완전 초기화가 진행 중 — 데몬 기동을 보류한다(완료 후 앱을 다시 실행하라)".to_string()), 0, 1),
                "dead + reset in progress: the base refusal, no spawn"
            );
            assert_eq!(reset.accepted(), 0);
            assert_eq!(
                sh.0,
                Err("cysd 가 연결은 받지만 응답하지 않습니다 (확인 요청(system.identify)에 답이 없음, 확인 시간 4초) — cysd 를 띄운 뒤에도 답이 없었습니다".to_string()),
                "dead, then the spawned stand-in accepts and does not answer: row 4 says so"
            );
            assert_eq!(sh.1, 1, "row 4: exactly the one spawn of the dead path");
            holder
        });
        assert_ended_by_itself(holder, "hung rig");
    }

    /// ★C-LOUD purpose test of the boot's first daemon step (option ii, head 2026-10-19; rows 5 and 3), with a counting
    /// spawner and an emit collector standing in for `handle.emit("daemon-error", ..)`: HUNG (launchd-owned or not) ->
    /// exactly one daemon-error, the specific not-answering text, then `Ok` (the boot goes on to daemon-ready as base did),
    /// the spawner never called, and the lock-file holder ends by itself (no signal). Dead -> the base path: launchd-owned
    /// falls back to a spawn after 5 s (Ok when the stand-in answers); not launchd-owned and nothing comes up -> the base
    /// `Err`, which the retry loop takes, with nothing emitted here. Responsive -> Ok, nothing emitted or spawned.
    #[cfg(unix)]
    #[test]
    fn c_loud_boot_first_step_announces_and_proceeds_on_hung_and_spawns_only_on_dead() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::time::{Duration, Instant};
        let holders = tauri::async_runtime::block_on(async {
            let _ok = RigDaemon::start("b-ok", RigMode::Responsive { pid: Some(1), live: 0 });
            let hung_l = RigDaemon::start("b-hung-l", RigMode::Hung);
            let hung_n = RigDaemon::start("b-hung-n", RigMode::Hung);
            let _absent_l = RigDaemon::start("b-absent-l", RigMode::DeadAbsent);
            let _stale_n = RigDaemon::start("b-stale-n", RigMode::DeadStale);
            tokio::time::sleep(Duration::from_millis(50)).await;
            let holders = vec![lock_holder(&hung_l, 7), lock_holder(&hung_n, 4)];

            let cell = |name: &'static str, launchd: bool, brings: Option<RigMode>| async move {
                let (log, resets) = (SpawnLog::default(), AtomicUsize::new(0));
                let emitted = std::sync::Mutex::new(Vec::<String>::new());
                let t = Instant::now();
                let r = must_end(
                    name,
                    boot_first_daemon_step(
                        &rig_dir(name).join("d.sock"),
                        launchd,
                        || resets.fetch_add(1, Ordering::SeqCst) > usize::MAX,
                        log.spawner(name, brings),
                        |m| emitted.lock().unwrap().push(m),
                    ),
                )
                .await;
                let took = t.elapsed();
                let rigs = std::mem::take(&mut *log.rigs.lock().unwrap());
                (r, log.calls(), emitted.into_inner().unwrap(), took, rigs)
            };
            let responsive = Some(RigMode::Responsive { pid: Some(5), live: 0 });
            let (ok_l, ok_n, hl, hn, al, sn) = tokio::join!(
                cell("b-ok", true, responsive),
                cell("b-ok", false, responsive),
                cell("b-hung-l", true, responsive),
                cell("b-hung-n", false, responsive),
                cell("b-absent-l", true, responsive),
                cell("b-stale-n", false, None),
            );

            for (what, c) in [("responsive, launchd", &ok_l), ("responsive", &ok_n)] {
                assert_eq!((c.0.clone(), c.1, c.2.len()), (Ok(()), 0, 0), "{what}");
                assert!(c.3 < Duration::from_millis(1900), "{what} took {:?}", c.3);
            }

            assert_eq!(hl.0, Ok(()), "hung, launchd-owned: the boot goes on (daemon-ready next), not the retry loop");
            assert_eq!(hl.1, 0, "hung, launchd-owned: no sibling spawn");
            assert_eq!(hl.2.len(), 1, "hung, launchd-owned: exactly one daemon-error: {:?}", hl.2);
            assert_eq!(hl.2[0], "cysd 가 연결은 받지만 응답하지 않습니다 (확인 요청(system.identify)에 답이 없음, 확인 시간 5초) — 새 cysd 를 띄우지 않았고, 떠 있는 cysd 를 멈추지도 않았습니다", "hung, launchd-owned: the whole 5 s wait, not the last slice");
            assert!(hl.3 >= Duration::from_millis(4900) && hl.3 < Duration::from_millis(6500), "hung, launchd took {:?}", hl.3);

            assert_eq!((hn.0.clone(), hn.1), (Ok(()), 0), "hung, not launchd-owned: goes on, no spawn");
            assert_eq!(
                hn.2,
                vec!["cysd 가 연결은 받지만 응답하지 않습니다 (확인 요청(system.identify)에 답이 없음, 확인 시간 2초) — 새 cysd 를 띄우지 않았고, 떠 있는 cysd 를 멈추지도 않았습니다".to_string()],
                "hung, not launchd-owned: exactly one daemon-error with the specific text"
            );
            assert!(hn.3 >= Duration::from_millis(1900) && hn.3 < Duration::from_millis(3000), "hung took {:?}", hn.3);
            assert_eq!((hung_l.accepted() >= 2, hung_n.accepted()), (true, 1), "probes only; no second daemon in front");

            assert_eq!((al.0.clone(), al.1, al.2.len()), (Ok(()), 1, 0), "dead, launchd-owned: the base sibling-spawn fallback");
            assert!(al.3 >= Duration::from_millis(4900) && al.3 < Duration::from_millis(6500), "dead, launchd took {:?}", al.3);
            assert_eq!(
                (sn.0.clone(), sn.1, sn.2.len()),
                (Err("cysd did not come up within 4s".to_string()), 1, 0),
                "dead, nothing comes up: the base Err for the retry loop, nothing emitted"
            );
            holders
        });
        for (h, what) in holders.into_iter().zip(["hung, launchd-owned", "hung"]) {
            assert_ended_by_itself(h, what);
        }
    }

    /// ★C-LOUD-STICKY (codex early warning on e18372bb, head 2026-10-19): a wedged accept loop is first "accepts but does
    /// not answer" and then, once its backlog holds the probe's own unaccepted connection, "connect refused". Once a
    /// decision has seen accept-but-no-answer it must keep it: no downgrade to Unreachable, so no spawn. On the `Wedged`
    /// rig: (0) the rig really gives that sequence; (1) row 5: the launchd-owned boot step never spawns, announces once,
    /// goes on, does not reach the reset check, and the lock-file holder is not signalled; (2) row 4: a dead daemon is
    /// spawned once, and when the stand-in is wedged the wait reports not-answering (spawned) instead of "did not come
    /// up" (which would send the boot into the retry loop and its spawns); (3) `wait_for_readiness` itself keeps it.
    /// macOS only: the rig's "refused after the first connect" rests on Darwin backlog behaviour, measured on Darwin
    /// 27.0.0; the same sequence on Linux was not measured, and the full cys-app suite runs in CI on macOS only
    /// (ci-branch.yml). The fix itself is checked
    /// on every platform by the source pin (`c_probe_and_a2_never_stop_a_process_source_pin`, the kept-evidence arm).
    #[cfg(target_os = "macos")]
    #[test]
    fn c_loud_mixed_state_hung_then_refused_never_downgrades_to_spawn() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::time::{Duration, Instant};
        let holder = tauri::async_runtime::block_on(async {
            // (0) the rig: the first connect is taken into the backlog and not answered, the next one is refused.
            let probe_rig = RigDaemon::start("m-rig", RigMode::Wedged);
            let first = must_end("first probe on a wedged rig", probe_readiness(&probe_rig.sock, DAEMON_ANSWER_DEADLINE)).await;
            assert!(matches!(first, Readiness::NotAnswering(_)), "rig: the first connect is accepted and not answered: {first:?}");
            let second = must_end("second probe on a wedged rig", probe_readiness(&probe_rig.sock, DAEMON_ANSWER_DEADLINE)).await;
            assert_eq!(second, Readiness::Unreachable, "rig: the next connect is refused (the first one still holds the slot)");

            // (1) row 5 on a wedged launchd-owned daemon.
            let boot_rig = RigDaemon::start("m-boot", RigMode::Wedged);
            let holder = lock_holder(&boot_rig, 8);
            let (log, resets) = (SpawnLog::default(), AtomicUsize::new(0));
            let emitted = std::sync::Mutex::new(Vec::<String>::new());
            let r = must_end(
                "boot step on a wedged rig",
                boot_first_daemon_step(
                    &boot_rig.sock,
                    true,
                    || resets.fetch_add(1, Ordering::SeqCst) > usize::MAX,
                    log.spawner("m-boot", None),
                    |m| emitted.lock().unwrap().push(m),
                ),
            )
            .await;
            let emitted = emitted.into_inner().unwrap();
            assert_eq!(log.calls(), 0, "mixed state (row 5): the spawner must never be called");
            assert_eq!(resets.load(Ordering::SeqCst), 0, "mixed state (row 5): the spawn path (reset check) is not reached");
            assert_eq!(r, Ok(()), "mixed state (row 5): the boot goes on");
            assert_eq!(emitted.len(), 1, "mixed state (row 5): exactly one daemon-error: {emitted:?}");
            assert_eq!(emitted[0], "cysd 가 연결은 받지만 응답하지 않습니다 (확인 요청(system.identify)에 답이 없음, 확인 시간 5초) — 새 cysd 를 띄우지 않았고, 떠 있는 cysd 를 멈추지도 않았습니다", "mixed state (row 5): the whole 5 s wait");

            // (2) row 4: dead first, then the spawned stand-in is wedged.
            let _dead = RigDaemon::start("m-row4", RigMode::DeadAbsent);
            let log4 = SpawnLog::default();
            let r4 = must_end(
                "row 4 on a wedged stand-in",
                ensure_daemon_on(&rig_dir("m-row4").join("d.sock"), || false, log4.spawner("m-row4", Some(RigMode::Wedged))),
            )
            .await;
            let _stand_in = std::mem::take(&mut *log4.rigs.lock().unwrap());
            assert_eq!(log4.calls(), 1, "row 4: only the dead path's one spawn");
            assert_eq!(
                r4,
                Err("cysd 가 연결은 받지만 응답하지 않습니다 (확인 요청(system.identify)에 답이 없음, 확인 시간 4초) — cysd 를 띄운 뒤에도 답이 없었습니다".to_string()),
                "row 4 keeps not-answering, not 'did not come up' (that would send the boot into the retry loop)"
            );

            // (3) the wait itself keeps what it saw, inside the same budget.
            let wait_rig = RigDaemon::start("m-wait", RigMode::Wedged);
            let t = Instant::now();
            let r = must_end("wait_for_readiness on a wedged rig", wait_for_readiness(&wait_rig.sock, 50)).await;
            let took = t.elapsed();
            assert_eq!(r, Readiness::NotAnswering("확인 요청(system.identify)에 답이 없음".into()), "never downgraded");
            assert!(took >= Duration::from_millis(4900) && took < Duration::from_millis(6500), "the budget is kept: {took:?}");
            holder
        });
        assert_ended_by_itself(holder, "wedged rig");
    }

    /// ★A1 purpose test: with force true the guard asks nothing, so no connection reaches any rig and a hung daemon cannot
    /// block it. With force false it is the base guard on every shape, including the base's block on a hung daemon
    /// (UNCHANGED-BLOCKS: bounding it would change the force:false contract; not approved, head 2026-10-19).
    /// The counter is `dept_live_session_count` on the rig socket: the same rule as `live_session_count` (which is
    /// pinned to the default socket), so a rig, never the live daemon, answers.
    #[cfg(unix)]
    #[test]
    fn a1_session_guard_force_true_asks_nothing_and_force_false_is_the_base_guard() {
        use std::time::{Duration, Instant};
        tauri::async_runtime::block_on(async {
            let busy = RigDaemon::start("a1-busy", RigMode::Responsive { pid: Some(11), live: 2 });
            let idle = RigDaemon::start("a1-idle", RigMode::Responsive { pid: Some(12), live: 0 });
            let absent = RigDaemon::start("a1-absent", RigMode::DeadAbsent);
            let hung = RigDaemon::start("a1-hung", RigMode::Hung);
            tokio::time::sleep(Duration::from_millis(50)).await;

            for rig in [&busy, &idle, &absent, &hung] {
                let t = Instant::now();
                assert_eq!(must_end("force=true guard", update_session_guard(true, || dept_live_session_count(&rig.sock))).await, Ok(()));
                assert!(t.elapsed() < Duration::from_millis(1900), "force=true took {:?}", t.elapsed());
                assert_eq!(rig.accepted(), 0, "force=true must not ask the daemon at all ({})", rig.sock.display());
            }

            assert_eq!(
                update_session_guard(false, || dept_live_session_count(&busy.sock)).await,
                Err("live_sessions:2".to_string())
            );
            assert_eq!(update_session_guard(false, || dept_live_session_count(&idle.sock)).await, Ok(()));
            assert_eq!(
                update_session_guard(false, || dept_live_session_count(&absent.sock)).await,
                Ok(()),
                "base: a failed count folds to 0"
            );
            let blocked = tokio::time::timeout(
                Duration::from_secs(3),
                update_session_guard(false, || dept_live_session_count(&hung.sock)),
            )
            .await;
            assert!(blocked.is_err(), "force=false on a hung daemon still blocks, as in the base: {blocked:?}");
            assert_eq!(hung.accepted(), 1);
        });
    }

    /// ★A2 purpose test: the stop plan names a pid only when identify answered with one; a dead daemon is skipped at
    /// once (as in the base); a hung daemon is skipped at the 2 s deadline with the lock-file pid recorded for the log
    /// and nothing else. `lock_file_pid` reads `<socket>.lock` (cysd: socket_path.with_extension("lock")).
    #[cfg(unix)]
    #[test]
    fn a2_plan_daemon_stop_against_responsive_dead_and_hung_rigs() {
        use std::time::{Duration, Instant};
        tauri::async_runtime::block_on(async {
            let ok = RigDaemon::start("a2-ok", RigMode::Responsive { pid: Some(4242), live: 0 });
            let nopid = RigDaemon::start("a2-nopid", RigMode::Responsive { pid: None, live: 0 });
            let absent = RigDaemon::start("a2-absent", RigMode::DeadAbsent);
            let stale = RigDaemon::start("a2-stale", RigMode::DeadStale);
            let hung = RigDaemon::start("a2-hung", RigMode::Hung);
            let hung_nolock = RigDaemon::start("a2-hung-nolock", RigMode::Hung);
            for d in [&absent, &stale, &hung] {
                std::fs::write(d.sock.with_extension("lock"), "777").unwrap();
            }
            tokio::time::sleep(Duration::from_millis(50)).await;

            let t = Instant::now();
            assert_eq!(plan_daemon_stop(&ok.sock).await, DaemonStopPlan::Stop(4242));
            assert_eq!(plan_daemon_stop(&nopid.sock).await, DaemonStopPlan::Skip { timed_out: false, lock_pid: None });
            for d in [&absent, &stale] {
                assert_eq!(
                    plan_daemon_stop(&d.sock).await,
                    DaemonStopPlan::Skip { timed_out: false, lock_pid: None },
                    "dead: skip, nothing recorded (base: nothing happened)"
                );
            }
            assert!(t.elapsed() < Duration::from_millis(1900), "answered and dead plans took {:?}", t.elapsed());

            let t = Instant::now();
            assert_eq!(
                must_end("plan on a hung rig", plan_daemon_stop(&hung.sock)).await,
                DaemonStopPlan::Skip { timed_out: true, lock_pid: Some(777) }
            );
            let took = t.elapsed();
            assert!(took >= Duration::from_millis(1900) && took < Duration::from_millis(3000), "hung plan took {took:?}");
            assert_eq!(
                must_end("plan on a hung rig", plan_daemon_stop(&hung_nolock.sock)).await,
                DaemonStopPlan::Skip { timed_out: true, lock_pid: None }
            );

            // The lock-file reader: decimal pid with whitespace; 0, garbage, empty and absent are None.
            let lock = hung_nolock.sock.with_extension("lock");
            for (content, want) in [(" 123 \n", Some(123)), ("0", None), ("abc", None), ("", None), ("-5", None)] {
                std::fs::write(&lock, content).unwrap();
                assert_eq!(lock_file_pid(&hung_nolock.sock), want, "lock content {content:?}");
            }
            std::fs::remove_file(&lock).unwrap();
            assert_eq!(lock_file_pid(&hung_nolock.sock), None);
        });
    }

    /// ★Purpose test (design rev9 section 4: "a later binary update must still download, verify and install, with a
    /// responsive, a dead and a hung daemon") for the daemon-touching steps of `install_update` in their production
    /// order on Mac/Linux: the session guard, then the stop plan. drain is a sidecar with its own 12 s hard watchdog
    /// (cys.rs `Command::Drain`); download and install touch no daemon. force=true is what both UI callers pass;
    /// force=false is run on the shapes where the base did not block (the hung force=false cell is the A1 test's
    /// UNCHANGED-BLOCKS). Base on a hung daemon: blocked forever at the first rpc (force=true included).
    #[cfg(unix)]
    #[test]
    fn a1_a2_install_update_daemon_steps_end_on_every_daemon_shape() {
        use std::time::{Duration, Instant};
        tauri::async_runtime::block_on(async {
            for force in [true, false] {
                let tag = if force { "t" } else { "f" };
                let ok = RigDaemon::start(&format!("p-{tag}-ok"), RigMode::Responsive { pid: Some(31), live: 0 });
                let absent = RigDaemon::start(&format!("p-{tag}-absent"), RigMode::DeadAbsent);
                let hung = RigDaemon::start(&format!("p-{tag}-hung"), RigMode::Hung);
                tokio::time::sleep(Duration::from_millis(50)).await;
                let mut cells: Vec<(&RigDaemon, DaemonStopPlan, Duration)> = vec![
                    (&ok, DaemonStopPlan::Stop(31), Duration::from_millis(1900)),
                    (&absent, DaemonStopPlan::Skip { timed_out: false, lock_pid: None }, Duration::from_millis(1900)),
                ];
                if force {
                    cells.push((&hung, DaemonStopPlan::Skip { timed_out: true, lock_pid: None }, Duration::from_secs(3)));
                }
                for (rig, want, bound) in cells {
                    let t = Instant::now();
                    assert_eq!(must_end("session guard", update_session_guard(force, || dept_live_session_count(&rig.sock))).await, Ok(()));
                    assert_eq!(must_end("stop plan", plan_daemon_stop(&rig.sock)).await, want, "force={force} {}", rig.sock.display());
                    assert!(t.elapsed() < bound, "force={force} {}: {:?} >= {bound:?}", rig.sock.display(), t.elapsed());
                }
            }
        });
    }

    /// What a function can do to a process, counted in its production text (whole-line comments dropped): kill and
    /// signal words (case-insensitive), process launch and exit, raw OS calls, launchctl and osascript, every rpc / request
    /// form, and rpc method families that act on seats or the daemon. ★R1-1 (reflection 1): kill-words alone missed
    /// stops that carry none (`surface.close` / `surface.reap` close seats, `launchctl bootout` ends a daemon).
    fn capability_census(code: &str) -> Vec<(&'static str, usize)> {
        const KILL_WORDS: &[&str] =
            &["kill", "sigterm", "sigkill", "sigint", "sighup", "sigquit", "sigstop", "signal", "terminate", "raise("];
        const CAPS: &[&str] = &[
            "Command::new", ".spawn(", "process::exit", "libc::", "nix::", "launchctl", "osascript",
            "rpc_oneshot(", "rpc_on(", "rpc_once(", " rpc(", "rpc_full", "conn_cell", "request(", "request_on(",
            "request_on_timeout(", "\"surface.", "\"ledger.", "\"system.", "\"daemon.", "\"channel.",
        ];
        let low = code.to_lowercase();
        let mut out = vec![("killwords", KILL_WORDS.iter().map(|t| low.matches(t).count()).sum())];
        out.extend(CAPS.iter().map(|t| (*t, code.matches(t).count())).filter(|(_, n)| *n > 0));
        out
    }

    /// ★0.14.52 update repair, CEO ruling 5 absolute condition: neither the C probe nor A2 may stop or signal any process.
    /// Source pin over the production text (`wu_prod`; whole-line comments dropped by `wu_code`): (1) every function on
    /// the probe / A2 / update path has exactly its measured capability census (new functions: only the one
    /// `system.identify` call; existing ones: equal to base 4ed79fdd, e.g. `stop_running_daemon` keeps its 8 kill-words =
    /// the Unix SIGTERM of the answered pid + the Windows ledger.kill / taskkill block); (2) the Unix plan arm of
    /// `stop_running_daemon` holds no capability, a Skip plan maps to no pid, and the SIGTERM stays inside
    /// `if let Some(pid) = pid`; (3) the wiring is the design table's (rows 1-5) and A1's. A stop or signal re-added
    /// anywhere on these paths, by kill, by rpc or by launchctl, turns this red.
    #[test]
    fn c_probe_and_a2_never_stop_a_process_source_pin() {
        let expected: &[(&str, &[(&str, usize)])] = &[
            ("async fn identify_within(", &[("killwords", 0), ("rpc_oneshot(", 1), ("\"system.", 1)]),
            ("async fn probe_readiness(", &[("killwords", 0), ("rpc_once(", 1), ("\"system.", 1)]),
            ("async fn wait_for_readiness(", &[("killwords", 0)]),
            ("fn not_answering_error(", &[("killwords", 0)]),
            ("fn readiness_budget(", &[("killwords", 0)]),
            ("fn is_not_answering(", &[("killwords", 0)]),
            ("fn announce_not_answering(", &[("killwords", 0)]),
            ("async fn boot_first_daemon_step(", &[("killwords", 0)]),
            ("async fn ensure_daemon_on(", &[("killwords", 0)]),
            ("enum Readiness", &[("killwords", 0)]),
            ("async fn plan_daemon_stop(", &[("killwords", 0)]),
            ("fn lock_file_pid(", &[("killwords", 0)]),
            ("async fn update_session_guard<", &[("killwords", 0)]),
            ("enum DaemonStopPlan", &[("killwords", 0)]),
            ("enum IdentifyMiss", &[("killwords", 0)]),
            // Existing functions on the path: equal to base 4ed79fdd (measured with tools/capability_census.py).
            // C-LOUD moved the spawn half of ensure_daemon, unchanged, into spawn_bundled_cysd: the base census moved with it.
            ("async fn ensure_daemon(", &[("killwords", 0)]),
            // 0.15.3 ROTATE-STALE-ROLE moved the builder line, unchanged plus the identity scrub, into bundled_cysd_command.
            ("fn spawn_bundled_cysd(", &[("killwords", 0), (".spawn(", 1)]),
            ("fn bundled_cysd_command(", &[("killwords", 0), ("Command::new", 1)]),
            ("async fn rpc_oneshot(", &[("killwords", 0), ("rpc_oneshot(", 1)]),
            ("async fn install_update(", &[("killwords", 0)]),
            (
                "async fn stop_running_daemon(",
                &[("killwords", 8), ("Command::new", 1), ("libc::", 2), (" rpc(", 3), ("\"ledger.", 2), ("\"system.", 1)],
            ),
        ];
        for (sig, want) in expected {
            let code = wu_code(wu_seg(sig));
            assert_eq!(
                capability_census(&code),
                want.to_vec(),
                "`{sig}`: capability census changed; the probe / A2 path must never stop or signal a process:\n{code}"
            );
        }
        let probe = wu_code(wu_seg("async fn identify_within("));
        assert!(probe.contains("rpc_oneshot(socket, \"system.identify\", json!({}))"), "the probe is one identify on a private connection");

        let stop = wu_code(wu_seg("async fn stop_running_daemon("));
        let arm_at = stop
            .find("    #[cfg(unix)]\n    let pid = match plan_daemon_stop(&default_socket()).await {")
            .expect("the Unix plan arm is gone or changed shape");
        let arm = &stop[arm_at..arm_at + stop[arm_at..].find("\n    };\n").expect("end of the Unix plan arm")];
        assert_eq!(capability_census(arm), vec![("killwords", 0)], "the Unix plan arm holds a capability:\n{arm}");
        assert!(arm.contains("DaemonStopPlan::Stop(pid) => Some(pid),"), "only an answered identify names the pid");
        let skip = &arm[arm.find("DaemonStopPlan::Skip").expect("the Skip arm")..];
        assert!(
            skip.trim_end().ends_with("None\n        }") && !skip.contains("Some(") && skip.matches("lock_pid").count() == 2,
            "a Skip plan must map to no pid; lock_pid only in the binding and the log line (no fallback onto it):\n{skip}"
        );
        let guard_at = stop.find("    if let Some(pid) = pid {").expect("the stop branch");
        assert_eq!(stop.matches("libc::kill(").count(), 1, "one Unix SIGTERM, as in the base");
        assert!(arm_at < guard_at && guard_at < stop.find("libc::kill(").unwrap(), "the Unix SIGTERM must stay inside `if let Some(pid) = pid`");

        let prod = wu_code(wu_prod());
        assert_eq!(prod.matches("wait_for_connect(").count(), 0, "design row 1: the presence helper served only rows 4 and 5");
        assert_eq!(prod.matches("connect().await.is_ok()").count(), 1, "only row 2 keeps the presence check");
        assert!(
            wu_code(wu_seg("async fn maybe_autoregister_launchd(")).contains("let running = connect().await.is_ok();"),
            "row 2 (launchd autoregister `running`) stays PRESENCE"
        );
        // ★C-LOUD (CEO ruling 2026-10-19 option B; head option ii): only a failed connect reaches a spawn, and a daemon
        // that accepts but does not answer is announced at boot, which then goes on as base did.
        assert_eq!(
            wu_code(wu_seg("async fn ensure_daemon(")),
            "async fn ensure_daemon() -> Result<(), String> {\n    ensure_daemon_on(&default_socket(), cys::factory_reset::reset_in_progress, spawn_bundled_cysd).await",
            "ensure_daemon = ensure_daemon_on with the live socket, the live reset check and the real spawner"
        );
        let on = wu_code(wu_seg("async fn ensure_daemon_on("));
        let row3 = on
            .find("    match probe_readiness(socket, DAEMON_ANSWER_DEADLINE).await {\n        Readiness::Answers => return Ok(()),\n        Readiness::NotAnswering(why) => return Err(not_answering_error(&why, DAEMON_ANSWER_DEADLINE, false)),\n        Readiness::Unreachable => {}\n    }")
            .expect("row 3: an answer returns Ok, accepts-but-no-answer returns the loud error, only Unreachable goes on");
        let reset = on.find("    if reset_in_progress() {").expect("the reset check");
        let spawn = on.find("    spawn()?;").expect("the spawn");
        assert_eq!(on.matches("spawn()").count(), 1, "ensure_daemon_on spawns at one place");
        assert!(row3 < reset && reset < spawn, "probe -> reset check -> spawn (the base order)");
        assert!(
            on.contains("    match wait_for_readiness(socket, ROW4_ATTEMPTS).await {\n        Readiness::Answers => Ok(()),\n        Readiness::NotAnswering(why) => Err(not_answering_error(&why, readiness_budget(ROW4_ATTEMPTS), true)),\n        Readiness::Unreachable => Err(\"cysd did not come up within 4s\".into()),"),
            "row 4 is REPLY-HEALTH and says which way it failed"
        );
        // ★C-LOUD-STICKY: rows 4 and 5 read `wait_for_readiness`, which must never let a later failed connect replace an
        // accepted-but-unanswered try (that downgrade is what opened the spawn path on a wedged daemon in e18372bb).
        let wait = wu_code(wu_seg("async fn wait_for_readiness("));
        assert!(
            wait.contains("        match probe_readiness(socket, left.min(DAEMON_ANSWER_DEADLINE)).await {\n            Readiness::Answers => return Readiness::Answers,\n            Readiness::Unreachable if matches!(last, Readiness::NotAnswering(_)) => {}\n            seen => last = seen,\n        }"),
            "accepted-but-unanswered evidence is kept against a later refused connect:\n{wait}"
        );
        let boot = wu_code(wu_seg("async fn boot_first_daemon_step("));
        let row5 = boot
            .find("        match wait_for_readiness(socket, ROW5_ATTEMPTS).await {\n            Readiness::Answers => Ok(()),\n            Readiness::NotAnswering(why) => Err(not_answering_error(&why, readiness_budget(ROW5_ATTEMPTS), false)),\n            Readiness::Unreachable => {")
            .expect("row 5: accepts-but-no-answer is reported, not replaced");
        assert_eq!(boot.matches("ensure_daemon_on(").count(), 2, "row 5's fallback and the not-launchd-owned path");
        assert!(
            row5 < boot.find("ensure_daemon_on(").unwrap(),
            "row 5's sibling-spawn fallback sits only in the Unreachable arm"
        );
        assert!(
            boot.contains("    match result {\n        Err(e) if is_not_answering(&e) => {\n            announce_not_answering(e, emit_error);\n            Ok(())\n        }\n        other => other,\n    }"),
            "option ii: a not-answering daemon is announced and the boot goes on"
        );
        let main_fn = wu_code(wu_seg("fn main() {"));
        let first = main_fn
            .find("let mut result = boot_first_daemon_step(\n                    &default_socket(),\n                    launchd_owns,\n                    cys::factory_reset::reset_in_progress,\n                    spawn_bundled_cysd,\n                    |m| {\n                        let _ = handle.emit(\"daemon-error\", m);")
            .expect("the boot's first daemon step, emitting into daemon-error");
        let retry = main_fn.find("                if result.is_err() {").expect("the retry loop");
        let retry_arm = main_fn
            .find("                            Err(e) if is_not_answering(&e) => {\n                                announce_not_answering(e, |m| {\n                                    let _ = handle.emit(\"daemon-error\", m);\n                                });\n                                result = Ok(());\n                                break;")
            .expect("retry loop: accepts-but-no-answer is announced and the boot goes on");
        let ready = main_fn.find("let _ = handle.emit(\"daemon-ready\", ());").expect("daemon-ready");
        assert!(first < retry && retry < retry_arm && retry_arm < ready, "first step -> retry loop -> daemon-ready");
        assert_eq!(main_fn.matches("boot_first_daemon_step(").count(), 1);
        assert_eq!(prod.matches("spawn_bundled_cysd").count(), 3, "the spawner: its definition, ensure_daemon and the boot step");
        let install = wu_code(wu_seg("async fn install_update("));
        assert!(install.contains("update_session_guard(force, live_session_count).await?;"), "A1: the guard with the real counter");
        assert_eq!(install.matches("live_session_count").count(), 1, "install_update asks the count only through the guard");
        assert!(
            install.find("update_session_guard(").unwrap() < install.find("build_updater(&app)?").unwrap(),
            "the guard runs before the download, as the base guard did"
        );
        let guard = wu_code(wu_seg("async fn update_session_guard<"));
        assert!(guard.contains("    if force {\n        return Ok(());\n    }\n    let sessions = count().await.unwrap_or(0);"), "A1 shape");
    }

    // ── 0.14.42 사용량 계정 병합·fan-out 재현 검체(수정 전 적색) ──────────────

    /// 관측 경로 오류(source_error)는 **아직 관측되지 않은** 계정 행에서 어느 데몬이 냈든 살아남는다 —
    /// 본부(오류 없음)와 부서(agy 거부)가 같은 antigravity 행을 내면 부서의 오류가 먼저 온 본부 행에 묻혔다.
    #[test]
    fn merge_account_rows_carries_source_error_for_unobserved_rows() {
        let hq = json!({"accounts": [
            {"provider": "antigravity", "account_id": "default", "label": "Antigravity (agy)",
             "profiles": [".gemini/antigravity-cli"], "rate": [], "updated_at": null, "source": "", "source_error": null}
        ]});
        let dept = json!({"accounts": [
            {"provider": "antigravity", "account_id": "default", "label": "Antigravity (agy)",
             "profiles": [".gemini/antigravity-cli"], "rate": [], "updated_at": null, "source": "", "source_error": "agy_http_403"}
        ]});
        let m = merge_account_rows(&[hq.clone(), dept.clone()]);
        assert_eq!(m.len(), 1);
        assert_eq!(m[0]["source_error"], "agy_http_403", "부서가 낸 경로 오류가 병합에서 사라졌다: {}", m[0]);
        // 순서를 바꿔도 같다
        assert_eq!(merge_account_rows(&[dept.clone(), hq.clone()])[0]["source_error"], "agy_http_403");
        // 한 데몬이라도 신선 관측을 냈으면 그 행이 이기고, 남의 오류를 덧씌우지 않는다
        let seen = json!({"accounts": [
            {"provider": "antigravity", "account_id": "default", "label": "Antigravity (agy)",
             "profiles": [".gemini/antigravity-cli"], "rate": [{"label": "5h", "used_pct": 10.0, "resets_at": null}],
             "updated_at": 1000.0, "source": "agy-rpc", "source_error": null}
        ]});
        let m = merge_account_rows(&[dept.clone(), seen.clone()]);
        assert_eq!(m[0]["source"], "agy-rpc");
        assert!(m[0]["source_error"].is_null(), "관측된 행에 남의 오류가 붙었다: {}", m[0]);
        // 서로 다른 계정은 접히지 않는다(키 = provider + account_id)
        let two = json!({"accounts": [
            {"provider": "claude", "account_id": "u-1", "label": "a", "profiles": [".claude-1"], "updated_at": null},
            {"provider": "claude", "account_id": "u-2", "label": "b", "profiles": [".claude-2"], "updated_at": null}
        ]});
        assert_eq!(merge_account_rows(&[two]).len(), 2);
    }

    // ── 0.14.43 계정 병합 가산 키(current_profiles · in_use · alias) 검체 ──────────────
    // 데몬 행의 새 키는 구버전 데몬에는 없다. UI 는 '키 부재'(구버전)·'null'(판정 불가)·'빈 배열'(이전 로그인)을 서로 다르게
    // 읽으므로 병합은 이 셋을 뭉개지 않는다 — 없는 키를 지어내지도, 있는 값을 승자 값 하나로 덮지도 않는다.

    /// 병합 검체용 claude 행 — 가산 키는 `extra`(객체)에 호출자가 넣은 것만 들어간다(구버전 행 = 가산 키 없음).
    fn acct_merge_row(updated_at: f64, extra: Value) -> Value {
        let mut row = json!({"provider": "claude", "account_id": "u-1", "label": "a@corp.example",
            "profiles": [".claude-1"], "rate": [], "updated_at": updated_at, "source": "statusline"});
        for (k, v) in extra.as_object().into_iter().flatten() {
            row[k.as_str()] = v.clone();
        }
        row
    }

    /// 데몬 하나의 `usage.accounts` 응답.
    fn acct_merge_resp(rows: Vec<Value>) -> Value {
        json!({"accounts": rows})
    }

    /// 세 응답(본부 + 부서 둘)의 입력 순서·관측 시각 배정 6가지.
    fn acct_merge_perms3() -> [[usize; 3]; 6] {
        [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]]
    }

    /// current_profiles 는 승자(updated_at 큰 쪽)와 무관하게 응답 전체의 합집합이다(정렬·중복 제거 — profiles 와 같은 방식).
    /// 본부는 좌석 폴더에, 부서는 개인 폴더·좌석 폴더에 로그인된 것으로 본다 — 승자 값 하나만 남기면 다른 데몬이 본 폴더가 사라진다.
    #[test]
    fn merge_account_rows_unions_current_profiles_whoever_wins() {
        for (hq_ts, dept_ts) in [(100.0, 200.0), (200.0, 100.0)] {
            let hq = acct_merge_resp(vec![acct_merge_row(hq_ts, json!({"current_profiles": [".cys/claude"]}))]);
            let dept = acct_merge_resp(vec![acct_merge_row(
                dept_ts,
                json!({"current_profiles": [".cys/claude", ".claude-2", ".cys/claude"]}),
            )]);
            for resps in [[hq.clone(), dept.clone()], [dept.clone(), hq.clone()]] {
                let m = merge_account_rows(&resps);
                assert_eq!(m.len(), 1);
                assert_eq!(
                    m[0]["current_profiles"],
                    json!([".claude-2", ".cys/claude"]),
                    "hq_ts={hq_ts} dept_ts={dept_ts}: 승자와 무관하게 합집합·정렬·중복 제거여야 한다: {}",
                    m[0]
                );
            }
        }
        // 본부 + 부서 둘 — 가운데 부서가 구버전이고 가장 새 관측(승자)이어도 앞뒤 응답의 폴더가 합쳐진다. 입력 순서 6가지 모두 같다
        let rows = [
            acct_merge_resp(vec![acct_merge_row(100.0, json!({"current_profiles": [".cys/claude"]}))]),
            acct_merge_resp(vec![acct_merge_row(300.0, json!({}))]), // 구버전 · 승자
            acct_merge_resp(vec![acct_merge_row(
                200.0,
                json!({"current_profiles": [".cys/claude-default-dept-1", ".claude-2"]}),
            )]),
        ];
        for ord in acct_merge_perms3() {
            let resps: Vec<Value> = ord.iter().map(|&i| rows[i].clone()).collect();
            let m = merge_account_rows(&resps);
            assert_eq!(
                m[0]["current_profiles"],
                json!([".claude-2", ".cys/claude", ".cys/claude-default-dept-1"]),
                "입력 순서 {ord:?}: {}",
                m[0]
            );
            assert_eq!(m[0]["updated_at"], json!(300.0), "승자는 가장 새 관측이다(종전 규칙)");
        }
        // 빈 배열도 '키 있음'이다 — 둘 다 빈 배열이면 빈 배열이 남는다(지금은 어느 폴더에도 로그인돼 있지 않은 이전 계정이라는 신호.
        // 키를 지우면 UI 가 profiles 로 폴백해 옛 로그인 폴더를 '현재'로 되살린다). 한쪽만 비었으면 다른 쪽 값.
        let empty = |ts: f64| acct_merge_resp(vec![acct_merge_row(ts, json!({"current_profiles": []}))]);
        let m = merge_account_rows(&[empty(100.0), empty(200.0)]);
        assert_eq!(m[0].get("current_profiles"), Some(&json!([])), "둘 다 빈 배열이면 빈 배열이 남아야 한다: {}", m[0]);
        let one = acct_merge_resp(vec![acct_merge_row(50.0, json!({"current_profiles": [".claude-2"]}))]);
        for resps in [[empty(100.0), one.clone()], [one.clone(), empty(100.0)]] {
            assert_eq!(merge_account_rows(&resps)[0]["current_profiles"], json!([".claude-2"]));
        }
    }

    /// 어느 응답에도 current_profiles 가 없으면(전부 구버전) 병합 결과에도 키를 만들지 않는다 — UI 는 키 부재를
    /// '구버전 → profiles 폴백'으로, 빈 배열을 '이전 로그인'으로 읽는다. 없는 키를 빈 배열로 만들면 모든 claude 계정이 '이전 로그인'이 된다.
    #[test]
    fn merge_account_rows_makes_no_current_profiles_key_when_every_response_is_legacy() {
        let legacy = |ts: f64, profs: Value| acct_merge_resp(vec![acct_merge_row(ts, json!({"profiles": profs}))]);
        for (hq_ts, dept_ts) in [(100.0, 200.0), (200.0, 100.0)] {
            let m = merge_account_rows(&[
                legacy(hq_ts, json!([".cys/claude"])),
                legacy(dept_ts, json!([".claude-2"])),
            ]);
            assert_eq!(m.len(), 1);
            assert!(
                m[0].get("current_profiles").is_none(),
                "hq_ts={hq_ts}: 구버전끼리의 병합이 current_profiles 키를 만들었다: {}",
                m[0]
            );
            // profiles 합집합은 종전 그대로
            assert_eq!(m[0]["profiles"], json!([".claude-2", ".cys/claude"]));
        }
        // 세 응답 모두 구버전이어도 같다
        let m = merge_account_rows(&[
            legacy(100.0, json!([".cys/claude"])),
            legacy(300.0, json!([".claude-2"])),
            legacy(200.0, json!([".claude-3"])),
        ]);
        assert!(m[0].get("current_profiles").is_none(), "세 응답 병합이 키를 만들었다: {}", m[0]);
        // 데몬이 하나뿐이면 병합할 것이 없다 — 행이 그대로다(구버전이면 가산 키가 계속 없다)
        let solo = acct_merge_row(100.0, json!({}));
        assert_eq!(merge_account_rows(&[acct_merge_resp(vec![solo.clone()])]), vec![solo]);
        // 배열이 아닌 값(IPC 오염 null)은 키 없음으로 본다 — 병합이 배열을 지어내지 않는다
        let bad = |ts: f64| acct_merge_resp(vec![acct_merge_row(ts, json!({"current_profiles": null}))]);
        let m = merge_account_rows(&[bad(100.0), bad(200.0)]);
        assert!(!m[0]["current_profiles"].is_array(), "배열이 아닌 값뿐인데 배열이 만들어졌다: {}", m[0]);
    }

    /// 일부 응답에만 current_profiles 가 있으면 있는 것들의 합집합 — 구버전 행이 승자(더 새 관측)여도 새 데몬이 본 폴더가 남는다.
    /// 세 가산 키가 한 병합에서 함께 움직이는 실제 모양(새 본부 + 구버전 부서)도 같이 핀한다.
    #[test]
    fn merge_account_rows_takes_current_profiles_from_the_only_daemon_that_reports_it() {
        for (new_ts, old_ts) in [(100.0, 200.0), (200.0, 100.0)] {
            let new = acct_merge_resp(vec![acct_merge_row(new_ts, json!({"current_profiles": [".cys/claude"]}))]);
            let old = acct_merge_resp(vec![acct_merge_row(old_ts, json!({}))]);
            for resps in [[new.clone(), old.clone()], [old.clone(), new.clone()]] {
                let m = merge_account_rows(&resps);
                assert_eq!(
                    m[0]["current_profiles"],
                    json!([".cys/claude"]),
                    "new_ts={new_ts} old_ts={old_ts}: 있는 쪽 값이 남아야 한다: {}",
                    m[0]
                );
            }
        }
        // 배열이 아닌 값(null)을 보낸 응답은 키 없는 응답과 같다 — 배열을 보낸 쪽 값이 그대로
        let weird = acct_merge_resp(vec![acct_merge_row(300.0, json!({"current_profiles": null}))]);
        let real = acct_merge_resp(vec![acct_merge_row(100.0, json!({"current_profiles": [".claude-2"]}))]);
        for resps in [[weird.clone(), real.clone()], [real.clone(), weird.clone()]] {
            assert_eq!(merge_account_rows(&resps)[0]["current_profiles"], json!([".claude-2"]));
        }
        // 실제 모양: 새 본부(오래된 관측 · 현재 폴더 · 사용 중 · 별명) + 구버전 부서(새 관측 = 승자 · 가산 키 없음)
        let hq = acct_merge_resp(vec![acct_merge_row(
            100.0,
            json!({"current_profiles": [".cys/claude"], "in_use": true, "alias": "업무용"}),
        )]);
        let dept = acct_merge_resp(vec![acct_merge_row(
            200.0,
            json!({"profiles": [".cys/claude-default-dept-1"], "source": "rollout"}),
        )]);
        for resps in [[hq.clone(), dept.clone()], [dept.clone(), hq.clone()]] {
            let m = merge_account_rows(&resps);
            assert_eq!(m.len(), 1);
            assert_eq!(m[0]["source"], "rollout", "승자는 구버전 부서 행이다(종전 규칙): {}", m[0]);
            assert_eq!(m[0]["current_profiles"], json!([".cys/claude"]));
            assert_eq!(m[0]["in_use"], json!(true));
            assert_eq!(m[0]["alias"], "업무용");
            assert_eq!(m[0]["profiles"], json!([".claude-1", ".cys/claude-default-dept-1"]));
        }
    }

    /// in_use 는 승자 값이 아니라 같은 계정 행 전체로 정한다 — 하나라도 true → true · 아니면 하나라도 null/키 부재 → null ·
    /// 전부 false → false. 한 데몬이라도 '지금 쓰는 중'이라 하면 쓰는 중이고, 판정하지 못한 데몬(null · 구버전)이 있으면
    /// 'false(미사용)'로 단정하지 않는다. 4 상태 × 4 상태 × 승자 두 방향 = 32가지를 표로 못박는다.
    #[test]
    fn merge_account_rows_in_use_is_any_true_then_unknown_then_all_false() {
        let (t, f, n) = (json!(true), json!(false), Value::Null);
        // 상태: true · false · null · 키 부재(구버전 데몬 = None)
        let states: [(&str, Option<Value>); 4] =
            [("true", Some(t.clone())), ("false", Some(f.clone())), ("null", Some(n.clone())), ("부재", None)];
        // 기대표 — 행 = 본부 상태 · 열 = 부서 상태(위와 같은 순서)
        let expect: [[Value; 4]; 4] = [
            [t.clone(), t.clone(), t.clone(), t.clone()], // 본부 true
            [t.clone(), f.clone(), n.clone(), n.clone()], // 본부 false
            [t.clone(), n.clone(), n.clone(), n.clone()], // 본부 null
            [t.clone(), n.clone(), n.clone(), n.clone()], // 본부 부재
        ];
        let mk = |ts: f64, v: &Option<Value>| {
            let extra = match v {
                Some(v) => json!({"in_use": v}),
                None => json!({}),
            };
            acct_merge_resp(vec![acct_merge_row(ts, extra)])
        };
        for (i, (hn, hv)) in states.iter().enumerate() {
            for (j, (dn, dv)) in states.iter().enumerate() {
                // 승자(updated_at 큰 쪽)를 양쪽 다 시험한다 — 승자 값만 따르면 어느 한 방향에서 어긋난다
                for (hq_ts, dept_ts) in [(100.0, 200.0), (200.0, 100.0)] {
                    let m = merge_account_rows(&[mk(hq_ts, hv), mk(dept_ts, dv)]);
                    assert_eq!(m.len(), 1);
                    assert_eq!(
                        m[0].get("in_use"),
                        Some(&expect[i][j]),
                        "본부={hn} 부서={dn} (hq_ts={hq_ts} dept_ts={dept_ts}): {}",
                        m[0]
                    );
                }
            }
        }
        // 세 응답(본부 + 부서 둘)도 같은 규칙 — 입력 순서(6가지)와 관측 시각 배정(6가지)에 무관하다
        let st = |name: &str| -> Option<Value> {
            match name {
                "true" => Some(json!(true)),
                "false" => Some(json!(false)),
                "null" => Some(Value::Null),
                _ => None,
            }
        };
        let triples: [([&str; 3], Value); 6] = [
            (["false", "false", "false"], json!(false)),
            (["false", "false", "null"], Value::Null),
            (["false", "false", "부재"], Value::Null),
            (["false", "true", "false"], json!(true)),
            (["null", "null", "false"], Value::Null),
            (["null", "false", "true"], json!(true)),
        ];
        for (names, want) in &triples {
            for ord in acct_merge_perms3() {
                for tsord in acct_merge_perms3() {
                    let resps: Vec<Value> =
                        ord.iter().map(|&i| mk(100.0 * (tsord[i] + 1) as f64, &st(names[i]))).collect();
                    let m = merge_account_rows(&resps);
                    assert_eq!(
                        m[0].get("in_use"),
                        Some(want),
                        "{names:?} 입력 순서 {ord:?} 시각 배정 {tsord:?}: {}",
                        m[0]
                    );
                }
            }
        }
        // bool 도 null 도 아닌 값(IPC 오염)은 판정 불가와 같다 — true 로도 false 로도 읽지 않는다
        for junk in [json!("yes"), json!(1), json!([])] {
            for (hq_ts, dept_ts) in [(100.0, 200.0), (200.0, 100.0)] {
                let m = merge_account_rows(&[mk(hq_ts, &Some(json!(false))), mk(dept_ts, &Some(junk.clone()))]);
                assert_eq!(m[0].get("in_use"), Some(&Value::Null), "false + {junk} (hq_ts={hq_ts}): {}", m[0]);
                let m = merge_account_rows(&[mk(hq_ts, &Some(junk.clone())), mk(dept_ts, &Some(json!(true)))]);
                assert_eq!(m[0].get("in_use"), Some(&json!(true)), "{junk} + true (hq_ts={hq_ts}): {}", m[0]);
            }
        }
        // 데몬이 하나뿐이면 병합할 것이 없다 — 값(false)이든 키 부재든 행이 그대로다
        let only_false = acct_merge_row(100.0, json!({"in_use": false}));
        assert_eq!(merge_account_rows(&[acct_merge_resp(vec![only_false.clone()])]), vec![only_false]);
    }

    /// alias: 승자 행의 값이 비어 있으면(null · 키 부재 · 빈 문자열 · 문자열 아님) 다른 행의 비어 있지 않은 값을 이어받는다.
    /// 승자에게 값이 있으면 그것이 이긴다(진 쪽의 다른 별명이 덮지 않는다) · 둘 다 비면 지어내지 않는다.
    #[test]
    fn merge_account_rows_alias_is_inherited_only_when_the_winner_has_none() {
        // 승자(더 새 관측)의 별명이 빈 네 가지 모양 × 진 쪽이 별명을 가진 경우 — 입력 순서 둘 다
        for (shape, extra) in [
            ("null", json!({"alias": null})),
            ("부재", json!({})),
            ("빈 문자열", json!({"alias": ""})),
            ("문자열 아님", json!({"alias": 7})),
        ] {
            let win = acct_merge_resp(vec![acct_merge_row(200.0, extra)]);
            let lose = acct_merge_resp(vec![acct_merge_row(100.0, json!({"alias": "업무용"}))]);
            for resps in [[win.clone(), lose.clone()], [lose.clone(), win.clone()]] {
                let m = merge_account_rows(&resps);
                assert_eq!(m[0]["alias"], "업무용", "승자 별명이 {shape}: 이어받지 못했다: {}", m[0]);
                assert_eq!(m[0]["updated_at"], json!(200.0), "승자는 더 새 관측이다(종전 규칙)");
            }
        }
        // 승자에게 별명이 있으면 그 값 — 진 쪽이 다른 별명을 가져도 덮지 않는다
        let win = acct_merge_resp(vec![acct_merge_row(200.0, json!({"alias": "새 별명"}))]);
        let lose = acct_merge_resp(vec![acct_merge_row(100.0, json!({"alias": "옛 별명"}))]);
        for resps in [[win.clone(), lose.clone()], [lose.clone(), win.clone()]] {
            assert_eq!(merge_account_rows(&resps)[0]["alias"], "새 별명");
        }
        // 승자만 별명이 있고 진 쪽은 비었으면 그대로
        let bare = acct_merge_resp(vec![acct_merge_row(100.0, json!({"alias": null}))]);
        for resps in [[win.clone(), bare.clone()], [bare.clone(), win.clone()]] {
            assert_eq!(merge_account_rows(&resps)[0]["alias"], "새 별명");
        }
        // 둘 다 비어 있으면 지어내지 않는다 — 키 부재는 부재 그대로 · null 은 null 그대로
        let none_a = acct_merge_resp(vec![acct_merge_row(100.0, json!({}))]);
        let none_b = acct_merge_resp(vec![acct_merge_row(200.0, json!({}))]);
        let m = merge_account_rows(&[none_a, none_b]);
        assert!(m[0].get("alias").is_none(), "별명이 어디에도 없는데 키가 생겼다: {}", m[0]);
        let nul = |ts: f64| acct_merge_resp(vec![acct_merge_row(ts, json!({"alias": null}))]);
        let m = merge_account_rows(&[nul(100.0), nul(200.0)]);
        assert_eq!(m[0].get("alias"), Some(&Value::Null), "별명이 없는데 값이 생겼다: {}", m[0]);
        // 세 응답: 본부(별명 · 가장 오래된 관측) + 구버전 부서 둘(더 새 관측) — 승자가 두 번 바뀌어도 별명이 이어진다
        let rows = [
            acct_merge_resp(vec![acct_merge_row(100.0, json!({"alias": "업무용"}))]),
            acct_merge_resp(vec![acct_merge_row(200.0, json!({}))]),
            acct_merge_resp(vec![acct_merge_row(300.0, json!({"alias": ""}))]),
        ];
        for ord in acct_merge_perms3() {
            let resps: Vec<Value> = ord.iter().map(|&i| rows[i].clone()).collect();
            let m = merge_account_rows(&resps);
            assert_eq!(m[0]["alias"], "업무용", "입력 순서 {ord:?}: {}", m[0]);
            assert_eq!(m[0]["updated_at"], json!(300.0));
        }
    }

    /// 승자(updated_at 큰 쪽)가 정하는 종전 키는 그대로 승자 행의 값이다 — rate · rate_observed_at · updated_at · source 를
    /// 섞어 쓰지 않는다. 가산 규칙이 세 키(current_profiles · in_use · alias)만 건드린다는 핀.
    #[test]
    fn merge_account_rows_other_keys_still_follow_the_winner_row() {
        let old = acct_merge_row(
            100.0,
            json!({"rate": [{"label": "5h", "used_pct": 10.0, "resets_at": 9000.0, "alert_eligible": false}],
                   "rate_observed_at": 100.0, "source": "rollout", "plan": "pro",
                   "current_profiles": [".claude-2"], "in_use": false, "alias": "예비"}),
        );
        let new = acct_merge_row(
            200.0,
            json!({"rate": [{"label": "5h", "used_pct": 40.0, "resets_at": 9500.0, "alert_eligible": true}],
                   "rate_observed_at": 190.0, "source": "statusline", "plan": "max",
                   "current_profiles": [".cys/claude"], "in_use": false, "alias": "업무용"}),
        );
        for rows in [[old.clone(), new.clone()], [new.clone(), old.clone()]] {
            let resps: Vec<Value> = rows.iter().map(|r| acct_merge_resp(vec![r.clone()])).collect();
            let m = merge_account_rows(&resps);
            assert_eq!(m.len(), 1);
            for k in ["rate", "rate_observed_at", "updated_at", "source", "plan"] {
                assert_eq!(m[0][k], new[k], "{k} 는 승자(updated_at 200) 행의 값이어야 한다: {}", m[0]);
            }
            assert_eq!(m[0]["alias"], "업무용", "승자의 별명이 있으면 그것: {}", m[0]);
            assert_eq!(m[0]["in_use"], json!(false), "둘 다 false 면 false: {}", m[0]);
            assert_eq!(m[0]["current_profiles"], json!([".claude-2", ".cys/claude"]));
        }
    }

    /// 부서 fan-out 은 소켓마다 상한을 두되 **동시에** 묻는다 — 순차면 무응답 부서 N개가 N×상한만큼 전체를 늦춘다.
    #[cfg(unix)]
    #[test]
    fn usage_fanout_asks_every_socket_concurrently() {
        use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _};
        use tokio::net::UnixListener;
        let dir = std::env::temp_dir().join(format!("cys-acct-fanout-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let ok_sock = dir.join("ok.sock");
        let hung: Vec<std::path::PathBuf> = (0..3).map(|i| dir.join(format!("hang{i}.sock"))).collect();
        let elapsed = tauri::async_runtime::block_on(async {
            let ok = UnixListener::bind(&ok_sock).unwrap();
            tauri::async_runtime::spawn(async move {
                if let Ok((mut s, _)) = ok.accept().await {
                    let (r, mut w) = s.split();
                    let mut br = BufReader::new(r);
                    let mut l = String::new();
                    let _ = br.read_line(&mut l).await;
                    let _ = w
                        .write_all(b"{\"ok\":true,\"result\":{\"accounts\":[{\"provider\":\"codex\",\"account_id\":\"default\"}]}}\n")
                        .await;
                    let _ = w.flush().await;
                    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                }
            });
            for h in &hung {
                let l = UnixListener::bind(h).unwrap();
                tauri::async_runtime::spawn(async move {
                    if let Ok((_s, _)) = l.accept().await {
                        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                    }
                });
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await; // bind 안정화
            let mut targets = hung.clone();
            targets.push(ok_sock.clone());
            let t0 = std::time::Instant::now();
            let resps = fanout_usage_accounts(targets, std::time::Duration::from_millis(400)).await;
            let el = t0.elapsed();
            assert_eq!(resps.len(), 1, "응답한 소켓의 결과만 남는다");
            assert_eq!(resps[0]["accounts"][0]["provider"], "codex");
            el
        });
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            elapsed < std::time::Duration::from_millis(1000),
            "무응답 3개가 순차로 상한을 누적했다: {elapsed:?} (병렬이면 ≈400ms, 순차면 ≥1200ms)"
        );
    }

    // ── CLI PATH 설치 헬퍼 ──────────────────────────────────────────
    #[test]
    fn sh_squote_escapes_spaces_and_quotes() {
        assert_eq!(sh_squote("/usr/local/bin"), "'/usr/local/bin'");
        assert_eq!(sh_squote("/Users/x/a b/cys.app"), "'/Users/x/a b/cys.app'");
        // 단일따옴표는 '\'' 시퀀스로 안전 이스케이프
        assert_eq!(sh_squote("a'b"), "'a'\\''b'");
    }

    // ★BLOCK-1(2026-08-25): 예전 본문은 `ln -sf` 하나였고, 그것은 대상이 일반 파일이어도 unlink 후
    // 심볼릭으로 갈아 끼운다 = 남의 실체 설치본을 말없이 파괴했다. 이제 백업(mv) 뒤에 링크를 만든다.
    #[test]
    fn build_install_script_backs_up_real_files_and_uses_ln_sfn() {
        let cys = std::path::Path::new("/Applications/cys.app/Contents/MacOS/cys");
        let cysd = std::path::Path::new("/Applications/cys.app/Contents/MacOS/cysd");
        let s = build_install_script(cys, cysd, "/usr/local/bin", "1700000000");
        assert_eq!(
            s,
            format!(
                "export PATH=/usr/bin:/bin:/usr/sbin:/sbin; /bin/mkdir -p '/usr/local/bin' && \
if [ -e '/usr/local/bin/cys' ] || [ -L '/usr/local/bin/cys' ]; then _cys_bak=1; \
if [ -L '/usr/local/bin/cys' ]; then _cys_t=$(/usr/bin/readlink '/usr/local/bin/cys' | {NORM}); \
case \"$_cys_t\" in \
*/cys.app/Contents/MacOS/cys|*/cys.app/Contents/MacOS/cysd) _cys_bak=0;; esac; fi; \
if [ \"$_cys_bak\" = 1 ]; then \
if [ -e '/usr/local/bin/cys.cys-backup-1700000000' ] || [ -L '/usr/local/bin/cys.cys-backup-1700000000' ]; then \
echo '{MSG}/usr/local/bin/cys.cys-backup-1700000000 (그 자리의 /usr/local/bin/cys 는 그대로 두었습니다. 1초 뒤 다시 시도하세요)' >&2; exit 1; fi; \
/bin/mv '/usr/local/bin/cys' '/usr/local/bin/cys.cys-backup-1700000000' \
&& echo 'CYS-BACKED-UP:/usr/local/bin/cys:/usr/local/bin/cys.cys-backup-1700000000'; fi; fi && \
/bin/ln -sfn '/Applications/cys.app/Contents/MacOS/cys' '/usr/local/bin/cys' && \
if [ -e '/usr/local/bin/cysd' ] || [ -L '/usr/local/bin/cysd' ]; then _cys_bak=1; \
if [ -L '/usr/local/bin/cysd' ]; then _cys_t=$(/usr/bin/readlink '/usr/local/bin/cysd' | {NORM}); \
case \"$_cys_t\" in \
*/cys.app/Contents/MacOS/cys|*/cys.app/Contents/MacOS/cysd) _cys_bak=0;; esac; fi; \
if [ \"$_cys_bak\" = 1 ]; then \
if [ -e '/usr/local/bin/cysd.cys-backup-1700000000' ] || [ -L '/usr/local/bin/cysd.cys-backup-1700000000' ]; then \
echo '{MSG}/usr/local/bin/cysd.cys-backup-1700000000 (그 자리의 /usr/local/bin/cysd 는 그대로 두었습니다. 1초 뒤 다시 시도하세요)' >&2; exit 1; fi; \
/bin/mv '/usr/local/bin/cysd' '/usr/local/bin/cysd.cys-backup-1700000000' \
&& echo 'CYS-BACKED-UP:/usr/local/bin/cysd:/usr/local/bin/cysd.cys-backup-1700000000'; fi; fi && \
/bin/ln -sfn '/Applications/cys.app/Contents/MacOS/cysd' '/usr/local/bin/cysd'",
                NORM = SHELL_PATH_NORMALIZER,
                MSG = BACKUP_COLLIDE_MSG
            )
        );
        // 백업(mv)이 링크 생성보다 **먼저** 와야 한다 — 순서가 뒤집히면 이미 파괴된 뒤다.
        assert!(
            s.find("/bin/mv '/usr/local/bin/cys'").unwrap()
                < s.find("/bin/ln -sfn '/Applications/cys.app/Contents/MacOS/cys'").unwrap(),
            "백업이 링크 생성보다 뒤에 있다: {s}"
        );
        // ★BSD ln: -n 이 없으면 대상이 '디렉터리를 가리키는 심볼릭'일 때 그 디렉터리 안에 링크를
        // 만든다 = root 권한 쓰기가 target_dir 밖으로 샌다.
        assert!(!s.contains("ln -sf '"), "ln -sf(-n 없음) 회귀: {s}");
        assert!(s.contains("ln -sfn "), "ln -sfn 이어야 한다: {s}");
        // 셸에서 date 를 부르지 않는다(스크립트 이름과 보고 문구가 갈라지면 안 된다).
        assert!(!s.contains("date"), "타임스탬프는 Rust 가 박는다: {s}");
        // ★C1(4R) 조건이 `-e && ! -L` 로 되돌아가면 남의 심볼릭을 말없이 파괴하는 상태로 회귀한다.
        assert!(
            !s.contains("] && [ ! -L "),
            "심볼릭 축 백업 가드가 2R 형태(-e && !-L)로 회귀했다: {s}"
        );
        // ★I4(4R) 승격 스크립트는 상속 PATH 를 믿지 않는다(TN2065) — 프렐류드 + 절대경로 **둘 다**.
        assert!(s.starts_with(SCRIPT_PATH_PRELUDE), "PATH 프렐류드 누락: {s}");
        for bare in [
            "; mkdir", "then mv ", "&& mv ", "&& ln ", "$(readlink", "; rm ", "then rm ", "| sed ",
        ] {
            assert!(!s.contains(bare), "절대경로 없이 부르는 명령이 남아 있다({bare}): {s}");
        }
        assert!(s.contains("/bin/mkdir -p"), "mkdir 절대경로: {s}");
        assert!(s.contains("/usr/bin/readlink "), "readlink 절대경로: {s}");
        // ★MAJOR-6(5R) 셸도 정규화한다 — 판정(Rust)과 집행(셸)이 같은 경로 문자열을 본다.
        assert!(s.contains("/usr/bin/sed "), "sed 절대경로(I4 계약): {s}");
        assert!(
            s.contains(SHELL_PATH_NORMALIZER),
            "설치 집행이 readlink 원문을 그대로 대조한다(판정·집행 분리 회귀): {s}"
        );
        // ★I5(4R) 스크립트가 자기가 한 일을 stdout 으로 보고한다(계획이 아니라 사실).
        assert!(s.contains("echo 'CYS-BACKED-UP:"), "자기보고 표식 누락: {s}");
    }

    // ★BLOCK-1 **실행** 검증: 문자열 단언만으로는 셸 의미론(ln -sf 가 일반 파일을 unlink 한다)을
    // 잡을 수 없다. 임시 디렉터리를 target_dir 로 삼아 실제 /bin/sh 로 돌려 결과를 관측한다.
    // (root 불필요 — 승격은 osascript 의 몫이고 스크립트 본문 의미론만 검사한다.)
    #[cfg(unix)]
    #[test]
    fn install_script_backs_up_foreign_file_instead_of_destroying_it() {
        let base = std::env::temp_dir().join(format!("cys-install-script-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let bin = base.join("bin");
        // ★C1(4R) 소스는 **실제 번들 레이아웃**이어야 한다 — 멱등 판정이 "이 심볼릭이 우리 번들을
        // 가리키는가"(links_into_cys_bundle)로 바뀌었기 때문이다. 임의 디렉터리를 소스로 쓰면
        // 두 번째 설치가 자기 링크를 '남의 것'으로 보고 백업해 멱등성이 깨진다(그게 정상 동작이다).
        let src = base.join("cys.app/Contents/MacOS");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("cys"), "OURS").unwrap();
        std::fs::write(src.join("cysd"), "OURSD").unwrap();
        // 남의 설치본(Homebrew·수동 빌드)이 이미 **실체 파일**로 있다.
        std::fs::write(bin.join("cys"), "FOREIGN-BINARY").unwrap();

        let td = bin.to_string_lossy().to_string();
        let script = build_install_script(&src.join("cys"), &src.join("cysd"), &td, "T1");
        let st = std::process::Command::new("/bin/sh")
            .arg("-c")
            .arg(&script)
            .status()
            .unwrap();
        assert!(st.success(), "설치 스크립트 실패: {script}");

        // ① 남의 파일은 사라지지 않고 백업으로 살아 있다(예전 `ln -sf` 는 여기서 파괴했다).
        let bak = bin.join("cys.cys-backup-T1");
        assert_eq!(
            std::fs::read_to_string(&bak).unwrap_or_default(),
            "FOREIGN-BINARY",
            "남의 실체 파일이 백업되지 않고 파괴됐다"
        );
        // ② 우리 링크가 생겼다.
        assert!(
            std::fs::symlink_metadata(bin.join("cys"))
                .unwrap()
                .file_type()
                .is_symlink(),
            "심볼릭이 만들어지지 않았다"
        );
        // ③ 반복 설치는 멱등 — 이미 심볼릭이면 mv 분기가 돌지 않아 백업이 쌓이지 않는다.
        let script2 = build_install_script(&src.join("cys"), &src.join("cysd"), &td, "T2");
        assert!(std::process::Command::new("/bin/sh")
            .arg("-c")
            .arg(&script2)
            .status()
            .unwrap()
            .success());
        assert!(
            !bin.join("cys.cys-backup-T2").exists(),
            "심볼릭 재설치가 백업을 쌓았다(멱등성 깨짐)"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    /// ★C1(2026-08-25 4R) **파괴 대칭 회귀 핀**: 설치는 남의 *심볼릭*도 백업한다.
    /// 2R 은 실체 파일만 백업했고(`-e && ! -L`) 남의 심볼릭은 말없이 갈아 끼웠다 — 그런데 해제 쪽은
    /// 같은 대상을 SkipForeignTarget 으로 지켰다. 같은 파일에 대해 해제는 지키고 설치는 파괴하는
    /// 상태가 BLOCK-1 이 고친 병의 나머지 절반이었다. 이 핀이 그 절반을 박제한다.
    #[cfg(unix)]
    #[test]
    fn install_script_backs_up_a_foreign_symlink_but_stays_idempotent_on_ours() {
        let base = std::env::temp_dir().join(format!("cys-install-sym-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let bin = base.join("bin");
        let src = base.join("cys.app/Contents/MacOS");
        let other = base.join("otherpkg");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(src.join("cys"), "OURS").unwrap();
        std::fs::write(src.join("cysd"), "OURSD").unwrap();
        std::fs::write(other.join("cys"), "THEIRS").unwrap();
        // 남의 도구가 만든 심볼릭(수동 설치·다른 패키지 매니저).
        std::os::unix::fs::symlink(other.join("cys"), bin.join("cys")).unwrap();

        let td = bin.to_string_lossy().to_string();
        // ① Rust 순수 판정과 ② 셸 실행이 **같은 결론**이어야 한다.
        let pre: Vec<LinkProbe> = ["cys", "cysd"]
            .iter()
            .map(|n| probe_link(&format!("{td}/{n}")))
            .collect();
        assert_eq!(
            plan_install_backups(&pre, "S1"),
            vec![(
                format!("{td}/cys"),
                format!("{td}/cys.cys-backup-S1")
            )],
            "남의 심볼릭이 백업 계획에 들어오지 않았다 — 사용자에게 통보할 근거가 없다"
        );
        let script = build_install_script(&src.join("cys"), &src.join("cysd"), &td, "S1");
        let out = std::process::Command::new("/bin/sh").arg("-c").arg(&script).output().unwrap();
        assert!(out.status.success(), "설치 스크립트 실패: {script}");

        // 남의 링크는 파괴되지 않고 **링크 그대로** 옮겨졌다 = 원 대상 문자열을 잃지 않았다.
        let moved = bin.join("cys.cys-backup-S1");
        assert_eq!(
            std::fs::read_link(&moved).unwrap(),
            other.join("cys"),
            "심볼릭을 mv 했는데 원 대상 문자열이 보존되지 않았다"
        );
        // (I5) 스크립트가 자기가 한 일을 stdout 으로 보고했다.
        let said = String::from_utf8_lossy(&out.stdout).to_string();
        assert_eq!(
            parse_pair_markers(&said, BACKUP_MARK),
            vec![(format!("{td}/cys"), format!("{td}/cys.cys-backup-S1"))],
            "스크립트 자기보고가 없다 — 승격 창 안의 사실을 읽을 방법이 사라진다: {said}"
        );
        // ③ 재설치는 여전히 멱등이다(우리 번들 심볼릭은 백업 대상이 아니다).
        let s2 = build_install_script(&src.join("cys"), &src.join("cysd"), &td, "S2");
        assert!(std::process::Command::new("/bin/sh").arg("-c").arg(&s2).status().unwrap().success());
        assert!(
            !bin.join("cys.cys-backup-S2").exists() && !bin.join("cysd.cys-backup-S2").exists(),
            "멱등 재설치가 백업을 쌓았다"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    /// ★MINOR-7(2026-08-25 10R) **백업 목적지 이름 충돌 회귀핀 — 문서가 코드보다 안전했던 비대칭.**
    ///
    /// 9라운드까지 승격 스크립트는 `/bin/mv {d} {b}` 직행이었다. 같은 epoch 초에 두 번 설치되고 두 번
    /// 다 그 자리에 남의 파일이 있으면 `mv` 가 **첫 번째 백업본을 덮어써** 남의 원본 하나가 영구
    /// 소멸했다. 같은 절차의 문서 정본(`docs/INSTALL.md` §B "폴백 — 수동 sudo")은 그 자리에서 이미
    /// `[ -e "$b" ] || [ -L "$b" ]` 로 중단하고 있었다.
    ///
    /// ★이 핀은 **`mv -n` 오답도 함께 잡는다.** `mv -n` 은 덮기를 거부하고도 exit 0 이라 `&&` 체인이
    /// 이어져 `ln -sfn` 이 백업 없이 원본을 갈아 끼운다 — ①과 ③이 그 결과를 정확히 빨갛게 만든다.
    #[cfg(unix)]
    #[test]
    fn install_script_aborts_when_backup_name_collides() {
        let base = std::env::temp_dir().join(format!("cys-install-collide-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let bin = base.join("bin");
        let src = base.join("cys.app/Contents/MacOS");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("cys"), "OURS").unwrap();
        std::fs::write(src.join("cysd"), "OURSD").unwrap();
        // 지금 자리에 있는 남의 실체 파일 + **같은 스탬프의 백업본이 이미 있다**(같은 초 재설치).
        std::fs::write(bin.join("cys"), "FOREIGN-NOW").unwrap();
        std::fs::write(bin.join("cys.cys-backup-K1"), "FOREIGN-EARLIER").unwrap();

        let td = bin.to_string_lossy().to_string();
        let script = build_install_script(&src.join("cys"), &src.join("cysd"), &td, "K1");
        // 오답 재도입 차단: `mv -n` 은 이 파일에 다시 나타나서는 안 된다.
        assert!(
            !script.contains("/bin/mv -n"),
            "`mv -n` 오답이 재도입됐다(거부해도 exit 0 → 백업 없이 링크): {script}"
        );
        let out = std::process::Command::new("/bin/sh")
            .arg("-c")
            .arg(&script)
            .output()
            .unwrap();

        // ① 중단한다. (`mv -n` 이었다면 여기서 exit 0 이라 통과해 버린다.)
        assert!(
            !out.status.success(),
            "백업 이름이 이미 차 있는데 스크립트가 성공으로 끝났다: {script}"
        );
        // ② 먼저 있던 백업본(= 남의 원본의 마지막 사본)이 덮이지 않았다.
        assert_eq!(
            std::fs::read_to_string(bin.join("cys.cys-backup-K1")).unwrap_or_default(),
            "FOREIGN-EARLIER",
            "이미 있던 백업본을 덮어썼다 — 남의 원본이 영구 소멸한다"
        );
        // ③ **백업 없이 링크가 만들어지지 않았다** — 자리에는 남의 실체 파일이 그대로다.
        assert!(
            !std::fs::symlink_metadata(bin.join("cys"))
                .unwrap()
                .file_type()
                .is_symlink(),
            "백업에 실패했는데 링크를 만들었다(원본 소멸)"
        );
        assert_eq!(
            std::fs::read_to_string(bin.join("cys")).unwrap_or_default(),
            "FOREIGN-NOW",
            "중단했는데 그 자리의 남의 파일이 바뀌었다"
        );
        // ④ 사유를 **stderr** 로 말한다 — `do shell script` 는 실패 시 stdout 을 버리므로,
        //    이 경로여야 `install_cli_to_path` 의 "심볼릭 생성 실패: …" 로 사용자에게 닿는다.
        let said_err = String::from_utf8_lossy(&out.stderr).to_string();
        assert!(
            said_err.contains(BACKUP_COLLIDE_MSG),
            "중단 사유가 stderr 로 나오지 않았다(사용자에게 도달할 경로가 없다): {said_err:?}"
        );
        // ⑤ 하지 않은 일을 했다고 보고하지 않는다(자기보고 0건).
        let said_out = String::from_utf8_lossy(&out.stdout).to_string();
        assert!(
            parse_pair_markers(&said_out, BACKUP_MARK).is_empty(),
            "백업하지 않았는데 자기보고를 냈다: {said_out:?}"
        );
        // ⑥ 체인이 실제로 끊겼다 — 뒤따르는 `cysd` 링크도 만들어지지 않는다(규약 ⑥ '앞은 실패').
        assert!(
            std::fs::symlink_metadata(bin.join("cysd")).is_err(),
            "cys 에서 중단했는데 cysd 링크가 만들어졌다(exit 가 체인을 끊지 못했다)"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    /// ★C1 Rust 순수 판정의 대칭 핀: **설치의 백업 여부와 해제의 보호 여부는 같은 함수**여야 한다.
    #[test]
    fn install_backup_and_uninstall_guard_share_one_judgment() {
        let ours = "/Applications/cys.app/Contents/MacOS/cys";
        let cases = [
            // (probe, 백업해야 하는가)
            (probe("/usr/local/bin/cys", false, false, None), false), // 없음
            (probe("/usr/local/bin/cys", true, false, None), true),   // 남의 실체 파일
            (probe("/usr/local/bin/cys", true, true, Some(ours)), false), // 우리 링크(멱등)
            (probe("/usr/local/bin/cys", true, true, Some("/opt/homebrew/bin/cys")), true), // 남의 링크
            (probe("/usr/local/bin/cys", true, true, None), true), // 대상 못 읽는 링크 = 모르면 지킨다
        ];
        for (p, want) in cases {
            assert_eq!(install_backup_needed(&p), want, "백업 판정 어긋남: {p:?}");
            // 대칭 확인: 해제가 '지킨다'(Skip*)고 본 것은 설치도 '지킨다'(=백업)여야 한다.
            let guarded = matches!(
                decide_cli_uninstall(&p),
                UninstallAction::SkipNotSymlink | UninstallAction::SkipForeignTarget
            );
            assert_eq!(
                install_backup_needed(&p),
                guarded,
                "해제는 지키는데 설치는 파괴하는 비대칭이 남아 있다: {p:?}"
            );
        }
    }

    // (BLOCK-1c) 사용자에게 무엇이 백업될지 보고하려면 Rust 가 스크립트와 **같은 판정**을 해야 한다.
    #[test]
    fn plan_install_backups_matches_shell_condition() {
        let ours = "/Applications/cys.app/Contents/MacOS/cys";
        let b = plan_install_backups(
            &[
                probe("/usr/local/bin/cys", true, false, None), // 실체 파일 → 백업
                probe("/usr/local/bin/cysd", true, true, Some(ours)), // **우리** 심볼릭 → 백업 없음(멱등)
            ],
            "S",
        );
        assert_eq!(
            b,
            vec![(
                "/usr/local/bin/cys".to_string(),
                "/usr/local/bin/cys.cys-backup-S".to_string()
            )]
        );
        // 부재는 백업 대상이 아니다(셸 `[ -e ] || [ -L ]` 이 둘 다 거짓).
        assert!(plan_install_backups(
            &[probe("/usr/local/bin/cys", false, false, None)],
            "S"
        )
        .is_empty());
        // ★C1(4R) dangling·대상 미상 심볼릭은 **우리 것이라는 증거가 없으므로** 백업 대상이다.
        // 2R 은 `!is_symlink` 로 통째로 제외해 남의 링크를 말없이 갈아 끼웠다.
        assert_eq!(
            plan_install_backups(&[probe("/usr/local/bin/cysd", true, true, None)], "S"),
            vec![(
                "/usr/local/bin/cysd".to_string(),
                "/usr/local/bin/cysd.cys-backup-S".to_string()
            )]
        );
        // 우리 번들을 가리키는 dangling 링크(앱 삭제 후 재설치)는 멱등 — 백업 없음.
        assert!(plan_install_backups(
            &[probe(
                "/usr/local/bin/cysd",
                true,
                true,
                Some("/Applications/cys.app/Contents/MacOS/cysd")
            )],
            "S"
        )
        .is_empty());
    }

    #[test]
    fn classify_bundle_dir_distinguishes_canonical_translocated_backup_nonstandard() {
        use std::path::Path;
        assert_eq!(
            classify_bundle_dir(Path::new("/Applications/cys.app/Contents/MacOS")),
            BundleKind::Canonical
        );
        assert_eq!(
            classify_bundle_dir(Path::new("/Users/x/Applications/cys.app/Contents/MacOS")),
            BundleKind::Canonical
        );
        assert_eq!(
            classify_bundle_dir(Path::new(
                "/private/var/folders/aa/bb/AppTranslocation/CCCC/d/cys.app/Contents/MacOS"
            )),
            BundleKind::Translocated
        );
        assert_eq!(
            classify_bundle_dir(Path::new("/Applications/cys.app.bak-044/Contents/MacOS")),
            BundleKind::Backup
        );
        assert_eq!(
            classify_bundle_dir(Path::new("/Applications/cys.app.prev-210050/Contents/MacOS")),
            BundleKind::Backup
        );
        assert_eq!(
            classify_bundle_dir(Path::new("/Users/x/Downloads/cys.app/Contents/MacOS")),
            BundleKind::NonStandard
        );
    }

    #[test]
    fn classify_bundle_dir_volumes_applications_is_not_canonical() {
        use std::path::Path;
        // ★/Volumes 가드(reviewer1): DMG·외장 마운트 안의 Applications 폴더/심링크 경유 실행은
        // ends_with("/Applications")를 만족해도 Canonical 이 아니다(언마운트 시 죽은 경로 → 자기삭제 재발).
        assert_ne!(
            classify_bundle_dir(Path::new("/Volumes/cys 0.12.91/Applications/cys.app/Contents/MacOS")),
            BundleKind::Canonical,
            "/Volumes 하위 Applications 는 Canonical 오판 금지",
        );
        assert_eq!(
            classify_bundle_dir(Path::new("/Volumes/cys 0.12.91/Applications/cys.app/Contents/MacOS")),
            BundleKind::NonStandard,
        );
        // 정규 경로 불변(회귀 핀).
        assert_eq!(
            classify_bundle_dir(Path::new("/Applications/cys.app/Contents/MacOS")),
            BundleKind::Canonical,
            "/Applications 는 Canonical 불변",
        );
        assert_eq!(
            classify_bundle_dir(Path::new("/Users/x/Applications/cys.app/Contents/MacOS")),
            BundleKind::Canonical,
            "~/Applications 는 Canonical 불변",
        );
        // boot_path_verdict 도 델리게이션 결과로 안전모드 진입(비-Canonical=NonCanonical).
        assert_eq!(
            boot_path_verdict(
                Path::new("/Volumes/cys 0.12.91/Applications/cys.app/Contents/MacOS/cys-app"),
                false,
            ),
            BootPathVerdict::NonCanonical,
            "/Volumes 하위 Applications 는 부트 안전모드 진입",
        );
    }

    // ★MINOR-7: stdout 잡음을 경로로 격상하면 목록 1순위가 잡음이 되어 installed 가
    // installed_shadowed 로 오판되고, 존재하지도 않는 "앞을 가리는 cys" 를 지우라고 안내하게 된다.
    #[test]
    fn parse_which_a_rejects_non_absolute_path_noise() {
        let out = "__cys_probe_begin__\n\
cys: aliased to /Applications/cys.app/Contents/MacOS/cys\n\
zsh: no such file or directory: cys\n\
/usr/local/bin/cys\n\
cys is a shell builtin\n\
\x20 /opt/homebrew/bin/cys  \n\
\n__cys_probe_end__\n";
        assert_eq!(
            parse_which_a(out, PROBE_BEGIN_MARK, PROBE_END_MARK).unwrap(),
            vec![
                "/usr/local/bin/cys".to_string(),
                "/opt/homebrew/bin/cys".to_string(),
            ],
            "절대경로가 아닌 줄은 경로가 아니다"
        );
        // 잡음만 있는 출력은 빈 목록 → classify_install_status 가 unverified 로 떨어뜨린다.
        assert!(parse_which_a(
            "__cys_probe_begin__\ncys not found\nsome rc banner\n__cys_probe_end__\n",
            PROBE_BEGIN_MARK,
            PROBE_END_MARK
        )
        .unwrap()
        .is_empty());
    }

    #[test]
    fn parse_which_a_returns_precedence_ordered_paths() {
        let out = "__cys_probe_begin__\n/Users/x/.local/bin/cys\n/opt/homebrew/bin/cys\n\n\
/usr/local/bin/cys\n__cys_probe_end__\n";
        assert_eq!(
            parse_which_a(out, PROBE_BEGIN_MARK, PROBE_END_MARK).unwrap(),
            vec![
                "/Users/x/.local/bin/cys".to_string(),
                "/opt/homebrew/bin/cys".to_string(),
                "/usr/local/bin/cys".to_string(),
            ]
        );
    }

    /// ★C4(4R) 표식 대칭 회귀 핀: **시작 표식 바깥의 줄은 측정에 들어오지 않는다.**
    /// 3R 은 끝 표식만 넣어 '완주 여부'는 잡았지만 앞쪽 rc 배너가 목록 1순위를 차지하는 것은
    /// 막지 못했다(adv7). 그리고 표식이 없거나 순서가 어긋나면 **측정 실패**여야 한다.
    #[test]
    fn parse_which_a_only_adopts_lines_between_the_two_marks() {
        // ① 시작 표식 앞의 절대경로 줄(로그인 rc 배너)은 목록에 들어오지 않는다.
        let noisy = "/opt/corp/toolchain/env\n__cys_probe_begin__\n/usr/local/bin/cys\n__cys_probe_end__\n";
        assert_eq!(
            parse_which_a(noisy, PROBE_BEGIN_MARK, PROBE_END_MARK).unwrap(),
            vec!["/usr/local/bin/cys".to_string()],
            "시작 표식 앞의 잡음이 1순위를 차지하면 정상 설치가 그림자로 뒤집힌다"
        );
        // ② 끝 표식 뒤의 줄도 마찬가지.
        let trailing = "__cys_probe_begin__\n/usr/local/bin/cys\n__cys_probe_end__\n/opt/after/cys\n";
        assert_eq!(
            parse_which_a(trailing, PROBE_BEGIN_MARK, PROBE_END_MARK).unwrap(),
            vec!["/usr/local/bin/cys".to_string()]
        );
        // ③ 표식 부재·순서 역전은 '빈 목록'이 아니라 **측정 실패**다(헌장: 측정 불능 ≠ 통과).
        assert!(parse_which_a("/usr/local/bin/cys\n", PROBE_BEGIN_MARK, PROBE_END_MARK).is_err());
        assert!(parse_which_a(
            "__cys_probe_end__\n/usr/local/bin/cys\n__cys_probe_begin__\n",
            PROBE_BEGIN_MARK,
            PROBE_END_MARK
        )
        .is_err());
        // ④ (adv1) 공백을 포함한 줄은 경로가 아니다 — zsh 함수 래퍼 본문이 가짜 그림자가 됐다.
        let wrapper = "__cys_probe_begin__\ncys () {\n\t/opt/foo/cys --wrap \"$@\"\n}\n\
/usr/local/bin/cys\n__cys_probe_end__\n";
        assert_eq!(
            parse_which_a(wrapper, PROBE_BEGIN_MARK, PROBE_END_MARK).unwrap(),
            vec!["/usr/local/bin/cys".to_string()],
            "함수 래퍼 본문이 경로로 격상되면 존재하지 않는 경로를 지우라고 안내하게 된다"
        );
        // ⑤ (C5) cys 구간과 cysd 구간이 서로 섞이지 않는다 — 표식 전체 동일성 비교.
        let both = "__cys_probe_begin__\n/a/cys\n__cys_probe_end__\n\
__cys_probe_begin_d__\n/b/cysd\n__cys_probe_end_d__\n";
        assert_eq!(
            parse_which_a(both, PROBE_BEGIN_MARK, PROBE_END_MARK).unwrap(),
            vec!["/a/cys".to_string()]
        );
        assert_eq!(
            parse_which_a(both, PROBE_BEGIN_MARK_D, PROBE_END_MARK_D).unwrap(),
            vec!["/b/cysd".to_string()]
        );
    }

    #[test]
    fn plan_cli_install_refuses_translocated_and_backup() {
        // translocated → Err
        assert!(plan_cli_install(
            std::path::Path::new("/private/var/folders/x/AppTranslocation/Y/d/cys.app/Contents/MacOS"),
            "/usr/local/bin",
            "S"
        ).is_err());
        // backup → Err
        assert!(plan_cli_install(
            std::path::Path::new("/Applications/cys.app.bak-044/Contents/MacOS"),
            "/usr/local/bin",
            "S"
        ).is_err());
    }

    #[test]
    fn autoregister_allowed_only_canonical() {
        // 무음 launchd 자동등록은 Canonical 만 허용한다. 예전에는 plan_cli_install 이 NonStandard 를
        // 경고만 하고 허용해 의도적 divergence 였으나, D5(2026-08-23)로 저쪽도 거부하면서 판정이 수렴했다.
        // NonStandard(~/Downloads·/Volumes 등)도 거부 — 휘발/이동 경로가 plist 에 각인되면 언마운트·삭제
        // 시 죽은 경로 데몬 무한 스폰(리뷰어1 F1). 비-Canonical 은 ensure_daemon 런타임 폴백으로 안전.
        assert!(autoregister_allowed(&BundleKind::Canonical), "정규 번들(/Applications·~/Applications)만 자동등록 허용");
        assert!(!autoregister_allowed(&BundleKind::Translocated), "임시 경로는 자동등록 거부");
        assert!(!autoregister_allowed(&BundleKind::Backup), "백업 번들은 자동등록 거부");
        assert!(!autoregister_allowed(&BundleKind::NonStandard), "비표준(Downloads·USB 등)도 자동등록 거부");
    }

    // ── T4: 부트 안전모드 감지 게이트 ─────────────────────────────────────
    #[test]
    fn boot_path_verdict_positive_and_negative_cases() {
        use std::path::Path;
        // 양성 3케이스(비-Canonical=안전모드 진입) — escape env 없음(false).
        assert_eq!(
            boot_path_verdict(
                Path::new("/private/var/folders/ab/AppTranslocation/CD12/d/cys.app/Contents/MacOS/cys-app"),
                false,
            ),
            BootPathVerdict::Translocated,
            "AppTranslocation 임시 경로 = Translocated",
        );
        assert_eq!(
            boot_path_verdict(
                Path::new("/Volumes/cys 0.12.91/cys.app/Contents/MacOS/cys-app"),
                false,
            ),
            BootPathVerdict::NonCanonical,
            "DMG(/Volumes) 직실행 = NonCanonical",
        );
        assert_eq!(
            boot_path_verdict(
                Path::new("/Users/x/Downloads/cys.app/Contents/MacOS/cys-app"),
                false,
            ),
            BootPathVerdict::NonCanonical,
            "임의(Downloads) 경로 = NonCanonical",
        );
        // 음성 2케이스(Canonical=정상 부트 그대로).
        assert_eq!(
            boot_path_verdict(
                Path::new("/Applications/cys.app/Contents/MacOS/cys-app"),
                false,
            ),
            BootPathVerdict::Canonical,
            "/Applications 정규 설치 = Canonical",
        );
        assert_eq!(
            boot_path_verdict(
                Path::new("/Users/x/dev/cys/target/release/cys-app"),
                true,
            ),
            BootPathVerdict::Canonical,
            "CYS_ALLOW_NONCANONICAL=1(escape env) = 무조건 Canonical(개발·CI 자기감금 방지)",
        );
    }

    #[test]
    fn boot_path_verdict_escape_overrides_and_user_applications() {
        use std::path::Path;
        // ~/Applications 도 Canonical(정규 allowlist).
        assert_eq!(
            boot_path_verdict(
                Path::new("/Users/x/Applications/cys.app/Contents/MacOS/cys-app"),
                false,
            ),
            BootPathVerdict::Canonical,
        );
        // escape env 는 translocation 경로마저 Canonical 로 덮는다(무조건 = 최우선 단락).
        assert_eq!(
            boot_path_verdict(
                Path::new("/private/var/folders/ab/AppTranslocation/x/cys.app/Contents/MacOS/cys-app"),
                true,
            ),
            BootPathVerdict::Canonical,
        );
        // escape 없는 개발 target/ 는 NonCanonical(하네스가 env 로 스스로 풀어야 함).
        assert_eq!(
            boot_path_verdict(
                Path::new("/Users/x/dev/cys/target/debug/cys-app"),
                false,
            ),
            BootPathVerdict::NonCanonical,
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn translocation_guidance_carries_recovery_steps() {
        // 안내는 ①Applications 드래그 ②구버전 종료·교체 ③xattr quarantine 제거를 모두 담아야 한다.
        let g = translocation_guidance(BootPathVerdict::Translocated);
        assert!(g.contains("Applications"), "① Applications 드래그 설치 안내 포함");
        assert!(g.contains("구버전") && g.contains("종료"), "② 구버전 종료·교체 안내 포함");
        assert!(
            g.contains("xattr -d com.apple.quarantine /Applications/cys.app"),
            "③ quarantine 제거 명령 포함",
        );
        // NonCanonical 도 동일 복구 절차를 안내한다(원인 문구만 일반화).
        let n = translocation_guidance(BootPathVerdict::NonCanonical);
        assert!(n.contains("xattr -d com.apple.quarantine /Applications/cys.app"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn boot_verdict_command_feeds_pull_path() {
        // 프론트 pull 경로(emit-before-listen 회피)의 백엔드 반쪽을 커맨드 레벨로 검증한다: start()가
        // invoke("boot_verdict")로 받는 값이 안전모드면 Some(안내)·정상이면 None 이어야 안내 표시가 성립.
        // 테스트 프로세스 exe(target/…/deps/cys_app-*)는 비정규 경로 → escape env 없으면 Some.
        // CYS_ALLOW_NONCANONICAL 은 이 커맨드 외 어떤 테스트도 읽지 않아 병렬 간섭 없음.
        std::env::remove_var("CYS_ALLOW_NONCANONICAL");
        let g = boot_verdict();
        assert!(g.is_some(), "비정규 실행(test 하네스 경로)에서 pull 은 안내 문구를 반환");
        assert!(
            g.unwrap().contains("xattr -d com.apple.quarantine /Applications/cys.app"),
            "pull 이 반환한 안내에 복구 명령 포함(프론트 stickyToast 본문)",
        );
        std::env::set_var("CYS_ALLOW_NONCANONICAL", "1");
        assert!(boot_verdict().is_none(), "escape env 에서는 None(정상 부트 — 안내 미표시)");
        std::env::remove_var("CYS_ALLOW_NONCANONICAL");
    }

    /// ★ATOMIC-1 짝 회귀 핀(2026-08-01 실사고): 반쪽 번들 기동 점검이 **거짓 경보를 내지 않고**
    /// **진짜 결손은 이름으로 말하는지**를 커맨드 층위에서 고정한다.
    /// 실행 프로세스(test 하네스)는 번들 밖이라 `bundle_integrity()` 는 None 이어야 한다 —
    /// 여기서 Some 이 나오면 모든 개발 빌드가 손상 경보를 띄운다(가장 비싼 오탐).
    #[cfg(target_os = "macos")]
    #[test]
    fn bundle_integrity_is_silent_outside_a_bundle_and_names_defects_inside_one() {
        assert!(
            bundle_integrity().is_none(),
            "번들 밖 실행(개발 빌드·테스트 하네스)에서는 어떤 경보도 내면 안 된다"
        );
        // 번들 안 판정은 순수 함수 조합으로 검사한다(프로세스 exe 를 옮길 수는 없으므로).
        // 사고 상태(Info.plist 유실)를 그대로 만들어, 탐지가 꺼지지 않고 결손을 지목하는지 본다.
        let base = std::env::temp_dir().join(format!("cys-app-integ-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let app = base.join("cys.app");
        std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        let exe = app.join("Contents/MacOS/cys-app");
        std::fs::write(&exe, b"x").unwrap();
        // Info.plist 없음 = 실사고 최종 상태.
        let found = cys::app_bundle::enclosing_bundle(&exe).expect("레이아웃만으로 번들을 지목해야 한다");
        let defects = cys::app_bundle::verify(&found, &cys::app_bundle::VerifySpec::installed());
        assert!(
            defects.contains(&cys::app_bundle::BundleDefect::InfoPlistMissing),
            "가장 파괴적인 손상이 '판정 불가'로 새면 안 된다: {defects:?}"
        );
        let msg = cys::app_bundle::damaged_bundle_guidance(&found, &defects);
        assert!(msg.contains("Info.plist") && msg.contains("휴지통"), "원인 + 복구 절차");
        let _ = std::fs::remove_dir_all(&base);
    }

    // ★D5(2026-08-23): NonStandard 는 '경고 후 진행'에서 **거부**로 승격됐다. root 소유 심볼릭이
    // 사용자 쓰기 가능한 임의 경로를 가리키는 상태를 만들지 않는다. 이 테스트는 그 승격을 못박는다.
    #[test]
    fn plan_cli_install_refuses_nonstandard_and_names_actual_path() {
        // CliInstallPlan 은 Debug 를 파생하지 않으므로(경로만 담는 내부 계획) match 로 받는다.
        let err = match plan_cli_install(
            std::path::Path::new("/Users/x/Downloads/cys.app/Contents/MacOS"),
            "/usr/local/bin",
            "S"
        ) {
            Ok(_) => panic!("nonstandard 는 거부되어야 한다 — 경고 후 진행으로 되돌아갔다"),
            Err(e) => e,
        };
        // 사용자가 원인을 알 수 있게 **실제 현재 경로**와 다음 조치를 함께 준다.
        assert!(err.contains("/Users/x/Downloads/cys.app"), "실제 번들 경로를 알려야 한다: {err}");
        assert!(err.contains("Applications"), "다음 조치(Applications로 이동) 안내가 있어야 한다: {err}");
    }

    // ★MINOR-6(2026-08-25): D5 의 거부 근거("root 링크가 사용자 쓰기 가능 경로를 가리키면 안 된다")는
    // classify_bundle_dir 의 ends_with("/Applications") 판정 때문에 실제로는 성립하지 않았다 —
    // /tmp/Applications · ~/Downloads/Applications 같은 **사용자가 직접 만드는** 디렉터리가 Canonical
    // 로 통과했다. classify_bundle_dir 은 autoregister·boot 게이트가 공유하므로 건드리지 않고,
    // 설치 전용 엄격 판정을 덧댄다.
    #[test]
    fn strict_install_bundle_ok_accepts_only_the_two_real_applications_dirs() {
        use std::path::Path;
        // ★BLOCK-2/3(2026-08-25 5R) 더미 홈은 `/Users/x/` 형태다 — scripts/secret-scan.sh 의 허용 목록
        // (`/Users/(user|x|youruser|USERNAME|runner|home)`)이자 이 파일의 기존 관례다. `/tmp/*` 로
        // 옮기지 않은 이유: 바로 아래 반례가 `/tmp/Applications` 이므로 홈까지 /tmp 로 옮기면
        // '홈 아래 Applications'(정답)와 '사용자가 만든 Applications 유사 경로'(반례)가 같은 뿌리를
        // 공유해 이 테스트가 검사하려던 구분 자체가 사라진다.
        let home = Path::new("/Users/x");
        assert!(strict_install_bundle_ok(
            Path::new("/Applications/cys.app/Contents/MacOS"),
            home
        ));
        assert!(strict_install_bundle_ok(
            Path::new("/Users/x/Applications/cys.app/Contents/MacOS"),
            home
        ));
        // ★반례: classify_bundle_dir 은 이 셋을 전부 Canonical 로 본다(그게 결함이었다).
        for bad in [
            "/tmp/Applications/cys.app/Contents/MacOS",
            "/Users/x/Downloads/Applications/cys.app/Contents/MacOS",
            "/Applications/Utilities/Applications/cys.app/Contents/MacOS",
            // 다른 사용자의 홈 아래 Applications — 위 home 과 뿌리가 다르므로 거부되어야 한다.
            "/Users/user/Applications/cys.app/Contents/MacOS",
        ] {
            assert_eq!(
                classify_bundle_dir(Path::new(bad)),
                BundleKind::Canonical,
                "전제 확인: 이 경로는 classify_bundle_dir 상 Canonical 이다 — {bad}"
            );
            assert!(
                !strict_install_bundle_ok(Path::new(bad), home),
                "사용자가 만들 수 있는 Applications 유사 경로는 거부되어야 한다: {bad}"
            );
        }
        // 번들 구조가 어긋난 입력도 거부(cys.app 이 아니거나 Contents/MacOS 가 아님).
        assert!(!strict_install_bundle_ok(
            Path::new("/Applications/Other.app/Contents/MacOS"),
            home
        ));
        assert!(!strict_install_bundle_ok(Path::new("/Applications/cys.app"), home));
    }

    #[test]
    fn plan_cli_install_refuses_applications_lookalike_directories() {
        for bad in [
            "/tmp/Applications/cys.app/Contents/MacOS",
            "/Users/x/Downloads/Applications/cys.app/Contents/MacOS",
            "/Applications/Utilities/Applications/cys.app/Contents/MacOS",
        ] {
            let r = plan_cli_install(std::path::Path::new(bad), "/usr/local/bin", "S");
            let err = match r {
                Ok(_) => panic!("Applications 유사 경로가 설치를 통과했다: {bad}"),
                Err(e) => e,
            };
            assert!(err.contains("Applications"), "다음 조치 안내가 있어야 한다: {err}");
        }
        // 진짜 /Applications 는 그대로 통과(회귀 핀).
        assert!(plan_cli_install(
            std::path::Path::new("/Applications/cys.app/Contents/MacOS"),
            "/usr/local/bin",
            "S"
        )
        .is_ok());
        // 이 기계의 실제 홈 Applications 도 통과해야 한다(엄격 판정이 과하게 잠기지 않았는가).
        let home_bundle = cys::home_dir().join("Applications/cys.app/Contents/MacOS");
        assert!(
            plan_cli_install(&home_bundle, "/usr/local/bin", "S").is_ok(),
            "~/Applications 설치가 막혔다: {}",
            home_bundle.display()
        );
    }

    #[test]
    fn plan_cli_install_canonical_has_no_location_warning() {
        let plan = plan_cli_install(
            std::path::Path::new("/Applications/cys.app/Contents/MacOS"),
            "/usr/local/bin",
            "S"
        ).expect("정규 번들은 진행");
        assert!(plan.warnings.iter().all(|w| !w.contains("표준 위치")));
        // osascript 인자는 do shell script + 승격 + 멱등 스크립트를 감싼다(AppleScript 큰따옴표 리터럴)
        assert!(plan.osascript_arg.starts_with("do shell script \""));
        assert!(plan.osascript_arg.ends_with("\" with administrator privileges"));
    }

    #[test]
    fn applescript_str_escapes_backslash_and_doublequote() {
        assert_eq!(applescript_str("/usr/local/bin"), "\"/usr/local/bin\"");
        assert_eq!(applescript_str("a\"b"), "\"a\\\"b\"");
        assert_eq!(applescript_str("a\\b"), "\"a\\\\b\"");
    }

    // 회귀 가드: osascript 인자는 AppleScript 큰따옴표 리터럴로 감싸야 한다(작은따옴표면 -2741로
    // 모든 호출이 admin 프롬프트 전에 실패 = dead-on-arrival). 내부 셸 경로는 작은따옴표 유지.
    #[test]
    fn osascript_arg_wraps_shell_in_applescript_double_quotes() {
        let plan = plan_cli_install(
            std::path::Path::new("/Applications/cys.app/Contents/MacOS"),
            "/usr/local/bin",
            "S",
        )
        .unwrap();
        assert!(plan.osascript_arg.starts_with("do shell script \""));
        assert!(plan.osascript_arg.ends_with("\" with administrator privileges"));
        assert!(!plan.osascript_arg.starts_with("do shell script '"));
        assert!(plan.osascript_arg.contains("'/usr/local/bin/cys'"));
        assert!(plan.osascript_arg.contains("ln -sfn"));
    }

    // ── D3: 설치 등급(installed / installed_shadowed / unverified) ────────
    #[test]
    fn classify_install_status_installed_only_when_target_is_first() {
        let v = classify_install_status(
            &WhichProbe::Completed(vec!["/usr/local/bin/cys".into()]),
            "/usr/local/bin/cys",
            "zsh",
        );
        assert_eq!(v.status, "installed");
        assert_eq!(v.shadowed_by, None);
        assert!(v.warnings.is_empty(), "성공에는 경고가 붙지 않는다");
        assert_eq!(v.effective_cys.as_deref(), Some("/usr/local/bin/cys"));
    }

    #[test]
    fn classify_install_status_shadowed_when_other_cys_precedes() {
        let v = classify_install_status(
            &WhichProbe::Completed(vec![
                "/opt/homebrew/bin/cys".into(),
                "/usr/local/bin/cys".into(),
            ]),
            "/usr/local/bin/cys",
            "zsh",
        );
        assert_eq!(v.status, "installed_shadowed");
        assert_eq!(v.shadowed_by.as_deref(), Some("/opt/homebrew/bin/cys"));
        assert!(v.warnings.iter().any(|w| w.contains("/opt/homebrew/bin/cys")),
            "무엇이 가리는지 경로를 알려야 한다");
        // ★MAJOR-4: 잰 셸을 밝힌다(예전 문구는 'PATH 앞쪽'이라는 전칭 주장이었다).
        assert!(v.warnings[0].contains("zsh"), "어느 셸 기준인지 밝혀야 한다: {}", v.warnings[0]);
    }

    // ★헌장: "측정 불능은 어떤 게이트에서도 통과가 아니다". which 가 죽거나 매달려도 '설치 완료'로
    // 올라가면 안 된다 — 예전 `.ok()`+`unwrap_or_default()` 경로가 정확히 그 사고였다.
    #[test]
    fn classify_install_status_unverified_on_measurement_failure_or_empty() {
        let failed = classify_install_status(
            &WhichProbe::Unmeasured("zsh 5초 타임아웃".into()),
            "/usr/local/bin/cys",
            "zsh",
        );
        assert_eq!(failed.status, "unverified");
        assert_eq!(failed.shadowed_by, None);
        assert!(failed.warnings.iter().any(|w| w.contains("타임아웃")), "사유를 사용자에게 전달");

        // 측정은 됐지만 PATH 에서 cys 를 못 찾은 경우도 '확인됨'이 아니다.
        let empty = classify_install_status(&WhichProbe::Completed(vec![]), "/usr/local/bin/cys", "zsh");
        assert_eq!(empty.status, "unverified");
        assert_eq!(empty.effective_cys, None);

        // ★MINOR-9: 같은 unverified 라도 원인이 둘이다. UI·문서가 "검증 명령 실패 또는 응답 없음"
        // 으로 **단정**했던 오안내의 뿌리 — 경고문 접두를 안정된 판별자로 고정해 분기를 노출한다.
        assert!(
            failed.warnings[0].starts_with("PATH 확인 실패:"),
            "측정 실패 분기의 신호가 없다: {}",
            failed.warnings[0]
        );
        assert!(
            empty.warnings[0].starts_with("PATH 확인 결과:"),
            "측정 성공 + 미발견 분기의 신호가 없다: {}",
            empty.warnings[0]
        );
        assert!(
            empty.warnings[0].contains("정상 실행됐지만"),
            "검증 명령이 실패했다고 오단정하면 안 된다: {}",
            empty.warnings[0]
        );
        // ★MAJOR-4: 무엇으로 쟀는지(로그인 셸 이름)를 밝힌다 — 전칭 'PATH 1순위' 주장 금지.
        for v in [&failed, &empty] {
            assert!(
                v.warnings[0].contains("zsh"),
                "어느 셸로 쟀는지 밝혀야 한다: {}",
                v.warnings[0]
            );
        }
    }

    // ── 계약 v2: unverified 의 기계 판별자(unverified_reason) ────────────
    // ★산문은 계약이 될 수 없다. MINOR-9 는 "경고문 첫 구절을 안정 판별자로 고정한다"고 선언했지만
    // 소비자는 접두가 아니라 문장 속 어절을 정규식으로 봤고, 같은 warnings 배열에 백업 통보문이
    // 합류해 판정 대상 문자열이 오염됐다. 판별을 필드로 올리고 그 불변식을 여기서 못박는다.
    #[test]
    fn unverified_reason_is_machine_readable_and_only_set_when_unverified() {
        let probe_failed = classify_install_status(
            &WhichProbe::Unmeasured("zsh 5초 타임아웃".into()),
            "/usr/local/bin/cys",
            "zsh",
        );
        let not_on_path =
            classify_install_status(&WhichProbe::Completed(vec![]), "/usr/local/bin/cys", "zsh");
        let installed = classify_install_status(
            &WhichProbe::Completed(vec!["/usr/local/bin/cys".into()]),
            "/usr/local/bin/cys",
            "zsh",
        );
        let shadowed = classify_install_status(
            &WhichProbe::Completed(vec![
                "/opt/homebrew/bin/cys".into(),
                "/usr/local/bin/cys".into(),
            ]),
            "/usr/local/bin/cys",
            "zsh",
        );

        assert_eq!(probe_failed.unverified_reason, Some(UNVERIFIED_PROBE_FAILED));
        assert_eq!(not_on_path.unverified_reason, Some(UNVERIFIED_NOT_ON_PATH));
        assert_eq!(installed.unverified_reason, None);
        assert_eq!(shadowed.unverified_reason, None);
        // 값 자체가 계약이다 — 오타 나면 UI 분기가 통째로 죽는다.
        assert_eq!(UNVERIFIED_PROBE_FAILED, "probe_failed");
        assert_eq!(UNVERIFIED_NOT_ON_PATH, "not_on_path");
        // 불변식: unverified 일 때만 Some.
        for v in [&probe_failed, &not_on_path, &installed, &shadowed] {
            assert_eq!(
                v.unverified_reason.is_some(),
                v.status == "unverified",
                "unverified 가 아닌데 사유가 붙었거나 그 반대다: {} / {:?}",
                v.status,
                v.unverified_reason
            );
        }
    }

    // TS 가 보는 것은 이 JSON 뿐이다 — 키 이름(snake_case)과 null 표현을 고정한다.
    #[test]
    fn install_report_serializes_unverified_reason_for_the_ui() {
        let mk = |status: &str, reason: Option<&str>| InstallCliReport {
            ok: status == "installed",
            status: status.to_string(),
            target_dir: "/usr/local/bin".into(),
            cys_link: "/usr/local/bin/cys".into(),
            cysd_link: "/usr/local/bin/cysd".into(),
            source_cys: "/Applications/cys.app/Contents/MacOS/cys".into(),
            effective_cys: None,
            shadowed_by: None,
            unverified_reason: reason.map(|r| r.to_string()),
            warnings: vec![],
        };
        let j = serde_json::to_value(mk("unverified", Some(UNVERIFIED_PROBE_FAILED))).unwrap();
        assert_eq!(j["unverified_reason"], serde_json::json!("probe_failed"));
        let j = serde_json::to_value(mk("unverified", Some(UNVERIFIED_NOT_ON_PATH))).unwrap();
        assert_eq!(j["unverified_reason"], serde_json::json!("not_on_path"));
        let j = serde_json::to_value(mk("installed", None)).unwrap();
        assert!(
            j.get("unverified_reason").is_some(),
            "필드는 항상 존재해야 한다(없으면 TS 가 undefined 와 null 을 구분 못 한다): {j}"
        );
        assert!(j["unverified_reason"].is_null(), "성공에는 사유가 없다: {j}");
    }

    // ── MINOR-N2/N5: 검증 셸의 종료 상태를 버리지 않는다 ─────────────────
    // 예전 코드는 `Ok((_, stdout))` 로 성공 플래그를 폐기해, rc=1 + 빈 stdout 을 Completed(vec![]) 로
    // 접었다. 그 결과 "검증 명령은 정상 실행됐지만 PATH에서 못 찾았다"는 거짓 진술이 나가고 UI 는
    // 셸 설정에 PATH 를 추가하라는 틀린 안내를 했다.
    #[test]
    fn interpret_which_probe_never_folds_a_failed_shell_into_an_empty_result() {
        let m = |s: &str| format!("__cys_probe_begin__\n{s}__cys_probe_end__\n");
        // (1) rc 비정상 + 빈 stdout = /bin/tcsh -lc 의 실측 형태 → 측정 실패여야 한다.
        match interpret_which_probe(false, "", "tcsh", PROBE_BEGIN_MARK, PROBE_END_MARK) {
            WhichProbe::Unmeasured(reason) => {
                assert!(reason.contains("tcsh"), "무엇으로 쟀는지 밝혀야 한다: {reason}");
            }
            WhichProbe::Completed(v) => {
                panic!("rc!=0 을 '측정 성공 + 결과 없음'으로 접으면 안 된다: {v:?}")
            }
        }
        // (2) rc 는 정상인데 표식이 없다 = 셸이 명령을 끝까지 돌리지 않았다 → 측정 실패.
        assert!(
            matches!(
                interpret_which_probe(
                    true,
                    "/usr/local/bin/cys\n",
                    "zsh",
                    PROBE_BEGIN_MARK,
                    PROBE_END_MARK
                ),
                WhichProbe::Unmeasured(_)
            ),
            "완료 표식이 없으면 측정 성공으로 치면 안 된다"
        );
        // (2b · C4) rc 정상 + 끝 표식만 있고 **시작 표식이 없다** → 역시 측정 실패.
        assert!(
            matches!(
                interpret_which_probe(
                    true,
                    "/usr/local/bin/cys\n__cys_probe_end__\n",
                    "zsh",
                    PROBE_BEGIN_MARK,
                    PROBE_END_MARK
                ),
                WhichProbe::Unmeasured(_)
            ),
            "시작 표식이 없으면 측정 구간을 특정할 수 없다 = 측정 실패"
        );
        // (3) 표식 + rc 정상 + 경로 없음 = 진짜 '못 찾음'(PATH 문제). zsh 는 못 찾으면 stdout 에
        //     'cys not found' 를 찍는다(실측) — 절대경로가 아니라 parse_which_a 가 걸러낸다.
        match interpret_which_probe(
            true,
            &m("cys not found\n"),
            "zsh",
            PROBE_BEGIN_MARK,
            PROBE_END_MARK,
        ) {
            WhichProbe::Completed(v) => assert!(v.is_empty(), "잡음이 경로로 격상되면 안 된다: {v:?}"),
            WhichProbe::Unmeasured(r) => panic!("정상 측정을 실패로 접으면 안 된다: {r}"),
        }
        // (4) 표식 + 경로 = 정상 측정. 표식 줄은 목록에 섞이지 않는다.
        match interpret_which_probe(
            true,
            &m("/usr/local/bin/cys\n"),
            "zsh",
            PROBE_BEGIN_MARK,
            PROBE_END_MARK,
        ) {
            WhichProbe::Completed(v) => assert_eq!(v, vec!["/usr/local/bin/cys".to_string()]),
            WhichProbe::Unmeasured(r) => panic!("정상 측정을 실패로 접으면 안 된다: {r}"),
        }
        // 프로브 명령에 표식 두 쌍이 실제로 박혀 있어야 (3)(4)와 C5 가 성립한다.
        let cmd = which_probe_command();
        for mark in [
            PROBE_BEGIN_MARK,
            PROBE_END_MARK,
            PROBE_BEGIN_MARK_D,
            PROBE_END_MARK_D,
        ] {
            assert!(cmd.contains(mark), "프로브 명령에 표식 {mark} 누락: {cmd}");
        }
        assert!(
            cmd.starts_with(&format!("echo {PROBE_BEGIN_MARK}")),
            "시작 표식이 which 보다 먼저 나와야 한다: {cmd}"
        );
    }

    // ★실물 셸 재현: macOS 동봉 csh 계열은 `-lc` 를 받지 못한다(둘 다 /etc/shells 등재 = $SHELL 로
    // 실제 존재할 수 있다). 수리 전 코드는 이 결과를 '설치됐지만 PATH에 없음'으로 오보고했다.
    #[test]
    fn real_csh_family_login_shell_probe_is_measurement_failure() {
        let cmd = which_probe_command();
        let mut checked = 0;
        for sh in ["/bin/tcsh", "/bin/csh"] {
            if !std::path::Path::new(sh).exists() {
                continue;
            }
            checked += 1;
            let pair = run_which_probe(sh, &cmd, sh);
            match pair.cys {
                WhichProbe::Unmeasured(_) => {}
                WhichProbe::Completed(v) => {
                    panic!("{sh} 는 -lc 를 받지 못한다 — 측정 성공으로 접으면 안 된다: {v:?}")
                }
            }
            // (C5) cysd 축도 같은 실패를 봐야 한다 — 한 셸 실행이 실패했는데 한쪽만 성공일 수 없다.
            assert!(
                matches!(pair.cysd, WhichProbe::Unmeasured(_)),
                "{sh} 실패인데 cysd 축만 측정 성공으로 접혔다"
            );
        }
        assert!(checked > 0, "macOS 라면 csh 계열이 하나는 있어야 한다(전제 확인)");
        // 폴백 판정: csh 계열만 대체 셸을 준다. 표준 셸의 실패는 rc·환경 문제라 재시도해도 같다.
        assert_eq!(probe_fallback_shell("/bin/tcsh"), Some("/bin/zsh"));
        assert_eq!(probe_fallback_shell("/bin/csh"), Some("/bin/zsh"));
        assert_eq!(probe_fallback_shell("/bin/zsh"), None);
        assert_eq!(probe_fallback_shell("/bin/bash"), None);
        assert_eq!(probe_fallback_shell("/opt/homebrew/bin/fish"), None);
    }

    // 정상 셸에서는 '찾지 못함'이 측정 실패로 오분류되지 않아야 한다(반대 방향 회귀 핀).
    #[test]
    fn real_zsh_probe_reports_not_found_as_a_successful_measurement() {
        if !std::path::Path::new("/bin/zsh").exists() {
            return;
        }
        let cmd = format!(
            "echo {PROBE_BEGIN_MARK}; which -a cys-no-such-binary-xyz; echo {PROBE_END_MARK}; \
echo {PROBE_BEGIN_MARK_D}; which -a cysd-no-such-binary-xyz; echo {PROBE_END_MARK_D}"
        );
        let pair = run_which_probe("/bin/zsh", &cmd, "zsh");
        match pair.cys {
            WhichProbe::Completed(v) => assert!(v.is_empty(), "없는 바이너리인데 경로가 나왔다: {v:?}"),
            WhichProbe::Unmeasured(r) => panic!("정상 로그인 셸 측정이 실패로 접혔다: {r}"),
        }
        // (C5) cysd 축도 같은 실행에서 정상 측정으로 잡혀야 한다.
        match pair.cysd {
            WhichProbe::Completed(v) => assert!(v.is_empty(), "없는 바이너리인데 경로가 나왔다: {v:?}"),
            WhichProbe::Unmeasured(r) => panic!("cysd 축 측정이 실패로 접혔다: {r}"),
        }
    }

    // ── MAJOR-N1: 부분 성공은 부분 성공으로 보고한다 ─────────────────────
    #[test]
    fn install_failure_message_carries_the_moved_paths_but_no_command_prose() {
        let base = "심볼릭 생성 실패: mv: rename /usr/local/bin/cysd: Operation not permitted";
        // 옮겨진 것이 없으면 문구를 늘리지 않는다.
        assert_eq!(install_failure_message(base, &[]), base);
        let msg = install_failure_message(
            base,
            &[(
                "/usr/local/bin/cys".to_string(),
                "/usr/local/bin/cys.cys-backup-1756000000".to_string(),
            )],
        );
        assert!(msg.starts_with(base), "원래 실패 사유를 지우면 안 된다: {msg}");
        assert!(msg.contains("/usr/local/bin/cys.cys-backup-1756000000"), "{msg}");
        assert!(msg.contains("/usr/local/bin/cys → "), "어느 원본이 어디로 갔는지가 사실이다: {msg}");
        // ★G2(5R) 되돌리는 **명령 문장**은 UI 가 조립한다 — 백엔드가 만들면 같은 사실이
        // cli_install_status.backups 를 읽은 UI 토스트와 겹쳐 두 벌로 나간다.
        assert!(!msg.contains("sudo "), "복구 명령 산문이 백엔드에 남아 있다(G2 회귀): {msg}");
    }

    // ★실물 셸 재현(요구): 스크립트가 **중간에** 실패하는 시나리오를 sh 로 실제로 돌려, 그 시점의
    // 에러 문자열에 이미 옮겨진 백업 경로가 들어가는지 단언한다. 수리 전 코드는 rc!=0 이면 백업
    // 보고 루프에 닿기 전에 return 했으므로 이 문자열이 만들어질 수조차 없었다.
    #[cfg(target_os = "macos")]
    #[test]
    fn partial_install_failure_reports_the_backup_that_already_moved() {
        use std::process::Command;
        let root = std::env::temp_dir().join(format!(
            "cys-n1-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let target_dir = root.join("bin");
        let src_dir = root.join("cys.app/Contents/MacOS");
        std::fs::create_dir_all(&target_dir).unwrap();
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::write(src_dir.join("cys"), b"src-cys").unwrap();
        std::fs::write(src_dir.join("cysd"), b"src-cysd").unwrap();
        // 남의 실체 바이너리(심볼릭 아님) 둘. cysd 는 immutable 로 잠가 mv 를 거부시킨다
        // (실측: chflags uchg → `mv: rename …: Operation not permitted`, rc=1).
        std::fs::write(target_dir.join("cys"), b"other-cys").unwrap();
        std::fs::write(target_dir.join("cysd"), b"other-cysd").unwrap();
        let cysd_path = target_dir.join("cysd");
        assert!(Command::new("/usr/bin/chflags")
            .arg("uchg")
            .arg(&cysd_path)
            .status()
            .unwrap()
            .success());

        let stamp = "TESTSTAMP";
        let td = target_dir.to_string_lossy().to_string();
        // 프로덕션과 같은 순서: 사전 관측 → 백업 계획 → 스크립트 실행 → 재관측 → 문구 합성.
        let pre: Vec<LinkProbe> = ["cys", "cysd"]
            .iter()
            .map(|n| probe_link(&format!("{td}/{n}")))
            .collect();
        let planned = plan_install_backups(&pre, stamp);
        assert_eq!(planned.len(), 2, "전제: 둘 다 백업 대상이다");

        let script = build_install_script(&src_dir.join("cys"), &src_dir.join("cysd"), &td, stamp);
        let out = Command::new("/bin/sh").arg("-c").arg(&script).output().unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let observed = observe_existing_backups(&planned);
        let msg = install_failure_message(&format!("심볼릭 생성 실패: {stderr}"), &observed);

        // 뒷정리를 먼저 예약하지 못하므로(패닉 시 잠금 잔존) 단언 전에 푼다.
        let _ = Command::new("/usr/bin/chflags")
            .arg("nouchg")
            .arg(&cysd_path)
            .status();
        let cys_bak = format!("{td}/cys.cys-backup-{stamp}");
        let cys_bak_exists = std::path::Path::new(&cys_bak).exists();
        let cys_is_symlink = std::fs::symlink_metadata(format!("{td}/cys"))
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false);
        let _ = std::fs::remove_dir_all(&root);

        assert!(!out.status.success(), "전제: 스크립트는 중간에 실패해야 한다 (stderr={stderr})");
        assert!(cys_bak_exists, "전제: cys 는 이미 백업으로 옮겨졌다");
        assert!(cys_is_symlink, "전제: cys 링크까지 만들어진 부분 성공 상태다");
        assert_eq!(observed.len(), 1, "실제로 존재하는 백업만 보고한다: {observed:?}");
        assert!(msg.contains(&cys_bak), "옮겨진 백업 경로가 에러 문구에 없다: {msg}");
        assert!(
            msg.contains(&format!("{td}/cys → {cys_bak}")),
            "어느 원본이 어디로 갔는지(사실)가 없다: {msg}"
        );
        // ★G2(5R) 복구 명령 산문은 백엔드가 만들지 않는다.
        assert!(!msg.contains("sudo "), "복구 명령 산문이 백엔드에 남아 있다(G2 회귀): {msg}");
        assert!(msg.contains("mv"), "원래 실패 사유(mv 거부)도 남아야 한다: {msg}");
    }

    // ── MINOR-N8: APFS 펌링크 별칭을 거부하지 않는다 ─────────────────────
    #[test]
    fn strict_install_bundle_ok_accepts_data_volume_firmlink_alias() {
        use std::path::Path;
        // (BLOCK-2/3) 더미 홈은 스캐너 허용 형태 `/Users/x/` — 위 테스트와 같은 근거.
        let home = Path::new("/Users/x");
        // 실측(2026-08-25): /Applications 와 /System/Volumes/Data/Applications 는 inode 21011 로 동일.
        // current_exe() 는 정규화하지 않으므로 데이터 볼륨 경유 exec 세션에서 이 형태가 온다.
        assert!(strict_install_bundle_ok(
            Path::new("/System/Volumes/Data/Applications/cys.app/Contents/MacOS"),
            home
        ));
        assert!(strict_install_bundle_ok(
            Path::new("/System/Volumes/Data/Users/x/Applications/cys.app/Contents/MacOS"),
            home
        ));
        // 홈 쪽만 데이터 볼륨 형태로 들어와도 성립해야 한다(같은 펌링크의 반대편).
        assert!(strict_install_bundle_ok(
            Path::new("/Users/x/Applications/cys.app/Contents/MacOS"),
            Path::new("/System/Volumes/Data/Users/x")
        ));
        // ★반례: 정규화가 가드를 넓히면 안 된다.
        for bad in [
            "/System/Volumes/Data/tmp/Applications/cys.app/Contents/MacOS",
            "/System/Volumes/Data/Users/user/Applications/cys.app/Contents/MacOS",
            "/System/Volumes/DataX/Applications/cys.app/Contents/MacOS",
            "/tmp/Applications/cys.app/Contents/MacOS",
            "/System/Volumes/Data/Applications/Other.app/Contents/MacOS",
        ] {
            assert!(
                !strict_install_bundle_ok(Path::new(bad), home),
                "정규화가 가드를 넓혔다: {bad}"
            );
        }
        // 정규화 자체의 경계.
        assert_eq!(
            strip_data_volume_prefix(Path::new("/System/Volumes/Data/Applications")),
            std::path::PathBuf::from("/Applications")
        );
        assert_eq!(
            strip_data_volume_prefix(Path::new("/System/Volumes/Data")),
            std::path::PathBuf::from("/")
        );
        assert_eq!(
            strip_data_volume_prefix(Path::new("/System/Volumes/DataX/Applications")),
            std::path::PathBuf::from("/System/Volumes/DataX/Applications")
        );
        assert_eq!(
            strip_data_volume_prefix(Path::new("/Applications")),
            std::path::PathBuf::from("/Applications")
        );
    }

    // ── D6: which 검증 타임아웃(무기한 hang 차단) ──────────────────────
    #[test]
    fn run_capture_with_timeout_returns_stdout_and_kills_hung_child() {
        let (ok, out) = run_capture_with_timeout(
            "/bin/sh",
            &["-c", "echo hi"],
            std::time::Duration::from_secs(5),
        )
        .expect("정상 종료는 Ok");
        assert!(ok);
        assert_eq!(out.trim(), "hi");

        // 매달린 자식은 기한 초과로 kill 되고, 호출자는 반드시 돌아온다(빈 성공으로 접히지 않는다).
        let started = std::time::Instant::now();
        let hung = run_capture_with_timeout(
            "/bin/sh",
            &["-c", "sleep 30"],
            std::time::Duration::from_millis(300),
        );
        assert!(hung.is_err(), "기한 초과는 Err(측정 실패)여야 한다");
        assert!(started.elapsed() < std::time::Duration::from_secs(10), "기한 안에 돌아와야 한다");

        // 실행 자체가 불가능한 경우도 Err — 조용한 빈 결과가 아니다.
        assert!(run_capture_with_timeout(
            "/nonexistent/cys-probe",
            &[],
            std::time::Duration::from_secs(1)
        )
        .is_err());
    }

    // ★MAJOR-3(2026-08-25) 회귀 트립와이어 — **실제로 손자를 띄운다**.
    // 예전 구현(파이프 + 드레인 스레드 무기한 join)은 이 두 시나리오에서 무기한 블록했다:
    // read_to_string 은 write-end 가 **전부** 닫혀야 EOF 를 보는데, 자식을 kill 해도 stdout 을 물고
    // 있는 손자가 살아 있으면 EOF 가 오지 않는다. 기존 D6 테스트가 초록이던 이유는
    // `sh -c "sleep 30"` 이 exec 대체되어 손자가 아예 없는 유일한 형태였기 때문이다.
    #[cfg(unix)]
    #[test]
    fn run_capture_with_timeout_returns_even_when_grandchild_holds_stdout() {
        // ① 자식은 즉시 끝나지만 손자가 stdout 을 계속 물고 있다.
        let started = std::time::Instant::now();
        let (ok, out) = run_capture_with_timeout(
            "/bin/sh",
            &["-c", "sleep 12 & echo alive"],
            std::time::Duration::from_secs(5),
        )
        .expect("자식이 정상 종료했으므로 Ok");
        assert!(ok, "자식은 0으로 끝났다");
        assert_eq!(out.trim(), "alive", "자식이 남긴 출력은 그대로 읽혀야 한다");
        assert!(
            started.elapsed() < std::time::Duration::from_secs(5),
            "손자가 stdout 을 물고 있어도 즉시 돌아와야 한다(경과 {:?})",
            started.elapsed()
        );

        // ② 자식도 매달리고 손자도 stdout 을 물고 있다 — kill 뒤에도 EOF 는 오지 않는다.
        let started = std::time::Instant::now();
        let hung = run_capture_with_timeout(
            "/bin/sh",
            &["-c", "sleep 12 & sleep 12"],
            std::time::Duration::from_secs(1),
        );
        assert!(hung.is_err(), "기한 초과는 Err(측정 실패)여야 한다");
        assert!(
            started.elapsed() < std::time::Duration::from_secs(6),
            "kill 뒤 손자 EOF 를 기다리면 안 된다(경과 {:?})",
            started.elapsed()
        );
    }

    // 임시 파일 누수 금지 — 프로브는 어느 경로로 빠져나가든(정상·타임아웃·spawn 실패) 자기 흔적을
    // 남기지 않는다. 수천 번 호출돼도 TMPDIR 이 차면 안 된다. 격리 디렉터리로 재서 병렬 테스트와
    // 경합하지 않게 한다.
    #[cfg(unix)]
    #[test]
    fn run_capture_with_timeout_cleans_up_its_temp_file() {
        let dir = std::env::temp_dir().join(format!("cys-probe-cleanup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let a = run_capture_with_timeout_in(&dir, "/bin/sh", &["-c", "echo x"], std::time::Duration::from_secs(5));
        assert_eq!(a.expect("정상 종료").1.trim(), "x");
        // 타임아웃 + 손자가 stdout 을 물고 있는 경로에서도 파일은 지워져야 한다.
        assert!(run_capture_with_timeout_in(
            &dir,
            "/bin/sh",
            &["-c", "sleep 12 & sleep 12"],
            std::time::Duration::from_millis(300)
        )
        .is_err());
        assert!(run_capture_with_timeout_in(
            &dir,
            "/nonexistent/cys-probe",
            &[],
            std::time::Duration::from_secs(1)
        )
        .is_err());

        let left: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        assert!(left.is_empty(), "프로브 임시 파일이 남았다: {left:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ── D4a: 해제 가드(비가역) ────────────────────────────────────────
    #[test]
    fn links_into_cys_bundle_matches_only_bundle_binaries() {
        assert!(links_into_cys_bundle("/Applications/cys.app/Contents/MacOS/cys"));
        assert!(links_into_cys_bundle("/Users/x/Applications/cys.app/Contents/MacOS/cysd"));
        // 백업 번들·타 앱·임의 경로는 우리 링크가 아니다.
        assert!(!links_into_cys_bundle("/Applications/cys.app.bak-044/Contents/MacOS/cys"));
        assert!(!links_into_cys_bundle("/Applications/Other.app/Contents/MacOS/cys"));
        assert!(!links_into_cys_bundle("/opt/homebrew/bin/cys"));
        // 번들 안이어도 cys/cysd 가 아닌 파일은 대상이 아니다.
        assert!(!links_into_cys_bundle("/Applications/cys.app/Contents/MacOS/cys-app"));
    }

    fn probe(path: &str, present: bool, is_symlink: bool, target: Option<&str>) -> LinkProbe {
        LinkProbe {
            path: path.into(),
            present,
            is_symlink,
            link_target: target.map(|t| t.to_string()),
        }
    }

    // ★반례 4종: 일반 파일 / 타 앱 번들 지시 링크 / 부재 / dangling 링크.
    // dangling(대상 파일이 이미 없는 링크)은 **반드시 제거 대상**이다 — 앱을 지운 뒤 남은 죽은
    // 명령이 정확히 그 상태이고, 그게 이 기능이 존재하는 이유다.
    #[test]
    fn decide_cli_uninstall_removes_only_our_symlink() {
        // ① 일반 파일(다른 도구가 설치한 실체 바이너리) — 절대 지우지 않는다
        assert_eq!(
            decide_cli_uninstall(&probe("/usr/local/bin/cys", true, false, None)),
            UninstallAction::SkipNotSymlink
        );
        // ② 심볼릭이지만 대상이 우리 번들 밖
        assert_eq!(
            decide_cli_uninstall(&probe(
                "/usr/local/bin/cys",
                true,
                true,
                Some("/opt/homebrew/Cellar/cys/1.0/bin/cys")
            )),
            UninstallAction::SkipForeignTarget
        );
        // ③ 부재 — 할 일 없음
        assert_eq!(
            decide_cli_uninstall(&probe("/usr/local/bin/cysd", false, false, None)),
            UninstallAction::SkipAbsent
        );
        // ④ dangling(앱 삭제 후 남은 잔재) — 제거 대상
        assert_eq!(
            decide_cli_uninstall(&probe(
                "/usr/local/bin/cys",
                true,
                true,
                Some("/Applications/cys.app/Contents/MacOS/cys")
            )),
            UninstallAction::Remove
        );
        // 대상 경로를 읽지 못한 링크도 지우지 않는다(모르면 손대지 않는다)
        assert_eq!(
            decide_cli_uninstall(&probe("/usr/local/bin/cys", true, true, None)),
            UninstallAction::SkipForeignTarget
        );
    }

    // ★MAJOR-2: 비특권 사전 관측(probe_link)은 root 집행의 가드가 될 수 없다 — 그 사이에 사용자가
    // 비밀번호를 치는 시간 제한 없는 창이 있다. 승격 스크립트 **자신이** 재검증해야 한다.
    #[test]
    fn build_uninstall_script_reverifies_symlink_and_target_before_rm() {
        let s = build_uninstall_script(
            &[
                "/usr/local/bin/cys".to_string(),
                "/usr/local/bin/cysd".to_string(),
            ],
            &[],
        );
        // ① 심볼릭 재검사 ② readlink 대조 — 둘 다 스크립트 문자열 안에 있어야 한다.
        assert!(s.contains("[ -L '/usr/local/bin/cys' ]"), "-L 재검사 누락: {s}");
        assert!(s.contains("[ -L '/usr/local/bin/cysd' ]"), "-L 재검사 누락: {s}");
        assert!(s.contains("/usr/bin/readlink '/usr/local/bin/cys'"), "readlink 대조 누락: {s}");
        assert!(s.contains("/usr/bin/readlink '/usr/local/bin/cysd'"), "readlink 대조 누락: {s}");
        // ★I4(4R) 설치와 **같은 대칭 수리**: PATH 프렐류드 + 절대경로 호출(TN2065).
        assert!(s.starts_with(SCRIPT_PATH_PRELUDE), "해제 스크립트에 PATH 프렐류드 누락: {s}");
        for bare in ["$(readlink", "; rm ", "then rm ", "; mv ", "&& mv ", "| sed "] {
            assert!(!s.contains(bare), "절대경로 없이 부르는 명령이 남아 있다({bare}): {s}");
        }
        // ★MAJOR-6(5R) 설치와 **같은** 정규화가 해제 집행에도 있어야 한다(한쪽만 고치면 갈라진다).
        assert!(
            s.contains(SHELL_PATH_NORMALIZER),
            "해제 집행이 readlink 원문을 그대로 대조한다(판정·집행 분리 회귀): {s}"
        );
        assert!(s.contains("/bin/rm -f '/usr/local/bin/cys'"), "rm 절대경로: {s}");
        assert!(
            s.contains("*/cys.app/Contents/MacOS/cys|*/cys.app/Contents/MacOS/cysd"),
            "번들 마커 대조 누락(links_into_cys_bundle 과 같은 마커여야 한다): {s}"
        );
        // 가드 없는 일괄 rm(예전 본문)이 남아 있으면 회귀다.
        assert!(
            !s.contains("/bin/rm -f '/usr/local/bin/cys' '/usr/local/bin/cysd'"),
            "가드 없는 일괄 rm 회귀: {s}"
        );
        assert!(!s.contains("rm -r"), "재귀 삭제 금지: {s}");
        // 지우는 대상은 여전히 리터럴 인용 경로 하나씩(경로 전개 없음).
        assert!(s.contains("/bin/rm -f '/usr/local/bin/cys'"));
        assert!(s.contains("/bin/rm -f '/usr/local/bin/cysd'"));
    }

    // ★MAJOR-2 **실행** 검증: 관측 이후 대상이 바뀐 상황(TOCTOU 창이 닫힌 뒤의 세계)을 만들어 놓고
    // 스크립트를 돌린다. 예전 본문(`rm -f <경로들>`)은 셋을 전부 지웠다.
    #[cfg(unix)]
    #[test]
    fn uninstall_script_refuses_non_symlink_and_foreign_target_at_execution_time() {
        use std::os::unix::fs::symlink;
        let base = std::env::temp_dir().join(format!("cys-uninstall-script-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();

        // ① 사전 관측 뒤 실체 파일로 바뀐 경로(남의 설치본) — 살아남아야 한다.
        let real = base.join("real");
        std::fs::write(&real, "FOREIGN-BINARY").unwrap();
        // ② 남의 번들을 가리키게 바뀐 심볼릭 — 살아남아야 한다.
        let foreign = base.join("foreign");
        symlink("/opt/homebrew/Cellar/cys/1.0/bin/cys", &foreign).unwrap();
        // ③ 진짜 우리 링크(대상이 이미 없는 dangling) — 지워져야 한다. 이게 기능의 존재 이유다.
        let ours = base.join("ours");
        symlink("/Applications/cys.app/Contents/MacOS/cys", &ours).unwrap();

        let paths: Vec<String> = [&real, &foreign, &ours]
            .iter()
            .map(|p| p.to_string_lossy().to_string())
            .collect();
        let script = build_uninstall_script(&paths, &[]);
        let st = std::process::Command::new("/bin/sh")
            .arg("-c")
            .arg(&script)
            .status()
            .unwrap();
        assert!(st.success(), "해제 스크립트 실패: {script}");

        assert_eq!(
            std::fs::read_to_string(&real).unwrap_or_default(),
            "FOREIGN-BINARY",
            "심볼릭이 아닌 실체 파일을 root 권한으로 지웠다"
        );
        assert!(
            std::fs::symlink_metadata(&foreign).is_ok(),
            "남의 번들을 가리키는 링크를 지웠다"
        );
        assert!(
            std::fs::symlink_metadata(&ours).is_err(),
            "우리 링크(dangling)는 지워져야 한다 — 가드가 과하게 잠겼다"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn plan_cli_uninstall_removes_ours_and_explains_skips() {
        let plan = plan_cli_uninstall(
            &[
                probe("/usr/local/bin/cys", true, true, Some("/Applications/cys.app/Contents/MacOS/cys")),
                probe("/usr/local/bin/cysd", true, false, None),
            ],
            &[],
        );
        assert_eq!(plan.remove, vec!["/usr/local/bin/cys".to_string()]);
        assert_eq!(plan.skipped.len(), 1);
        assert!(plan.skipped[0].contains("/usr/local/bin/cysd"));
        assert!(plan.skipped[0].contains("심볼릭이 아니라"), "왜 안 지웠는지 읽을 수 있어야 한다");
        // ★C3(4R) 등급 판정은 **기계 태그**로 한다 — 문구를 정규식으로 읽지 않는다.
        assert_eq!(plan.skipped_reasons, vec![SKIP_REASON_NOT_SYMLINK.to_string()]);
        assert!(!all_skips_benign(&plan.skipped_reasons), "남의 실체 파일이 남았는데 무해로 접혔다");
        let arg = plan.osascript_arg.expect("제거 대상이 있으면 승격 인자 생성");
        // 설치와 동일 규약: 바깥은 AppleScript 큰따옴표(작은따옴표면 -2741), 내부 경로는 sh_squote.
        assert!(arg.starts_with("do shell script \""));
        assert!(arg.ends_with("\" with administrator privileges"));
        assert!(arg.contains("'/usr/local/bin/cys'"));
        assert!(!arg.contains("'/usr/local/bin/cysd'"), "건드리지 않기로 한 경로가 스크립트에 새면 안 된다");
    }

    #[test]
    fn plan_cli_uninstall_never_elevates_when_nothing_to_remove() {
        let plan = plan_cli_uninstall(
            &[
                probe("/usr/local/bin/cys", false, false, None),
                probe("/usr/local/bin/cysd", false, false, None),
            ],
            &[],
        );
        assert!(plan.remove.is_empty());
        assert!(plan.osascript_arg.is_none(), "지울 것이 없으면 관리자 프롬프트를 띄우지 않는다");
        assert_eq!(plan.skipped.len(), 2);
        // (C3) '이미 없었다' 둘뿐이면 등급은 무해(성공)다.
        assert_eq!(
            plan.skipped_reasons,
            vec![SKIP_REASON_ABSENT.to_string(), SKIP_REASON_ABSENT.to_string()]
        );
        assert!(all_skips_benign(&plan.skipped_reasons));
    }

    // ── D4b: 버튼 라벨을 가르는 상태 판정 ─────────────────────────────
    #[test]
    fn classify_cli_links_maps_absent_ours_partial_foreign() {
        let ours = "/Applications/cys.app/Contents/MacOS/cys";
        assert_eq!(
            classify_cli_links(&[
                probe("/usr/local/bin/cys", false, false, None),
                probe("/usr/local/bin/cysd", false, false, None),
            ]),
            CliLinkState::Absent
        );
        assert_eq!(
            classify_cli_links(&[
                probe("/usr/local/bin/cys", true, true, Some(ours)),
                probe("/usr/local/bin/cysd", true, true, Some("/Applications/cys.app/Contents/MacOS/cysd")),
            ]),
            CliLinkState::Ours
        );
        assert_eq!(
            classify_cli_links(&[
                probe("/usr/local/bin/cys", true, true, Some(ours)),
                probe("/usr/local/bin/cysd", false, false, None),
            ]),
            CliLinkState::Partial
        );
        assert_eq!(
            classify_cli_links(&[
                probe("/usr/local/bin/cys", true, false, None),
                probe("/usr/local/bin/cysd", false, false, None),
            ]),
            CliLinkState::Foreign
        );
    }

    /// ★MAJOR-1 전제 판정(2026-08-25 7R) — UI 담당이 이 답에 의존한다. 제안된 동치
    /// **"state=="partial" 이면서 notes 가 비어 있지 않다 ⟺ 남의 것이 실제로 있다"** 는
    /// **성립하지 않는다.** 그러므로 경고 등급의 근거로 쓰면 안 된다.
    ///
    /// 방향을 나눠서 본다(`cli_install_status` 의 notes 조립부를 읽고 그 구조를 그대로 못박는다):
    ///
    /// · (⟹) partial + 남의 것 있음 → notes 비지 않음 : **성립한다.** notes 조립 1단계가
    ///   `decide_cli_uninstall` 의 `SkipNotSymlink`·`SkipForeignTarget` **마다 한 줄씩 반드시**
    ///   만들고(둘 다 `Some` 을 돌려주는 분기다), 그 두 값은 `classify_cli_links` 의 `foreign`
    ///   카운트와 **같은 판정**이다.
    ///
    /// · (⟸) partial + notes 비지 않음 → 남의 것 있음 : **성립하지 않는다.** 이유가 둘이고 둘 다
    ///   독립적으로 치명적이다.
    ///     ① `Partial` 은 정의상 '우리 것이 한쪽뿐'일 뿐이다 — 나머지 한쪽이 **없어도**
    ///        (`SkipAbsent`) Partial 이다. 즉 `foreign == 0` 인 partial 이 실재한다.
    ///     ② notes 는 남의 파일 사유만 담는 채널이 **아니다**. state 가 `Ours|Partial` 이면
    ///        `path_shadow_note`·`cysd_shadow_warning` 의 PATH 그림자·측정실패 문장이 **같은
    ///        배열에 합류**한다(G4). 그래서 남의 것이 0인 partial 에서도 notes 는 비지 않는다.
    ///
    /// ★그리고 기존 계약 필드만으로는 두 세계를 **가를 수 없다**(개수로도 안 된다). 아래 ③이
    /// 그 충돌을 못박는다: 남의 실체 cysd 가 있는 partial 과 cysd 가 아예 없는 partial 이
    /// `state`·`installed`·`notes.len()`·`backups` 가 전부 같은 값으로 관측되는 조합이 있다.
    /// → 새 필드 없이 성립하는 유일한 판정은 **`state` 하나**다: `"partial"` 과 `"foreign"` 을
    ///   경고 등급으로 본다. 과경고가 아니다 — ④가 보이듯 `Ours`·`Absent` 는 `foreign == 0` 이
    ///   **구조적으로 보장**되므로 정상 상태가 경고로 물들지 않는다.
    #[test]
    fn major1_premise_partial_with_notes_does_not_imply_foreign_present() {
        let ours_cys = "/Applications/cys.app/Contents/MacOS/cys";
        let foreign_count = |ps: &[LinkProbe]| {
            ps.iter()
                .filter(|p| {
                    matches!(
                        decide_cli_uninstall(p),
                        UninstallAction::SkipNotSymlink | UninstallAction::SkipForeignTarget
                    )
                })
                .count()
        };

        // ① 남의 것이 **하나도 없는** partial 이 실재한다(우리 cys 링크 + cysd 부재).
        let benign = vec![
            probe("/usr/local/bin/cys", true, true, Some(ours_cys)),
            probe("/usr/local/bin/cysd", false, false, None),
        ];
        assert_eq!(classify_cli_links(&benign), CliLinkState::Partial);
        assert_eq!(
            foreign_count(&benign),
            0,
            "partial 인데 남의 것이 0인 조합이 없다면 동치가 성립할 수도 있었다 — 실재한다"
        );

        // ② 그 상태에서 notes 는 **비어 있지 않다**. cys 는 PATH 1순위가 target 이라 조용하지만
        //    (None), cysd 는 어디에도 없으므로 반드시 말한다(Some). 남의 파일 0 · notes 1.
        let cys_seen = WhichProbe::Completed(vec!["/usr/local/bin/cys".into()]);
        let cysd_missing = WhichProbe::Completed(vec![]);
        assert!(
            path_shadow_note(&cys_seen, "/usr/local/bin/cys", "cys", "zsh").is_none(),
            "cys 가 PATH 1순위 target 이면 이 축은 말하지 않는다(그래야 아래 한 줄이 cysd 축의 것임이 확정된다)"
        );
        assert!(
            cysd_shadow_warning(&cys_seen, &cysd_missing, "/usr/local/bin/cysd", "zsh").is_some(),
            "남의 것이 0인 partial 에서도 notes 는 한 줄이 실린다 — 이것이 (⟸) 방향의 반례다"
        );

        // ③ **개수로도 가를 수 없다**: 남의 실체 cysd 가 있는 partial 도 같은 관측을 낸다.
        //    남의 실체 파일은 그 자리에 실재하므로 `which -a cysd` 의 1순위가 곧 target 이고
        //    (paths_equivalent → None), 그림자 축은 침묵한다. 남는 것은 남의 파일 사유 한 줄뿐.
        //    → 두 세계 모두 state="partial" · installed=true · notes.len()==1 · backups=[] 이다.
        let dangerous = vec![
            probe("/usr/local/bin/cys", true, true, Some(ours_cys)),
            probe("/usr/local/bin/cysd", true, false, None), // 남의 **실체 파일**
        ];
        assert_eq!(classify_cli_links(&dangerous), CliLinkState::Partial);
        assert_eq!(foreign_count(&dangerous), 1);
        let cysd_present = WhichProbe::Completed(vec!["/usr/local/bin/cysd".into()]);
        assert!(
            cysd_shadow_warning(&cys_seen, &cysd_present, "/usr/local/bin/cysd", "zsh").is_none(),
            "남의 실체 파일이 그 자리에 있으면 그림자 축은 침묵한다 — 그래서 이쪽도 notes.len()==1 이다"
        );
        // 두 세계의 기계 관측이 실제로 같다는 것을 한 줄로 못박는다.
        let machine_view = |ps: &[LinkProbe], shadow_lines: usize| {
            let state = classify_cli_links(ps);
            (
                matches!(state, CliLinkState::Ours | CliLinkState::Partial), // installed
                format!("{state:?}"),
                foreign_count(ps) + shadow_lines, // notes.len()
            )
        };
        assert_eq!(
            machine_view(&benign, 1),
            machine_view(&dangerous, 0),
            "기존 계약 필드(state·installed·notes.len())만으로는 두 세계가 구분되지 않는다 — \
그래서 UI 는 notes 유무를 경고 근거로 쓸 수 없고, 새 필드 없이 성립하는 판정은 state 하나뿐이다"
        );

        // ④ 과경고가 아님의 근거: Ours·Absent 는 foreign == 0 이 **구조적으로 보장**된다.
        //    (Ours = 두 축이 전부 Remove, Absent = 두 축이 전부 SkipAbsent)
        let ours = vec![
            probe("/usr/local/bin/cys", true, true, Some(ours_cys)),
            probe(
                "/usr/local/bin/cysd",
                true,
                true,
                Some("/Applications/cys.app/Contents/MacOS/cysd"),
            ),
        ];
        let absent = vec![
            probe("/usr/local/bin/cys", false, false, None),
            probe("/usr/local/bin/cysd", false, false, None),
        ];
        assert_eq!(classify_cli_links(&ours), CliLinkState::Ours);
        assert_eq!(foreign_count(&ours), 0);
        assert_eq!(classify_cli_links(&absent), CliLinkState::Absent);
        assert_eq!(foreign_count(&absent), 0);
    }

    // 라벨과 행동의 일치 가드: '해제' 라벨(installed=true)은 실제로 지울 것이 있을 때만 뜬다.
    #[test]
    fn install_label_state_agrees_with_uninstall_plan() {
        for probes in [
            vec![
                probe("/usr/local/bin/cys", true, false, None),
                probe("/usr/local/bin/cysd", false, false, None),
            ],
            vec![
                probe("/usr/local/bin/cys", true, true, Some("/opt/homebrew/bin/cys")),
                probe("/usr/local/bin/cysd", false, false, None),
            ],
            vec![
                probe("/usr/local/bin/cys", true, true, Some("/Applications/cys.app/Contents/MacOS/cys")),
                probe("/usr/local/bin/cysd", false, false, None),
            ],
        ] {
            let state = classify_cli_links(&probes);
            let installed = matches!(state, CliLinkState::Ours | CliLinkState::Partial);
            let plan = plan_cli_uninstall(&probes, &[]);
            assert_eq!(
                installed,
                !plan.remove.is_empty(),
                "'해제' 라벨과 실제 제거 대상이 어긋났다: {state:?}"
            );
        }
    }

    /// ★D2a(purge-safety 2026-07-16) 회귀 트립와이어: GUI purge 는 --purge-workdir 를 절대
    /// 되살리지 않는다 — 전 부서 cwd=$HOME 현실에서 홈 스냅샷·격리(파괴) 경로였다(실사고).
    /// 재도입하려면 백엔드 D1a 게이트(workdir_owned)와 모달 고지문("작업 폴더 보존")을 함께 바꿔야
    /// 하며, 그 전에 이 테스트가 막는다.
    #[test]
    fn purge_dept_cmd_never_requests_workdir_purge() {
        let src = include_str!("main.rs");
        let start = src
            .find("async fn purge_dept_daemon_by_socket")
            .expect("purge_dept_daemon_by_socket 정의 소실 — 트립와이어 재배선 필요");
        let seg = &src[start..start + src[start..].find("\n#[tauri::command]").unwrap_or(src.len() - start)];
        assert!(
            !seg.contains("--purge-workdir"),
            "GUI purge 가 --purge-workdir 를 다시 요청함 — 홈 파괴 경로 재개방(실사고 2026-07-16 재발)"
        );
        assert!(seg.contains("--purge-state"), "purge 명령 골격 변형 — 트립와이어 재검토 필요");
    }

    /// ★완전 초기화 트립와이어(DESIGN-factory-reset.md §7): GUI 커맨드는 ①직접 rm 을 만들지
    /// 않고(격리 독트린 — 삭제는 lib 코어의 mv·manifest 경로뿐) ②lib 코어(cys::factory_reset)에
    /// 위임하며 ③부서 purge 실사고의 --purge-workdir 류 작업폴더 파괴 경로를 절대 열지 않는다.
    #[test]
    fn factory_reset_cmd_delegates_and_never_deletes_directly() {
        let src = include_str!("main.rs");
        let start = src
            .find("async fn factory_reset_execute")
            .expect("factory_reset_execute 정의 소실 — 트립와이어 재배선 필요");
        let seg = &src[start..start + src[start..].find("\n#[tauri::command]").unwrap_or(src.len() - start)];
        for banned in ["rm -rf", "remove_dir_all", "remove_file", "--purge-workdir"] {
            assert!(
                !seg.contains(banned),
                "factory_reset_execute 가 '{banned}' 를 포함 — 격리 독트린 위반(직접 삭제 금지)"
            );
        }
        assert!(
            seg.contains("cys::factory_reset::execute_quarantine"),
            "factory_reset_execute 가 lib 코어 위임을 벗어남 — 이중 구현 금지(계약: DESIGN-factory-reset.md)"
        );
        assert!(
            seg.contains("stop_daemons_and_unregister"),
            "정지 단계 소실 — 살아있는 데몬 밑에서 격리하는 경로가 열린다"
        );
        // ★P0-1: GUI 실행 경로도 RAII 센티널을 무장해야 한다(누락 시 리셋 중 데몬이 되살아나고,
        // 실패 시 해제자가 없어 데몬 기동이 최대 15분 막힌다 — 시뮬레이션 확정 결함).
        assert!(
            seg.contains("ResetSentinel::arm()"),
            "GUI 실행 경로에 센티널 무장이 없다(P0-1)"
        );
        // ★P0-6: 격리 목적지 사전 점검 없이 데몬을 죽이면 안 된다.
        assert!(
            seg.contains("trash_root_ready"),
            "격리 폴더 사전 점검이 빠졌다 — 데몬만 죽이고 실패하는 경로가 열린다(P0-6)"
        );
    }

    // ══════════════ 팀 부트 단일 계약(W4 · B5·B15·B16 · G34 GUI) ══════════════

    /// B16: 경고는 **의무(Fatal) 역할이 빠졌을 때만** 난다. 리뷰어·grok(Degrade)은 대체 폴백으로
    /// 보완되므로 경고 대상이 아니다 — 이 규율이 깨지면 "건강한 팀 + grok 미설치"(사실상 전 기계)
    /// 에서 재부트마다 '팀 기동 실패' 위경보가 뜬다(P3-B16 실증).
    #[test]
    fn boot_warning_only_for_mandatory_failures() {
        let degrade_only = r#"cys boot — 편성 점검
· grok: CLI 'grok' 미설치 — 건너뜀
{"roles":[{"role":"cso","outcome":"launched","mandatory":true},
          {"role":"worker","outcome":"already_alive","mandatory":true},
          {"role":"reviewer-grok","outcome":"missing","mandatory":false,"install_hint":"npm i -g grok"},
          {"role":"reviewer-gemini","outcome":"failed","mandatory":false}],
 "summary":{"launched":1,"failed":1,"missing":1,"fatal_failed":0,"lock":"acquired"}}"#;
        assert_eq!(boot_json_fatal_message(degrade_only), None, "Degrade 실패가 경고를 만들었다");
        assert_eq!(cys_boot_signal(Some(0), degrade_only), BootSignal::Silent);

        let fatal = r#"{"roles":[{"role":"cso","outcome":"missing","mandatory":true,
                                  "install_hint":"winget install Anthropic.Claude"}],
                        "summary":{"fatal_failed":1}}"#;
        let msg = boot_json_fatal_message(fatal).expect("Fatal 인데 경고가 없다");
        // B15: install_hint 는 **생산자 문구 그대로** — GUI 가 플랫폼 사본을 만들지 않는다
        assert!(msg.contains("winget install Anthropic.Claude"), "install_hint 미표출: {msg}");
        assert!(msg.contains("cso=missing"), "역할·판정 미표출: {msg}");
        assert!(matches!(cys_boot_signal(Some(1), fatal), BootSignal::Warn(_)));
    }

    /// busy(exit 75)는 실패가 아니라 정보다 — 훅↔GUI 중첩 부트는 정상 시나리오다(G11·하드 제약 6-⑧).
    #[test]
    fn boot_busy_is_info_not_warning() {
        let busy = r#"{"roles":[{"role":"cso","outcome":"busy","mandatory":true}],
                       "summary":{"busy":5,"lock":"busy"}}"#;
        match cys_boot_signal(Some(cys::EXIT_BOOT_BUSY), busy) {
            BootSignal::Info(m) => assert!(m.contains("건너뜁니다"), "busy 안내 문구: {m}"),
            other => panic!("busy 가 정보 신호가 아니다: {other:?}"),
        }
        // 파싱 실패 + 미지 비0 은 fail-closed 로 경고한다(조용한 성공 금지)
        assert!(matches!(cys_boot_signal(Some(4), "산문만"), BootSignal::Warn(_)));
        assert!(matches!(cys_boot_signal(None, ""), BootSignal::Warn(_)));
        assert_eq!(cys_boot_signal(Some(0), "산문만"), BootSignal::Silent);
    }

    /// 1차 경로(체인)의 타입드 exit 소비 — 정상 완주는 무신호, 정상 skip·단독 각성은 정보,
    /// 단계 실패는 경고(단계명 + 생산자 detail 인용).
    #[test]
    fn bootstrap_chain_signal_consumes_typed_exit_space() {
        let done = r#"{"ok":true,"marker":"base 마커 기록","lane":"base"}"#;
        assert_eq!(bootstrap_chain_signal(Some(0), done, ""), BootSignal::Silent);
        let solo = r#"{"ok":true,"marker":"부서장 단독 각성(CEO 티켓 부재)","solo_awakening":true,"dept":"dept-2"}"#;
        match bootstrap_chain_signal(Some(0), solo, "") {
            BootSignal::Info(m) => assert!(m.contains("CEO 티켓"), "티켓 안내 누락: {m}"),
            other => panic!("단독 각성이 정보 신호가 아니다: {other:?}"),
        }
        assert!(matches!(bootstrap_chain_signal(Some(11), "", ""), BootSignal::Info(_)));
        match bootstrap_chain_signal(Some(7), "", "") {
            BootSignal::Warn(m) => assert!(m.contains("master"), "정당거부 처방 누락: {m}"),
            other => panic!("claim 정당거부가 경고가 아니다: {other:?}"),
        }
        // exit 4(④boot Fatal) — 단계명과 생산자 detail(install_hint 포함)을 인용한다
        let se = "[bootstrap] 단계 실패: ④boot (exit 1)\n의무(Fatal) 역할 기동 실패: cso=missing [claude 설치: curl -fsSL https://claude.ai/install.sh | bash]";
        match bootstrap_chain_signal(Some(4), "", se) {
            BootSignal::Warn(m) => {
                assert!(m.contains("팀 기동(④cys boot)"), "단계 라벨 누락: {m}");
                assert!(m.contains("claude.ai/install.sh"), "생산자 힌트 미인용: {m}");
            }
            other => panic!("체인 실패가 경고가 아니다: {other:?}"),
        }
        assert!(matches!(bootstrap_chain_signal(None, "", ""), BootSignal::Warn(_)));
    }

    /// ★B5 트립와이어: GUI 는 팀 부트 판정에 **stdout 산문 문자열**을 다시 쓰지 않는다.
    /// (구 판정 재료였던 "신규 기동 0"·"미설치" 매칭이 되살아나면 RC1 사본 드리프트가 재발한다.)
    #[test]
    fn gui_boot_diagnosis_has_no_prose_matching() {
        let src = include_str!("main.rs");
        let start = src.find("fn spawn_orchestra_boot").expect("팀 부트 함수 소실");
        let end = start + src[start..].find("\nfn emit_boot_signal").expect("배선 변형");
        let seg = &src[start..end];
        for banned in ["신규 기동 0", "\"미설치\"", "contains(\"미설치\")"] {
            assert!(!seg.contains(banned), "산문 문자열 매칭 재도입: {banned}");
        }
        assert!(seg.contains("javis_bootstrap.py"), "1차 경로가 체인이 아니다(B5 미착지)");
        assert!(seg.contains("boot-degraded"), "폴백 강등이 조용하다(typed 신호 부재)");
        assert!(seg.contains("--json"), "폴백이 typed 계약을 소비하지 않는다");
    }

    /// ★0.15.3 ROTATE-PIN-FIX (head 610): the requirement health pin H-DOC-8 protects - "the team-boot command gets the
    /// bundled runtime on PATH" (Windows: python3.exe / bash.exe) - measured on the BUILT command, not on the span's text.
    /// ROTATE-STALE-ROLE moved `inject_runtime_path` out of `spawn_orchestra_boot` into `apply_orchestra_boot_env`, which
    /// the span's `apply_env` closure calls for both the chain and the fallback command. RED when the helper loses the call
    /// (the env pairs go) or the span stops calling the helper (the source half).
    #[test]
    fn team_boot_command_gets_the_bundled_runtime_on_path() {
        let envs = |cmd: &std::process::Command| -> Vec<(String, Option<String>)> {
            cmd.get_envs()
                .map(|(k, v)| (k.to_string_lossy().into_owned(), v.map(|v| v.to_string_lossy().into_owned())))
                .collect()
        };
        let mut want = std::process::Command::new("true");
        inject_runtime_path(&mut want);
        let want = envs(&want);
        assert!(want.iter().any(|(k, v)| k == "PATH" && v.is_some()), "premise: inject_runtime_path sets PATH here: {want:?}");
        for (socket, pack, sref) in [(None, None, None), (Some("/x/cys-dept-a/cys.sock"), Some("/x/pack-dept-a"), Some("surface:3"))] {
            let mut got = std::process::Command::new("true");
            apply_orchestra_boot_env(&mut got, socket, pack.map(std::path::Path::new), sref);
            let got = envs(&got);
            for pair in &want {
                assert!(got.contains(pair), "team-boot command lost {:?} of inject_runtime_path (socket {socket:?}): {got:?}", pair.0);
            }
        }
        let src = include_str!("main.rs");
        let start = src.find("\nfn spawn_orchestra_boot").expect("team-boot function gone");
        let end = start + src[start..].find("\nfn emit_boot_signal").expect("span end gone");
        assert!(
            src[start..end].contains("apply_orchestra_boot_env(cmd, socket.as_deref()"),
            "spawn_orchestra_boot no longer builds its commands through apply_orchestra_boot_env"
        );
    }

    /// ★G34 GUI 지점: 부서 소켓 주입은 **레인 팩과 쌍**이어야 하고, 유도는 lib 단일 소스를 쓴다.
    #[test]
    fn dept_master_injects_lane_pack_pair() {
        let src = include_str!("main.rs");
        let start = src.find("async fn start_dept_master").expect("start_dept_master 소실");
        let end = start + src[start..].find("\n/// 부서 데몬 teardown").unwrap_or(600);
        let seg = &src[start..end];
        assert!(seg.contains("lane_pack_for_socket"), "레인 팩 유도 부재(중복 구현·미주입)");
        assert!(seg.contains("CYS_PACK_DIR"), "CYS_PACK_DIR 동반 주입 부재(G34 GUI 지점 미수리)");
        assert!(seg.contains("CYS_SOCKET"), "소켓 주입 소실");
        // 유도 함수가 lib 정본이다(GUI 사본 금지)
        let home = cys::home_dir();
        assert_eq!(
            cys::pack::lane_pack_for_socket(std::path::Path::new("/x/cys-dept-sales/cys.sock")),
            Some(home.join(".cys").join("pack-dept-sales"))
        );
        assert!(cys::pack::lane_pack_for_socket(std::path::Path::new("/x/cys/cys.sock")).is_none());
    }

    /// launch-agent stdout → surface ref 회수(1차 경로의 ③claim-role 귀속 전제).
    #[test]
    fn launched_surface_ref_reads_stdout_contract() {
        assert_eq!(
            launched_surface_ref(b"surface:42\n"),
            Some("surface:42".to_string())
        );
        // 진단 산문이 섞여도 stdout 의 surface 줄만 취한다(마지막 우선)
        assert_eq!(
            launched_surface_ref(b"noise\nsurface:7\ntrailing\n"),
            Some("surface:7".to_string())
        );
        assert_eq!(launched_surface_ref(b""), None);
        assert_eq!(launched_surface_ref(b"error: nope\n"), None);
    }

    /// ★SEAL-1 GUI 직스폰 층 회귀 핀(2026-08-01 실사고): `inject_runtime_path` 는 "자식이
    /// 번들 python 을 쓰게 만드는" 배선의 단일 지점이다 — 여기서 ENV_PY_NO_BYTECODE=1 이
    /// 빠지면 GUI 직스폰(bash/python3) 자식이 번들 안에 `__pycache__/*.pyc` 를 써서
    /// 코드서명 봉인을 깬다(다음 실행이 Gatekeeper 에 차단). lib.rs 의 python_command·
    /// spawn_env_pairs 핀과 **별개 층**이다 — 둘이 남아도 이 함수가 쌍을 잃으면 GUI 경로가 샌다.
    #[test]
    fn gui_direct_spawns_never_write_bytecode_into_the_bundle() {
        let mut cmd = std::process::Command::new("true");
        inject_runtime_path(&mut cmd);
        let got = cmd
            .get_envs()
            .find(|(k, _)| *k == std::ffi::OsStr::new(cys::ENV_PY_NO_BYTECODE))
            .and_then(|(_, v)| v)
            .map(|v| v.to_string_lossy().into_owned());
        assert_eq!(
            got.as_deref(),
            Some(cys::PY_NO_BYTECODE_ON),
            "inject_runtime_path 가 바이트코드 쓰기 차단 쌍을 잃었다 — GUI 직스폰 python 이 번들을 오염시킨다"
        );
    }

    /// ★W3 회귀 핀(2026-08-29 · 설치 중 라이벌 데몬 차단): GUI 관측·업데이트류 사이드카
    /// 조립점(`sealed_sidecar_cys`)은 CYS_NO_AUTOSTART=1 을 **반드시** 실어야 한다 — 빠지면
    /// 소켓이 죽은 창(특히 설치기가 $INSTDIR 을 갈아끼우는 동안)에 GUI 진단·업데이트 자식이
    /// 반쯤 추출된 cysd 를 라이벌로 autostart 한다(lib.rs 형제 스폰 핀
    /// `daemon_spawned_cli_children_seal_autostart` 의 GUI 대칭).
    #[test]
    fn gui_sidecar_builder_seals_autostart() {
        let cmd = sealed_sidecar_cys(&["agent-detect", "--json"]);
        let got = cmd
            .get_envs()
            .find(|(k, _)| *k == std::ffi::OsStr::new(cys::ENV_NO_AUTOSTART))
            .and_then(|(_, v)| v)
            .map(|v| v.to_string_lossy().into_owned());
        assert_eq!(
            got.as_deref(),
            Some(cys::NO_AUTOSTART_ON),
            "sealed_sidecar_cys 가 autostart 봉인을 잃었다 — 설치 창 라이벌 데몬 경로 부활"
        );
        // 빌더 승격이 인자를 삼키지 않는다 — 커맨드 계약 동시 핀.
        let args: Vec<String> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(args, ["agent-detect", "--json"]);
    }

    /// ★W3 지점 핀: 스펙 W3 가 지목한 세 GUI 스폰(진단 `claude_missing_hint` · 업데이트 팩
    /// 반영 `maybe_apply_pending_update` · 재시작 전 drain `install_update`)이 실제로 봉인
    /// 조립점을 소비하는지 함수 본문 단위로 박제한다 — 빌더만 남고 호출부가 raw Command 로
    /// 회귀하면 봉인이 무언으로 풀린다(census 검체의 marker 단언과 같은 장르 · 개수 위장 차단).
    ///
    /// ★범위 정직 고지: 사용자 버튼류(start_master·run_skill 등)·rotate 계열 drain·pane env 는
    /// **의도적으로** 범위 밖이다(스펙 W3 · SPAWN-MAP §C-3 — 그 지점들의 편입은 master 결정).
    #[test]
    fn gui_spec_w3_sites_consume_sealed_builder() {
        let src = include_str!("main.rs");
        // 자기참조 회피: 이 파일 자신을 스캔하므로 니들은 조각 결합으로 만든다(census 핀 규약).
        let marker = concat!("sealed_sidecar", "_cys(");
        for head in [
            concat!("fn claude_missing", "_hint("),
            concat!("fn maybe_apply_pending", "_update("),
            concat!("fn install", "_update("),
        ] {
            let start = src.find(head).unwrap_or_else(|| {
                panic!("{head} 정의를 못 찾았다 — 함수명이 바뀌었으면 이 핀도 함께 이사하라")
            });
            // 본문 = 정의부터 첫 최상위 닫는 중괄호(열 0 `}`)까지 — 이 파일의 top-level fn 규약.
            let end = src[start..]
                .find("\n}\n")
                .map(|e| start + e)
                .unwrap_or(src.len());
            let body = &src[start..end];
            assert!(
                body.contains(marker),
                "{head} 본문에 봉인 조립점({marker}) 소비가 없다 — raw Command 회귀 = 설치 창 라이벌 데몬 재발"
            );
        }
    }

    /// ★W-B2 회귀 핀(감사 blocker #4 의 GUI 절반): GUI 직스폰 env 키 집합 ⊇ pane 스폰
    /// **runtime 규약** env 키 집합(PATH·HOME backfill·PYTHONDONTWRITEBYTECODE·PYTHONUTF8).
    /// 종전 누락 2종(PYTHONUTF8·HOME backfill) 탓에 한국어 Windows(cp949) GUI 직스폰
    /// 부트 체인이 UnicodeEncodeError 로 즉사했다 — 목표는 누락 0 이고 이 핀이 그걸 박제한다.
    ///
    /// ★범위 한계(정직 고지): pane 스폰(state.rs `create_surface_with_env`)은 위 규약에 더해
    /// pane **정체성** env(TERM·LANG·CYS_SURFACE_ID/REF·CYS_SOCKET·CYS_PACK_DIR 등)를 얹지만,
    /// 그것들은 PTY/surface 소속 표식이라 "직스폰 CLI 자식"인 GUI 경로의 대칭 대상이 아니다 —
    /// 이 핀의 pane 측 기준은 **공용 규약(cys::spawn_env_pairs)** 이다. state.rs 는 bin
    /// 크레이트라 여기서 심볼 참조가 불가능하고(W-B2 는 state.rs 무접촉 제약) pane literal
    /// ("PYTHONUTF8","1")은 아래 ③에서 literal 거울로 핀한다.
    #[test]
    fn gui_spawn_env_matches_pane_spawn_env() {
        // ① 규약 완전집합 핀: 조건을 강제(PATH 변경 유발·HOME 부재·USERPROFILE 실재)하면
        //    4키 전부 나와야 한다 — 여기서 키가 빠지면 "규약 소비" 자체가 반쪽이 된다.
        let full = cys::spawn_env_pairs(
            std::path::Path::new("/nonexistent-exe-dir-for-pin"),
            "/usr/bin:/bin",
            None,
            Some("C:\\Users\\x"),
        );
        let full_keys: std::collections::BTreeSet<&str> =
            full.iter().map(|(k, _)| k.as_str()).collect();
        for want in ["PATH", "HOME", cys::ENV_PY_NO_BYTECODE, cys::ENV_PY_UTF8] {
            assert!(
                full_keys.contains(want),
                "공용 규약(spawn_env_pairs)에서 {want} 키가 사라졌다 — GUI/pane 대칭의 기반 소실"
            );
        }

        // ② 상위집합 핀: **같은 프로세스 env** 아래에서 GUI 직스폰(inject_runtime_path)이
        //    pane 규약 키를 하나도 빠뜨리지 않는다(W-B2 이전: PYTHONUTF8·HOME 2종 누락).
        let mut cmd = std::process::Command::new("true");
        inject_runtime_path(&mut cmd);
        let gui_keys: std::collections::BTreeSet<String> = cmd
            .get_envs()
            .filter_map(|(k, v)| v.map(|_| k.to_string_lossy().into_owned()))
            .collect();
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .expect("테스트 바이너리 exe_dir 조회 실패");
        let pane_pairs = cys::spawn_env_pairs_from_process(&exe_dir);
        let missing: Vec<&str> = pane_pairs
            .iter()
            .map(|(k, _)| k.as_str())
            .filter(|k| !gui_keys.contains(*k))
            .collect();
        assert!(
            missing.is_empty(),
            "GUI 직스폰 env 가 pane 규약 키를 누락했다: {missing:?} — cp949 즉사/HOME 붕괴 재발"
        );

        // ③ 무조건 쌍 2종은 값까지 literal 로 핀 — pane 측 state.rs literal("PYTHONUTF8","1")
        //    주입과의 파리티(중복 주입 무해 근거 = 값 동일)를 상수 우회 없이 못박는다.
        for (k, want) in [("PYTHONDONTWRITEBYTECODE", "1"), ("PYTHONUTF8", "1")] {
            let got = cmd
                .get_envs()
                .find(|(ek, _)| *ek == std::ffi::OsStr::new(k))
                .and_then(|(_, v)| v)
                .map(|v| v.to_string_lossy().into_owned());
            assert_eq!(
                got.as_deref(),
                Some(want),
                "GUI 직스폰 무조건 쌍 {k}={want} 소실 — 값이 다르면 pane literal 과의 무해 중복 근거도 무너진다"
            );
        }
    }

    // ══════════════════════════════════════════════════════════════════════
    // ★4R 계열 수리 회귀핀 + 적대적 반증 편입(adv1~adv9)
    // ──────────────────────────────────────────────────────────────────────
    // 이 블록은 **존치**한다. red→green 을 거친 반증이므로 지우면 그 결함이 무방비로 돌아온다.
    // 전부 **헤르메틱**하다: 실기계 로그인 프로필을 태우지 않고(스텁 셸 스크립트를 임시 디렉터리에
    // 만들어 그것을 셸로 지정) `/usr/local/bin` 을 절대 건드리지 않으며 `std::env::set_var` 를 쓰지
    // 않는다(전역 env 를 만지지 않으므로 병렬 실행 직렬화용 Mutex 자체가 필요 없다 — 잠금은 경합을
    // 줄이는 것이지 없애는 것이 아니므로, 아예 만지지 않는 쪽이 강하다).
    // ══════════════════════════════════════════════════════════════════════

    /// 테스트 전용 임시 루트(테스트마다 고유 — 병렬 실행 간섭 없음).
    #[cfg(unix)]
    fn adv_dir(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("cys-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// **스텁 로그인 셸**: 인자(-lc …)를 무시하고 미리 정해 둔 stdout 만 뱉는 실행 파일.
    /// 실기계 rc(~/.zshenv 등)를 태우지 않고도 "로그인 셸이 이런 출력을 냈다"를 재현할 수 있다.
    #[cfg(unix)]
    fn stub_shell(dir: &std::path::Path, name: &str, stdout: &str) -> String {
        use std::os::unix::fs::PermissionsExt;
        let p = dir.join(name);
        std::fs::write(
            &p,
            format!("#!/bin/sh\ncat <<'__CYS_STUB_EOF__'\n{stdout}\n__CYS_STUB_EOF__\n"),
        )
        .unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p.to_string_lossy().to_string()
    }

    /// 프로브 명령이 만드는 출력 형태(두 구간)를 그대로 조립한다.
    #[cfg(unix)]
    fn probe_stdout(cys_lines: &[&str], cysd_lines: &[&str]) -> String {
        let mut s = String::new();
        s.push_str(PROBE_BEGIN_MARK);
        s.push('\n');
        for l in cys_lines {
            s.push_str(l);
            s.push('\n');
        }
        s.push_str(PROBE_END_MARK);
        s.push('\n');
        s.push_str(PROBE_BEGIN_MARK_D);
        s.push('\n');
        for l in cysd_lines {
            s.push_str(l);
            s.push('\n');
        }
        s.push_str(PROBE_END_MARK_D);
        s
    }

    /// ADV-1 (C4 경화): 로그인 셸이 읽는 파일에 `cys` **함수 래퍼**가 있으면 `which -a cys` 는 함수
    /// 본문을 여러 줄로 뱉고, 본문 줄이 `/` 로 시작하면 예전 파서가 그것을 경로로 격상했다 —
    /// 그 결과 정상 설치가 `installed_shadowed` 로 뒤집히고, **존재하지 않는 경로**를 지우라고
    /// 안내했다(사용자는 지울 수도 없다).
    #[cfg(unix)]
    #[test]
    fn adv1_shell_function_wrapper_never_becomes_a_fake_shadow() {
        let dir = adv_dir("adv1");
        let target = dir.join("cys");
        std::fs::write(&target, b"ours").unwrap();
        let t = target.to_string_lossy().to_string();
        let cmd = which_probe_command();

        // 기준선: 래퍼 없는 출력.
        let clean = stub_shell(&dir, "sh-clean", &probe_stdout(&[&t], &[]));
        let base = classify_install_status(&run_which_probe(&clean, &cmd, "zsh").cys, &t, "zsh");
        assert_eq!(base.status, "installed", "전제 확인: 래퍼 없으면 정상 설치다");

        // 래퍼 있음: zsh 실측 형태(`cys () {` / 들여쓴 본문 / `}` 뒤에 진짜 경로).
        let wrapped = stub_shell(
            &dir,
            "sh-wrapped",
            &probe_stdout(
                &["cys () {", "\t/opt/foo/cys --wrap \"$@\"", "}", &t],
                &[],
            ),
        );
        let v = classify_install_status(&run_which_probe(&wrapped, &cmd, "zsh").cys, &t, "zsh");
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(v.status, base.status, "함수 래퍼가 판정을 바꾸면 안 된다(가짜 그림자)");
        assert_eq!(
            v.shadowed_by, base.shadowed_by,
            "존재하지 않는 경로를 지우라고 안내하게 된다"
        );
    }

    /// ADV-2 (I1): PATH 항목에 후행 슬래시가 있으면 which 가 `/dir//cys` 를 찍고, 문자열 완전일치가
    /// 어긋나 **우리가 방금 만든 링크 자신**을 '앞을 가리는 남의 cys' 로 지목한다 — 경고문이 자기
    /// 링크를 지우라고 안내하므로, 사용자가 따르면 설치가 스스로를 파괴한다.
    #[cfg(unix)]
    #[test]
    fn adv2_trailing_slash_path_never_shadows_our_own_link() {
        let dir = adv_dir("adv2");
        let target = dir.join("cys");
        std::fs::write(&target, b"ours").unwrap();
        let t = target.to_string_lossy().to_string();
        let doubled = format!("{}//cys", dir.to_string_lossy());
        let sh = stub_shell(&dir, "sh-slash", &probe_stdout(&[&doubled], &[]));
        let v = classify_install_status(&run_which_probe(&sh, &which_probe_command(), "zsh").cys, &t, "zsh");
        for w in &v.warnings {
            println!("[ADV-2] 경고문: {w}");
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(v.status, "installed", "같은 파일을 남의 것으로 오판하면 안 된다");
        assert_eq!(v.shadowed_by, None, "자기 링크를 지우라고 안내하면 안 된다");
    }

    /// ADV-3 (C1): 설치가 남의 **심볼릭**을 말없이 갈아 끼우던 파괴 비대칭. 같은 대상을 해제는
    /// SkipForeignTarget 으로 지킨다 — BLOCK-1 이 고친 병의 나머지 절반.
    #[cfg(unix)]
    #[test]
    fn adv3_install_no_longer_destroys_a_foreign_symlink_silently() {
        let root = adv_dir("adv3");
        let td = root.join("bin");
        let src = root.join("cys.app/Contents/MacOS");
        let other = root.join("otherpkg");
        std::fs::create_dir_all(&td).unwrap();
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(src.join("cys"), b"ours").unwrap();
        std::fs::write(src.join("cysd"), b"ours-d").unwrap();
        std::fs::write(other.join("cys"), b"THEIRS").unwrap();
        std::os::unix::fs::symlink(other.join("cys"), td.join("cys")).unwrap();

        let tds = td.to_string_lossy().to_string();
        let pre: Vec<LinkProbe> = ["cys", "cysd"]
            .iter()
            .map(|n| probe_link(&format!("{tds}/{n}")))
            .collect();
        let planned = plan_install_backups(&pre, "1700000000");
        let uninstall_verdict = decide_cli_uninstall(&pre[0]);
        assert_eq!(
            uninstall_verdict,
            UninstallAction::SkipForeignTarget,
            "전제: 해제는 남의 링크를 보호한다"
        );
        assert!(
            !planned.is_empty(),
            "설치가 남의 링크를 갈아 끼우면서 사용자에게 통보할 근거를 하나도 만들지 않았다"
        );

        let script = build_install_script(&src.join("cys"), &src.join("cysd"), &tds, "1700000000");
        let out = std::process::Command::new("/bin/sh").arg("-c").arg(&script).output().unwrap();
        assert!(out.status.success(), "전제: 설치 스크립트는 성공한다");
        let now = std::fs::read_link(td.join("cys")).unwrap();
        let backups: Vec<String> = std::fs::read_dir(&td)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.contains("cys-backup"))
            .collect();
        let said = String::from_utf8_lossy(&out.stdout).to_string();
        let _ = std::fs::remove_dir_all(&root);

        assert_eq!(now, src.join("cys"), "우리 링크로 갈아 끼워져야 한다");
        assert_eq!(backups.len(), 1, "남의 링크가 백업 없이 사라졌다: {backups:?}");
        assert!(
            !parse_pair_markers(&said, BACKUP_MARK).is_empty(),
            "스크립트가 자기가 한 일을 보고하지 않았다: {said}"
        );
    }

    /// ADV-4 (I3③): 설치가 남의 실체 파일을 백업한 뒤 해제를 하면 **원본이 복원되지 않아**
    /// 사용자의 cys 명령은 설치 전보다 나쁜 상태(아예 없음)로 남았다.
    #[cfg(unix)]
    #[test]
    fn adv4_uninstall_restores_the_users_original_binary() {
        let root = adv_dir("adv4");
        let td = root.join("bin");
        let src = root.join("cys.app/Contents/MacOS");
        std::fs::create_dir_all(&td).unwrap();
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("cys"), b"ours").unwrap();
        std::fs::write(src.join("cysd"), b"ours-d").unwrap();
        std::fs::write(td.join("cys"), b"USER-REAL-BINARY").unwrap();
        let tds = td.to_string_lossy().to_string();

        // ① 설치
        let script = build_install_script(&src.join("cys"), &src.join("cysd"), &tds, "1700000000");
        assert!(std::process::Command::new("/bin/sh").arg("-c").arg(&script).output().unwrap().status.success());
        // ② 해제 — 잔존 백업을 관측해 계획에 넣는다.
        let probes: Vec<LinkProbe> = ["cys", "cysd"]
            .iter()
            .map(|n| probe_link(&format!("{tds}/{n}")))
            .collect();
        let backups = observe_leftover_backups(&tds, &["cys", "cysd"]);
        assert_eq!(backups.len(), 1, "설치가 만든 백업을 상태 관측이 보지 못한다: {backups:?}");
        let plan = plan_cli_uninstall(&probes, &backups);
        assert_eq!(
            plan.restore,
            vec![(backups[0].clone(), format!("{tds}/cys"))],
            "복원 계획이 서지 않았다"
        );
        let us = build_uninstall_script(&plan.remove, &plan.restore);
        let out = std::process::Command::new("/bin/sh").arg("-c").arg(&us).output().unwrap();
        assert!(out.status.success(), "해제 스크립트 실패: {us}");
        let said = String::from_utf8_lossy(&out.stdout).to_string();

        let restored_content = std::fs::read_to_string(td.join("cys")).unwrap_or_default();
        let bak_gone = !std::path::Path::new(&backups[0]).exists();
        let cysd_gone = std::fs::symlink_metadata(td.join("cysd")).is_err();
        let markers = parse_pair_markers(&said, RESTORE_MARK);
        let _ = std::fs::remove_dir_all(&root);

        assert_eq!(
            restored_content, "USER-REAL-BINARY",
            "설치 전에 있던 사용자의 cys 가 해제 후에도 돌아오지 않았다"
        );
        assert!(bak_gone, "복원했는데 백업본이 그대로 남아 두 벌이 됐다");
        assert!(cysd_gone, "우리 cysd 링크는 지워져야 한다");
        assert_eq!(markers.len(), 1, "복원 사실을 stdout 으로 보고하지 않았다: {said}");
    }

    /// ADV-5 (C2): 해제 스크립트가 **중간에** 실패하면 이미 지운 것을 보고할 자리가 없었다
    /// (설치 쪽 MAJOR-N1 과 같은 결함 · 같은 커밋에서 한쪽만 고쳤다).
    #[cfg(unix)]
    #[test]
    fn adv5_uninstall_partial_failure_reports_what_already_happened() {
        use std::os::unix::fs::PermissionsExt;
        let root = adv_dir("adv5");
        let open_dir = root.join("open");
        let locked_dir = root.join("locked");
        let bundle = root.join("cys.app/Contents/MacOS");
        std::fs::create_dir_all(&open_dir).unwrap();
        std::fs::create_dir_all(&locked_dir).unwrap();
        std::fs::create_dir_all(&bundle).unwrap();
        std::fs::write(bundle.join("cys"), b"x").unwrap();
        std::fs::write(bundle.join("cysd"), b"y").unwrap();
        std::os::unix::fs::symlink(bundle.join("cys"), open_dir.join("cys")).unwrap();
        std::os::unix::fs::symlink(bundle.join("cysd"), locked_dir.join("cysd")).unwrap();
        // 두 번째 링크가 든 **디렉터리**를 읽기전용으로 만들어 rm 을 거부시킨다(chflags 보다 안전 —
        // 되돌리지 못한 채 패닉해도 remove_dir_all 이 막히지 않는다).
        std::fs::set_permissions(&locked_dir, std::fs::Permissions::from_mode(0o555)).unwrap();

        let probes: Vec<LinkProbe> = vec![
            probe_link(&open_dir.join("cys").to_string_lossy()),
            probe_link(&locked_dir.join("cysd").to_string_lossy()),
        ];
        let plan = plan_cli_uninstall(&probes, &[]);
        assert_eq!(plan.remove.len(), 2, "전제: 둘 다 우리 링크다");
        let script = build_uninstall_script(&plan.remove, &plan.restore);
        let out = std::process::Command::new("/bin/sh").arg("-c").arg(&script).output().unwrap();
        let rc_ok = out.status.success();
        // ★수리 지점: 실패 반환 **전에** 재관측하고 그 사실을 에러 문구에 담는다.
        // (MAJOR-5) 이 시나리오에는 복원이 없으므로 restored 는 빈 목록이다.
        let (gone, left) = observe_removed(&plan.remove, &[]);
        let msg =
            uninstall_failure_message("심볼릭 제거 실패: rm: Permission denied", &gone, &left, &[]);
        println!("[ADV-5] rc_ok={rc_ok} gone={gone:?} left={left:?}");
        println!("[ADV-5] 사용자에게 나가는 문구:\n{msg}");

        std::fs::set_permissions(&locked_dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        let _ = std::fs::remove_dir_all(&root);

        assert!(!rc_ok, "전제: 부분 실패 상황이다(잠긴 디렉터리에서 rm 이 거부돼야 한다)");
        assert_eq!(gone.len(), 1, "이미 지워진 것을 세지 못했다");
        assert_eq!(left.len(), 1, "남은 것을 세지 못했다");
        assert!(msg.contains("이미 제거된 것"), "부분 성공 사실이 문구에 없다: {msg}");
        assert!(msg.contains("남아 있는 것"), "잔존 사실이 문구에 없다: {msg}");
        // ★G2(5R) 사실은 남기되 **복구 명령 산문은 백엔드가 만들지 않는다** — 같은 사실을 상시
        // 기계 필드로도 들고 있어, 백엔드가 문장을 만들면 토스트가 두 벌이 된다.
        assert!(left.iter().all(|p| msg.contains(p)), "남은 경로가 문구에 없다: {msg}");
        assert!(!msg.contains("sudo "), "복구 명령 산문이 백엔드에 남아 있다(G2 회귀): {msg}");
    }

    /// ADV-6: `ln -sfn` 이 정말로 디렉터리 심볼릭 안으로 새지 않는지 실측(주석의 주장 검증).
    #[cfg(unix)]
    #[test]
    fn adv6_ln_sfn_does_not_leak_into_a_directory_symlink() {
        let root = adv_dir("adv6");
        let td = root.join("bin");
        let elsewhere = root.join("etc");
        std::fs::create_dir_all(&td).unwrap();
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::write(root.join("srcbin"), b"s").unwrap();
        std::os::unix::fs::symlink(&elsewhere, td.join("cys")).unwrap();
        let script = format!(
            "/bin/ln -sfn {} {}",
            sh_squote(&root.join("srcbin").to_string_lossy()),
            sh_squote(&td.join("cys").to_string_lossy())
        );
        let out = std::process::Command::new("/bin/sh").arg("-c").arg(&script).output().unwrap();
        let leaked = elsewhere.join("srcbin").exists();
        let replaced = std::fs::read_link(td.join("cys")).map(|t| t.ends_with("srcbin")).unwrap_or(false);
        println!("[ADV-6] rc={} leaked={leaked} replaced={replaced}", out.status.success());
        let _ = std::fs::remove_dir_all(&root);
        assert!(!leaked && replaced, "-n 이 누출을 막는다는 주석의 주장");
    }

    /// ADV-7 (C4): 끝 표식은 '명령이 끝까지 돌았다'만 증명한다 — **측정 출력의 격리**는 하지 않는다.
    /// rc 파일이 stdout 에 `/` 로 시작하는 한 줄만 뱉어도 그것이 목록 1순위(=가짜 그림자)가 된다.
    #[cfg(unix)]
    #[test]
    fn adv7_rc_stdout_noise_never_outranks_the_real_measurement() {
        let dir = adv_dir("adv7");
        let target = dir.join("cys");
        std::fs::write(&target, b"ours").unwrap();
        let t = target.to_string_lossy().to_string();
        // 사내 툴체인 프로필이 흔히 찍는 형태 — **공백 없는 절대경로 한 줄**(가장 강한 형태:
        // 공백 배제 규칙으로도 걸러지지 않으므로 오직 시작 표식만이 막는다).
        let mut noisy = String::from("/opt/corp/toolchain/env\n");
        noisy.push_str(&probe_stdout(&[&t], &[]));
        let sh = stub_shell(&dir, "sh-noisy", &noisy);
        let v = classify_install_status(&run_which_probe(&sh, &which_probe_command(), "zsh").cys, &t, "zsh");
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(v.status, "installed", "rc 배너가 측정을 오염시키면 안 된다");
        assert_eq!(v.shadowed_by, None);
    }

    /// ADV-8 (I2): `installed_shadowed`(=설치 미완료 경고) 직후 버튼 라벨이 '해제'로 뒤집혀
    /// 재시도 경로가 사라졌다 — 두 진실원(설치 판정=PATH 유효성 / 상태 조회=링크 존재)이 실제로
    /// 어긋나는 **전제**를 여기서 못박는다.
    ///
    /// ★G9(2026-08-25 5R) 라벨 단언은 여기서 **삭제**했다. 라벨 규칙의 유일 진실원은
    /// `ui/src/clipath.ts :: cliButtonIntent` 이고, Rust `cli_button_label` 은 아무도 부르지 않는
    /// 죽은 판정이면서 TS 와 **반대 규칙**을 초록으로 못박고 있었다(계약이 갈라진 사실의 은신처).
    /// 라벨 단언 이관처: `ui/src/clipath.test.ts`(bun test).
    #[cfg(unix)]
    #[test]
    fn adv8_shadowed_install_keeps_the_retry_path() {
        let root = adv_dir("adv8");
        let td = root.join("bin");
        let bundle = root.join("cys.app/Contents/MacOS");
        std::fs::create_dir_all(&td).unwrap();
        std::fs::create_dir_all(&bundle).unwrap();
        std::fs::write(bundle.join("cys"), b"x").unwrap();
        std::fs::write(bundle.join("cysd"), b"y").unwrap();
        std::os::unix::fs::symlink(bundle.join("cys"), td.join("cys")).unwrap();
        std::os::unix::fs::symlink(bundle.join("cysd"), td.join("cysd")).unwrap();
        let tds = td.to_string_lossy().to_string();
        let probes: Vec<LinkProbe> = ["cys", "cysd"]
            .iter()
            .map(|n| probe_link(&format!("{tds}/{n}")))
            .collect();
        let link_state = classify_cli_links(&probes);
        // 같은 순간의 설치 판정: 그림자화(앞을 가리는 남의 cys 가 있다).
        let v = classify_install_status(
            &WhichProbe::Completed(vec!["/opt/homebrew/bin/cys".into()]),
            &format!("{tds}/cys"),
            "zsh",
        );
        let _ = std::fs::remove_dir_all(&root);

        // 두 진실원이 같은 순간에 서로 다른 말을 한다 — 이것이 라벨 규칙이 필요한 이유이고,
        // 규칙 자체(어느 라벨을 낼 것인가)는 TS 가 소유한다(G9).
        assert_eq!(link_state, CliLinkState::Ours, "전제: 링크는 둘 다 만들어졌다");
        assert_eq!(v.status, "installed_shadowed", "전제: 설치는 미완료다");
    }

    /// ADV-9 (C5): 검증은 `cys` 하나만 쟀다. `cysd` 가 앞에서 가려져도 '설치 완료'가 나갔다.
    #[cfg(unix)]
    #[test]
    fn adv9_cysd_shadowing_is_measured_and_reported() {
        let cmd = which_probe_command();
        assert!(
            cmd.contains("cysd"),
            "cysd 링크를 만들어 놓고 cysd 가 실제로 잡히는지는 한 번도 재지 않는다: {cmd}"
        );

        let dir = adv_dir("adv9");
        let cys = dir.join("cys");
        let cysd = dir.join("cysd");
        std::fs::write(&cys, b"ours").unwrap();
        std::fs::write(&cysd, b"ours-d").unwrap();
        let (tc, tcd) = (
            cys.to_string_lossy().to_string(),
            cysd.to_string_lossy().to_string(),
        );
        // cys 는 우리 것이 1순위, cysd 는 남의 것이 앞을 가린다.
        let foreign_cysd = dir.join("foreign-cysd");
        std::fs::write(&foreign_cysd, b"theirs").unwrap();
        let fcd = foreign_cysd.to_string_lossy().to_string();
        let sh = stub_shell(&dir, "sh-cysd", &probe_stdout(&[&tc], &[&fcd, &tcd]));
        let pair = run_which_probe(&sh, &cmd, "zsh");
        let cys_verdict = classify_install_status(&pair.cys, &tc, "zsh");
        let warn = cysd_shadow_warning(&pair.cys, &pair.cysd, &tcd, "zsh");
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(cys_verdict.status, "installed", "cys 축은 정상이어야 한다(전제)");
        let warn = warn.expect("cysd 가 가려졌는데 사용자에게 아무 말도 하지 않는다");
        assert!(warn.contains(&fcd), "무엇이 가리는지 경로를 알려야 한다: {warn}");
        assert!(warn.contains("cysd"), "무엇이 문제인지 밝혀야 한다: {warn}");
    }

    // ── C2/C3/I1/I3 순수 판정 핀 ─────────────────────────────────────────

    /// ★C3(4R) **산문 금지 대칭**: 해제 등급 판정이 Rust 산문에 의존하지 않는다.
    /// 3R 은 설치 경로만 기계 필드(`unverified_reason`)로 옮겼고, 해제 경로의 소비자는 여전히
    /// '이미 해제' 라는 문구를 정규식으로 읽었다 — 문구를 한 단어만 다듬으면 정상 해제가 조용히
    /// '부분 완료'로 오보고된다.
    #[test]
    fn c3_uninstall_grade_is_decided_by_machine_tags_not_prose() {
        // 태그 집합은 셋뿐이고 Remove 는 skip 이 아니다.
        assert_eq!(skip_reason_tag(&UninstallAction::Remove), None);
        assert_eq!(skip_reason_tag(&UninstallAction::SkipAbsent), Some(SKIP_REASON_ABSENT));
        assert_eq!(
            skip_reason_tag(&UninstallAction::SkipNotSymlink),
            Some(SKIP_REASON_NOT_SYMLINK)
        );
        assert_eq!(
            skip_reason_tag(&UninstallAction::SkipForeignTarget),
            Some(SKIP_REASON_FOREIGN_TARGET)
        );
        // 'absent' 만 무해다. 남의 것이 남아 있으면 무해가 아니다.
        assert!(all_skips_benign(&[]), "건너뛴 것이 없으면 무해다");
        assert!(all_skips_benign(&[
            SKIP_REASON_ABSENT.to_string(),
            SKIP_REASON_ABSENT.to_string()
        ]));
        assert!(!all_skips_benign(&[
            SKIP_REASON_ABSENT.to_string(),
            SKIP_REASON_FOREIGN_TARGET.to_string()
        ]));
        assert!(!all_skips_benign(&[SKIP_REASON_NOT_SYMLINK.to_string()]));

        // ★계약 핀: 태그와 **인덱스가 1:1** 이고, 문구를 바꿔도 태그는 흔들리지 않는다.
        let plan = plan_cli_uninstall(
            &[
                probe("/usr/local/bin/cys", false, false, None),
                probe("/usr/local/bin/cysd", true, true, Some("/opt/homebrew/bin/cysd")),
            ],
            &[],
        );
        assert_eq!(plan.skipped.len(), plan.skipped_reasons.len(), "인덱스 대응이 깨졌다");
        assert_eq!(
            plan.skipped_reasons,
            vec![
                SKIP_REASON_ABSENT.to_string(),
                SKIP_REASON_FOREIGN_TARGET.to_string()
            ]
        );
        assert!(!all_skips_benign(&plan.skipped_reasons));
    }

    /// ★C3 **정규식 재도입 차단**(해제 경로 · 설치 경로엔 이미 있다).
    /// 소비자가 등급을 산문으로 되돌리면 Rust 문구 한 단어에 UI 등급이 매달린다.
    #[test]
    fn c3_uninstall_prose_is_never_a_contract() {
        // 기계 태그는 **ASCII 소문자+밑줄**만 쓴다 — 사람이 읽는 문구와 절대 겹치지 않는 모양이다.
        for tag in [
            SKIP_REASON_ABSENT,
            SKIP_REASON_NOT_SYMLINK,
            SKIP_REASON_FOREIGN_TARGET,
        ] {
            assert!(
                tag.chars().all(|c| c.is_ascii_lowercase() || c == '_'),
                "기계 태그에 산문이 섞였다: {tag}"
            );
        }
        // 문구가 바뀌어도 태그는 그대로다 — 이 관계가 계약이다.
        let a = plan_cli_uninstall(&[probe("/usr/local/bin/cys", false, false, None)], &[]);
        assert_eq!(a.skipped_reasons, vec![SKIP_REASON_ABSENT.to_string()]);
        assert!(
            a.skipped[0].contains("/usr/local/bin/cys"),
            "문구에는 경로가 있어야 한다(사람용): {:?}",
            a.skipped
        );
        // UI 는 문구가 아니라 태그를 본다. '이미 해제' 라는 어절이 문구에서 사라져도 등급은 불변.
        assert!(all_skips_benign(&a.skipped_reasons));
    }

    /// ★I1(4R) 경로 정규화는 **설치·해제·상태 조회 세 경로 모두**에 걸린다(계열!).
    #[test]
    fn i1_path_normalization_applies_to_all_three_paths() {
        // 순수 정규화 자체.
        assert_eq!(normalize_path_str("/usr/local/bin//cys"), "/usr/local/bin/cys");
        assert_eq!(normalize_path_str("/usr/local/bin/cys/"), "/usr/local/bin/cys");
        assert_eq!(normalize_path_str("///a////b//"), "/a/b");
        assert_eq!(normalize_path_str("/"), "/", "루트가 빈 문자열로 접히면 안 된다");
        assert_eq!(normalize_path_str("//"), "/");
        assert!(paths_equivalent("/usr/local/bin//cys", "/usr/local/bin/cys"));
        assert!(!paths_equivalent("/usr/local/bin/cys", "/usr/local/bin/cysd"));

        // ① 설치 판정: 후행 슬래시가 자기 링크를 그림자로 만들지 않는다.
        let v = classify_install_status(
            &WhichProbe::Completed(vec!["/usr/local/bin//cys".into()]),
            "/usr/local/bin/cys",
            "zsh",
        );
        assert_eq!(v.status, "installed");
        assert_eq!(v.shadowed_by, None);

        // ② 해제 판정: 연속 슬래시가 든 링크 대상도 우리 것으로 인식한다(못 지우면 영영 못 지운다).
        assert!(links_into_cys_bundle("/Applications//cys.app/Contents/MacOS/cys"));
        assert!(links_into_cys_bundle("/Applications/cys.app/Contents/MacOS//cysd"));
        assert_eq!(
            decide_cli_uninstall(&probe(
                "/usr/local/bin/cys",
                true,
                true,
                Some("/Applications//cys.app/Contents/MacOS/cys")
            )),
            UninstallAction::Remove
        );
        // 남의 것은 여전히 남의 것이다(정규화가 가드를 넓히지 않는다).
        assert!(!links_into_cys_bundle("/Applications/cys.app.bak-044/Contents/MacOS/cys"));
        assert!(!links_into_cys_bundle("/Applications//Other.app/Contents/MacOS/cys"));

        // ③ 상태 조회: 같은 판정을 공유하므로 자동으로 따라온다.
        assert_eq!(
            classify_cli_links(&[
                probe("/usr/local/bin/cys", true, true, Some("/Applications//cys.app/Contents/MacOS/cys")),
                probe("/usr/local/bin/cysd", true, true, Some("/Applications/cys.app/Contents/MacOS//cysd")),
            ]),
            CliLinkState::Ours
        );
    }

    /// ★I1 이중 확인: 문자열로 못 접는 별칭을 `(dev, ino)` 동일성으로 접는다.
    #[cfg(unix)]
    #[test]
    fn i1_inode_identity_folds_aliases_the_string_cannot() {
        let dir = adv_dir("i1ino");
        let real = dir.join("cys");
        std::fs::write(&real, b"ours").unwrap();
        let alias = dir.join("alias-cys");
        std::os::unix::fs::symlink(&real, &alias).unwrap();
        let (r, a) = (
            real.to_string_lossy().to_string(),
            alias.to_string_lossy().to_string(),
        );
        assert!(!paths_equivalent(&a, &r), "전제: 문자열로는 다른 경로다");
        assert!(same_file_ident(&a, &r), "같은 실체인데 (dev,ino) 가 다르다고 나온다");
        assert!(!same_file_ident("/nonexistent-a-xyz", "/nonexistent-b-xyz"), "관측 실패는 false");

        // 판정 앞단에서 접히면 그림자 오판이 사라진다.
        let folded = canonicalize_probe_to_target(WhichProbe::Completed(vec![a.clone()]), &r);
        let v = classify_install_status(&folded, &r, "zsh");
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(v.status, "installed", "같은 실체를 남의 것으로 오판했다");
    }

    /// ★I3①(4R) 백업본 이름 규칙은 **정확히 우리 것만** 집는다 — 남의 `.bak` 을 우리 것이라
    /// 착각하면 '복원'이 곧 남의 파일 파괴가 된다.
    #[test]
    fn i3_backup_name_rule_matches_only_our_own() {
        assert!(is_our_backup_name("cys.cys-backup-1700000000", "cys"));
        assert!(is_our_backup_name("cysd.cys-backup-1", "cysd"));
        // 이름이 다르다 / 접미가 다르다 / 스탬프가 숫자가 아니다 / 스탬프가 없다.
        assert!(!is_our_backup_name("cys.cys-backup-1700000000", "cysd"));
        assert!(!is_our_backup_name("cys.bak", "cys"));
        assert!(!is_our_backup_name("cys.cys-backup-STAMP", "cys"));
        assert!(!is_our_backup_name("cys.cys-backup-", "cys"));
        assert!(!is_our_backup_name("cys", "cys"));
        // 여러 개면 최신(스탬프 최대) 하나.
        let cands = vec![
            "/b/cys.cys-backup-100".to_string(),
            "/b/cys.cys-backup-900".to_string(),
            "/b/cys.cys-backup-500".to_string(),
            "/b/cys.bak".to_string(),
            "/other/cys.cys-backup-999".to_string(), // 다른 디렉터리 = 후보 아님
        ];
        assert_eq!(
            pick_restore_backup("/b/cys", &cands).as_deref(),
            Some("/b/cys.cys-backup-900")
        );
        assert_eq!(pick_restore_backup("/b/cysd", &cands), None, "이름이 다르면 복원하지 않는다");
    }

    /// ★I3①(4R) 상태 조회가 잔존 백업을 **관측**한다 — 60초 토스트를 놓치면 다시는 알 수 없었다.
    #[cfg(unix)]
    #[test]
    fn i3_leftover_backups_are_observable_from_the_status_path() {
        let dir = adv_dir("i3obs");
        let d = dir.to_string_lossy().to_string();
        std::fs::write(dir.join("cys"), b"link-placeholder").unwrap();
        std::fs::write(dir.join("cys.cys-backup-1700000000"), b"USER").unwrap();
        std::fs::write(dir.join("cysd.cys-backup-1700000001"), b"USERD").unwrap();
        std::fs::write(dir.join("cys.bak"), b"someone else").unwrap();
        let found = observe_leftover_backups(&d, &["cys", "cysd"]);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(found.len(), 2, "잔존 백업을 못 본다: {found:?}");
        assert!(found.iter().all(|p| p.contains(".cys-backup-")));
        // 없는 디렉터리는 빈 목록(에러가 아니라) — 클린 macOS 에서 매끄럽게 떨어진다.
        assert!(observe_leftover_backups("/nonexistent-dir-xyz", &["cys"]).is_empty());
    }

    /// ★I5(4R) 자기보고 파싱: 계획이 아니라 **사실**을 읽는다.
    #[test]
    fn i5_script_self_report_is_parsed_and_merged_with_observation() {
        let out = "noise line\n\
CYS-BACKED-UP:/usr/local/bin/cys:/usr/local/bin/cys.cys-backup-17\n\
  CYS-BACKED-UP:/usr/local/bin/cysd:/usr/local/bin/cysd.cys-backup-17  \n\
CYS-BACKED-UP:broken\n";
        assert_eq!(
            parse_pair_markers(out, BACKUP_MARK),
            vec![
                (
                    "/usr/local/bin/cys".to_string(),
                    "/usr/local/bin/cys.cys-backup-17".to_string()
                ),
                (
                    "/usr/local/bin/cysd".to_string(),
                    "/usr/local/bin/cysd.cys-backup-17".to_string()
                ),
            ],
            "구분자 없는 줄은 버리고, 앞뒤 공백은 관용한다"
        );
        assert!(parse_pair_markers(out, RESTORE_MARK).is_empty(), "접두가 다르면 집지 않는다");
        // 합집합: 자기보고 우선, 중복 제거, 관측만 있는 것도 살아남는다.
        let reported = vec![("a".to_string(), "a.bak".to_string())];
        let observed = vec![
            ("a".to_string(), "a.bak".to_string()),
            ("b".to_string(), "b.bak".to_string()),
        ];
        assert_eq!(
            merge_backup_facts(reported, observed),
            vec![
                ("a".to_string(), "a.bak".to_string()),
                ("b".to_string(), "b.bak".to_string())
            ]
        );
    }

    /// ★I7(4R) 부트 회귀핀: APFS 데이터볼륨 펌링크 형태도 Canonical 이다.
    /// 지금까지 핀은 `strict_install_bundle_ok` 쪽에만 있었다 — `classify_bundle_dir` 은
    /// autoregister·boot 안전모드 게이트가 공유하므로 그쪽이 뒤집히면 정규 설치가 안전모드로 떨어진다.
    #[test]
    fn classify_bundle_dir_pins_data_volume_firmlink_forms() {
        use std::path::Path;
        for p in [
            "/System/Volumes/Data/Applications/cys.app/Contents/MacOS",
            "/System/Volumes/Data/Users/x/Applications/cys.app/Contents/MacOS",
        ] {
            assert_eq!(
                classify_bundle_dir(Path::new(p)),
                BundleKind::Canonical,
                "데이터볼륨 경유 실행이 비정규로 떨어지면 정규 설치가 안전모드에 갇힌다: {p}"
            );
            assert!(
                autoregister_allowed(&classify_bundle_dir(Path::new(p))),
                "같은 판정을 쓰는 autoregister 가드도 함께 통과해야 한다: {p}"
            );
        }
        // 부트 게이트(같은 함수를 소비)도 정상 부트여야 한다.
        assert_eq!(
            boot_path_verdict(
                Path::new("/System/Volumes/Data/Applications/cys.app/Contents/MacOS/cys-app"),
                false,
            ),
            BootPathVerdict::Canonical,
        );
        assert_eq!(
            boot_path_verdict(
                Path::new("/System/Volumes/Data/Users/x/Applications/cys.app/Contents/MacOS/cys-app"),
                false,
            ),
            BootPathVerdict::Canonical,
        );
        // 설치 전용 엄격 판정도 같은 형태를 통과한다(펌링크 별칭 제거 — MINOR-N8).
        assert!(strict_install_bundle_ok(
            Path::new("/System/Volumes/Data/Applications/cys.app/Contents/MacOS"),
            Path::new("/Users/x")
        ));
        assert!(strict_install_bundle_ok(
            Path::new("/System/Volumes/Data/Users/x/Applications/cys.app/Contents/MacOS"),
            Path::new("/Users/x")
        ));
    }

    /// ★I6(2026-08-25 4R) **계약 기계화**: 손으로 쓴 표를 실물 덤프로 **대체**한다.
    ///
    /// clipath.test.ts 의 `RUST_*_REPORT` 표는 사본이라 실물이 바뀌어도 빨개지지 않았다(드리프트의
    /// 은신처). 이제 Rust 가 `#[derive(serde::Serialize)]` 실물을 직렬화해 **키 집합 + 타입 태그**를
    /// `ui/src/__contract__.json` 으로 덤프하고, TS 게이트가 그 파일을 읽어 expectShape 의 기준으로
    /// 삼는다. 어느 필드에 `#[serde(rename=...)]` 를 붙이면 이 파일의 키가 즉시 바뀌고 TS 픽스처와
    /// 어긋나 게이트가 빨개진다.
    ///
    /// Option 필드는 Some/None **두 표본**을 합집합해야 `"string|null"` 이 나온다 — 한 표본만 보면
    /// `"null"` 로 굳어 계약이 좁아진다.
    #[test]
    fn dump_report_contract_for_the_ui_gate() {
        use std::collections::{BTreeMap, BTreeSet};

        /// TS 쪽 `tagOf` 와 **같은 규칙**이어야 한다(빈 배열은 string[] — every() 가 true).
        fn tag_of(v: &serde_json::Value) -> &'static str {
            match v {
                serde_json::Value::Null => "null",
                serde_json::Value::Bool(_) => "boolean",
                serde_json::Value::Number(_) => "number",
                serde_json::Value::String(_) => "string",
                serde_json::Value::Array(a) => {
                    if a.iter().all(|x| x.is_string()) {
                        "string[]"
                    } else {
                        "unknown[]"
                    }
                }
                serde_json::Value::Object(_) => "object",
            }
        }

        fn shape(samples: &[serde_json::Value]) -> BTreeMap<String, String> {
            let mut acc: BTreeMap<String, BTreeSet<&'static str>> = BTreeMap::new();
            for s in samples {
                let obj = s.as_object().expect("리포트는 객체로 직렬화된다");
                for (k, v) in obj {
                    acc.entry(k.clone()).or_default().insert(tag_of(v));
                }
            }
            acc.into_iter()
                .map(|(k, tags)| {
                    let mut v: Vec<&str> = tags.iter().copied().filter(|t| *t != "null").collect();
                    v.sort_unstable();
                    if tags.contains("null") {
                        v.push("null");
                    }
                    (k, v.join("|"))
                })
                .collect()
        }

        let install_samples = vec![
            serde_json::to_value(InstallCliReport {
                ok: true,
                status: "installed".into(),
                target_dir: "/usr/local/bin".into(),
                cys_link: "/usr/local/bin/cys".into(),
                cysd_link: "/usr/local/bin/cysd".into(),
                source_cys: "/Applications/cys.app/Contents/MacOS/cys".into(),
                effective_cys: Some("/usr/local/bin/cys".into()),
                shadowed_by: Some("/opt/homebrew/bin/cys".into()),
                unverified_reason: Some(UNVERIFIED_NOT_ON_PATH.into()),
                warnings: vec!["w".into()],
            })
            .unwrap(),
            serde_json::to_value(InstallCliReport {
                ok: false,
                status: "unverified".into(),
                target_dir: "/usr/local/bin".into(),
                cys_link: "/usr/local/bin/cys".into(),
                cysd_link: "/usr/local/bin/cysd".into(),
                source_cys: "/Applications/cys.app/Contents/MacOS/cys".into(),
                effective_cys: None,
                shadowed_by: None,
                unverified_reason: None,
                warnings: vec![],
            })
            .unwrap(),
        ];
        let uninstall_samples = vec![serde_json::to_value(UninstallCliReport {
            ok: true,
            removed: vec!["/usr/local/bin/cys".into()],
            skipped: vec!["/usr/local/bin/cysd — 없음(이미 해제된 상태)".into()],
            skipped_reasons: vec![SKIP_REASON_ABSENT.into()],
            skipped_benign: true,
            restored: vec![],
            warnings: vec![],
        })
        .unwrap()];
        let status_samples = vec![serde_json::to_value(CliInstallStatusReport {
            platform_supported: true,
            installed: false,
            state: "absent".into(),
            cys_link: "/usr/local/bin/cys".into(),
            cysd_link: "/usr/local/bin/cysd".into(),
            notes: vec![],
            backups: vec!["/usr/local/bin/cys.cys-backup-1700000000".into()],
        })
        .unwrap()];

        let doc = serde_json::json!({
            "_generated_by": "src-tauri/src/main.rs :: dump_report_contract_for_the_ui_gate",
            "_contract": "키 집합 + 타입 태그. TS 게이트(ui/src/clipath.test.ts)의 expectShape 기준. 손으로 고치지 말 것 — cargo test 가 덮어쓴다.",
            "InstallCliReport": shape(&install_samples),
            "UninstallCliReport": shape(&uninstall_samples),
            "CliInstallStatusReport": shape(&status_samples),
        });

        // ★쓰기가 **먼저**다. 이 파일은 "Rust 가 실제로 보내는 것"의 거울이므로, 실물이 이상해도
        // 그대로 비춰야 TS 게이트가 그 이상함을 잡는다. 여기서 먼저 단언해 버리면 rename 사고가
        // Rust 층에서 멈춰 파일이 낡은 채로 남고, **TS 게이트는 초록으로 통과한다**(거울이 아니라
        // 필터가 된다). 실측 확인함(2026-08-25 I6 실험): 단언을 앞에 두면 TS 게이트가 안 빨개진다.
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../ui/src/__contract__.json");
        std::fs::write(
            &path,
            format!("{}\n", serde_json::to_string_pretty(&doc).unwrap()),
        )
        .unwrap_or_else(|e| panic!("계약 덤프 실패({}): {e}", path.display()));

        // 자기 점검(쓰기 뒤): Option 두 표본 합집합이 실제로 "string|null" 을 만들었는가 +
        // 이 라운드가 새로 요구한 기계 필드들이 실물에 실려 있는가.
        assert_eq!(
            doc["InstallCliReport"]["unverified_reason"], "string|null",
            "Option 필드 합집합이 깨졌다 — 한 표본만 보면 계약이 좁아진다"
        );
        assert_eq!(doc["InstallCliReport"]["warnings"], "string[]");
        assert_eq!(doc["UninstallCliReport"]["skipped_benign"], "boolean");
        assert_eq!(doc["UninstallCliReport"]["skipped_reasons"], "string[]");
        assert_eq!(doc["UninstallCliReport"]["restored"], "string[]");
        assert_eq!(
            doc["CliInstallStatusReport"]["backups"], "string[]",
            "잔존 백업이 기계 필드로 나가지 않으면 UI 가 다시 산문을 파싱하게 된다"
        );
    }

    // ── ★5R(2026-08-25) BLOCK-1 / MAJOR-4 / MAJOR-5 / MAJOR-6 / G3 회귀핀 ─────────────────

    /// ★BLOCK-1: osascript 반환값 줄 분리기(순수). CR·CRLF·LF 를 전부 나눈다.
    #[test]
    fn split_osascript_lines_handles_cr_crlf_and_lf() {
        assert_eq!(split_osascript_lines("A\rB\rC\n"), vec!["A", "B", "C"]);
        assert_eq!(split_osascript_lines("A\r\nB\nC"), vec!["A", "B", "C"]);
        assert_eq!(split_osascript_lines(""), Vec::<&str>::new());
        assert_eq!(split_osascript_lines("\r\n"), vec![""]);
        // 한글(다중바이트)이 섞여도 바이트 인덱싱이 경계를 깨지 않는다.
        assert_eq!(split_osascript_lines("가\r나\n"), vec!["가", "나"]);
        // 사람용 정규화는 CR 을 LF 로 편다 — 토스트에서 여러 줄이 한 줄로 뭉개지지 않게.
        assert_eq!(osascript_text_to_lf("A\rB\r\nC"), "A\nB\nC");
        // 회귀핀: 표준 `lines()` 로는 CR 구분을 못 나눈다(이것이 BLOCK-1 의 원인이었다).
        assert_eq!("A\rB\rC\n".lines().count(), 1);
    }

    /// ★BLOCK-1(b) **손으로 쓴 픽스처를 쓰지 않는다** — 실제 `osascript` 를 호출해 구분자를 얻고,
    /// 그 실물 문자열을 파서에 먹인다. `with administrator privileges` 가 없으므로 승인이 필요 없다.
    /// osascript 가 없는 환경이면 이 테스트만 건너뛰되 **건너뛴 사실을 stdout 에 찍는다**(무음 스킵 금지).
    #[test]
    fn parse_pair_markers_reads_real_osascript_return_values() {
        let out = match std::process::Command::new("osascript")
            .arg("-e")
            .arg("do shell script \"echo CYS-BACKED-UP:/a:/b; echo CYS-RESTORED:/c:/d\"")
            .output()
        {
            Ok(o) => o,
            Err(e) => {
                println!(
                    "[SKIP] parse_pair_markers_reads_real_osascript_return_values: \
osascript 를 실행할 수 없어 건너뜁니다({e}) — macOS 가 아닌 환경으로 보입니다."
                );
                return;
            }
        };
        let said = String::from_utf8_lossy(&out.stdout).to_string();
        println!("[REAL osascript stdout bytes] {:?}", said);
        assert!(out.status.success(), "전제: 승인 없이 성공해야 한다: {said}");
        // ★실물이 정말 CR 구분인지 먼저 못박는다 — 이 전제가 깨지면 수리의 근거가 사라진다.
        assert!(
            said.contains('\r'),
            "실물 구분자가 CR 이 아니다 — BLOCK-1 의 전제가 바뀌었다: {said:?}"
        );
        assert_eq!(
            parse_pair_markers(&said, BACKUP_MARK),
            vec![("/a".to_string(), "/b".to_string())],
            "실물 CR 구분 출력에서 백업 표식을 못 읽는다: {said:?}"
        );
        assert_eq!(
            parse_pair_markers(&said, RESTORE_MARK),
            vec![("/c".to_string(), "/d".to_string())],
            "두 번째 마커가 첫 마커와 같은 줄로 뭉쳐 읽혔다(BLOCK-1 회귀): {said:?}"
        );
    }

    /// ★MAJOR-4 **실패 경로도 실물로** 못박는다. 셸이 비-0 으로 끝나면 `do shell script` 는
    /// stderr(비면 stdout)를 `0:NN: execution error: ` 접두 뒤에 붙이고 끝에 종료상태 ` (3)` 을
    /// 덧붙인다 — 마커가 줄 첫머리에 없고 payload 뒤에 잡음이 붙는다.
    #[test]
    fn parse_pair_markers_reads_markers_from_a_failing_osascript_error_string() {
        let out = match std::process::Command::new("osascript")
            .arg("-e")
            .arg("do shell script \"echo CYS-BACKED-UP:/a:/b; echo CYS-RESTORED:/c:/d; exit 3\"")
            .output()
        {
            Ok(o) => o,
            Err(e) => {
                println!(
                    "[SKIP] parse_pair_markers_reads_markers_from_a_failing_osascript_error_string: \
osascript 를 실행할 수 없어 건너뜁니다({e}) — macOS 가 아닌 환경으로 보입니다."
                );
                return;
            }
        };
        assert!(!out.status.success(), "전제: 실패 경로여야 한다");
        // 프로덕션과 같은 방식으로 두 스트림을 합쳐 읽는다.
        let said = {
            let mut t = String::from_utf8_lossy(&out.stdout).to_string();
            t.push('\n');
            t.push_str(&String::from_utf8_lossy(&out.stderr));
            t
        };
        println!("[REAL osascript failure bytes] {:?}", said);
        assert!(
            said.contains("execution error"),
            "전제: 오류 문자열 형태가 바뀌었다: {said:?}"
        );
        assert_eq!(
            parse_pair_markers(&said, BACKUP_MARK),
            vec![("/a".to_string(), "/b".to_string())],
            "실패 경로에서 자기보고를 못 읽는다(마커가 줄 첫머리에 없다): {said:?}"
        );
        assert_eq!(
            parse_pair_markers(&said, RESTORE_MARK),
            vec![("/c".to_string(), "/d".to_string())],
            "마지막 마커 뒤에 붙는 종료상태 ' (3)' 가 경로에 섞여 들어갔다: {said:?}"
        );
    }

    /// ★MAJOR-6: 셸 `case` 패턴과 Rust 접미사 상수는 **한 규칙**이다.
    #[test]
    fn bundle_link_pattern_and_rust_suffixes_are_one_rule() {
        assert_eq!(
            BUNDLE_LINK_PATTERN,
            format!("*{BUNDLE_LINK_SUFFIX_CYS}|*{BUNDLE_LINK_SUFFIX_CYSD}"),
            "셸 패턴과 Rust 접미사가 갈라지면 판정과 집행이 다른 결론을 낸다"
        );
    }

    /// ★MAJOR-6 **판정(Rust) ↔ 집행(셸) 일치**를 실물 `/bin/sh` 로 확인한다.
    ///
    /// I1 은 `normalize_path_str` 을 Rust 에만 넣었고 셸 `case` 는 `readlink` 원문을 그대로 봤다.
    /// 그래서 `…/MacOS//cys` 형태에서 Rust=우리 것 / 셸=남의 것으로 갈렸다. 여기서는 **표를 손으로
    /// 쓰지 않고** 실제 심볼릭을 만들어 프로덕션 해제 스크립트를 돌린 뒤, 지워졌는가(집행)와
    /// `links_into_cys_bundle`(판정)이 **같은 답**인지 대조한다.
    #[cfg(unix)]
    #[test]
    fn major6_shell_execution_and_rust_judgment_agree_on_every_link_form() {
        let dir = adv_dir("major6");
        // (링크 대상 문자열, 사람이 읽는 설명) — 정답은 손으로 적지 않는다. Rust 판정을 기준으로
        // 삼고 셸 집행이 그것과 일치하는지만 본다(둘이 갈라지는 것이 결함이다).
        let targets: Vec<&str> = vec![
            "/Applications/cys.app/Contents/MacOS/cys",
            "/Applications//cys.app/Contents/MacOS/cys",
            "/Applications/cys.app/Contents/MacOS//cysd",
            "/Applications/cys.app/Contents/MacOS/cys/",
            "/a/cys.app/Contents/MacOS/cys.app/Contents/MacOS/cys",
            "/Applications/Other.app/Contents/MacOS/cys",
            "/Applications/cys.app.bak-1/Contents/MacOS/cys",
            "/opt/homebrew/bin/cys",
            "/Applications/cys.app/Contents/MacOS/cys-app",
        ];
        let mut paths: Vec<String> = vec![];
        for (i, t) in targets.iter().enumerate() {
            let p = dir.join(format!("link{i}"));
            std::os::unix::fs::symlink(t, &p).unwrap();
            paths.push(p.to_string_lossy().to_string());
        }
        let script = build_uninstall_script(&paths, &[]);
        println!("[MAJOR-6 script] {script}");
        let out = std::process::Command::new("/bin/sh")
            .arg("-c")
            .arg(&script)
            .output()
            .unwrap();
        println!("[MAJOR-6 stderr] {}", String::from_utf8_lossy(&out.stderr));
        assert!(out.status.success(), "해제 스크립트 실패: {script}");
        let mut mismatches: Vec<String> = vec![];
        for (i, t) in targets.iter().enumerate() {
            let removed_by_shell = std::fs::symlink_metadata(&paths[i]).is_err();
            let ours_by_rust = links_into_cys_bundle(t);
            println!("[MAJOR-6] {t} → 셸집행 제거={removed_by_shell} / Rust판정 우리것={ours_by_rust}");
            if removed_by_shell != ours_by_rust {
                mismatches.push(format!("{t} (셸={removed_by_shell}, Rust={ours_by_rust})"));
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            mismatches.is_empty(),
            "판정과 집행이 갈라진다 — 한쪽만 고친 수리다: {mismatches:?}"
        );
        // 표가 실제로 두 답을 다 담고 있어야 이 테스트가 의미가 있다(전부 같은 답이면 장식이다).
        assert!(targets.iter().any(|t| links_into_cys_bundle(t)));
        assert!(targets.iter().any(|t| !links_into_cys_bundle(t)));
    }

    /// ★MAJOR-6(설치 축 대칭): 연속 슬래시가 낀 **우리 링크**를 설치가 남의 것으로 보고 백업하면
    /// 멱등 재설치가 백업을 쌓는다(그리고 사용자에게 거짓 통보가 나간다). 실물 셸로 확인한다.
    #[cfg(unix)]
    #[test]
    fn major6_install_treats_a_double_slash_bundle_link_as_ours() {
        let root = adv_dir("major6i");
        let td = root.join("bin");
        let src = root.join("cys.app/Contents/MacOS");
        std::fs::create_dir_all(&td).unwrap();
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("cys"), b"ours").unwrap();
        std::fs::write(src.join("cysd"), b"ours-d").unwrap();
        // 우리 번들을 가리키지만 **연속 슬래시**가 낀 형태(사람이 손으로 만든 링크·PATH 잔재).
        let odd = format!("{}//cys", src.to_string_lossy());
        std::os::unix::fs::symlink(&odd, td.join("cys")).unwrap();
        let tds = td.to_string_lossy().to_string();

        let pre: Vec<LinkProbe> = ["cys", "cysd"]
            .iter()
            .map(|n| probe_link(&format!("{tds}/{n}")))
            .collect();
        // Rust 판정: 우리 것이므로 백업 계획에 들어가지 않는다.
        let planned = plan_install_backups(&pre, "M6");
        let script = build_install_script(&src.join("cys"), &src.join("cysd"), &tds, "M6");
        let out = std::process::Command::new("/bin/sh")
            .arg("-c")
            .arg(&script)
            .output()
            .unwrap();
        let backed_up = td.join("cys.cys-backup-M6").exists();
        let said = String::from_utf8_lossy(&out.stdout).to_string();
        let _ = std::fs::remove_dir_all(&root);

        assert!(out.status.success(), "설치 스크립트 실패: {script}");
        assert!(
            planned.iter().all(|(o, _)| !o.ends_with("/cys")),
            "Rust 판정이 우리 링크를 백업 대상으로 봤다: {planned:?}"
        );
        assert!(
            !backed_up,
            "셸 집행이 우리 링크를 남의 것으로 보고 백업했다 — 판정과 집행이 갈라졌다(MAJOR-6): {said}"
        );
    }

    /// ★MAJOR-5/G1: 해제가 **실패**했을 때, 실패 직전에 이미 되돌린 사용자 원본을
    /// '아직 남아 있는 것'으로 세어 지우라고 안내하면 안 된다(성공 경로에만 있던 예외의 대칭).
    #[cfg(unix)]
    #[test]
    fn major5_uninstall_failure_does_not_count_the_restored_original_as_leftover() {
        let dir = adv_dir("major5");
        let d = dir.to_string_lossy().to_string();
        // cys 자리: 복원이 일어나 **사용자 원본이 그 자리에 있다**(그래서 파일이 존재한다).
        std::fs::write(dir.join("cys"), b"USER-REAL-BINARY").unwrap();
        // cysd 자리: 지우지 못하고 우리 링크가 그대로 남았다.
        std::fs::write(dir.join("bundle-cysd"), b"x").unwrap();
        std::os::unix::fs::symlink(dir.join("bundle-cysd"), dir.join("cysd")).unwrap();
        let planned = vec![format!("{d}/cys"), format!("{d}/cysd")];
        let restored = vec![format!("{d}/cys")];

        let (gone, left) = observe_removed(&planned, &restored);
        let msg = uninstall_failure_message("심볼릭 제거 실패: rm: Permission denied", &gone, &left, &restored);
        println!("[MAJOR-5] gone={gone:?} left={left:?}\n{msg}");
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(gone, vec![format!("{d}/cys")], "복원된 자리는 '제거됨'이다");
        assert_eq!(left, vec![format!("{d}/cysd")], "정말 남은 것만 잔존이다");
        assert!(
            msg.contains("되돌린 것"),
            "복원 사실이 실패 문구에 없다 — 사용자는 자기 원본이 돌아왔는지 모른다: {msg}"
        );
        // ★핵심 회귀핀: 복원된 원본이 '아직 남아 있는 것' 목록에 실려서는 안 된다.
        let leftover_section = msg.split("아직 남아 있는 것").nth(1).unwrap_or("");
        assert!(
            !leftover_section.contains(&format!("{d}/cys\n")),
            "방금 되돌린 사용자 원본을 지우라고 안내한다(MAJOR-5 회귀): {msg}"
        );
        // (G2) 백엔드는 복구 명령 문장을 만들지 않는다.
        assert!(!msg.contains("sudo "), "복구 명령 산문이 백엔드에 남아 있다: {msg}");
    }

    /// ★G3: cysd 중복 경고 억제가 `Unmeasured` 분기에만 있고 **가장 흔한 경우**
    /// (둘 다 Completed(empty) = PATH 에 폴더가 없다)에는 없었다.
    #[test]
    fn g3_cysd_note_is_not_a_second_copy_of_the_cys_axis_fact() {
        let (tc, tcd) = ("/usr/local/bin/cys", "/usr/local/bin/cysd");
        // ① 둘 다 못 찾음 = 원인 하나(PATH 구성). cys 축이 이미 말했으므로 cysd 는 침묵한다.
        let both_empty = WhichProbe::Completed(vec![]);
        let v = classify_install_status(&both_empty, tc, "zsh");
        assert_eq!(v.status, "unverified");
        assert_eq!(v.unverified_reason, Some(UNVERIFIED_NOT_ON_PATH));
        assert_eq!(
            cysd_shadow_warning(&both_empty, &both_empty, tcd, "zsh"),
            None,
            "같은 원인을 두 번 말한다(G3 회귀)"
        );
        // ② cys 는 잡혔는데 cysd 만 없다 = **새 사실**이므로 반드시 말한다(과잉 억제 방지).
        let cys_ok = WhichProbe::Completed(vec![tc.to_string()]);
        let w = cysd_shadow_warning(&cys_ok, &both_empty, tcd, "zsh")
            .expect("cysd 만 없는 것은 새 사실이다 — 억제하면 안 된다");
        assert!(w.contains("cysd"), "{w}");
        // ③ 측정 자체가 실패면 cys 축의 unverified 경고가 같은 사실을 말한다 — 침묵(기존 계약).
        let unmeasured = WhichProbe::Unmeasured("shell died".into());
        assert_eq!(cysd_shadow_warning(&unmeasured, &unmeasured, tcd, "zsh"), None);
    }

    /// ★G4: 상태 조회용 그림자 고지는 **cys·cysd 두 축이 같은 함수**를 쓴다(계열).
    #[test]
    fn g4_status_shadow_note_covers_both_axes_with_one_rule() {
        let t = "/usr/local/bin/cys";
        // 정규화된 같은 경로면 조용하다(I1 과 같은 비교).
        assert_eq!(
            path_shadow_note(&WhichProbe::Completed(vec!["/usr/local/bin//cys".into()]), t, "cys", "zsh"),
            None
        );
        let shadowed = path_shadow_note(
            &WhichProbe::Completed(vec!["/opt/homebrew/bin/cys".into()]),
            t,
            "cys",
            "zsh",
        )
        .expect("앞을 가리는 것이 있으면 말해야 한다");
        assert!(shadowed.contains("/opt/homebrew/bin/cys"), "{shadowed}");
        // 측정 실패는 침묵하지 않는다 — 헌장: 측정 불능은 통과가 아니다.
        let unmeasured = path_shadow_note(&WhichProbe::Unmeasured("tcsh 실패".into()), t, "cys", "zsh")
            .expect("측정 실패를 조용히 삼키면 안 된다");
        assert!(unmeasured.contains("tcsh 실패"), "{unmeasured}");
        // 같은 함수가 cysd 축에도 그대로 쓰인다(이름만 다르다).
        let d = path_shadow_note(&WhichProbe::Completed(vec![]), "/usr/local/bin/cysd", "cysd", "zsh")
            .expect("cysd 축도 같은 규칙으로 말해야 한다");
        assert!(d.contains("cysd"), "{d}");
    }


    /// ★MAJOR-C(2026-08-25 6R) **판정 ≠ 집행 — 존재 술어 축 회귀핀.**
    ///
    /// `Path::exists()` 는 심볼릭을 **추종**한다. 그래서 대상이 사라진 심볼릭(dangling)을 '없다'고
    /// 답하는데, 집행하는 셸은 `[ -e X ] || [ -L X ]` 로 **링크 자체**를 본다. C1 이후 설치는 남의
    /// 심볼릭도 백업하므로 dangling 백업본은 정상 산출물이고, 그 위에서 사용자가 승격 프롬프트를
    /// 취소하면 아무 일도 없었는데 "이미 되돌림 / 이미 제거됨" 이라는 전부 거짓인 보고가 나갔다.
    ///
    /// 이 핀은 dangling 심볼릭을 **실제로 만들고** ①Rust 판정과 ②`/bin/sh` 집행이 같은 답을
    /// 내는지 실행으로 대조한다 — 문자열 단언만으로는 이 격차를 잡을 수 없다(MAJOR-6 과 같은 방식).
    #[cfg(unix)]
    #[test]
    fn majorc_existence_predicate_agrees_with_the_shell_on_dangling_symlinks() {
        use std::process::Command;
        let root = std::env::temp_dir().join(format!(
            "cys-majorc-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let td = root.join("bin");
        std::fs::create_dir_all(&td).unwrap();

        let orig = td.join("cys").to_string_lossy().to_string();
        let bak = backup_path_for(&orig, "1700000000");
        // 백업본은 **대상이 없는 심볼릭**이다 — 남의 도구가 이미 지워진 곳을 가리키고 있었고,
        // 설치가 그 링크를 통째로 mv 한 결과. 실물로 만든다.
        std::os::unix::fs::symlink(root.join("gone-target"), &bak).unwrap();
        // 우리 링크는 아직 그 자리에 있다(= 해제가 일어나지 않았다).
        std::os::unix::fs::symlink(
            root.join("cys.app/Contents/MacOS/cys"),
            std::path::Path::new(&orig),
        )
        .unwrap();

        // ① 셸의 존재 술어(집행 쪽 진실).
        let shell_sees_backup = Command::new("/bin/sh")
            .arg("-c")
            .arg(format!(
                "if [ -e {b} ] || [ -L {b} ]; then exit 0; else exit 1; fi",
                b = sh_squote(&bak)
            ))
            .status()
            .unwrap()
            .success();
        assert!(
            shell_sees_backup,
            "전제 붕괴: 셸이 dangling 백업본을 못 본다면 이 핀의 대조 대상이 없다"
        );
        // 그리고 exists() 는 **못 본다** — 이 사실이 격차의 원인이다(전제 고정).
        assert!(
            !std::path::Path::new(&bak).exists(),
            "전제 붕괴: dangling 심볼릭인데 exists() 가 true 다"
        );

        // ② 설치 쪽 보고: 백업본이 실재하므로 사용자에게 알려야 한다.
        let observed = observe_existing_backups(&[(orig.clone(), bak.clone())]);
        assert_eq!(
            observed,
            vec![(orig.clone(), bak.clone())],
            "dangling 백업본을 '생기지 않았다'고 지우면 사용자는 자기 파일을 되찾을 수 없다"
        );
        // 같은 축의 나머지 관측자도 함께 못박는다(전수 점검의 증거): 디렉터리 열거는 심볼릭을
        // 추종하지 않으므로 dangling 백업본도 그대로 잡힌다 — 해제가 되돌릴 후보를 잃지 않는다.
        assert_eq!(
            observe_leftover_backups(&td.to_string_lossy(), &["cys", "cysd"]),
            vec![bak.clone()],
            "해제가 dangling 백업본을 후보에서 놓치면 복원 대칭이 깨진다"
        );

        // ③ 해제 취소 분기: 아무 일도 일어나지 않았다 → 복원도 제거도 없다.
        //    집행 셸을 실제로 돌려 같은 결론인지 대조한다.
        let script = build_uninstall_script(&[], &[(bak.clone(), orig.clone())]);
        let out = Command::new("/bin/sh").arg("-c").arg(&script).output().unwrap();
        let said = String::from_utf8_lossy(&out.stdout).to_string();
        let shell_restored = parse_pair_markers(&said, RESTORE_MARK);
        assert!(
            shell_restored.is_empty(),
            "셸은 원본 자리가 차 있으면 복원하지 않는다: {said}"
        );
        let judged = observe_restored(&[(bak.clone(), orig.clone())]);
        assert!(
            judged.is_empty(),
            "판정이 셸과 어긋난다 — 아무 일도 없었는데 '되돌림'이라고 보고한다: {judged:?}"
        );
        // 그 거짓 보고가 흘러들던 곳: observe_removed 의 restored 예외.
        let (gone, left) = observe_removed(&[orig.clone()], &judged);
        assert!(
            gone.is_empty() && left == vec![orig.clone()],
            "링크가 남아 있는데 '제거됨'으로 세면 '✅ 해제 완료'가 거짓이 된다: gone={gone:?} left={left:?}"
        );

        // ④ 반대 방향(너무 조인 것이 아님을 증명): 원본 자리를 비우면 셸은 실제로 되돌리고,
        //    판정도 같은 답을 내야 한다.
        std::fs::remove_file(&orig).unwrap();
        let script2 = build_uninstall_script(&[], &[(bak.clone(), orig.clone())]);
        let out2 = Command::new("/bin/sh").arg("-c").arg(&script2).output().unwrap();
        let said2 = String::from_utf8_lossy(&out2.stdout).to_string();
        assert_eq!(
            parse_pair_markers(&said2, RESTORE_MARK),
            vec![(bak.clone(), orig.clone())],
            "셸이 dangling 백업본을 되돌리지 못했다: {said2}"
        );
        let judged2 = observe_restored(&[(bak.clone(), orig.clone())]);
        assert_eq!(
            judged2,
            vec![orig.clone()],
            "집행은 되돌렸는데 판정이 못 본다 — 같은 격차의 반대편"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    /// ★BLOCK-B(2026-08-25 6R) **소스 텍스트 불변식**: 아이템을 통째로 지우는 `#[cfg(…)]` 를
    /// 파일 최상위(열 0) 아이템 앞에 새로 두지 않는다. ★7R(MINOR-4)에서 대상 종류를 `fn` 에서
    /// `static`·`const`·`struct`·`enum`·`type`·`union`·`trait`·`impl`·`mod`·`use` 까지 넓혔다 —
    /// 예전에는 `fn` 이 아니면 판정에 **도달조차 하지 않아** 같은 병이 그대로 통과했다.
    ///
    /// 사고: `same_file_ident`·`canonicalize_probe_to_target` 에 `#[cfg(unix)]` 가 붙어 있었는데
    /// 호출부(`probe_path_shadows`)는 `#[cfg_attr(not(target_os = "macos"), allow(dead_code))]` 뿐이라
    /// **Windows 에서도 살아남았다**. `allow(dead_code)` 는 경고만 끄지 코드를 제거하지 않는다.
    /// 결과는 Windows 컴파일 즉사(`error[E0425]: cannot find function … found an item that was
    /// configured out`). 이 병은 개별 함수가 아니라 **형태**의 병이므로 형태를 못박는다:
    /// 플랫폼 갈라짐은 **본문 안**에 둔다(같은 파일의 `no_console` 이 원형).
    ///
    /// allowlist 는 base(v0.14.24)에 이미 있던 것들이다 — 그쪽은 호출부까지 같은 cfg 로 짝지어져
    /// 있고, 이 라운드의 지배 규칙(신규 기능 금지)에 따라 손대지 않는다. 여기에 이름을 **추가하려면**
    /// 그 함수의 모든 호출부가 같은 cfg 안에 있음을 먼저 확인해야 한다.
    #[test]
    fn blockb_no_new_file_level_cfg_gated_items() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/main.rs");
        // 측정 불능은 통과가 아니다 — 못 읽으면 실패한다.
        let src = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("main.rs 를 읽지 못했다({}): {e}", path.display()));
        let lines: Vec<&str> = src.lines().collect();

        // base(v0.14.24)에 이미 있던 최상위 cfg 게이트 함수들. 늘리지 않는다.
        const ALLOWED: &[&str] = &[
            "connect_to",
            "current_boot_verdict",
            "translocation_guidance",
            "bundle_integrity_guidance",
            "seal_selfdiag_marker",
            "seal_selfdiag_skips",
            // ★MINOR-4(7R) `fn` 이 아니라서 예전 스캐너가 **판정에 도달조차 못 했던** base 아이템.
            // 등재 근거를 확인했다: 유일한 사용처가 바로 아래 `seal_broken_cache()` 이고 그 함수도
            // 같은 `#[cfg(target_os = "macos")]` 안이라 짝이 맞는다(main.rs `SEAL_BROKEN_CACHE`).
            "SEAL_BROKEN_CACHE",
            "seal_broken_cache",
            "seal_cache_payload",
            "spawn_seal_selfdiag",
            "merge_integrity_pull",
            "nudge_folder_permissions",
            "maybe_autoregister_launchd",
            "maybe_macos_onboard",
            "onboard_init_pack",
            "maybe_windows_onboard",
        ];

        // ★MINOR-4(2026-08-25 7R) **`fn` 만 보던 스캐너를 아이템 전반으로 넓힌다.**
        //
        // 예전 스캐너는 선언 줄에서 `strip_prefix("fn ")` 에 실패하면 `continue` 했다 — 그래서
        // `static`·`const`·`struct`·`enum`·`type`·`impl` 은 offender 판정에 **도달조차 하지
        // 못했다**(사각이 가설이 아니었다: base 의 `#[cfg(target_os = "macos")] static
        // SEAL_BROKEN_CACHE` 가 그 자리에 실재했다). 그런데 이 핀이 막으려는 병은 "함수가 사라진다"
        // 가 아니라 **"아이템이 통째로 사라지는데 그 이름을 쓰는 코드는 살아남는다"** 이고, 그 병은
        // 종류를 가리지 않는다 — `static` 이 지워져도 `const` 가 지워져도 결과는 똑같은 E0425 다.
        const ITEM_KINDS: &[&str] = &[
            "fn ", "static ", "const ", "struct ", "enum ", "type ", "union ", "trait ", "impl ",
            "mod ", "use ",
        ];
        // 선언 앞에 붙을 수 있는 수식어. 겹쳐 붙는다(`pub unsafe async fn`)므로 순서대로 벗긴다.
        const MODIFIERS: &[&str] = &["pub(crate) ", "pub(super) ", "pub ", "unsafe ", "async "];

        let mut offenders: Vec<(usize, String)> = vec![];
        let mut kinds_seen: Vec<&str> = vec![];
        for (i, line) in lines.iter().enumerate() {
            // 열 0 = 아이템 자체를 지우는 위치. 함수 **안**의 들여쓴 cfg 블록은 대상이 아니다.
            if !line.starts_with("#[cfg(") {
                continue;
            }
            if !(line.contains("unix") || line.contains("target_os") || line.contains("windows")) {
                continue;
            }
            // 뒤따르는 최상위 속성·주석·빈 줄을 건너뛰고 아이템 선언 줄을 찾는다.
            let mut j = i + 1;
            while j < lines.len()
                && (lines[j].starts_with("#[")
                    || lines[j].starts_with("//")
                    || lines[j].trim().is_empty())
            {
                j += 1;
            }
            let Some(decl) = lines.get(j) else { continue };
            let mut rest = decl.trim_end();
            for m in MODIFIERS {
                rest = rest.strip_prefix(m).unwrap_or(rest);
            }
            let Some(kind) = ITEM_KINDS.iter().find(|k| rest.starts_with(**k)) else {
                // 종류를 읽지 못했으면 **통과시키지 않는다** — 측정 불능은 통과가 아니다(헌장).
                // 예전 스캐너의 `continue` 가 정확히 이 자리에서 사각을 만들었다.
                offenders.push((i + 1, format!("<종류를 읽지 못함: {}>", rest.trim())));
                continue;
            };
            kinds_seen.push(kind);
            let after = rest[kind.len()..].trim_start();
            // `static mut X` 처럼 종류 뒤에 한 번 더 붙는 수식어.
            let after = after.strip_prefix("mut ").unwrap_or(after);
            let name: String = after
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            // 식별자가 안 잡히는 형태(`impl<T> …`)는 선언 줄 전체를 이름 삼는다 — 조용히 넘기지 않는다.
            let name = if name.is_empty() {
                after.trim().to_string()
            } else {
                name
            };
            if !ALLOWED.contains(&name.as_str()) {
                offenders.push((i + 1, name));
            }
        }

        assert!(
            offenders.is_empty(),
            "최상위 cfg 로 아이템을 지우는 함수가 새로 생겼다(BLOCK-B 계열 재발). \
아이템을 지우면 호출부가 살아남아 다른 플랫폼에서 E0425 로 즉사한다 — 함수는 모든 플랫폼에서 \
존재하게 두고 본문 안에서 갈라라(`no_console` 형태). 호출부가 전부 같은 cfg 안이라고 확인했다면 \
그때만 ALLOWED 에 넣어라: {offenders:?}"
        );

        // ★전제 고정 A(MINOR-4): 확장이 **살아 있는가**. `fn` 아닌 종류를 한 번도 만나지 못했다면
        // 스캐너가 예전처럼 `fn` 만 보고 있다는 뜻이고, 그러면 이 핀은 사각을 가진 채 초록이 된다.
        // base 에 `static SEAL_BROKEN_CACHE` 가 있으므로 정상 상태에서는 반드시 하나 이상 잡힌다.
        assert!(
            kinds_seen.iter().any(|k| *k != "fn "),
            "스캐너가 `fn` 아닌 최상위 cfg 아이템을 하나도 만나지 못했다 — MINOR-4 확장이 되돌려졌거나 \
선언 줄 파싱이 헛돈다(그 상태의 초록은 '없다'가 아니라 '못 본다'이다): kinds_seen={kinds_seen:?}"
        );

        // 전제 고정 B: 스캐너가 실제로 무언가를 세고 있다(정규식이 헛돌면 이 핀은 항상 초록이다).
        let counted = lines
            .iter()
            .filter(|l| l.starts_with("#[cfg(") && (l.contains("unix") || l.contains("target_os") || l.contains("windows")))
            .count();
        assert!(counted >= 10, "스캐너가 최상위 cfg 속성을 못 찾고 있다(counted={counted})");
    }

    /// ★0.14.41 U7(WP-C1 · 반박 M1 · 온보딩 치명): GUI 가 올리는 관문 보류 처방(본부 마스터·부서장)은
    /// **폴더신뢰(2.1.261+)와 면책 창 둘 다** 기본 선택이 `No, exit` 임을 경고해야 한다. 새 설치의 GUI 첫
    /// 마스터가 바로 폴더신뢰 창을 만나는데, 종전 문안은 면책 창만 경고해 안내대로 Enter 를 누르면 마스터가
    /// 죽었다. 문안만 바꾼다(동작 변경 0).
    #[test]
    fn u7_gate_pending_prescriptions_warn_folder_trust_and_disclaimer_both_no_exit() {
        let src = include_str!("main.rs");
        let body = &src[..src.find("#[cfg(test)]\nmod tests {").expect("테스트 모듈 경계 소실")];
        for anchor in ["\"마스터 pane 은 떴고", "\"부서장 pane 은 떴고"] {
            let i = body.find(anchor).unwrap_or_else(|| panic!("처방 앵커 소실: {anchor}"));
            let seg = &body[i..i + body[i..].find(".trim()").expect("처방 끝 경계")];
            // 소스의 줄 잇기(`\` + 개행 + 들여쓰기)는 문자열에서 사라진다 — 공백을 접어 실제 문안으로 잰다.
            let flat = seg.replace("\\\n", "").split_whitespace().collect::<Vec<_>>().join(" ");
            // ★리뷰1 I-6(minor · 문안 병기): 방향키 처방(2.1.261+ 전용) 옆에 라벨 기준 문장도 있어야
            //   한다 — 사람은 자기 Claude 버전을 모르는 경우가 흔하다(동작 변경 0 · 병기만).
            for tok in ["폴더신뢰(2.1.261+)", "면책", "둘 다", "No, exit", "아래 방향키 1회 뒤 Enter",
                       "Yes, I trust this folder", "Yes, I accept"] {
                assert!(flat.contains(tok), "{anchor} 처방에 {tok:?} 가 없다: {flat}");
            }
            // 구 단독 경고(면책 창만) 문장이 남지 않았다 — 바늘은 이어 붙여 만든다(자기 매치 방지).
            let old = ["★면책 창의 기본", " 선택은 `No, exit` 이라"].concat();
            assert!(!flat.contains(&old), "{anchor}: 면책 창 단독 경고가 남았다");
        }
    }

    /// ★(0.14.41 · U14) 설정 열기 URL 은 **닫힌 표**다 — 고정 target 2개만 URL 을 얻고, 그 밖(임의
    /// 스킴·경로·주입 문자열·대소문자 변형·전체 디스크 접근)은 전부 None 이다.
    #[test]
    fn privacy_settings_url_is_a_closed_table() {
        for t in ["files", "login"] {
            let u = privacy_settings_url(t).unwrap_or_else(|| panic!("{t} 가 표에 없다"));
            assert!(u.starts_with("x-apple.systempreferences:com.apple."), "{u}");
            assert!(!u.contains(' ') && !u.contains(';') && !u.contains('&'), "{u}");
        }
        for bad in ["", "fda", "FILES", "https://x", "files;rm -rf /", "files ", "../files", "login\n"] {
            assert_eq!(privacy_settings_url(bad), None, "{bad:?} 가 URL 을 얻었다");
        }
    }

    /// 모르는 target 은 **스폰 전에** 거부된다(모든 OS) — 테스트는 유효 target 을 부르지 않는다
    /// (맥에서 실제 설정 창이 열린다).
    #[test]
    fn open_privacy_settings_rejects_unknown_target_before_spawn() {
        let e = open_privacy_settings("https://evil.example".into()).unwrap_err();
        assert!(e.contains("unknown target"), "{e}");
    }

    /// 경고 저장소는 폴더당 1건이다(emit 과 pull 이 겹쳐도, 점검이 두 번 돌아도 한 장).
    #[test]
    fn perm_warning_stash_dedupes_per_folder() {
        let mut v = Vec::new();
        stash_perm_warning(&mut v, "Desktop");
        stash_perm_warning(&mut v, "Documents");
        stash_perm_warning(&mut v, "Desktop");
        assert_eq!(v, vec!["Documents".to_string(), "Desktop".to_string()]);
    }

    /// `perm_warnings()` 의 pull 본체(리뷰1 m1) — `[{folder}]` 모양을 잰다. 저장소 내용을
    /// 무시하고 빈 목록을 돌려주는 `take(0)` 류 뮤테이션이 여기서 즉시 FAIL 한다.
    #[test]
    fn perm_warnings_from_returns_folder_shape() {
        let v = vec!["Desktop".to_string(), "Documents".to_string()];
        assert_eq!(
            perm_warnings_from(&v),
            vec![json!({"folder": "Desktop"}), json!({"folder": "Documents"})]
        );
        assert_eq!(perm_warnings_from(&[]), Vec::<Value>::new());
    }

    // ───────── ★(성찰 2회차 · R2F-UI) 앱 노브 셋의 공백(A4 n1) · 새 팀 표지의 응답 값 `spawned`(A3 n1) · 계정 병합의 키 부재(A2 m-1) ─────────

    /// ★R2F-UI(A4 n1): 앱의 되돌리기 노브 셋(`CYS_UPDATE_VERIFY` · `CYS_UPDATE_CHECKED_LAUNCH` · `CYS_DEPT_CREATE_STREAM`)은 **같은 해석 하나**(`knob_turned_off` — 앞뒤 공백을 걷은 값이 `0`)를 쓴다.
    /// 셋이 같은 값에서 같은 답을 내고, 셋의 본문은 그 함수의 부정이며, 제품 코드에 옛 식(`v != Some("0")`)이 남아 있지 않다 — 윈도우 cmd 의 `set X=0 && …` 가 값 끝에 공백을 붙여(`"0 "`)
    /// 되돌리기 손잡이가 듣지 않던 것이 이 핀의 대상이다. 데몬의 다른 노브와 같은 규칙이다.
    #[test]
    fn r2fui_app_knob_parsers_share_one_trim_rule() {
        let table: [Option<&str>; 16] = [
            None,
            Some(""),
            Some(" "),
            Some("0"),
            Some(" 0"),
            Some("0 "),
            Some(" 0 "),
            Some("\t0\r\n"),
            Some("00"),
            Some("0.0"),
            Some("-0"),
            Some("1"),
            Some("false"),
            Some("off"),
            Some("x"),
            Some("\u{ff10}"), // 전각 0 — 닮았지만 0 이 아니다
        ];
        for v in table {
            let off = knob_turned_off(v);
            assert_eq!(update_verify_from_env(v), !off, "CYS_UPDATE_VERIFY 해석이 공용 규칙과 다르다: {v:?}");
            assert_eq!(update_checked_launch_from_env(v), !off, "CYS_UPDATE_CHECKED_LAUNCH 해석이 공용 규칙과 다르다: {v:?}");
            assert_eq!(dept_create_stream_from_env(v), !off, "CYS_DEPT_CREATE_STREAM 해석이 공용 규칙과 다르다: {v:?}");
        }
        // 끄는 값은 앞뒤 공백을 걷은 `0` 뿐이다 — 옛 규칙과 갈라지는 것은 공백 낀 0 하나(윈도우 cmd `set X=0 && …`)
        for v in [Some("0"), Some(" 0"), Some("0 "), Some(" 0 "), Some("\t0\r\n")] {
            assert!(knob_turned_off(v), "{v:?} 는 끄는 값이어야 한다");
        }
        for v in [None, Some(""), Some(" "), Some("00"), Some("0.0"), Some("-0"), Some("1"), Some("false"), Some("off"), Some("x"), Some("\u{ff10}")] {
            assert!(!knob_turned_off(v), "{v:?} 는 끄는 값이 아니다");
        }
        // 소스 핀 — 셋의 본문은 공용 함수의 부정 하나 · 옛 식이 제품 코드 어디에도 없다 · 공용 함수는 trim 으로 비교한다
        for head in ["fn update_verify_from_env(", "fn update_checked_launch_from_env(", "fn dept_create_stream_from_env("] {
            let body = wu_code(wu_seg(head));
            assert!(body.contains("!knob_turned_off(v)"), "{head} 의 본문이 공용 규칙의 부정이 아니다:\n{body}");
        }
        assert_eq!(wu_code(wu_prod()).matches("v != Some(\"0\")").count(), 0, "옛 '정확히 0' 식이 제품 코드에 남았다");
        let shared = wu_code(wu_seg("fn knob_turned_off("));
        assert!(shared.contains("v.map(str::trim) == Some(\"0\")"), "공용 규칙이 앞뒤 공백을 걷어 `0` 과 비교하지 않는다:\n{shared}");
    }

    /// ★R2F-UI(A3 n1): `DeptStageSeen` — 응답의 `spawned` 가 되는 값. `spawn` 표지를 읽었으면 `Some(true)` · 다른 표지만 읽었으면 `Some(false)`(기존 팀을 돌려받은 호출) ·
    /// **하나도 못 읽었으면 `None`**(구 팩·스트리밍 끔 — 키를 싣지 않아 화면이 종전 식으로 판정한다 · `false` 를 싣는 것은 '표지 없음 = 새 팀으로 본다'는 종전 규칙을 뒤집는다).
    #[test]
    fn r2fui_stage_seen_reports_spawned_only_when_a_marker_was_read() {
        let run = |keys: &[&str]| {
            let seen = DeptStageSeen::default();
            for k in keys {
                seen.note(k);
            }
            seen.spawned()
        };
        assert_eq!(run(&[]), None, "표지를 하나도 못 읽었는데 값이 생겼다");
        // 새로 띄운 팀(create/allocate 신규): reserve → probe → spawn → wait → up → seat → done
        assert_eq!(run(&["reserve", "probe", "spawn", "wait", "up", "seat", "done"]), Some(true));
        // 기존 팀을 돌려받은 호출 — 재사용(reserve → probe → up → seat → done) · create 조기 반환(reserve → done) · allocate 멱등 반환(done 하나뿐)
        assert_eq!(run(&["reserve", "probe", "up", "seat", "done"]), Some(false));
        assert_eq!(run(&["reserve", "done"]), Some(false));
        assert_eq!(run(&["done"]), Some(false), "done 하나뿐인 갈래(allocate 멱등 반환)가 '표지 없음' 으로 읽히면 안 된다 — 이것이 순서 의존의 원인이었다");
        // 순서·반복에 무관하다 · 실패로 spawn 까지만 갔어도 spawn 은 읽은 것이다
        assert_eq!(run(&["spawn"]), Some(true));
        assert_eq!(run(&["done", "spawn"]), Some(true));
        assert_eq!(run(&["spawn", "spawn", "done"]), Some(true));
        // 이름이 닮은 키는 spawn 이 아니다(정확 일치만)
        for near in ["Spawn", "SPAWN", "spawn ", " spawn", "spawned", "spawn-2", "respawn", ""] {
            assert_eq!(run(&[near]), Some(false), "{near:?} 는 spawn 표지가 아니다(다른 표지로만 센다)");
        }
    }

    /// ★R2F-UI(A3 n1): 실제 스트리밍 실행기를 지나는 `spawned` — 스크립트가 낸 표지가 콜백을 거쳐 `DeptStageSeen` 에 기억된다. 새 팀 · 기존 팀 · 표지 없음(구 팩) · 노브 끔(콜백이 안 불린다) 네 갈래.
    #[cfg(unix)]
    #[test]
    fn r2fui_stage_seen_through_the_real_streaming_runner() {
        let run = |script: &str, stream: bool| -> Option<bool> {
            let sc = GuScript::new(script);
            let seen = std::sync::Arc::new(DeptStageSeen::default());
            let cb_seen = seen.clone();
            let cmd = sc.cmd();
            let out = gu_within(30, move || run_dept_child(cmd, stream, move |key: &str| cb_seen.note(key))).expect("실행");
            assert!(out.status.success(), "스크립트가 실패했다");
            seen.spawned()
        };
        let new_team = "printf '%s\\n' '[cys-dept] @stage reserve' '[cys-dept] @stage probe' '[cys-dept] @stage spawn' '[cys-dept] @stage wait' '[cys-dept] @stage up' '[cys-dept] @stage seat' '[cys-dept] @stage done' >&2\necho dept-1\n";
        let reuse = "printf '%s\\n' '[cys-dept] @stage reserve' '[cys-dept] @stage probe' '[cys-dept] @stage up' '[cys-dept] @stage done' >&2\necho dept-1\n";
        let done_only = "printf '%s\\n' '[cys-dept] @stage done' >&2\necho dept-1\n";
        let old_pack = "echo '[cys-dept] 예약 완료(dept-1)' >&2\necho dept-1\n";
        assert_eq!(run(new_team, true), Some(true), "새로 띄운 팀");
        assert_eq!(run(reuse, true), Some(false), "기존 팀을 돌려받은 호출");
        assert_eq!(run(done_only, true), Some(false), "done 하나뿐인 갈래");
        assert_eq!(run(old_pack, true), None, "표지를 내지 않는 구 팩 — 키를 싣지 않는다");
        assert_eq!(run(new_team, false), None, "노브 끔(CYS_DEPT_CREATE_STREAM=0 — 콜백이 불리지 않는다) — 키를 싣지 않는다(false 가 아니다)");
    }

    /// ★R2F-UI(A3 n1) 배선 핀: `allocate_dept_daemon` 은 표지 콜백 안에서 기억하고(`stage_seen_cb.note(key)`) 응답 객체에 **가산**으로 싣는다 — 기억은 객체 맨 끝(`Ok(info)` 바로 앞)의 한 블록이고
    /// `None` 이면 싣지 않는다. 기존 키(socket·socket_slug·name·display_name)는 그대로다. 화면이 읽는 이름 `spawned` 가 양쪽에서 같다.
    #[test]
    fn r2fui_allocate_dept_daemon_wires_the_stage_memory_into_the_response_additively() {
        let f = gu_code_only(&gu_prod_fn("async fn allocate_dept_daemon("));
        assert!(f.contains("let stage_seen = std::sync::Arc::new(DeptStageSeen::default());"), "표지 기억 객체를 만들지 않는다");
        assert!(f.contains("stage_seen_cb.note(key);"), "표지 콜백이 기억하지 않는다");
        let cb = f.find("run_dept_child(cmd, streaming, move |key: &str| {").expect("콜백 소실");
        let note = f.find("stage_seen_cb.note(key);").expect("note 소실");
        let emit = f.find("emit_app.emit(\"dept-create-progress\"").expect("이벤트 소실");
        assert!(cb < note && note < emit, "기억은 콜백 안(이벤트 전)이어야 한다");
        let tail = "    if let (Some(obj), Some(spawned)) = (info.as_object_mut(), stage_seen.spawned()) {\n        obj.insert(\"spawned\".into(), json!(spawned));\n    }\n    Ok(info)";
        assert!(f.ends_with(tail), "응답의 `spawned` 가산 블록이 함수 맨 끝(Ok(info) 바로 앞)에 있지 않다:\n{}", &f[f.len().saturating_sub(300)..]);
        assert_eq!(f.matches("\"spawned\"").count(), 1, "spawned 키를 싣는 곳은 한 곳이다");
        // 기존 응답 키는 그대로 — 가산이다
        for key in ["\"socket\"", "\"socket_slug\"", "\"name\"", "\"display_name\""] {
            assert!(f.contains(&format!("obj.insert({key}.into(),")), "기존 응답 키 {key} 가 사라졌다");
        }
        // 화면과 같은 이름
        let ui = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../ui/src/main.ts"))
            .expect("ui/src/main.ts 를 읽지 못했다 — 측정 불능은 통과가 아니다");
        assert!(ui.contains("spawned?: boolean;"), "화면의 응답 타입에 spawned 가 없다");
        assert!(ui.contains("typeof info.spawned === \"boolean\" ? info.spawned :"), "화면이 응답의 spawned 를 1순위로 읽지 않는다");
    }

    /// ★R2F-UI(A2 m-1): '신 데몬 키 부재 + 신 데몬 빈 배열 → 빈 배열' — 지금의 사양을 박는다(문서가 그렇게 적었다). 신 데몬도 이번에 읽지 못한 폴더가 낀 행에서는 `current_profiles` 키를 뺀다
    /// (accounts.rs `current_profiles_for`) — 키 부재가 곧 구버전 데몬은 아니다. 그 행이 다른 신 데몬의 빈 배열('어느 폴더에도 로그인돼 있지 않다')과 병합되면 결과는 **빈 배열**이다 —
    /// 키 있는 쪽이 이기고, 키 없는 쪽을 '구버전이니 profiles 로 폴백하라'는 신호로 되살리지 않는다. 입력 순서 둘 × 승자(관측 시각) 둘 = 4가지 모두 같다.
    #[test]
    fn r2fui_merge_new_daemon_missing_key_plus_new_daemon_empty_array_is_empty_array() {
        // 신 데몬 A — 읽지 못한 폴더가 낀 행: current_profiles 키가 없다(in_use 는 신 데몬이라 있다 · 판정 불가 null)
        let missing = |ts: f64| acct_merge_resp(vec![acct_merge_row(ts, json!({"profiles": [".cys/claude"], "in_use": null}))]);
        // 신 데몬 B — 이 계정이 지금 어느 폴더에도 로그인돼 있지 않다: 빈 배열(키는 있다)
        let empty = |ts: f64| acct_merge_resp(vec![acct_merge_row(ts, json!({"profiles": [".claude-2"], "current_profiles": [], "in_use": false}))]);
        for (a_ts, b_ts) in [(100.0, 200.0), (200.0, 100.0)] {
            for resps in [[missing(a_ts), empty(b_ts)], [empty(b_ts), missing(a_ts)]] {
                let m = merge_account_rows(&resps);
                assert_eq!(m.len(), 1);
                assert_eq!(
                    m[0].get("current_profiles"),
                    Some(&json!([])),
                    "a_ts={a_ts} b_ts={b_ts}: 키 없는 신 데몬 행 + 빈 배열 신 데몬 행은 빈 배열이어야 한다(키를 지우면 UI 가 profiles 로 폴백해 옛 로그인 폴더를 '현재' 로 되살린다): {}",
                    m[0]
                );
                // profiles 합집합·in_use(null 이 false 보다 우선 = 판정 불가)는 종전 규칙 그대로
                assert_eq!(m[0]["profiles"], json!([".claude-2", ".cys/claude"]));
                assert_eq!(m[0]["in_use"], Value::Null);
            }
        }
        // 대조: 키 없는 행끼리(둘 다 읽지 못함·구버전)는 키를 만들지 않는다 — 위의 결과가 '키 부재 = 빈 배열' 로 뭉개진 것이 아니다
        let m = merge_account_rows(&[missing(100.0), missing(200.0)]);
        assert!(m[0].get("current_profiles").is_none(), "키 없는 행끼리의 병합이 키를 만들었다: {}", m[0]);
    }

    // ═════════ 0.14.44 WC — B5·B6 오피스 건강 확인 · 화면 자산 복구 ═════════

    fn office_reply(status: u16, body: &str) -> Result<OfficeProbeReply, OfficeProbeError> {
        Ok(OfficeProbeReply { status, body: body.as_bytes().to_vec(), complete: true })
    }

    /// 응답 머리 해석 — 상태 번호 · Content-Length(대소문자 무관) · 머리 끝. 머리가 덜 왔으면 None · HTTP 가 아니면 None.
    #[test]
    fn b5_parse_head_status_length_and_partial() {
        let raw = b"HTTP/1.0 200 OK\r\nServer: x\r\ncontent-length: 5\r\n\r\nhello";
        assert_eq!(office_parse_head(raw), Some((200, Some(5), raw.len() - 5)));
        assert_eq!(office_parse_head(b"HTTP/1.1 404 Not Found\r\n\r\n"), Some((404, None, 26)));
        assert_eq!(office_parse_head(b"HTTP/1.1 200 OK\r\nContent-Le"), None, "머리가 덜 왔다");
        assert_eq!(office_parse_head(b"garbage\r\n\r\n"), None, "HTTP 가 아니다");
        assert_eq!(office_parse_head(b"HTTP/1.1 abc OK\r\n\r\n"), None, "상태 번호가 숫자가 아니다");
    }

    /// 건강 확인 판정 — /health 200 이면 기동 식별자·팩 버전·없는 자산(팩 상대경로)을 읽는다 · 자산 키가 없으면 '모름'(빈 목록).
    #[test]
    fn b5_health_value_reads_boot_id_and_missing_assets() {
        let body = r#"{"ok":true,"pid":1,"boot_id":"abc","pack_version":"0.14.44","assets":{"office3d_html":true,"office_boot_js":false,"three_module_js":false},"timeouts":0}"#;
        let v = office_health_value(&|p| {
            assert_eq!(p, "/health");
            office_reply(200, body)
        });
        assert_eq!(v["ok"], true);
        assert_eq!(v["reachable"], true);
        assert_eq!(v["legacy"], false);
        assert_eq!(v["boot_id"], "abc");
        assert_eq!(v["pack_version"], "0.14.44");
        assert_eq!(v["assets_missing"], json!(["web/office-boot.js", "web/vendor/three.module.js"]));
        // assets 가 없거나 모양이 다르면 모름 — 없다고 지어내지 않는다
        for b in [r#"{"ok":true,"boot_id":"x"}"#, r#"{"assets":"nope"}"#, "not json"] {
            let v = office_health_value(&|_| office_reply(200, b));
            assert_eq!(v["ok"], true, "{b}");
            assert_eq!(v["assets_missing"], json!([]), "{b}");
        }
    }

    /// 옛 브리지(/health 404)는 같은 꼴로 /world 를 본다 · 둘 다 안 되면 사유를 구분해 돌려준다(접속 불가 / 응답 없음 / 상태 번호).
    #[test]
    fn b5_health_value_legacy_world_fallback_and_reasons() {
        let v = office_health_value(&|p| if p == "/health" { office_reply(404, "") } else { office_reply(200, "{}") });
        assert_eq!((v["ok"].as_bool(), v["legacy"].as_bool(), v["reason"].as_str()), (Some(true), Some(true), Some("ok")));
        let v = office_health_value(&|p| if p == "/health" { office_reply(404, "") } else { Err(OfficeProbeError::NoResponse) });
        assert_eq!((v["ok"].as_bool(), v["legacy"].as_bool(), v["reason"].as_str()), (Some(false), Some(true), Some("no_response")));
        let v = office_health_value(&|_| Err(OfficeProbeError::NoConnect));
        assert_eq!((v["ok"].as_bool(), v["reachable"].as_bool(), v["reason"].as_str()), (Some(false), Some(false), Some("no_connect")));
        let v = office_health_value(&|_| Err(OfficeProbeError::NoResponse));
        assert_eq!((v["ok"].as_bool(), v["reachable"].as_bool(), v["reason"].as_str()), (Some(false), Some(true), Some("no_response")));
        let v = office_health_value(&|_| office_reply(500, ""));
        assert_eq!((v["ok"].as_bool(), v["reason"].as_str()), (Some(false), Some("status_500")));
        let v = office_health_value(&|_| Ok(OfficeProbeReply { status: 200, body: vec![], complete: false }));
        assert_eq!((v["ok"].as_bool(), v["reason"].as_str()), (Some(false), Some("incomplete")), "본문을 다 못 받은 200 은 통과가 아니다");
    }

    /// 실제 소켓으로 탐침 — 접속 불가 / 정상(Content-Length) / 응답 머리만 오고 본문이 멈춘 서버(시간 상한) / 64KB 이상 본문은 읽지 않고 성공.
    #[test]
    fn b5_probe_get_against_local_servers() {
        use std::io::{Read, Write};
        // 닫힌 포트
        // (병렬로 도는 다른 시험이 같은 임시 포트를 막 잡을 수 있다 — 실제로 접속이 거절되는 포트를 확인한 것만 쓴다)
        let closed = (0..50)
            .find_map(|_| {
                let l = std::net::TcpListener::bind("127.0.0.1:0").ok()?;
                let p = l.local_addr().ok()?.port();
                drop(l);
                std::net::TcpStream::connect_timeout(&std::net::SocketAddr::from(([127, 0, 0, 1], p)), std::time::Duration::from_millis(300)).is_err().then_some(p)
            })
            .expect("닫힌 포트를 찾지 못했다");
        assert_eq!(office_probe_get(closed, "/health"), Err(OfficeProbeError::NoConnect));
        // 정상
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let h = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut b = [0u8; 512];
            let n = s.read(&mut b).unwrap();
            let req = String::from_utf8_lossy(&b[..n]).to_string();
            let body = r#"{"ok":true,"boot_id":"z"}"#;
            let _ = s.write_all(format!("HTTP/1.0 200 OK\r\nContent-Length: {}\r\n\r\n{}", body.len(), body).as_bytes());
            req
        });
        let r = office_probe_get(port, "/health").unwrap();
        assert_eq!((r.status, r.complete), (200, true));
        assert!(String::from_utf8_lossy(&r.body).contains("\"boot_id\":\"z\""));
        let req = h.join().unwrap();
        assert!(req.starts_with("GET /health HTTP/1.1\r\n"), "{req}");
        // 64KB 보다 큰 본문 — 상한만큼만 읽고 성공으로 친다
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let h = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut b = [0u8; 512];
            let _ = s.read(&mut b);
            let body = vec![b'x'; 200 * 1024];
            let _ = s.write_all(format!("HTTP/1.0 200 OK\r\nContent-Length: {}\r\n\r\n", body.len()).as_bytes());
            let _ = s.write_all(&body);
        });
        let r = office_probe_get(port, "/world").unwrap();
        assert_eq!((r.status, r.complete, r.body.len()), (200, true, OFFICE_PROBE_BODY_CAP));
        let _ = h.join();
    }

    /// 실행 방식 — 맥: 자동(정책이 끄면 단추만) · 윈도우: 자동 없음, 단추는 플래그 뒤 · 플래그는 꺼져 있다.
    #[test]
    fn b6_repair_mode_matrix_and_windows_flag_off() {
        assert_eq!(office_repair_mode(false, false, false), "auto");
        assert_eq!(office_repair_mode(false, true, false), "button");
        assert_eq!(office_repair_mode(true, false, false), "none");
        assert_eq!(office_repair_mode(true, true, false), "none");
        assert_eq!(office_repair_mode(true, false, true), "button", "윈도우 단추는 플래그가 켜져야만");
        assert_eq!(office_repair_mode(true, true, true), "button");
        assert!(!OFFICE_REPAIR_WINDOWS_BUTTON, "윈도우 [복구] 단추는 CI 윈도우 레인·실기 확인 전에는 꺼 둔다(설계 B6-2)");
        assert!(office_policy_value_is_off(Some(&json!(0))));
        assert!(office_policy_value_is_off(Some(&json!("0"))));
        assert!(office_policy_value_is_off(Some(&json!(false))));
        assert!(!office_policy_value_is_off(Some(&json!(1))));
        assert!(!office_policy_value_is_off(Some(&json!("on"))));
        assert!(!office_policy_value_is_off(None), "키가 없으면 기본(켬)");
    }

    fn office_pack_dir(tag: &str, version: Option<&str>, present: &[&str]) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("wc-office-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("web/vendor")).unwrap();
        if let Some(v) = version {
            std::fs::write(d.join(".pack-version"), format!("{v}\n")).unwrap();
        }
        for rel in present {
            std::fs::write(d.join(rel), b"x").unwrap();
        }
        d
    }

    /// 복구 조율 — 없는 것만 · 파일이 있을 때는 명령 0회 · 버전이 다르면 실행 0회 · 원장 항목이 있는 파일은 건드리지 않는다 · 부분 성공.
    #[test]
    fn b6_repair_orchestration_missing_only_version_and_ledger() {
        let all = ["web/office3d.html", "web/office-boot.js", "web/vendor/three.module.js"];
        let ver = env!("CARGO_PKG_VERSION");
        // 전부 있다 → 명령 0회
        let d = office_pack_dir("allpresent", Some(ver), &all);
        let mut calls: Vec<String> = vec![];
        let v = repair_office_assets_with(&d, ver, &mut |r| { calls.push(r.to_string()); Ok(()) });
        assert_eq!(v["status"], "nothing_missing");
        assert!(calls.is_empty(), "파일이 있을 때 명령이 불렸다: {calls:?}");
        // 버전 표식이 다르거나 없다 → 실행 0회
        for (tag, version) in [("badver", Some("0.0.1")), ("nover", None)] {
            let d = office_pack_dir(tag, version, &[]);
            let v = repair_office_assets_with(&d, ver, &mut |r| { calls.push(r.to_string()); Ok(()) });
            assert_eq!(v["status"], "version_mismatch", "{tag}");
        }
        assert!(calls.is_empty(), "판이 다른 팩에서 명령이 불렸다: {calls:?}");
        // 하나만 없다 → 그 파일에만 · 파일이 실제로 생겨야 repaired
        let d = office_pack_dir("one", Some(ver), &[all[0], all[1]]);
        let dd = d.clone();
        let v = repair_office_assets_with(&d, ver, &mut |r| { calls.push(r.to_string()); std::fs::write(dd.join(r), b"healed").unwrap(); Ok(()) });
        assert_eq!(v["status"], "repaired");
        assert_eq!(calls, vec!["web/vendor/three.module.js".to_string()]);
        // 명령은 성공(0)이라고 했으나 파일이 안 생겼다 → failed(거짓 성공 금지)
        let d = office_pack_dir("liar", Some(ver), &[all[0], all[1]]);
        let v = repair_office_assets_with(&d, ver, &mut |_| Ok(()));
        assert_eq!((v["status"].as_str(), v["failed"].as_array().map(|a| a.len())), (Some("failed"), Some(1)));
        // 원장 항목이 있는 파일은 건드리지 않는다
        let d = office_pack_dir("ledger", Some(ver), &[all[0], all[1]]);
        std::fs::write(d.join(".merge-pending.json"), r#"{"web/vendor/three.module.js":{"kind":"kept-drift","ts":1}}"#).unwrap();
        calls.clear();
        let v = repair_office_assets_with(&d, ver, &mut |r| { calls.push(r.to_string()); Ok(()) });
        assert_eq!(v["status"], "ledger_entry");
        assert!(calls.is_empty(), "원장 항목이 있는 파일에 명령이 불렸다: {calls:?}");
        assert_eq!(v["skipped"], json!(["web/vendor/three.module.js"]));
        // 셋 다 없다 → 한 번에 하나씩 순서대로(부분 성공 포함)
        let d = office_pack_dir("three", Some(ver), &[]);
        calls.clear();
        let dd = d.clone();
        let v = repair_office_assets_with(&d, ver, &mut |r| {
            calls.push(r.to_string());
            if r.ends_with("office-boot.js") { Err("exit 1".into()) } else { std::fs::write(dd.join(r), b"healed").unwrap(); Ok(()) }
        });
        assert_eq!(calls, all.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(v["status"], "partial");
        assert_eq!(v["failed"], json!(["web/office-boot.js"]));
    }

    /// 병합 대기 원장을 만들거나 바꾸지 않는다 — 조율 함수가 원장 파일에 쓰지 않는다(읽기만).
    #[test]
    fn b6_repair_orchestration_never_writes_ledger() {
        let src = include_str!("main.rs");
        let prod = &src[..src.find("#[cfg(test)]\nmod tests {").expect("테스트 모듈 경계 소실")];
        let s = prod.find("fn repair_office_assets_with(").expect("조율 함수 소실");
        let body = &prod[s..s + prod[s..].find("\n}\n").expect("fn 끝")];
        for bad in ["save_merge_pending", "write_atomic", "std::fs::write", "remove_file", "rename("] {
            assert!(!body.contains(bad), "복구 조율이 원장·파일에 쓴다: {bad}");
        }
        assert!(body.contains("load_merge_pending"), "원장을 읽어 항목이 있는 파일을 건너뛰어야 한다");
    }

    /// 자식 실행기 — 표준입력은 닫혀 있고(읽으려는 자식이 즉시 끝난다) · 시간 상한을 넘기면 끝낸다 · 실패 종료코드는 Err.
    #[cfg(unix)]
    #[test]
    fn b6_run_command_with_timeout_closes_stdin_and_kills() {
        use std::time::{Duration, Instant};
        // cat 은 표준입력이 열려 있으면 영원히 기다린다 — 닫혀 있으면 즉시 끝난다.
        let t = Instant::now();
        assert!(run_command_with_timeout(std::process::Command::new("cat"), Duration::from_secs(5)).is_ok());
        assert!(t.elapsed() < Duration::from_secs(3), "표준입력이 닫혀 있지 않다");
        let mut c = std::process::Command::new("sleep");
        c.arg("30");
        let t = Instant::now();
        assert_eq!(run_command_with_timeout(c, Duration::from_millis(300)), Err("timeout".to_string()));
        assert!(t.elapsed() < Duration::from_secs(3));
        assert!(run_command_with_timeout(std::process::Command::new("false"), Duration::from_secs(5)).is_err());
    }

    /// 명령 등재 + 오피스 화면(원격 출처)이 백엔드 명령에 닿는 길이 없다 — capabilities 에 remote 없음 · 원격 도메인 IPC 허용 설정 없음 ·
    /// 앱 명령은 파일에 적지 않는다 · 자산 복구 명령은 사이드카 도우미 하나로만 부른다(새 스폰 지점 없음).
    #[test]
    fn office_iframe_has_no_ipc_path_and_commands_registered() {
        let src = include_str!("main.rs");
        let prod = &src[..src.find("#[cfg(test)]\nmod tests {").expect("테스트 모듈 경계 소실")];
        let i = prod.find("tauri::generate_handler![").expect("invoke_handler 소실");
        let reg = &prod[i..i + prod[i..].find("\n        ])").expect("핸들러 목록 끝")];
        for name in ["office_health", "repair_office_assets"] {
            assert!(reg.lines().any(|l| l.trim() == format!("{name},")), "{name} 이 invoke_handler 에 등재되지 않았다");
        }
        let cap: Value = serde_json::from_str(include_str!("../capabilities/default.json")).expect("capabilities 파싱");
        assert!(cap.get("remote").is_none(), "capabilities 에 remote 가 생겼다 — 오피스 화면이 백엔드 명령을 부를 수 있게 된다");
        assert_eq!(cap["windows"], json!(["main"]));
        let perms = cap["permissions"].as_array().unwrap();
        assert!(perms.iter().all(|p| p.as_str().map(|s| !s.contains("office") && !s.contains("feed")).unwrap_or(false)), "앱 명령은 capabilities 에 적지 않는다");
        let conf = include_str!("../tauri.conf.json");
        assert!(!conf.contains("dangerousRemoteDomainIpcAccess"), "원격 도메인 IPC 허용 설정이 생겼다");
        // 화면 자산 복구는 사이드카 도우미로만 — `Command::new` 를 새로 만들지 않는다
        let s = prod.find("fn run_pack_heal_missing_only(").expect("소실");
        let body = &prod[s..s + prod[s..].find("\n}\n").unwrap()];
        assert!(body.contains("sealed_sidecar_cys(&[\"pack-heal\", \"--missing-only\", rel])"));
        assert!(!body.contains("Command::new"));
    }

    // ═════════ 0.14.44 WC — C2 부서 항목 응답(feed_list_all · feed_reply 의 socket 인자) ═════════
    #[test]
    fn p12a_approval_registry_preserves_unknown_and_refuses_before_token_or_rpc() {
        let root = std::env::temp_dir().join(format!("p12a-registry-{}-{}", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir(&root).unwrap();
        let registry = root.join("depts.json");
        let head = std::path::PathBuf::from("/fixture/base/cys.sock");
        let lane = std::path::PathBuf::from("/fixture/cys-dept-example/cys.sock");
        let dir_of = |path: &std::path::Path| path.parent().map(std::path::Path::to_path_buf);
        let classify = |registry: &std::path::Path| {
            let paths = read_approval_registry(registry).ok().map(|rows| rows.into_iter().map(|(_, path, _)| path).collect::<Vec<_>>());
            approval_socket_with(&lane, &head, paths.as_deref(), &dir_of)
        };
        assert_eq!(classify(&registry), ApprovalSocket::RegistryUnknown);
        assert_eq!(classify(&root), ApprovalSocket::RegistryUnknown, "a directory cannot be read as a registry");
        std::fs::write(&registry, b"{").unwrap();
        assert_eq!(classify(&registry), ApprovalSocket::RegistryUnknown);
        std::fs::write(&registry, br#"{"depts":[]}"#).unwrap();
        assert_eq!(classify(&registry), ApprovalSocket::RegistryUnknown);
        std::fs::write(&registry, br#"{"depts":{}}"#).unwrap();
        assert_eq!(classify(&registry), ApprovalSocket::NotAllowed);
        std::fs::write(&registry, serde_json::to_vec(&json!({"depts":{"dept-example":{"socket":lane}}})).unwrap()).unwrap();
        assert_eq!(classify(&registry), ApprovalSocket::Allowed);
        assert_eq!(approval_socket_with(&head, &head, None, &dir_of), ApprovalSocket::Allowed);
        for (access, code) in [
            (ApprovalSocket::NotAllowed, "socket_not_allowed:"),
            (ApprovalSocket::RegistryUnknown, "registry_unavailable:"),
        ] {
            let blocked = repair_approval_params(access, json!({}), || panic!("refused route read token"))
                .map(|_| -> Value { panic!("refused route reached the RPC boundary") });
            assert!(blocked.unwrap_err().starts_with(code));
        }
    }

    fn pb(s: &str) -> std::path::PathBuf {
        std::path::PathBuf::from(s)
    }

    /// 맥: 본부는 항상 허용 · 부서는 등록부에 있고 이름 규칙에 맞고 토큰 폴더가 본부와 다를 때만.
    #[test]
    fn c2_reply_socket_allowed_unix_rules() {
        let dir_of = |p: &std::path::Path| p.parent().map(|d| d.to_path_buf());
        let head = pb("/state/cys/cys.sock");
        let sales = pb("/state/cys-dept-sales/cys.sock");
        let reg = vec![sales.clone(), pb("/state/cys-dept-ops/cys.sock")];
        assert!(feed_reply_socket_allowed_with(&head, &head, &reg, &dir_of), "본부는 허용");
        assert!(feed_reply_socket_allowed_with(&sales, &head, &reg, &dir_of), "등록된 부서는 허용");
        // 등록부에 없다
        assert!(!feed_reply_socket_allowed_with(&pb("/state/cys-dept-ghost/cys.sock"), &head, &reg, &dir_of));
        // 이름 규칙에 안 맞는다(등록부에는 있다)
        let odd = pb("/state/other/cys.sock");
        assert!(!feed_reply_socket_allowed_with(&odd, &head, &[odd.clone()], &dir_of));
        // 토큰 폴더가 본부와 같다 — 등록부에 본부와 같은 폴더의 소켓이 끼어든 검체: 본부 토큰이 엉뚱한 소켓으로 가지 않는다
        let same_dir = pb("/state/cys/cys-dept-evil.sock");
        assert_eq!(dept_name_from_socket(&same_dir.to_string_lossy()).as_deref(), Some("evil.sock"), "이름 규칙은 통과하는 검체여야 ③을 시험한다");
        assert!(!feed_reply_socket_allowed_with(&same_dir, &head, &[same_dir.clone()], &dir_of), "본부와 같은 토큰 폴더의 소켓은 거부");
        // 폴더를 계산하지 못하면 거부(fail-closed)
        assert!(!feed_reply_socket_allowed_with(&sales, &head, &reg, &|_| None));
    }

    /// 윈도우: 모든 파이프의 부모가 `\\.\pipe` 로 같다 — 소켓의 부모로 비교하면 부서가 전부 거부된다. 토큰 폴더(슬러그)로 비교하면 허용된다.
    #[test]
    fn c2_reply_socket_allowed_windows_pipe_rules() {
        let lad = pb("C:/Users/x/AppData/Local");
        let dir_of = move |p: &std::path::Path| Some(windows_token_dir(&lad, &p.to_string_lossy()));
        let head = pb(r"\\.\pipe\cys");
        let sales = pb(r"\\.\pipe\cys-dept-sales");
        let reg = vec![sales.clone()];
        // 계산 규칙: 본부는 루트 · 부서는 슬러그 하위
        assert_eq!(windows_token_dir(&pb("C:/L"), r"\\.\pipe\cys"), pb("C:/L/cys"));
        assert_eq!(windows_token_dir(&pb("C:/L"), r"\\.\pipe\cys-dept-sales"), pb("C:/L/cys/cys-dept-sales"));
        assert_eq!(windows_token_dir(&pb("C:/L"), r"\\.\pipe\cys-dept-s!ales"), pb("C:/L/cys/cys-dept-sales"), "파일시스템 안전 문자만");
        assert!(feed_reply_socket_allowed_with(&sales, &head, &reg, &dir_of), "윈도우 부서 파이프가 거부되면 안 된다(Fable V3)");
        // 대조: 부모 폴더 비교였다면 거부됐을 것이다
        let parent_of = |p: &std::path::Path| p.to_string_lossy().rsplit_once('\\').map(|(a, _)| pb(a));
        assert!(!feed_reply_socket_allowed_with(&sales, &head, &reg, &parent_of), "대조: 부모 비교는 모든 부서를 거부한다");
        // 이름이 본부와 같은 슬러그로 접히는 파이프는 폴더가 같아 거부
        let alias = pb(r"\\.\pipe\cys");
        assert!(feed_reply_socket_allowed_with(&alias, &head, &[], &dir_of), "본부 자신은 허용(소켓이 같다)");
    }

    /// 리뷰 1 의 7번 — 본부 상태 폴더를 가리키는 심볼릭 링크 아래의 소켓은 실경로 비교로 거부 · 폴더가 없으면 거부 · 윈도우 파이프 이름은 슬러그와 완전히 같아야 한다.
    #[cfg(unix)]
    #[test]
    fn c2_reply_socket_rejects_symlinked_head_dir_and_inexact_pipe_names() {
        let base = std::env::temp_dir().join(format!("wc-c2-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("head")).unwrap();
        std::fs::create_dir_all(base.join("other")).unwrap();
        std::os::unix::fs::symlink(base.join("head"), base.join("cys-dept-x")).unwrap();
        let head = base.join("head/cys.sock");
        let linked = base.join("cys-dept-x/cys.sock"); // 문자열로는 다른 폴더 · 실경로는 본부 폴더
        let ok_dept = base.join("other/cys-dept-y/cys.sock");
        std::fs::create_dir_all(ok_dept.parent().unwrap()).unwrap();
        let reg = vec![linked.clone(), ok_dept.clone()];
        let dir_of = |p: &std::path::Path| canonical_dir(p.parent().map(|d| d.to_path_buf()));
        assert!(!feed_reply_socket_allowed_with(&linked, &head, &reg, &dir_of), "심볼릭 링크로 본부 폴더를 가리키는 소켓은 거부");
        assert!(feed_reply_socket_allowed_with(&ok_dept, &head, &reg, &dir_of), "진짜 다른 폴더의 부서는 허용");
        let missing = base.join("none/cys-dept-z/cys.sock");
        assert!(!feed_reply_socket_allowed_with(&missing, &head, &[missing.clone()], &dir_of), "폴더를 풀지 못하면 거부");
        assert!(pipe_name_is_slug_exact(r"\\.\pipe\cys-dept-x") && !pipe_name_is_slug_exact(r"\\.\pipe\cys-dept-x.") && !pipe_name_is_slug_exact(r"\\.\pipe\cys-dept-x!"));
        let lad = pb("C:/L");
        let wdir = move |p: &std::path::Path| Some(windows_token_dir(&lad, &p.to_string_lossy()));
        let h = pb(r"\\.\pipe\cys");
        let bad = pb(r"\\.\pipe\cys-dept-x.");
        assert!(!feed_reply_socket_allowed_with(&bad, &h, &[bad.clone()], &wdir), "슬러그와 다른 파이프 이름은 거부");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// 배선 핀 — feed_reply 는 socket 인자를 받고 그 소켓의 토큰을 매번 새로 읽는다 · 토큰은 응답 값으로 나가지 않는다 · 본부 토큰을 부서 소켓에 붙이지 않는다 ·
    /// 에이전트 CLI(`cys.rs`)는 조작자 토큰을 모른다 · 명령 등재.
    #[test]
    fn c2_feed_reply_and_list_all_wiring() {
        let src = include_str!("main.rs");
        let prod = &src[..src.find("#[cfg(test)]\nmod tests {").expect("테스트 모듈 경계 소실")];
        let seg = |start: &str| -> &str {
            let s = prod.find(start).unwrap_or_else(|| panic!("`{start}` 소실"));
            &prod[s..s + prod[s..].find("\n}\n").expect("fn 끝")]
        };
        let reply = seg("async fn feed_reply(");
        assert!(reply.contains("socket: Option<String>"));
        assert!(reply.contains("feed_reply_socket_allowed(&sock)"), "허용 판정이 응답 앞에 있어야 한다");
        assert!(reply.contains("read_operator_token_for(sock)"), "토큰은 그 소켓의 것을 매번 새로 읽는다");
        assert!(!reply.contains("read_operator_token()") && !reply.contains("default_socket()"), "본부 고정으로 되돌아가면 안 된다");
        assert!(reply.contains("self_approval_denied") && reply.contains("owner_gui_required"), "거부 응답 때 토큰을 다시 읽어 1회 재시도하는 종전 규칙이 남아 있다");
        let all = seg("async fn feed_list_all(");
        assert!(all.contains("Duration::from_secs(2)"), "소켓당 2초");
        assert!(!all.contains("read_operator_token") && !all.contains("\"operator_token\""), "목록 응답에는 토큰이 실리지 않는다");
        let i = prod.find("tauri::generate_handler![").expect("invoke_handler 소실");
        let reg = &prod[i..i + prod[i..].find("\n        ])").expect("핸들러 목록 끝")];
        for name in ["feed_list", "feed_list_all", "feed_reply"] {
            assert!(reg.lines().any(|l| l.trim() == format!("{name},")), "{name} 미등재");
        }
        // 에이전트 CLI 불변 — operator_token 0건
        let cys_rs = include_str!("../../src/bin/cys.rs");
        assert!(!cys_rs.contains("operator_token"), "cys CLI 에 조작자 토큰이 생겼다");
    }
    /// ★S8 12.G — 휴지통 명령의 등재와 **토큰을 붙이는 명령의 목록**을 잠근다.
    ///
    /// 두 가지를 지킨다: ①읽기 둘(`trash_list`·`trash_order`)에는 토큰이 실리지 않는다(감사자가
    /// 거부당하지 않는 면이다) ②토큰을 붙이는 명령은 **잠근 그 목록과 정확히 같다**. 목록에 없는
    /// 이름이 하나라도 생기면 이 시험이 빨개진다: 부착면이 넓어지는 것은 S8 이 의존하는 등급이
    /// 넓어지는 것과 같다(설계 §5 B2 · H3).
    ///
    /// ★**개정(S8 재착륙 · 델타 §4 파급)**: 종전 이 시험의 이름과 문면은 「**정확히 네 개**」였다.
    /// §1(Option A)이 `trash_preview_start`·`trash_preview_poll` 을 들여오고 **둘 다 델타 §1.3 의
    /// 인증 봉투(= 삭제와 같은 오너 등급)를 요구**하므로 부착면은 **여섯**이 된다. 이 시험은 그
    /// 넓어짐을 **막는 장치가 아니라 의식하게 만드는 장치**이고, 지금 그것이 의식적으로 일어났다.
    /// ⇒ 숫자를 올리는 대신 **이름을 「잠근 목록」으로 바꿨다**: 수치가 이름에 박히면 다음 개정마다
    /// 이름이 거짓이 되고, 이 시험이 실제로 재는 것은 **개수가 아니라 집합**이다.
    /// ★**개정 2(동기 미리보기 퇴역 · 2단계 심사 minor)**: 잠근 집합이 **여섯에서 다섯으로 줄었다** —
    /// `trash_preview`(동기)를 등재와 함수째로 뺐기 때문이다. 왜 줄였는가: 리뷰어가 「그 빗장에
    /// 실제로 참여하는 호출자가 누구냐」를 물어 재 보니 **예약을 잡는 것은 `preview_start` 경로뿐**이고
    /// (`trash.rs` 의 `preview_lock_try_acquire`) 동기 경로는 `certify_names(root, state, &names, None, None)`
    /// 으로 **세션 마감도 빗장도 없이** 걸었다 ⇒ 그것이 남아 있는 동안은 「단일 플라이트가 인증자를
    /// 1로 묶는다」가 **GUI 경로에 대해서도 거짓**이었다. 퇴역 전에 호출자를 셌다: UI 0(핀 두 줄만
    /// 부재를 단언한다) · Tauri 0 · `cys` CLI 0. ⚠오너 등급 우회는 아니었다(두 경로 모두 오너 게이트
    /// 뒤다) — 그래서 major 가 아니라 minor 였다.
    /// ★**그 한계는 뒤이어 닫혔다**: 내가 「데몬 동사 `trash.preview` 는 남아 있다(raw RPC 전용)」고
    /// 보고했고, 부서장이 **퇴역을 판정**해 그 동사와 함수가 **같은 판에서** 제거됐다(별 커밋 ·
    /// `src/bin/cysd/trash.rs` 의 `the_synchronous_preview_verb_is_retired_and_cannot_come_back` 가
    /// 재출현을 잠근다).
    /// ⛔★**정정(S18 ⒟-4 · 4단계 심사 적색)**: 종전 이 자리에는 「⇒ 단일 플라이트가 1로 묶는 것이 이제
    /// **인증자 전체**다」라고 적혀 있었고 그것은 **과장**이었다. `src/bin/cysd/trash.rs` 의
    /// `certify_entry` 머리 주석이 적는 대로, **쓸기·봉인(집행) 경로의 항목 인증 셋은 빗장 밖**이고
    /// 항목별 상한으로만 유계다. ⇒ 정확한 문면은 「**단일 플라이트는 「미리보기 인증자」를 1로 묶는다.
    /// 미리보기 대 쓸기는 1이 아니다**」이고, 그것이 **의도된 선택**이다(빗장을 쓸기까지 넓히면
    /// 쓸기가 오너의 미리보기를 기다린다).
    /// ★**이 검사는 그 문면을 검증하지 않는다** — 이 검사가 보는 것은 **등재 목록과 토큰 부착 집합**이고,
    /// 다른 크레이트(`cysd`)의 호출자 수는 **볼 수 없다**. 그래서 그 주장은 여기 산문으로만 있었고
    /// **아무 단언도 그것을 읽지 않았다**(= 구멍 난 핀은 확신으로 읽히므로 선언보다 나쁘다 · 선례 T-S3-OBL).
    /// ⇒ 처분: 그 불변식을 **이 검사의 약속에서 떼어** 내고, 세는 일은 그것을 **볼 수 있는 자리**에
    /// 세웠다 — `cysd` 쪽 검사 `the_enforcement_path_certifiers_outside_the_latch_are_exactly_three`
    /// 가 집행 경로 인증 호출자를 **세어서** 셋이 아니면 빨개지고, 그때 이 주석도 함께 고치게 만든다.
    /// ⇒ ★이 검사의 이름은 **바꾸지 않는다**: 이름이 약속하는 것(등재 + 잠근 토큰 부착 집합)은
    /// 실제로 **이 검사가 탐지하는 것**이다(이름이 거짓인 자리가 아니었다 — 거짓은 주석이었다).
    #[test]
    fn s8_trash_commands_are_registered_and_the_token_attach_list_is_the_locked_set() {
        // 경계는 기존 배선 핀(c2_feed_reply_and_list_all_wiring)과 같은 식으로 잡는다.
        let src = include_str!("main.rs");
        let prod = &src[..src.find("#[cfg(test)]\nmod tests {").expect("테스트 모듈 경계 소실")];
        let seg = |head: &str| -> &str {
            let i = prod.find(head).unwrap_or_else(|| panic!("`{head}` 소실"));
            &prod[i..i + prod[i..].find("\n}\n").expect("fn 끝")]
        };
        let i = prod.find("tauri::generate_handler![").expect("invoke_handler 소실");
        let reg = &prod[i..i + prod[i..].find("\n        ])").expect("핸들러 목록 끝")];
        for name in [
            "trash_list",
            "trash_order",
            "trash_preview_start",
            "trash_preview_poll",
            "trash_delete",
        ] {
            assert!(reg.lines().any(|l| l.trim() == format!("{name},")), "{name} 미등재");
        }
        // ★퇴역의 결박: 동기 미리보기는 **등재돼 있지 않고 함수도 없다**(다시 들어오면 빨개진다).
        assert!(
            !reg.lines().any(|l| l.trim() == "trash_preview,"),
            "동기 trash_preview 가 다시 등재됐다 — 그것은 빗장에 참여하지 않는 두 번째 인증자다"
        );
        assert!(
            !prod.contains("async fn trash_preview("),
            "동기 trash_preview 명령이 되살아났다"
        );
        for ro in ["async fn trash_list(", "async fn trash_order("] {
            let body: &str = seg(ro);
            assert!(!body.contains("read_operator_token_for") && !body.contains("\"operator_token\""),
                    "{ro} 읽기 전용인데 토큰이 실린다");
        }
        for rw in [
            "async fn trash_preview_start(",
            "async fn trash_preview_poll(",
            "async fn trash_delete(",
        ] {
            let body: &str = seg(rw);
            assert!(body.contains("read_operator_token_for(&sock)"), "{rw} 토큰을 매번 새로 읽어야 한다");
            // ★`rpc_on` 은 message 만 올려 코드를 잃는다 ⇒ 둘 중 하나여야 한다. `_classified` 는
            //   비멱등 명령(삭제)이 전송 **부류**까지 필요해서 쓰는 변종이고(MJR-4 · 델타 §2.2),
            //   error.code 보존은 둘이 같다.
            assert!(
                body.contains("rpc_full(") || body.contains("rpc_full_classified("),
                "{rw} 데몬의 error.code 가 화면까지 살아야 한다"
            );
            assert!(!body.contains("socket: Option<String>"), "{rw} 소켓 인자를 받으면 안 된다(기지 전용)");
        }
        // ★MJR-4 결박 — 삭제만은 **부류를 아는** 전송을 쓴다(그냥 `rpc_full` 로 되돌리면 화면이
        //   Class 2 에서도 「지우지 않았습니다」를 말하게 된다).
        {
            let del: &str = seg("async fn trash_delete(");
            assert!(
                del.contains("rpc_full_classified(&sock, \"trash.delete\""),
                "삭제가 부류 없는 전송으로 되돌아갔다 — 전송 불확실을 거부로 보고하게 된다"
            );
            assert!(
                del.contains("TransportClass::Uncertain") && del.contains("TRASH_DELETE_UNCERTAIN_CODE"),
                "삭제가 Class 2 를 코드로 표시하지 않는다"
            );
            // ★화면 쪽 정의처와 **같은 문자열**인가(두 자리가 어긋나면 수신증이 조용히 거부로 떨어진다).
            // ★문면이 아니라 **값**에 걸린다: 상수 이름이 있는 줄을 찾아 그 줄이 값을 품는지만 본다
            //   (따옴표 종류·공백·줄바꿈을 포맷터가 바꿔도 적색이 되지 않는다).
            let ui = include_str!("../../ui/src/trashconfirm.ts");
            let decl = ui
                .lines()
                .find(|l| l.contains("TRASH_DELETE_UNCERTAIN_CODE") && l.contains('='));
            let decl = decl.unwrap_or_else(|| {
                panic!(
                    "ui 쪽 TRASH_DELETE_UNCERTAIN_CODE 선언 줄을 찾지 못했다 — \
                     ★이름이 바뀐 것일 수 있다(문면 변경)이고 계약 위반과는 다르다. \
                     두 자리의 **값**이 같은지 손으로 확인한 뒤 이 핀의 찾는 이름을 고쳐라."
                )
            });
            assert!(
                decl.contains(TRASH_DELETE_UNCERTAIN_CODE),
                "ui 쪽 표식 값이 데몬측과 다르다({decl}) — ★선언 줄의 **문면**이 바뀐 것일 수 있으니 \
                 계약 위반(값이 실제로 다름)과 구별하라: 값이 같다면 이 핀을 고치는 것이 맞고, \
                 다르다면 전송 불확실이 조용히 거부로 떨어진다는 뜻이다"
            );
            assert_eq!(TRASH_DELETE_UNCERTAIN_CODE, "transport_uncertain");
        }

        // ★부착면의 전수: `read_operator_token_for` 를 쓰는 **최상위 명령 함수**는 잠근 집합과 같다.
        //   감싸는 함수는 **열 0 의 `fn`/`async fn` 줄**을 거슬러 찾는다(feed_reply 안의 중첩
        //   `async fn call(` 처럼 들여쓴 보조 함수는 그 바깥 명령으로 귀속된다).
        let mut callers: Vec<String> = Vec::new();
        for (k, _) in prod.match_indices("read_operator_token_for") {
            let head = &prod[..k];
            let owner = head
                .lines()
                .rev()
                .find_map(|l| {
                    let t = l.strip_prefix("async fn ").or_else(|| l.strip_prefix("fn "))?;
                    Some(t.split('(').next().unwrap_or(t).trim().to_string())
                })
                .unwrap_or_else(|| "?".into());
            // 빈 이름 = 정의 줄 자신(`fn read_operator_token_for(` 의 중간에서 끊긴 조각)이다.
            if !owner.is_empty() && owner != "read_operator_token_for" {
                callers.push(owner);
            }
        }
        callers.sort();
        callers.dedup();
        assert_eq!(
            callers,
            vec![
                // S6 adds only owner_token to close; no operator exemption is granted.
                "close_surface".to_string(),
                "feed_reply".to_string(),
                // T5b (rewrite: the locked set was close_surface, feed_reply, send_input, trash_delete,
                // trash_preview_poll, trash_preview_start): CONTRACTS C5 O-C5-3 rules that the two
                // repair-approval commands read `read_operator_token_for(socket)` — through their one
                // helper, and ONLY for `repair.approval_list` / `approval_start` / `approval_reject`.
                // The token is a filter there, never the approval (C5 5.10 — the daemon's own child,
                // the OS user verification, decides); no deletion verb is sent by it.
                "repair_approval_rpc".to_string(),
                // 0.15.0 T6 (interpretation 36): the revert button is a human's — old expectation had no
                // repair_revert_last in this set
                "repair_revert_last".to_string(),
                "send_input".to_string(),
                "trash_delete".to_string(),
                "trash_preview_poll".to_string(),
                "trash_preview_start".to_string()
            ],
            "operator token 부착 명령 목록이 잠근 집합과 다르다(부착면이 넓어지면 삭제 등급도 넓어진다)"
        );
    }


    /// 목록 응답 — 응답 없는 부서(닫힌 소켓)가 있어도 본부와 나머지가 오고, 그 부서는 오류 행으로 남는다 — 실제 소켓 없이 볼 수 있는 부분: 기본 소켓이 없으면 본부 행이 ok=false.
    /// (등록부·소켓 접속은 라이브라 시험에서 부르지 않는다 — 판정은 위 순수 함수가 맡는다.)
    #[test]
    fn c2_registered_dept_sockets_sorted_and_canonical_filled() {
        let mut reg = json!({"depts": {"zeta": {"display_name": "제타"}, "alpha": {"socket": "/x/cys-dept-alpha/cys.sock"}}});
        fill_canonical_dept_sockets(&mut reg);
        assert_eq!(reg["depts"]["alpha"]["socket"], "/x/cys-dept-alpha/cys.sock", "값이 있는 소켓은 건드리지 않는다");
        assert!(reg["depts"]["zeta"]["socket"].as_str().map(|s| s.contains("cys-dept-zeta")).unwrap_or(false), "빈 등재는 canonical 로 채운다");
    }

    // ───────────────────────────────────────────────────────────────────────────────────────
    // ★MJR-4 결박 — `test_delete_transport_loss_receipt_is_unknown_not_refused`(델타 §2.3).
    //
    // 이 검체가 재는 것(6단정 중 **전송 쪽**): ⑴flush 뒤 단절은 `TransportClass::Uncertain` 이다
    // ⑵그 실패에 **자동 재전송이 0건**이다(소켓이 받은 `trash.delete` 가 정확히 1건) ⑶양성 대조로
    // 바이트 미송신은 `Definite` 다. 문면 쪽 다섯 단정(제목·상태·본문·제목 금지어·본문 금지어)은
    // 순수 모듈 검사 `ui/src/trashconfirm.test.ts` 의 같은 이름 검체가 **동작으로** 잰다 —
    // 토스트는 이 층에서 관측할 수 없고, 그 판정은 화면이 아니라 `trashTransportReceipt` 에 있다.
    // ⚠못 보는 것(델타가 적은 그대로): 데몬 **안에서** 디스크 삭제가 어디까지 갔는지는 이 층에서
    // 볼 수 없다 — 그것은 `DELETE-LEDGER.jsonl` 만이 안다. 그래서 수신증이 「알 수 없다」여야 한다.
    // ───────────────────────────────────────────────────────────────────────────────────────
    #[cfg(unix)]
    #[test]
    fn test_delete_transport_loss_receipt_is_unknown_not_refused() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::io::AsyncBufReadExt as _;
        use tokio::net::UnixListener;
        let dir = std::env::temp_dir().join(format!("cys-mjr4-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let eof_sock = dir.join("eof.sock");
        let gone_sock = dir.join("never-bound.sock");
        let _ = std::fs::remove_file(&eof_sock);
        let _ = std::fs::remove_file(&gone_sock);
        let seen = std::sync::Arc::new(AtomicUsize::new(0));

        tauri::async_runtime::block_on(async {
            // 모의 데몬 — 요청 한 줄을 **읽고**(= 바이트가 나갔다) 응답 없이 **끊는다**(EOF 주입).
            let l = UnixListener::bind(&eof_sock).unwrap();
            let c = seen.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    match l.accept().await {
                        Ok((mut s, _)) => {
                            let mut line = String::new();
                            let mut br = BufReader::new(&mut s);
                            if br.read_line(&mut line).await.unwrap_or(0) > 0
                                && line.contains("\"trash.delete\"")
                            {
                                c.fetch_add(1, Ordering::SeqCst);
                            }
                            // s 를 여기서 떨어뜨린다 = flush 뒤 단절.
                        }
                        Err(_) => break,
                    }
                }
            });
            tokio::time::sleep(std::time::Duration::from_millis(50)).await; // bind 안정화

            // ⑴ Class 2 — 전송 불확실
            let err = rpc_full_classified(
                &eof_sock,
                "trash.delete",
                json!({"confirm_id": "cf-1", "names": ["dept-9-1760000000"], "digest": "d"}),
            )
            .await
            .expect_err("응답이 없으므로 실패여야 한다");
            assert_eq!(
                err.0,
                TransportClass::Uncertain,
                "flush 뒤 단절이 확정적 비실행으로 분류됐다 — 화면이 「지우지 않았습니다」라고 거짓을 말한다: {}",
                err.1
            );
            // ⑵ ★자동 재전송 0건 — 삭제는 비멱등이므로 한 번만 나가야 한다.
            assert_eq!(
                seen.load(Ordering::SeqCst),
                1,
                "삭제 요청이 두 번 이상 나갔다 — 맹목 재전송은 삭제를 두 번 거는 길이다"
            );

            // ⑶ ★양성 대조(Class 1) — 소켓이 없으면 **바이트가 한 개도** 나가지 않는다.
            let err2 = rpc_full_classified(&gone_sock, "trash.delete", json!({"confirm_id": "cf-2"}))
                .await
                .expect_err("없는 소켓이면 실패여야 한다");
            assert_eq!(
                err2.0,
                TransportClass::Definite,
                "바이트 미송신이 전송 불확실로 분류됐다 — 안전한 재시도를 막는다: {}",
                err2.1
            );
            assert_eq!(seen.load(Ordering::SeqCst), 1, "대조군이 모의 데몬에 닿았다");
        });
        let _ = std::fs::remove_dir_all(&dir);
    }
}

// 「스스로 해결」(0.15.0 · TRACKS §6.6) — T0 골격 앱 명령 셋의 등재 핀.
#[cfg(test)]
mod repair_stub_tests {
    use super::*;

    /// The three stub commands are registered in `generate_handler!` (style of
    /// `office_iframe_has_no_ipc_path_and_commands_registered`) and refuse with the "not implemented"
    /// sentence. The unrelated `repair_office_assets` stays registered (not every `repair_*` command
    /// is this feature's).
    #[test]
    fn repair_stub_commands_registered() {
        let src = include_str!("main.rs");
        let prod = &src[..src.find("#[cfg(test)]\nmod tests {").expect("테스트 모듈 경계 소실")];
        let head = concat!("tauri::generate_", "handler![");
        assert_eq!(prod.matches(head).count(), 1, "exactly one invoke_handler registration");
        let i = prod.find(head).expect("invoke_handler 소실");
        let reg = &prod[i..i + prod[i..].find("\n        ])").expect("핸들러 목록 끝")];
        for name in ["repair_approval_list", "repair_approval_decide", "repair_revert_last", "repair_office_assets"] {
            assert!(reg.lines().any(|l| l.trim() == format!("{name},")), "{name} 이 invoke_handler 에 등재되지 않았다");
        }
        for sig in [
            "async fn repair_approval_list(socket: Option<String>) -> Result<Value, String> {",
            "async fn repair_approval_decide(request_id: String, decision: String, socket: Option<String>) -> Result<(), String> {",
            "async fn repair_revert_last(socket: Option<String>) -> Result<Value, String> {",
        ] {
            assert_eq!(prod.matches(&format!("#[tauri::command]\n{sig}")).count(), 1, "signature drifted: {sig}");
        }
        let nyi = cys::repair::NOT_IMPLEMENTED_KO.to_string();
        tauri::async_runtime::block_on(async {
            // T5b (rewrite: the two approval commands were "not implemented" stubs — their bodies are
            // in now): a socket the lane-socket gate does not allow is refused BEFORE any request or
            // token read; an unknown decision word is refused before any request. No call here reaches
            // a daemon (none of these sockets exists).
            let gate = repair_approval_list(Some("/x.sock".into())).await.unwrap_err();
            assert!(gate.starts_with("socket_not_allowed:") || gate.starts_with("registry_unavailable:"), "{gate}");
            let gate = repair_approval_decide("rq-1".into(), "approve".into(), Some("/x.sock".into())).await.unwrap_err();
            assert!(gate.starts_with("socket_not_allowed:") || gate.starts_with("registry_unavailable:"), "{gate}");
            let bad = repair_approval_decide("rq-1".into(), "allow".into(), Some("/x.sock".into())).await.unwrap_err();
            assert!(bad.starts_with("invalid_decision:"), "{bad}");
            // T6 (rewrite — old expectation `Err(nyi)`): the body exists; with no daemon at the given
            // socket it answers a sentence and never starts a daemon (appendix A 1-16)
            let r = repair_revert_last(Some("/nonexistent-dir-t6/cys.sock".into())).await;
            assert!(matches!(&r, Err(m) if m.contains("데몬에 닿지 못했습니다")), "{r:?}");
            assert_ne!(r, Err(nyi.clone()));
        });
    }

    /// T6 — '직전 수리 되돌리기' picks the newest repair in force of this lane (then of any lane), never
    /// a closed one; none in force → no pick.
    #[test]
    fn repair_revert_last_picks_newest_in_force() {
        // RULINGS CT11 — REWRITTEN. Old expectation: the app picked from `repair.list` by repair NUMBER,
        // this lane's own first — `{R-2 probation base, R-10 in_use base, R-11 reverted base,
        // R-12 probation dept-x}` → "R-10". Now the daemon chooses by this lane's application
        // evidence; the app sends `{"latest": true}` (+ the operator token when it has one) and names
        // no repair itself.
        assert_eq!(repair_revert_last_params(None), serde_json::json!({"latest": true}));
        assert_eq!(
            repair_revert_last_params(Some("tok".into())),
            serde_json::json!({"latest": true, "operator_token": "tok"})
        );
    }

    /// Appendix A 1-16: the button's command never starts a daemon — it talks to the socket only
    /// (`rpc_full`); no `cys` sidecar, no launchctl, no daemon start in its body.
    /// RULINGS CT11: the palette's confirmation says what each platform does — Windows: the two-move
    /// deposit-first form, never "원자적 맞바꾸기" — and names the most recently APPLIED repair.
    #[test]
    fn repair_revert_last_sentences_are_platform_true() {
        let ui = include_str!("../../ui/src/main.ts");
        let at = ui.find("id: \"act:repair-revert-last\"").expect("the palette item");
        let item = &ui[at..at + ui[at..].find("action:").unwrap()];
        assert!(item.contains("body: IS_WINDOWS"), "the body depends on the platform");
        // DR8 (REWRITTEN — old expectation: the Windows text contains "두 번의 옮기기" for every
        // revert): each form is named for what it really does — changed files moved out then the
        // pre-image placed, created files only moved out, deleted files only placed, hooks re-registered
        // the Windows text runs from `? "` to the first `: "` AFTER it (the item's own `id: "` comes
        // before it)
        let q = item.find("? \"").unwrap();
        let colon = q + item[q..].find(": \"").unwrap();
        let win = &item[q..colon];
        assert!(win.contains("먼저 보관소로 옮긴 뒤") && win.contains("새로 만든 파일은 보관소로 옮기기만") && win.contains("지운 파일은 적용 전 내용을 놓기만") && win.contains("훅 등록은 다시 등록"), "{win}");
        assert!(!win.contains("원자적 맞바꾸기"), "{win}");
        let mac = &item[colon..];
        assert!(mac.contains("바뀐 파일은 원자적 맞바꾸기로") && mac.contains("새로 만든 파일은 보관소로 옮겨서"), "{mac}");
        assert!(item.contains("가장 최근에 적용된 수리"));
    }

    #[test]
    fn repair_revert_last_never_autostarts() {
        let src = include_str!("main.rs");
        let at = src.find("async fn repair_revert_last(socket: Option<String>)").unwrap();
        let body = &src[at..at + src[at..].find("\n}\n").unwrap()];
        for forbidden in ["launchctl", "Command::new", "spawn", "start_daemon", "ensure_daemon", "sidecar"] {
            assert!(!body.contains(forbidden), "{forbidden} in repair_revert_last");
        }
        assert!(body.contains("rpc_full(&sock, \"repair.revert\""));
    }

    /// T5b (C5 O-C5-3 · guard rails "운영자 표를 매번 다시 읽기" and the lane-socket gate): the
    /// approval commands reuse `feed_reply`'s two devices — the gate first, then the token read
    /// FRESH on every call (no cache) — and `approve` maps to `repair.approval_start` (which only
    /// starts the helper), `reject` to `repair.approval_reject`.
    #[test]
    fn repair_approval_commands_reuse_gate_and_fresh_token() {
        let src = include_str!("main.rs");
        let prod = &src[..src.find("#[cfg(test)]\nmod tests {").expect("테스트 모듈 경계 소실")];
        let body = &prod[prod.find("async fn repair_approval_rpc(").expect("repair_approval_rpc")..];
        let body = &body[..body.find("\n}\n").expect("end")];
        let gate = body.find("check_approval_socket(&sock)").expect("lane-socket gate");
        let token = body.find("read_operator_token_for(&sock)").expect("fresh token read");
        let call = body.find("rpc_full(&sock, method, params)").expect("the request");
        assert!(gate < token && token < call, "gate → token → request order");
        assert!(!prod.contains("static REPAIR_TOKEN") && !prod.contains("OnceLock<String>"), "a cached token");
        assert!(prod.contains("\"approve\" => \"repair.approval_start\""));
        assert!(prod.contains("\"reject\" => \"repair.approval_reject\""));
    }

    /// U15 fix1 F1(CEO A2172): 답이 오지 않는 승인 목록 읽기가 같은 소켓의 회신·결정을 늦추지 않는다.
    #[cfg(unix)]
    #[test]
    fn repair_approval_list_read_never_delays_a_reply_or_a_decision() {
        use std::time::{Duration, Instant};
        use tokio::net::UnixListener;
        let dir = std::env::temp_dir().join(format!("cys-u15-list-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let sock = dir.join("d.sock");
        let _ = std::fs::remove_file(&sock);
        tauri::async_runtime::block_on(async {
            // 목록 요청만 붙잡고 나머지는 곧바로 답하는 데몬
            let listener = UnixListener::bind(&sock).unwrap();
            tauri::async_runtime::spawn(async move {
                while let Ok((s, _)) = listener.accept().await {
                    tauri::async_runtime::spawn(async move {
                        let (r, mut w) = s.into_split();
                        let mut lines = BufReader::new(r).lines();
                        while let Ok(Some(l)) = lines.next_line().await {
                            if l.contains("\"repair.approval_list\"") {
                                tokio::time::sleep(Duration::from_secs(30)).await;
                            }
                            let _ = w.write_all(b"{\"id\":1,\"ok\":true,\"result\":{}}\n").await;
                        }
                    });
                }
            });
            let list_sock = sock.clone();
            let t0 = Instant::now();
            let list = tauri::async_runtime::spawn(async move { repair_approval_list_read(&list_sock, json!({})).await });
            tokio::time::sleep(Duration::from_millis(200)).await; // 목록 요청이 먼저 나간다
            for method in ["feed.reply", "repair.approval_start"] {
                let t = Instant::now();
                let got = tokio::time::timeout(Duration::from_secs(1), rpc_full(&sock, method, json!({}))).await;
                assert!(matches!(got, Ok(Ok(_))), "{method} waited behind the held list read: {got:?} after {:?}", t.elapsed());
                println!("{method} answered in {:?} while the list was held", t.elapsed());
            }
            let got = tokio::time::timeout(Duration::from_secs(5), list).await.expect("the list read has no limit").unwrap();
            println!("list read ended after {:?}: {got:?}", t0.elapsed());
            assert!(got.is_err(), "an unanswered list ends in an error: {got:?}");
            assert!(t0.elapsed() >= Duration::from_millis(1900) && t0.elapsed() < Duration::from_secs(4), "about 2 s: {:?}", t0.elapsed());
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// U15 fix1(head): 답이 온 목록은 예전 길과 같은 값으로 화면에 닿고, 데몬의 오류는 오류로 닿는다.
    #[cfg(unix)]
    #[test]
    fn repair_approval_list_read_answers_like_the_old_path() {
        use std::sync::{Arc, Mutex};
        use tokio::net::UnixListener;
        let dir = std::env::temp_dir().join(format!("cys-u15-answer-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let sock = dir.join("d.sock");
        let _ = std::fs::remove_file(&sock);
        let listed = json!({"lane": "base", "requests": [{"request_id": "q1", "repair_id": "R-1", "expires_at": 1.5}]});
        tauri::async_runtime::block_on(async {
            let listener = UnixListener::bind(&sock).unwrap();
            let seen = Arc::new(Mutex::new(Vec::<Value>::new()));
            let (log, answer) = (seen.clone(), listed.clone());
            tauri::async_runtime::spawn(async move {
                while let Ok((s, _)) = listener.accept().await {
                    let (log, answer) = (log.clone(), answer.clone());
                    tauri::async_runtime::spawn(async move {
                        let (r, mut w) = s.into_split();
                        let mut lines = BufReader::new(r).lines();
                        while let Ok(Some(l)) = lines.next_line().await {
                            let req: Value = serde_json::from_str(&l).unwrap();
                            let resp = if req["params"]["deny"] == json!(true) {
                                json!({"id": 1, "ok": false, "error": {"code": "forbidden", "message": "refused by the daemon"}})
                            } else {
                                json!({"id": 1, "ok": true, "result": answer})
                            };
                            log.lock().unwrap().push(req);
                            let _ = w.write_all(format!("{resp}\n").as_bytes()).await;
                        }
                    });
                }
            });
            let params = json!({"operator_token": "stub"});
            let new = repair_approval_list_read(&sock, params.clone()).await;
            let sent = seen.lock().unwrap().clone();
            assert_eq!(sent.len(), 1, "one request for one read: {sent:?}");
            assert_eq!(sent[0]["method"], json!("repair.approval_list"));
            assert_eq!(sent[0]["params"], params, "the params reach the daemon as given");
            let old = repair_rpc_result(rpc_full(&sock, "repair.approval_list", params).await.unwrap());
            println!("answered list -> new: {new:?}");
            assert_eq!(new, Ok(listed.clone()), "the UI consumes the result object");
            assert_eq!(new, old, "the same value as through the old path");
            let denied = json!({"deny": true});
            let new = repair_approval_list_read(&sock, denied.clone()).await;
            let old = repair_rpc_result(rpc_full(&sock, "repair.approval_list", denied).await.unwrap());
            println!("daemon error -> new: {new:?} / old: {old:?}");
            assert_eq!(new, Err("refused by the daemon".to_string()), "a daemon error stays an error");
            assert_eq!(old, Err("forbidden: refused by the daemon".to_string()), "the old path also put the code first");
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// U15 fix1 F1: 상한 있는 일회성 길은 **승인 목록 읽기 하나만** 나른다 — 결정·승인 단계·다른 RPC 는 이 길에 닿지 않는다.
    #[test]
    fn repair_approval_list_read_carries_the_list_only() {
        let src = include_str!("main.rs");
        let prod = &src[..src.find("#[cfg(test)]\nmod tests {").expect("테스트 모듈 경계 소실")];
        assert_eq!(prod.matches("repair_approval_list_read(").count(), 2, "one definition, one call");
        assert!(prod.contains("    if method == \"repair.approval_list\" {\n        return repair_approval_list_read(&sock, params).await;\n    }\n"));
        let body = &prod[prod.find("async fn repair_approval_list_read(").expect("the read")..];
        let body = &body[..body.find("\n}\n").expect("end")];
        // 메서드를 받지 않는다 — 목록 이름이 못박혀 있다
        assert!(body.starts_with("async fn repair_approval_list_read(sock: &std::path::Path, params: Value) -> Result<Value, String> {"));
        assert_eq!(body.matches("repair.").count(), 1, "one method name in the read: {body}");
        assert!(body.contains("tokio::time::timeout(Duration::from_secs(2), rpc_oneshot(sock, \"repair.approval_list\", params))"));
        assert!(!body.contains("rpc_full("), "the pooled connection: {body}");
        let rpc = &prod[prod.find("async fn repair_approval_rpc(").expect("rpc")..];
        let rpc = &rpc[..rpc.find("\n}\n").expect("end")];
        assert!(!rpc.contains("rpc_oneshot("), "the approval steps stay on rpc_full: {rpc}");
    }
}

// ★0.15.3 ROTATE-STALE-ROLE — census + scrub pins (test-only module, after the production boundary).
#[cfg(test)]
mod stale_role_tests;
