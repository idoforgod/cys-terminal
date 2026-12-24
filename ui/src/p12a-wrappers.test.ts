import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import * as repair from "./repaircard";
import { sameSocket } from "./wsreconcile";

const source = readFileSync(new URL("./main.ts", import.meta.url), "utf8");
const transpiler = new (globalThis as unknown as {
  Bun: { Transpiler: new (options: { loader: "ts" }) => { transformSync: (text: string) => string } };
}).Bun.Transpiler({ loader: "ts" });
const base = "/fixture/cys.sock";
const lane = "/fixture/cys-dept-dept-1/cys.sock";
const card = { request_id: "rq-1", repair: "R-1", state: "pending", expires_at: 4_000_000_000 };

function hold<T>() {
  let release!: (value: T) => void;
  const promise = new Promise<T>((resolve) => { release = resolve; });
  return { promise, release };
}

class Element {
  children: Element[] = [];
  className = "";
  dataset: Record<string, string> = {};
  hidden = false;
  textContent = "";
  clears = 0;
  onclick?: () => void | Promise<void>;
  set innerHTML(_value: string) { this.children = []; this.clears++; }
  appendChild(child: Element) { this.children.push(child); return child; }
  append(...children: Element[]) { this.children.push(...children); }
  addEventListener() {}
  replaceChildren(...children: Element[]) { this.children = children; }
}

