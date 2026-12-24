// 「스스로 해결」(0.15.0 · T5b · C5) — 수리 최종 승인 카드. 승인(Feed) 탭 안에서만 그린다 — 아무것도 저절로 뜨지 않는다
// (팀 만들기 제안 확인 창의 '자동으로 띄우지 않는다' 규칙과 같은 동작 · 설계 §4-7 5단계).
// ★카드는 데몬이 계산한 사실(대상 파일 · 원본 바이트 지문 · 예행 결과 · 실패하면 어떻게 돌아오는지)과 워커가 쓴 글을
//   **나누어** 보여 준다(워커의 글에는 숨은 지시가 섞일 수 있다 — 팀 제안 카드의 선례). 모든 글은 textContent 로만 넣는다.
// ★[수정 최종 승인]은 이 화면에서 한 번 더 확인한 뒤에만 데몬에 '시작'을 보낸다 — 승인을 만드는 것은 데몬이 띄운
//   도우미의 운영체제 본인 확인(Touch ID · 로그인 암호)이고, 앱은 결과를 기다리지 않는다(결과는 사건으로 온다).
// 순수 모듈 — DOM 문서와 결정 콜백을 받는다(Tauri 불요 · repaircard.test.ts 가 핀).

export const REPAIR_CARD_TITLE = "수리 최종 승인 요청";
export const REPAIR_APPROVE_LABEL = "수정 최종 승인";
export const REPAIR_REJECT_LABEL = "거절";
export const REPAIR_CONFIRM_TEXT =
  "승인하면 운영체제 본인 확인 창(Touch ID 또는 로그인 암호)이 뜹니다. 본인 확인을 마쳐야 승인되고, 그 뒤 데몬이 이 후보를 적용합니다.";
export const REPAIR_CONFIRM_YES = "본인 확인 시작";
export const REPAIR_CONFIRM_NO = "취소";
export const REPAIR_WORKER_TEXT_HEADING = "워커가 쓴 설명(데몬이 확인한 사실이 아닙니다)";
export const REPAIR_FACTS_HEADING = "데몬이 확인한 사실";
export const REPAIR_EXPIRED_TEXT = "승인 시간이 지났습니다";
export const REPAIR_TOAST_TITLE = "수리 최종 승인 요청 1건";
export const REPAIR_TOAST_BODY = "Control Center 의 '승인 Feed' 탭에서 카드를 여세요 — 창은 저절로 뜨지 않습니다.";

export interface RepairCardFacts {
  classification_label?: string;
  targets?: string[];
  fingerprint_sha256?: string;
  rehearsal?: { ok: boolean; summary: string } | null;
  prerehearsal_possible?: boolean;
  prerehearsal_note?: string | null;
  on_failure?: string;
  screen_notes?: string[];
  other_lanes?: string[];
  identical_bytes_note?: string | null;
  resubmits_used?: number;
}

export interface RepairCard {
  binding?: string;
  request_id: string;
  repair: string;
  state: string;
  state_label?: string;
  expires_at?: number;
  facts?: RepairCardFacts;
  worker_text?: string;
  reason?: string | null;
}

/** 남은 시간(분) — 만료 시각(초)과 지금(밀리초). 음수는 0. */
export function minutesLeft(expiresAt: number | undefined, nowMs: number): number {
  if (typeof expiresAt !== "number") return 0;
  return Math.max(0, Math.floor((expiresAt * 1000 - nowMs) / 60000));
}

function line(doc: Document, cls: string, text: string): HTMLElement {
  const d = doc.createElement("div");
  d.className = cls;
  d.textContent = text;
  return d;
}

// ── 승인 요청은 데몬(부서)마다 따로 있다 — 회신할 수 있는 소켓마다 묻고, 그리는 것은 그 소켓의 가장 새 답이다 ──

