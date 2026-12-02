// AUTOINSTALL-A(0.15.3) — 동의 화면·진행 표시의 순수 판정/문구(DOM·invoke 없음 → bun test 로 검증).
// 계약: round/_evidence/0153-autoinstall-impl/SEAM.md (결과 파일 형식 = RunSnapshot) · 백엔드 src/agent_install.rs.
// 이 파일은 화면 상태(체크박스·단추 활성·문구)만 안다. 설치·판정·기록은 전부 백엔드가 한다.

export type CliKey = "claude" | "codex" | "agy";

export type Verdict =
  | "present"
  | "installed"
  | "failed"
  | "timed_out"
  | "declined"
  | "pending"
  | "running";

/** 백엔드 `agent_install_view` 의 CLI 한 줄. */
export interface CliInfo {
  key: CliKey;
  display: string;
  vendor: string;
  /** 설치기 주소(동의 화면에 그대로 보인다). */
  source_url: string;
  /** 실제로 실행될 명령(화면 표시와 실행기가 같은 정의처에서 나온다). */
  command: string;
  /** 공급사 약관 주소(백엔드 키 terms). 화면은 번호로만 열기를 요청한다(agent_install_open_terms). */
  terms: string[];
  /** 전체 경로 `--version` 이 답한다(= 이미 설치됨). */
  present: boolean;
  path: string | null;
  version: string | null;
}

/** SEAM.md 의 결과 파일 한 CLI 칸. */
export interface RunCli {
  selected: boolean;
  verdict: Verdict;
  path: string | null;
  bin_dir?: string | null;
  version: string | null;
  detail: string | null;
  seconds?: number | null;
}

/** SEAM.md 의 결과 파일(진행 중이면 state=running). */
export interface RunSnapshot {
  schema: number;
  state: "running" | "done";
  run_id: string;
  clis: Partial<Record<CliKey, RunCli>>;
}

export type Ticks = Record<CliKey, boolean>;

export const CLI_ORDER: CliKey[] = ["claude", "codex", "agy"];

/** 체크박스 기본값 — 아직 없는 CLI 는 켜짐, 이미 있는 CLI 는 꺼짐(이미 설치됨으로 표시). */
export function defaultTicks(clis: CliInfo[]): Ticks {
  const t: Ticks = { claude: false, codex: false, agy: false };
  for (const c of clis) t[c.key] = !c.present;
  return t;
}

export function toggleTick(ticks: Ticks, key: CliKey): Ticks {
  return { ...ticks, [key]: !ticks[key] };
}

/** 설치할 CLI 키(고정 순서). 이미 있는 CLI 는 체크돼 있어도 설치 대상이 아니다(건너뛰고 present 로 보인다). */
export function selectedKeys(clis: CliInfo[], ticks: Ticks): CliKey[] {
  const present = new Set(clis.filter((c) => c.present).map((c) => c.key));
  return CLI_ORDER.filter((k) => ticks[k] && !present.has(k));
}

/** [선택한 항목 설치] 단추: 설치할 것이 하나라도 있어야 켜진다. */
export function installEnabled(clis: CliInfo[], ticks: Ticks): boolean {
  return selectedKeys(clis, ticks).length > 0;
}

/** 화면에 늘 보이는 평문 고지(순서 고정). 마지막 줄 둘은 "지금은 아님/닫기"와 다시 열기 안내다. */
export function disclosureLines(): string[] {
  return [
    "이 도구들은 Anthropic · OpenAI · Google 이 만든 제3자 도구이며, 각 공급사의 약관을 따릅니다. 아래 약관 링크를 먼저 읽어 주세요.",
    "설치는 각 공급사가 공개한 설치 스크립트를 위에 표시된 주소·명령 그대로 내려받아 실행합니다. 로그인한 사용자 권한으로만 실행되고 관리자 권한은 쓰지 않습니다. 세 개를 모두 설치하면 디스크를 약 1GB(macOS)~1.6GB(Windows) 씁니다.",
    "로그인은 설치가 끝난 뒤 사용자가 직접 합니다. 자비스는 계정·키·토큰을 읽거나 저장하거나 보내지 않습니다.",
    "Claude Code 는 모든 권한 확인을 건너뛰는 모드(claude --dangerously-skip-permissions)로 시작되며, 그 모드의 시작 경고는 미리 수락된 상태로 실행됩니다. 이 모드가 싫으면 Claude 칸의 체크를 해제하세요.",
    "[나중에]를 누르거나 창을 닫으면 아무것도 설치하지 않고 이전과 똑같이 동작합니다. 이 화면은 상단 [CLI 설치] 단추로 언제든 다시 열 수 있습니다.",
  ];
}

export const CONSENT_TITLE = "Claude · Codex · Antigravity CLI 설치";
export const BTN_INSTALL = "선택한 항목 설치";
export const BTN_NOT_NOW = "나중에";
export const BTN_RETRY = "다시 시도";
export const BTN_DONE = "닫기";

/** 진행·결과 한 줄(상태 이름 → 사용자가 읽는 말). */
export function verdictLabel(v: Verdict): string {
  switch (v) {
    case "present":
      return "이미 설치됨";
    case "installed":
      return "설치 완료";
    case "failed":
      return "설치 실패";
    case "timed_out":
      return "시간 초과";
    case "declined":
      return "설치하지 않음";
    case "pending":
      return "대기 중";
    case "running":
      return "설치 중…";
  }
}

/** 재시도 단추가 필요한 상태(실패·시간 초과). */
export function needsRetry(v: Verdict): boolean {
  return v === "failed" || v === "timed_out";
}

/** 실행이 끝났는가(진행 표시를 멈출 시점). 결과가 없거나 running 이면 아직이다. */
export function runDone(run: RunSnapshot | null): boolean {
  return run !== null && run.state === "done";
}

/** 실패 상세(공급사 출력 마지막 줄들)를 화면용으로 자른다 — 최대 12줄, 한 줄 300자. */
export function failedDetailLines(detail: string | null | undefined): string[] {
  if (!detail) return [];
  return detail
    .split(/\r?\n/)
    .map((l) => l.trimEnd())
    .filter((l) => l.length > 0)
    .slice(-12)
    .map((l) => (l.length > 300 ? `${l.slice(0, 300)}…` : l));
}

/** 실행 요약 한 줄(토스트용). */
export function runSummary(run: RunSnapshot): string {
  const parts: string[] = [];
  for (const k of CLI_ORDER) {
    const c = run.clis[k];
    if (!c || c.verdict === "declined") continue;
    parts.push(`${k} ${verdictLabel(c.verdict)}`);
  }
  return parts.join(" · ");
}

/** 백엔드 agent_install_view 응답. */
export interface InstallView {
  os: "unix" | "windows";
  auto_show: boolean;
  running: boolean;
  consent: { state: "absent" | "recorded" | "unreadable"; decision?: string; selected?: CliKey[] };
  clis: CliInfo[];
  result: RunSnapshot | null;
}

/** 시작 때 자동으로 열지: 백엔드 판정(auto_show) + 다른 모달이 없고 설치가 돌고 있지 않을 때만. */
export function shouldOpenAtStart(view: InstallView, otherModalOpen: boolean): boolean {
  return view.auto_show === true && !otherModalOpen && view.running !== true;
}

/** 재시도 단추를 붙일 CLI(끝난 실행의 실패·시간 초과만, 고정 순서). */
export function retryKeys(run: RunSnapshot | null): CliKey[] {
  if (!runDone(run)) return [];
  return CLI_ORDER.filter((k) => {
    const c = run!.clis[k];
    return c !== undefined && needsRetry(c.verdict);
  });
}