function fixture(open = true) {
  const board = new Element();
  const badge = new Element();
  const indicator = new Element();
  const noticeRow = new Element();
  const management = new Element();
  let revision = "first";
  let consent = false;
  let removed = false;
  let busy = false;
  const calls: string[] = [];
  const io: { name: string; args: unknown }[] = [];
  const events: unknown[][] = [];
  const feedback: string[] = [];
  const daemonDecisions: string[] = [];
  const missing: string[] = [];
  let member = true;
  let unknown = false;
  let denyRepair = false;
  let denyDecisionForOtherGate = false;
  let requests = [card];
  let feedRead: (() => Promise<unknown>) | undefined;
  let repairRead: (() => Promise<unknown>) | undefined;
  let pipeRead: (() => Promise<unknown>) | undefined;
  let furtherFeed = 0;
  let notice = { labels: [] as string[], unknown: false };
  const entries = () => member ? { "dept-1": { socket: lane, display_name: "Department 1" } } : {};
  const rows = () => [
    { socket: base, dept: null, ok: true, items: [], replyable: true },
    ...(member ? [{ socket: lane, dept: "dept-1", ok: true, items: [], replyable: true }] : []),
  ];
  const org = { feed: { pending: 0 }, surfaces: [] };
  async function invoke(name: string, args?: { socket?: string; binding?: string; expected?: string }) {
    calls.push(name);
    io.push({ name, args });
    switch (name) {
      case "approval_scope": return { base_socket: base, known: !unknown, revision, lanes: unknown ? [] : rows().slice(1) };
      case "review_department_registration":
        if (removed) throw Error("removed");
        if (busy) throw "busy"; // Tauri rejects with the command's own string
        if (args?.expected === undefined || !args.expected) return { display: "Development", account: "A", workspace: "/workspace", revision };
        if (!consent || args.expected !== revision) throw Error("stale");
        revision = "restored";
        member = true;
        notice = { labels: [], unknown: false };
        return { restored: true };
      case "repair_registration_notice": return notice;
      case "list_depts":
        if (unknown) throw Error("registry read failed");
        return { depts: entries() };
      case "feed_list_all": {
        furtherFeed++;
        const blocked = feedRead;
        feedRead = undefined;
        return blocked ? blocked() : { sockets: rows() };
      }
      case "feed_list": return { items: [] };
      case "org_status": return org;
      case "repair_approval_list": {
        if (args?.socket?.startsWith("\\\\.\\pipe\\")) return pipeRead?.() ?? { lane: "cys-dept-dept-1", requests: [] };
        if (args?.socket !== lane) return { lane: "base", requests: [] };
        if (unknown || denyRepair) throw Error("registry_unavailable: registry read failed");
        const blocked = repairRead;
        repairRead = undefined;
        return blocked ? blocked() : { lane: "cys-dept-dept-1", requests: requests.map(row => ({ ...row, binding: revision + row.request_id })) };
      }
      case "repair_approval_decide":
        if (!member && args?.socket === lane) throw Error("socket_not_allowed: registry removed");
        if (denyDecisionForOtherGate && args?.socket === lane) throw Error("socket_not_allowed: operator directory unavailable");
        if (args?.socket === lane && args.binding !== revision + card.request_id) throw Error("socket_not_allowed: stale binding");
        daemonDecisions.push(name); return {};
      default: throw Error(`Unhandled test IPC ${name}`);
    }
  }
  const flights = new Set<string>();
  const state: Record<string, unknown> = {
    ...repair, sameSocket, invoke,
    ccOpen: open, ccTab: "feed", workspaces: [{}],
    feedRefreshGen: 0, feedDrawnGen: 0, feedPendingExpanded: false, feedDeptExpanded: new Set(),
    repairBaseSocket: undefined, lastKnownRegDepts: null,
    approvalScope: undefined, approvalRoster: [], confirmedApprovals: new Map(), approvalFlights: new Map(),
    pendingBySocket: new Map(), repairPendingBySocket: new Map(), pendingApprovals: 0,
    DEFAULT_SOCKET_KEY: "", T_LIST: 5_000, T_REG: 5_000, T_REPAIR_LIST: 5_000, PENDING_RENDER_CAP: 50,
    document: { createElement: () => new Element(), getElementById: (id: string) =>
      id === "cc-feed-items" ? board : id === "cc-approval-availability" ? indicator : id === "cc-feed-availability" ? noticeRow :
      id === "cc-registration-actions" ? management : badge },
    confirmModal: async () => consent,
    switchToWorkspaceBySocket: () => "missing",
    repairStore: repair.createRepairStore({ ask: (socket) => invoke("repair_approval_list", { socket: socket ?? undefined }), wait: (p) => p, limitMs: 5_000, again() {} }),
    rpcT: (p: Promise<unknown>) => p,
    claimFlight: (key: string) => !flights.has(key) && !!flights.add(key),
    releaseFlightWhenSettled: (key: string, p: Promise<unknown>) => void p.then(() => flights.delete(key), () => flights.delete(key)),
    current: () => (state.selected ?? {}), nodeSig: new Map(), seatAccts: new Map(),
    selected: { socket: lane, name: "Department 1" }, IS_WINDOWS: false, IS_MACOS: true,
    socketForSlug: new Map([["dept-1", lane]]),
    upsertTaskCell: (...args: unknown[]) => events.push(["cell", ...args]),
    removeDeadPane: (...args: unknown[]) => events.push(["exit", ...args]),
    isClosingSid: () => false,
    ownerNamedDept: (_socket: string, name: string) => name,
    deptPendingRows: () => [], renderOtherWorkspacePending() {}, renderBulkConfirm() {},
    alertsQuiet: () => false, renderWsTabs() {}, refreshAccountsShared() {}, renderUsageBar() {},
    daemonToast: (_kind: string, title: string, body?: string) => { feedback.push(...[title, body].filter((x): x is string => !!x)); },
    toast: (_kind: string, title: string, body?: string) => { feedback.push(...[title, body].filter((x): x is string => !!x)); },
  };
  const required = ["refreshFeed", "refreshSidebarStatus", "onDaemonEvent", "updatePendingBadges", "decideRepair"];
  const optional = ["runApprovalRefresh", "requestApprovalRefresh", "approvalRead", "finishApprovalReads", "renderApprovalFeed",
    "refreshApprovalRegistrationNotice", "manageRegistration", "invalidateApprovalRoster", "reloadDepartment"];
  const names = [...required, ...optional.filter((name) => new RegExp(`^(async )?function ${name}\\(`, "m").test(source))];
  const functions = names.map((name) => {
    const start = source.search(new RegExp(`^(async )?function ${name}\\(`, "m"));
    if (start < 0) throw Error(`Setup: missing production wrapper ${name}`);
    return source.slice(start, source.indexOf("\n}\n", start) + 2);
  }).join("\n");
  const initializers = source.match(/^const approvalRefresh = .*;$/m)?.[0] ?? "";
  const api = new Function("scope", `with (scope) { ${transpiler.transformSync(functions + "\n" + initializers)}
    return { refreshFeed, refreshSidebarStatus, onDaemonEvent, ${names.includes("approvalRead") ? "approvalRead" : ""} }; }`)(new Proxy(state, {
    has: (_target, key) => typeof key === "string" && (key in state || !(key in globalThis)),
    get: (target, key) => {
      if (typeof key !== "string") return undefined;
      if (key in target) return target[key];
      missing.push(key);
      throw Error(`Setup: missing ${key}`);
    },
  })) as {
    refreshFeed: (followUp?: boolean, supersede?: boolean) => Promise<void>;
    refreshSidebarStatus: (supersede?: boolean) => Promise<void>;
    onDaemonEvent: (event: Record<string, unknown>) => void;
    approvalRead: (socket: string, generation: number, followUp: boolean) => Promise<unknown>;
  };
  return {
    ...api, state, board, badge, indicator, noticeRow, calls, io, events, rows, missing, feedback, daemonDecisions,
    management, allow: () => { consent = true; }, tombstone: () => { removed = true; }, lockRegistry: () => { busy = true; },
    replace: () => { revision = "second"; },
    omit: (labels: string[], unknown = false) => { notice = { labels, unknown }; },
    denyDecision: () => { denyDecisionForOtherGate = true; },
    ids: () => board.children.flatMap((child) => child.dataset.requestId ?? []),
    feedCalls: () => furtherFeed,
    setFeed: (read: () => Promise<unknown>) => { feedRead = read; },
    setPipe: (read: () => Promise<unknown>) => { pipeRead = read; },
    setRepair: (read: () => Promise<unknown>) => { repairRead = read; },
    setUnknown: () => { unknown = true; },
    setGateUnreadable: () => { unknown = false; denyRepair = true; },
    removeLane: () => { member = false; },
    clearRequests: () => { requests = []; },
    setOrdinaryCount: (count: number) => { org.feed.pending = count; },
    count: () => Number(badge.textContent),
  };
}