/** `feed_list_all` 의 한 행(이름은 앱이 이미 푼 것) — `dept` 는 등록부 키, 본부는 null. */
export interface RepairRow {
  socket?: string;
  label: string;
  dept: string | null;
  replyable: boolean;
}
/** 승인 목록을 물어볼 소켓 하나와 그 소켓을 갖는다는 행들. socket 없음 = 본부. rows 없음 = 행을 못 읽는 옛 길(부서 줄·실패 줄 없음). */
export interface RepairSource {
  socket?: string;
  rows?: { label: string; dept: string | null }[];
}
export interface RepairDept {
  text: string;
  verified: boolean;
}
/** 그릴 카드와 그 카드가 온 곳 — 단추는 이 소켓에 묶인다. */
export interface RepairShown {
  card: RepairCard;
  socket?: string;
  name?: string;
  dept?: RepairDept;
  readOnly?: boolean;
}
export interface RepairUnreadable {
  label: string;
  error: string;
}
export interface RepairBoard {
  cards: RepairShown[];
  failed: RepairUnreadable[];
}

/** 묻는 곳: 행이 있으면 앱이 회신할 수 있는 소켓마다 한 번(보통 목록을 읽었는지와 상관없다), 없으면 지금 창 하나.
 *  `baseSocket` = 본부 데몬의 경로: 그 경로를 적은 곳과 '지정 없음'은 **한 곳**이다(키 undefined) — 묻기·밀린 호출·이름 확인·같은 카드가 모두 이 키를 쓴다. */
export function repairSources(rows: readonly RepairRow[] | null, activeSocket: string | undefined, baseSocket?: string): RepairSource[] {
  const key = (socket: string | undefined) => (socket === baseSocket ? undefined : socket);
  if (!rows) return [{ socket: key(activeSocket) }];
  const bySocket = new Map<string | undefined, RepairSource>();
  for (const r of rows) {
    if (!r.replyable) continue;
    const socket = key(r.socket);
    const src = bySocket.get(socket) ?? { socket, rows: [] };
    src.rows!.push({ label: r.label, dept: r.dept });
    bySocket.set(socket, src);
  }
  return [...bySocket.values()];
}

/**
 * 부서 이름 줄. 레인 = 데몬이 답한 값(그 데몬의 소켓 경로를 한 줄로 편 것 · 본부는 "base"), 부서 규칙은 앱의
 * `dept_name_from_socket` 과 같은 `cys-dept-<이름>`. 한 행만 그 소켓을 갖고 레인이 그 행의 부서를 말할 때만 확인된 것이다 —
 * 아니면 목록의 이름과 답한 데몬을 **둘 다** 적는다(어느 한쪽을 확인된 것처럼 내놓지 않는다).
 */
export function repairDeptLine(
  rows: readonly { label: string; dept: string | null }[],
  lane: unknown,
  names: ReadonlyMap<string, string>,
): RepairDept {
  const said = typeof lane === "string" ? lane : "";
  const dept = said === "base" ? null : /(?:^|_)cys-dept-(.+?)(?:_cys\.sock)?$/.exec(said)?.[1];
  if (rows.length === 1 && dept !== undefined && dept === rows[0].dept) return { text: `부서: ${rows[0].label}`, verified: true };
  const answered = dept === null ? "본부" : dept !== undefined ? (names.get(dept) ?? dept) : said || "알 수 없음";
  return { text: `부서 확인 안 됨 — 목록의 이름: ${rows.map((r) => r.label).join(", ")} · 답한 데몬: ${answered}`, verified: false };
}

type RepairOutcome = { lane: unknown; requests: unknown[] } | { error: string };
/** 한 소켓의 읽기: 밀린 호출은 많아야 하나, `last` 는 마지막으로 끝난 호출의 답. */
interface RepairSlot {
  call?: { done: Promise<void>; startedAt: number; late: boolean; joined: boolean };
  last?: RepairOutcome;
}
export interface RepairStore {
  /** 목록 호출 하나. */
  ask: (socket: string | null) => Promise<unknown>;
  /** 상한 대기(넘기면 거절) — 호출은 취소되지 않는다. */
  wait: (p: Promise<void>, ms: number) => Promise<void>;
  limitMs: number;
  /** 밀린 호출에 바깥 갱신이 얹혔다가 끝났다 — 그 사이의 사건을 놓치지 않게 한 번 더(따라 그리기) 그린다. */
  again: () => void;
  slots: Map<string | undefined, RepairSlot>;
}
export function createRepairStore(o: Omit<RepairStore, "slots">): RepairStore {
  return { ...o, slots: new Map() };
}

