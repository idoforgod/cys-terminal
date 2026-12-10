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
  set innerHTML(_value: string) { this.children = []; this.clears++; }
  appendChild(child: Element) { this.children.push(child); return child; }
  append(...children: Element[]) { this.children.push(...children); }
  addEventListener() {}
  replaceChildren(...children: Element[]) { this.children = children; }
}

function fixture(open = true) {
  const board = new Element();
  const badge = new Element();
  const calls: string[] = [];
  const missing: string[] = [];
  let member = true;
  let unknown = false;
  let denyRepair = false;
  let requests = [card];
  let feedRead: (() => Promise<unknown>) | undefined;
  let repairRead: (() => Promise<unknown>) | undefined;
  let pipeRead: (() => Promise<unknown>) | undefined;
  let furtherFeed = 0;
  const entries = () => member ? { "dept-1": { socket: lane, display_name: "Department 1" } } : {};
  const rows = () => [
    { socket: base, dept: null, ok: true, items: [], replyable: true },
    ...(member ? [{ socket: lane, dept: "dept-1", ok: true, items: [], replyable: true }] : []),
  ];
  const org = { feed: { pending: 0 }, surfaces: [] };
  async function invoke(name: string, args?: { socket?: string }) {
    calls.push(name);
    switch (name) {
      case "approval_scope": return { base_socket: base, known: !unknown, lanes: unknown ? [] : rows().slice(1) };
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
        return blocked ? blocked() : { lane: "cys-dept-dept-1", requests };
      }
      case "repair_approval_decide": return {};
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
    document: { createElement: () => new Element(), getElementById: (id: string) => id === "cc-feed-items" ? board : badge },
    repairStore: repair.createRepairStore({ ask: (socket) => invoke("repair_approval_list", { socket: socket ?? undefined }), wait: (p) => p, limitMs: 5_000, again() {} }),
    rpcT: (p: Promise<unknown>) => p,
    claimFlight: (key: string) => !flights.has(key) && !!flights.add(key),
    releaseFlightWhenSettled: (key: string, p: Promise<unknown>) => void p.then(() => flights.delete(key), () => flights.delete(key)),
    current: () => ({}), nodeSig: new Map(), seatAccts: new Map(),
    ownerNamedDept: (_socket: string, name: string) => name,
    deptPendingRows: () => [], renderOtherWorkspacePending() {}, renderBulkConfirm() {},
    alertsQuiet: () => false, renderWsTabs() {}, refreshAccountsShared() {}, renderUsageBar() {},
    daemonToast() {}, toast() {},
  };
  const required = ["refreshFeed", "refreshSidebarStatus", "onDaemonEvent", "updatePendingBadges", "decideRepair"];
  const optional = ["runApprovalRefresh", "requestApprovalRefresh", "approvalRead", "finishApprovalReads", "renderApprovalFeed"];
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
    ...api, state, board, badge, calls, rows, missing,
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