async function drain() {
  await new Promise<void>((resolve) => setTimeout(resolve, 0));
}

test("P12A registry unavailable preserves the last confirmed approval without offering a decision", async () => {
  const w = fixture();
  await w.refreshSidebarStatus();
  await w.refreshFeed();
  expect(w.missing).toEqual([]);
  expect(w.count()).toBe(1);
  expect(w.ids()).toEqual(["rq-1"]);

  w.setUnknown();
  await w.refreshSidebarStatus(true);
  await w.refreshFeed();
  expect(w.missing).toEqual([]);
  expect(w.count()).toBe(1);
  expect(w.ids()).toEqual(["rq-1"]);
  const retained = w.board.children.find((child) => child.dataset.requestId === "rq-1");
  expect(retained?.children.some((child) => child.className === "cc-feed-actions")).toBe(false);
  expect(w.calls.filter((name) => name === "repair_approval_decide")).toHaveLength(0);
  w.setGateUnreadable();
  const reads = w.calls.filter((name) => name === "repair_approval_list").length;
  await w.refreshSidebarStatus(true);
  expect(w.calls.filter((name) => name === "repair_approval_list").length).toBeGreaterThan(reads);
  expect(w.count()).toBe(1);
  expect(w.ids()).toEqual(["rq-1"]);
  expect(w.calls.filter((name) => name === "repair_approval_decide")).toHaveLength(0);
});