/** 이 갱신의 읽기: 밀린 호출이 없으면 시작하고 있으면 얹힌다. 그 호출이 **시작한 때부터** 상한까지만 기다린다. */
async function readRepairs(store: RepairStore, socket: string | undefined, followUp: boolean): Promise<RepairSlot> {
  let found = store.slots.get(socket);
  if (!found) store.slots.set(socket, (found = {}));
  const slot = found;
  // 따라 그리기는 얹혀도 또 청하지 않는다 — 청하면 번갈아 끝나는 두 소켓이 서로를 끝없이 다시 그리게 한다.
  if (slot.call) slot.call.joined ||= !followUp;
  else {
    const call = { done: Promise.resolve(), startedAt: Date.now(), late: false, joined: false };
    slot.call = call;
    const settle = (last: RepairOutcome) => {
      slot.last = last;
      slot.call = undefined;
      if (call.joined) store.again();
    };
    call.done = new Promise<unknown>((resolve) => resolve(store.ask(socket ?? null))).then(
      (v) => {
        const r = v as { lane?: unknown; requests?: unknown } | null;
        settle(Array.isArray(r?.requests) ? { lane: r.lane, requests: r.requests } : { error: "응답 형식이 다릅니다" });
      },
      (e) => settle({ error: String(e) }),
    );
  }
  const call = slot.call!;
  const left = call.startedAt + store.limitMs - Date.now();
  if (left <= 0) call.late = true;
  else
    await store.wait(call.done, left).catch(() => {
      call.late = true; // 실패는 아래에서 '읽지 못함' 한 줄로 보인다
    });
  return slot;
}

/** 소켓마다 한꺼번에 읽고 묶음 순서로 `into` 에 모은다(부르는 쪽이 빈 판을 갖고 시작한다). 못 읽은 곳은 failed 에 — 다른 곳의 카드는 남는다.
 *  카드의 같음은 (소켓, request_id) 다. */
export async function collectRepairCards(
  store: RepairStore,
  sources: readonly RepairSource[],
  into: RepairBoard = { cards: [], failed: [] },
  followUp = false,
): Promise<RepairBoard> {
  const slots = await Promise.all(sources.map((s) => readRepairs(store, s.socket, followUp)));
  const names = new Map<string, string>();
  for (const s of sources) for (const r of s.rows ?? []) if (r.dept !== null) names.set(r.dept, r.label);
  sources.forEach(({ socket, rows }, i) => {
    const slot = slots[i];
    // 상한을 넘긴 밀린 호출이 있으면 앞선 답은 낡았다 — 카드를 남기지 않는다.
    const last = slot.call?.late ? undefined : slot.last;
    const name = rows?.map((r) => r.label).join(", ");
    const fail = (error: string) => {
      if (name !== undefined) into.failed.push({ label: name, error });
    };
    if (!last) return fail("Error: rpc timeout");
    if ("error" in last) return fail(last.error);
    const seen = new Set<string>();
    let bad = false;
    for (const card of last.requests as (RepairCard | null)[]) {
      if (!card || typeof card.request_id !== "string") bad = true;
      else if (!seen.has(card.request_id)) {
        seen.add(card.request_id);
        into.cards.push({ card, socket, name, dept: rows && repairDeptLine(rows, last.lane, names) });
      }
    }
    if (bad) fail("응답 형식이 다릅니다");
  });
  return into;
}

/** 누르는 순간의 확인: 그 소켓의 **마지막 답**이 이 요청을 아직 '대기'(시간 안)로 싣고 있는가. 화면의 카드는 그 답보다 낡을 수 있다.
 *  마지막 답이 실패이거나 밀린 호출이 상한을 넘겼으면 '싣고 있지 않다'(그때 그리는 카드도 없다). */