test("P12A superseded refresh preserves the visible board until the newer refresh draws", async () => {
  const w = fixture();
  await w.refreshFeed();
  expect(w.missing).toEqual([]);
  expect(w.ids()).toEqual(["rq-1"]);
  const host = w.board.children.find((child) => child.dataset.requestId);
  const clears = w.board.clears;
  const first = hold<unknown>(), second = hold<unknown>();
  w.setFeed(() => first.promise);
  const older = w.refreshFeed();
  await drain();
  w.setFeed(() => second.promise);
  const newer = w.refreshFeed(false, true);
  await drain();
  expect(w.feedCalls()).toBe(3);
  first.release({ sockets: w.rows() });
  await older;
  expect(w.missing).toEqual([]);
  expect(w.board.clears).toBe(clears);
  expect(w.board.children.find((child) => child.dataset.requestId)).toBe(host);
  second.release({ sockets: w.rows() });
  await newer;
  expect(w.ids()).toEqual(["rq-1"]);
});

test("P12A a removed lane cannot return through an admitted old repair reply", async () => {
  const w = fixture(false);
  w.state.workspaces = [{}, { socket: lane, seat: true }];
  const reply = hold<unknown>();
  let admitted = false;
  w.setRepair(() => { admitted = true; return reply.promise; });
  const old = w.refreshSidebarStatus();
  await drain();
  expect(admitted).toBe(true);
  w.removeLane();
  await w.refreshSidebarStatus(true);
  expect(w.missing).toEqual([]);
  expect(w.count()).toBe(0);
  reply.release({ lane: "cys-dept-dept-1", requests: [card] });
  await old;
  expect(w.count()).toBe(0);
  w.state.ccOpen = true;
  await w.refreshFeed();
  expect(w.ids()).toEqual([]);
});

test("P12A closed Control Center updates the badge on repair-created and resolved events without polling Feed", async () => {
  const w = fixture(false);
  expect(w.count()).toBe(0);
  w.onDaemonEvent({ name: "repair.approval.created", category: "repair" });
  await drain();
  expect(w.missing).toEqual([]);
  expect(w.count()).toBe(1);
  w.clearRequests();
  w.onDaemonEvent({ name: "repair.approval.resolved", category: "repair" });
  await drain();
  expect(w.count()).toBe(0);
  expect(w.calls.filter((name) => name === "feed_list" || name === "feed_list_all")).toHaveLength(0);
});

test("P12REST C1 publishes the ordinary count from an admitted trailing sidebar refresh", async () => {
  const w = fixture(false);
  const reply = hold<unknown>();
  let admitted = false;
  w.clearRequests();
  w.setRepair(() => { admitted = true; return reply.promise; });
  const first = w.refreshSidebarStatus();
  await drain();
  expect(admitted).toBe(true);
  w.setOrdinaryCount(3);
  const trailing = w.refreshSidebarStatus();
  await drain();
  reply.release({ lane: "cys-dept-dept-1", requests: [] });
  await Promise.all([first, trailing]);
  expect(w.missing).toEqual([]);
  expect(w.count()).toBe(3);
});

test("P12REST C2 sends one raw repair read for equivalent pipe spellings", async () => {
  const w = fixture(false);
  const reply = hold<unknown>();
  w.setPipe(() => reply.promise);
  const name = "\\\\.\\pipe\\cys-dept-dept-1";
  const first = w.approvalRead(name, 1, false);
  // Treat the alias as a follow-up reader so this fixture does not schedule
  // another refresh when it joins. Only the aliased in-flight read is under test.
  const second = w.approvalRead("\\\\.\\pipe\\CYS-DEPT-DEPT-1", 1, true);
  const requested = () => w.calls.filter((call) => call === "repair_approval_list").length;
  const during = requested();
  const result = { lane: "cys-dept-dept-1", requests: [] };
  reply.release(result);
  expect(await Promise.all([first, second])).toEqual([result, result]);
  expect(w.missing).toEqual([]);
  expect(during).toBe(1);
  await w.approvalRead(name, 2, false);
  expect(requested()).toBe(2);
});