export function repairStillPending(store: RepairStore, socket: string | undefined, requestId: string, nowMs: number): boolean {
  const slot = store.slots.get(socket);
  const last = slot?.call?.late ? undefined : slot?.last;
  if (!last || "error" in last) return false;
  return (last.requests as (RepairCard | null)[]).some(
    (c) => c?.request_id === requestId && c.state === "pending" && !(typeof c.expires_at === "number" && nowMs >= c.expires_at * 1000),
  );
}

/** 읽지 못한 부서 한 줄 — 조용히 비우지 않는다. */
export function repairUnreadableLine(doc: Document, f: RepairUnreadable): HTMLElement {
  return line(doc, "cc-empty repair-unreadable", `${f.label} 의 수리 승인 요청을 읽지 못했습니다: ${f.error}`);
}

interface ApprovalRefreshJob {
  generation: number;
  includeBoard: boolean;
  followUp: boolean;
  started: boolean;
  done: Promise<void>;
  finish: () => void;
}

// Only admitted jobs take a generation. Routine triggers merge into one trailing
// request; view/lane changes can invalidate a job while its bounded reads drain.
export function createApprovalRefresh(run: (job: ApprovalRefreshJob) => Promise<void>) {
  let nextGeneration = 0;
  let writable = 0;
  let active: ApprovalRefreshJob | undefined;
  let trailing: ApprovalRefreshJob | undefined;
  let running = 0;

  function makeJob(includeBoard: boolean, followUp: boolean): ApprovalRefreshJob {
    let finish!: () => void;
    const done = new Promise<void>((resolve) => { finish = resolve; });
    return { generation: 0, includeBoard, followUp, started: false, done, finish };
  }

  function start(job: ApprovalRefreshJob): ApprovalRefreshJob {
    job.generation = ++nextGeneration;
    writable = job.generation;
    active = job;
    running++;
    void Promise.resolve().then(async () => {
      job.started = true;
      try {
        if (job.generation === writable) await run(job);
      } finally {
        running--;
        if (active === job) active = undefined;
        job.finish();
        if (trailing && !active && running < 2) {
          const queued = trailing;
          trailing = undefined;
          start(queued);
        }
      }
    }).catch((error) => console.error("Approval refresh failed", error));
    return job;
  }

  function request(includeBoard: boolean, supersede: boolean, followUp: boolean): ApprovalRefreshJob {
    if (active && !active.started && !supersede) {
      active.includeBoard ||= includeBoard;
      active.followUp &&= followUp;
      return active;
    }
    if (supersede && active) {
      writable = 0;
      active = undefined;
    }
    const queued = trailing ?? makeJob(includeBoard, followUp);
    queued.includeBoard ||= includeBoard;
    queued.followUp &&= followUp;
    if (active || running >= 2) {
      trailing = queued;
      return queued;
    }
    trailing = undefined;
    return start(queued);
  }

  return {
    request,
    current: (generation: number) => generation !== 0 && generation === writable,
  };
}

/**
 * 카드 하나. `decide(request_id, "approve"|"reject")` 는 확인을 마친 뒤에만 불린다.
 * 대기(pending) 카드만 단추를 갖고, 본인 확인 중(verifying)이면 단추 없이 그 상태만 적는다.
 */