test("A3540 notice appears beside the closed panel and in Feed without changing its numeric count", async () => {
  const w = fixture(false);
  await w.refreshSidebarStatus();
  expect(w.count()).toBe(1);
  w.omit(["dept-2"]);
  await w.refreshSidebarStatus();
  await drain();
  expect(w.missing).toEqual([]);
  expect(w.count()).toBe(1);
  expect(w.indicator.textContent).toContain("미확인 부서 후보 dept-2");
  expect(w.calls.filter((method) => method === "feed_list_all" || method === "feed_list")).toHaveLength(0);
  w.state.ccOpen = true;
  await w.refreshFeed();
  await drain();
  expect(w.noticeRow.textContent).toContain("미확인 부서 후보 dept-2");
  expect(w.ids()).toEqual(["rq-1"]);
  expect(w.io.some(({ args }) => JSON.stringify(args)?.includes("dept-2"))).toBe(false);
  expect(w.daemonDecisions).toEqual([]);
});

test("A3540 notice neither claims an absent candidate nor invents a name for an unknown registry", async () => {
  const w = fixture();
  await w.refreshFeed();
  expect(w.indicator.textContent).toBe("");
  expect(w.noticeRow.textContent).toBe("");
  w.omit([], true);
  await w.refreshFeed();
  await drain();
  expect(w.noticeRow.textContent).toContain("등록");
  expect(w.noticeRow.textContent).not.toContain("dept-");
});

test("Row9 removal while a read is pending cannot display an answer or count", async () => {
  const w = fixture();
  const reply = hold<unknown>();
  w.setRepair(() => reply.promise);
  const pending = w.refreshFeed();
  await drain();
  w.removeLane();
  reply.release({ lane: "cys-dept-dept-1", requests: [card] });
  await pending;
  await drain();
  expect(w.ids()).toEqual([]);
  expect(w.count()).toBe(0);
  expect(w.daemonDecisions).toEqual([]);
});

test("A3540 C1 a stale card denied by the registry gate gives one reason and sends no daemon decision", async () => {
  const w = fixture();
  await w.refreshFeed();
  w.removeLane();
  const rendered = w.board.children.find((child) => child.dataset.requestId === "rq-1");
  const actions = rendered?.children.find((child) => child.className === "cc-feed-actions");
  const reject = actions?.children.find((child) => child.textContent === repair.REPAIR_REJECT_LABEL);
  expect(typeof reject?.onclick).toBe("function");
  await reject!.onclick!();
  await drain();
  expect(w.feedback).toEqual(["부서의 승인 연결을 확인할 수 없어 요청에 응답하지 않았습니다."]);
  expect(w.calls.filter((method) => method === "repair_approval_decide")).toHaveLength(1);
  expect(w.daemonDecisions).toEqual([]);
  expect(w.ids()).toEqual([]);
});

test("A3540 keeps shared omitted-workspace events and org_status unchanged", async () => {
  const w = fixture(false);
  w.removeLane();
  w.state.workspaces = [{ socket: lane }];
  for (const name of ["status.changed", "task.changed", "surface.exited"]) {
    w.onDaemonEvent({ name, socket_slug: "dept-1", surface_id: 42 });
  }
  await drain();
  expect(w.missing).toEqual([]);
  expect(w.io.filter(({ name }) => name === "org_status")).toEqual([{ name: "org_status", args: { socket: lane } }]);
  expect(w.events).toEqual([["cell", "dept-1", 42, {}], ["cell", "dept-1", 42, {}], ["exit", 42, lane, true]]);
});