export function buildRepairCard(
  doc: Document,
  card: RepairCard,
  nowMs: number,
  decide: (requestId: string, decision: "approve" | "reject") => void,
  // `stillPending` 이 거짓이면(그 사이 온 답에 이 요청이 없다) 시간이 지난 것과 같이: 보내지 않고 `onExpired` 로 다시 그린다.
  opts: { dept?: RepairDept; clock?: () => number; onExpired?: () => void; stillPending?: () => boolean; readOnly?: boolean;
    openDepartment?: () => void } = {},
): HTMLElement {
  const box = doc.createElement("div");
  box.className = "cc-feed-item repair-card";
  box.dataset.requestId = card.request_id;
  const f = card.facts ?? {};
  box.appendChild(line(doc, "repair-card-title", `${REPAIR_CARD_TITLE} — ${card.repair} (${card.state_label ?? card.state})`));
  if (opts.dept) box.appendChild(line(doc, opts.dept.verified ? "repair-card-dept" : "repair-card-dept repair-card-warn", opts.dept.text));
  const facts = doc.createElement("div");
  facts.className = "repair-card-facts";
  facts.appendChild(line(doc, "repair-card-heading", REPAIR_FACTS_HEADING));
  if (f.classification_label) facts.appendChild(line(doc, "repair-card-fact", `종류: ${f.classification_label}`));
  facts.appendChild(line(doc, "repair-card-fact", `대상 파일: ${(f.targets ?? []).join(", ")}`));
  if (f.fingerprint_sha256) facts.appendChild(line(doc, "repair-card-fact", `원본 바이트 지문: ${f.fingerprint_sha256}`));
  if (f.rehearsal) facts.appendChild(line(doc, "repair-card-fact", `예행 결과: ${f.rehearsal.ok ? "통과" : "실패"} — ${f.rehearsal.summary}`));
  if (f.prerehearsal_possible === false && f.prerehearsal_note) facts.appendChild(line(doc, "repair-card-fact repair-card-warn", f.prerehearsal_note));
  if (f.on_failure) facts.appendChild(line(doc, "repair-card-fact", `실패하면: ${f.on_failure}`));
  for (const n of f.screen_notes ?? []) facts.appendChild(line(doc, "repair-card-fact", `보호장치 심사: ${n}`));
  if (f.identical_bytes_note && (f.other_lanes ?? []).length > 0)
    facts.appendChild(line(doc, "repair-card-fact", `${f.identical_bytes_note} (부서: ${(f.other_lanes ?? []).join(", ")})`));
  facts.appendChild(line(doc, "repair-card-fact", `남은 시간: ${minutesLeft(card.expires_at, nowMs)}분`));
  box.appendChild(facts);
  const worker = doc.createElement("div");
  worker.className = "repair-card-worker";
  worker.appendChild(line(doc, "repair-card-heading", REPAIR_WORKER_TEXT_HEADING));
  worker.appendChild(line(doc, "repair-card-worker-text", card.worker_text ?? ""));
  box.appendChild(worker);
  const retry = () => {
    if (!opts.openDepartment) return;
    const open = doc.createElement("button");
    open.textContent = "부서 열기 · 담당 워커에게 재제출 요청";
    open.onclick = opts.openDepartment;
    box.appendChild(open);
  };
  if (card.state !== "pending" || opts.readOnly) {
    if (card.state === "expired") retry();
    return box;
  }
  // 시간이 지난 요청은 데몬이 받지 않는다 — 결정을 내놓지 않는다. 화면에 있는 동안 지날 수 있으니 누를 때마다 다시 본다.
  const endMs = typeof card.expires_at === "number" ? card.expires_at * 1000 : undefined;
  if (endMs !== undefined && nowMs >= endMs) {
    box.appendChild(line(doc, "repair-card-expired", REPAIR_EXPIRED_TEXT));
    retry();
    return box;
  }
  const clock = opts.clock ?? (() => nowMs);
  const live = (act: () => void) => () => {
    if ((endMs !== undefined && clock() >= endMs) || opts.stillPending?.() === false) opts.onExpired?.();
    else act();
  };
  const actions = doc.createElement("div");
  actions.className = "cc-feed-actions";
  const approve = doc.createElement("button");
  approve.textContent = REPAIR_APPROVE_LABEL;
  const reject = doc.createElement("button");
  reject.textContent = REPAIR_REJECT_LABEL;
  reject.onclick = live(() => decide(card.request_id, "reject"));
  approve.onclick = live(() => {
    // 한 번 더 확인 — 이 확인은 화면 안의 줄일 뿐 창을 띄우지 않는다
    actions.replaceChildren();
    actions.appendChild(line(doc, "repair-card-confirm", REPAIR_CONFIRM_TEXT));
    const yes = doc.createElement("button");
    yes.textContent = REPAIR_CONFIRM_YES;
    yes.onclick = live(() => {
      yes.disabled = true;
      decide(card.request_id, "approve");
    });
    const no = doc.createElement("button");
    no.textContent = REPAIR_CONFIRM_NO;
    no.onclick = () => {
      actions.replaceChildren(approve, reject);
    };
    actions.append(yes, no);
  });
  actions.append(approve, reject);
  box.appendChild(actions);
  return box;
}