test("A3542 a different gate can refuse a registered approval without blaming registration", async () => {
  const w = fixture(true);
  await w.refreshFeed();
  const card = w.board.children.find((child) => child.dataset.requestId === "rq-1");
  const actions = card?.children.find((child) => child.className === "cc-feed-actions");
  const reject = actions?.children.find((child) => child.textContent === repair.REPAIR_REJECT_LABEL);
  expect(typeof reject?.onclick).toBe("function");
  w.denyDecision();
  await reject!.onclick!();
  await drain();
  expect(w.feedback).toEqual(["부서의 승인 연결을 확인할 수 없어 요청에 응답하지 않았습니다."]);
  expect(w.daemonDecisions).toEqual([]);
  expect(w.ids()).toContain("rq-1");
});

test("Row9 management requires confirmation, refreshes without answering, then accepts one deliberate decision", async () => {
  for (const yes of [true, false]) {
    const w = fixture();
    w.removeLane();
    w.omit(["dept-1"]);
    await w.refreshFeed();
    const option = w.management.children[0];
    expect(typeof option?.onclick).toBe("function");
    await option.onclick!();
    expect(w.ids()).toEqual([]);
    expect(w.calls.filter(name => name === "review_department_registration")).toHaveLength(1);
    w.allow();
    await w.management.children[0].onclick!();
    await drain();
    expect(w.daemonDecisions).toEqual([]);
    expect(w.ids()).toEqual(["rq-1"]);
    expect(w.count()).toBe(1);
    const actions = w.board.children.find(c => c.dataset.requestId)?.children.find(c => c.className === "cc-feed-actions")!;
    await actions.children.find(c => c.textContent === (yes ? repair.REPAIR_APPROVE_LABEL : repair.REPAIR_REJECT_LABEL))!.onclick!();
    if (yes) await actions.children.find(c => c.textContent === repair.REPAIR_CONFIRM_YES)!.onclick!();
    await drain();
    expect(w.daemonDecisions).toEqual(["repair_approval_decide"]);
    expect(w.missing).toEqual([]);
  }
});

test("Row9 removal history refuses recovery and leaves retry available", async () => {
  const w = fixture();
  w.removeLane();
  w.omit(["dept-1"]);
  w.tombstone();
  w.allow();
  await w.refreshFeed();
  await w.management.children[0]?.onclick?.();
  expect(w.calls.filter(n => n === "review_department_registration")).toHaveLength(1);
  expect(w.ids()).toEqual([]);
  expect(w.daemonDecisions).toEqual([]);
  expect(w.management.children.length).toBeGreaterThan(0);
});

test("A5946 a registry in use is called in use, not unreadable, and the line says what to do", async () => {
  const w = fixture();
  w.removeLane();
  w.omit(["dept-1"]);
  w.lockRegistry();
  await w.refreshFeed();
  await w.management.children[0]?.onclick?.();
  expect(w.feedback).toEqual(["부서 등록부를 다른 작업이 쓰고 있습니다.", "바뀐 것은 없습니다. 잠시 뒤 다시 누르세요."]);
  expect(w.management.children.length).toBeGreaterThan(0);
});

test("Row9 socket reuse with the same request ID invalidates both old actions", async () => {
  const w = fixture();
  await w.refreshFeed();
  const actions = w.board.children.find(c => c.dataset.requestId)?.children.find(c => c.className === "cc-feed-actions")!;
  const reject = actions.children.find(c => c.textContent === repair.REPAIR_REJECT_LABEL)!;
  await actions.children.find(c => c.textContent === repair.REPAIR_APPROVE_LABEL)!.onclick!();
  const confirm = actions.children.find(c => c.textContent === repair.REPAIR_CONFIRM_YES)!;
  w.replace();
  await w.refreshFeed(false, true);
  await reject.onclick!();
  await confirm.onclick!();
  await drain();
  expect(w.calls.filter(n => n === "repair_approval_decide")).toHaveLength(0);
  expect(w.ids()).toEqual(["rq-1"]);
});
