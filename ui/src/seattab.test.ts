// P17 seat tab (0156-P17-SEAT-TAB-CODE, STAGE 1: tests first).
//
// Owner's two sentences, and nothing else: a Codex seat (daemon label agent === "codex") is not in the shared split;
// it has a seat tab that is the whole terminal area.
//
// Method (same seam as closecallbacks.test.ts / csosidewiring.test.ts): the REAL function text of main.ts is cut out by
// name, transpiled and run against a small fake world. No second copy of any algorithm lives here. Names that are absent
// from main.ts at the base commit make a test fail with "SETUP: ... absent" — that is class N (the thing does not exist yet),
// never a semantic red.
//
// Classes (stated per test in its name):
//   R  = the base code has the function; the test fails on the base commit because of what the function DOES.
//   N  = the thing does not exist at the base commit; the test cannot be a semantic red there.
//   G  = guard: passes on the base commit and must keep passing (it protects what the unit must not break).
//        F2a-d are G tripwires: they read main.ts for ABSENCE of a new route and are green on the base (fix round: relabelled from N).
import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import * as SL from "./seatlayout";
import * as WR from "./wsreconcile";
import * as PT from "./panetitle";
import * as RA from "./roleactivity";
import * as FA from "./folderaccess";
import * as DP from "./deptprogress";
import * as DL from "./deptlabel";
import * as TR from "./transfer";
import { missingKnownWorkspaces } from "./wsreconcile";

declare const Bun: { Transpiler: new (o: { loader: "ts" }) => { transformSync(s: string): string } };
// eslint-disable-next-line @typescript-eslint/no-explicit-any
type Any = any;

const SRC = readFileSync(new URL("./main.ts", import.meta.url), "utf-8");
const TS = new Bun.Transpiler({ loader: "ts" });
const X = "/fixture/dept-x/cys.sock";
const Y = "/fixture/dept-y/cys.sock";

// ---------------------------------------------------------------- cutting real code out of main.ts
function fnText(name: string): string {
  const m = new RegExp(`^(?:async )?function ${name}\\(`, "m").exec(SRC);
  if (!m) throw new Error(`SETUP: production function ${name} is absent; not a semantic red`);
  const end = SRC.indexOf("\n}\n", m.index);
  if (end < 0) throw new Error(`SETUP: function end missing for ${name}`);
  return SRC.slice(m.index, end + 2);
}
function declaration(name: string): string {
  const m = new RegExp(`^(?:const|let) ${name}\\b`, "m").exec(SRC);
  if (!m) throw new Error(`SETUP: production declaration ${name} absent`);
  const end = SRC.indexOf(";\n", m.index);
  if (end < 0) throw new Error(`SETUP: declaration end missing for ${name}`);
  return SRC.slice(m.index, end + 1);
}

/** The unit's own helper functions. At the base commit none exists, so every harness is unchanged there; once a helper exists
 *  in main.ts it is cut out with the rest (a helper is real code under test, never a stub). Added in the second tests-only commit. */
const SEAT_HELPERS = ["seatTabsOf", "isCodexRow", "placeCodexSeat", "extractCodexToSeatTabs", "pruneEmptySeatTabs", "dropOrphanSeatTabs",
  "shellHome", "takeSeatTabs", "dropSeatTabs",
  // Owner repair for both close paths and the visible-only render of New/Split.
  "defaultOwnerLost", "restoreDefaultOwner", "showNewShell"];
function hasFn(name: string): boolean {
  return new RegExp(`^(?:async )?function ${name}\\(`, "m").test(SRC);
}

/** A scope in which an unknown name is a loud setup fault, not a silent undefined (product catch blocks swallow errors). */
function build(defs: Record<string, unknown>, fns0: string[], decls: string[] = [], extraReturn = "", extraSrc = "") {
  const fns = [...fns0, ...SEAT_HELPERS.filter((n) => hasFn(n) && !fns0.includes(n))];
  const target: Record<string, unknown> = Object.assign(Object.create(null), defs);
  const missing: string[] = [];
  const scope = new Proxy(target, {
    has: (t, k) => (typeof k !== "string" ? false : k in t ? true : k in globalThis ? false : true),
    get: (t, k) => {
      if (typeof k !== "string") return undefined;
      if (k in t) return t[k];
      missing.push(k);
      throw new Error(`SETUP: missing dependency ${k}`);
    },
    set: (t, k, v) => { t[k as string] = v; return true; },
  });
  const body = TS.transformSync(decls.map(declaration).join("\n") + "\n" + fns.map(fnText).join("\n") + "\n" + extraSrc);
  const names = [...fns, ...decls.map((d) => d)].join(", ");
  const api = new Function("__scope", `with (__scope) {\n${body}\nreturn { ${names}${extraReturn ? ", " + extraReturn : ""} };\n}`)(scope) as Any;
  return { api, target, missing };
}

// ---------------------------------------------------------------- fixtures
const pane = (sid: number, role?: string): Any => (role ? { type: "pane", sid, role } : { type: "pane", sid });
const split = (a: Any, b: Any, dir: "row" | "col" = "row"): Any => ({ type: "split", dir, a, b });
const dept = (id: number, socket: string | undefined, tree: Any, extra: Any = {}): Any => ({ id, name: `dept-${id}`, socket, tree, ...extra });
const seat = (id: number, socket: string | undefined, sid: number, extra: Any = {}): Any =>
  ({ id, name: "reviewer-codex", socket, seat: true, tree: pane(sid, "reviewer-codex"), ...extra });
const sidsOf = (t: Any, out: number[] = []): number[] => {
  if (!t) return out;
  if (t.type === "pane") { if (t.sid > 0) out.push(t.sid); } else { sidsOf(t.a, out); sidsOf(t.b, out); }
  return out;
};
const key = (sid: number, socket?: string) => `${socket ?? ""}#${sid}`;
function deferred<T>() {
  let resolve!: (v: T) => void;
  const promise = new Promise<T>((r) => { resolve = r; });
  return { promise, resolve };
}

class FakeEl {
  tag: string; className = ""; textContent = ""; title = ""; innerHTML = "";
  dataset: Record<string, string> = {}; style: Record<string, string> = {};
  children: FakeEl[] = []; attrs: Record<string, string> = {}; isConnected = true; removed = false;
  listeners = new Map<string, ((e: Any) => unknown)[]>();
  classList = { add: (_c: string) => {}, remove: (_c: string) => {}, toggle: (_c: string, _on?: boolean) => {} };
  constructor(tag: string) { this.tag = tag; }
  append(...c: FakeEl[]) { this.children.push(...c); }
  prepend(...c: FakeEl[]) { this.children.unshift(...c); }
  appendChild(c: FakeEl) { this.children.push(c); return c; }
  setAttribute(k: string, v: string) { this.attrs[k] = v; }
  removeAttribute(k: string) { delete this.attrs[k]; }
  remove() { this.removed = true; }
  addEventListener(t: string, fn: (e: Any) => unknown) { this.listeners.set(t, [...(this.listeners.get(t) ?? []), fn]); }
  async fire(t: string, e: Any = {}) { for (const fn of this.listeners.get(t) ?? []) await fn(e); }
  find(cls: string): FakeEl | undefined { return this.children.find((c) => c.className === cls); }
}

// ================================================================ harness 1: the 3-second tick and render()
interface Row { surface_id: number; title: string; role: string | null; agent?: string | null; exited: boolean; live_cwd: string | null }
const row = (surface_id: number, role: string | null, agent: string | null = null, extra: Partial<Row> = {}): Row =>
  ({ surface_id, title: `s${surface_id}`, role, agent, exited: false, live_cwd: "/fixture", ...extra });

function tickHarness(workspaces: Any[], activeWs: number, rowsBySock: Record<string, Row[]>,
  extra: { defs?: Record<string, unknown>; fns?: string[]; decls?: string[] } = {}) {
  const root = {
    children: [] as Any[],
    clears: 0, // every full render() clears the host: this counts them
    set innerHTML(_v: string) { this.children = []; this.clears++; },
    appendChild(c: Any) { this.children.push(c); },
  };
  const panes = new Map<string, Any>();
  const calls: { command: string; args: Any }[] = [];
  const mkRuntime = (sid: number, sk?: string) => {
    const rt = { sid, socket: sk, el: new FakeEl("div"), usageEl: {}, titleEl: { isContentEditable: false, textContent: "", title: "", dataset: {} },
      observer: { disconnect() {} }, unlisten: [], term: { dispose() {}, focus() {} } };
    panes.set(key(sid, sk), rt);
    return rt;
  };
  for (const w of workspaces) for (const s of sidsOf(w.tree)) mkRuntime(s, w.socket);
  const defs: Record<string, unknown> = {
    ...SL, ...WR, ...PT, ...RA, ...FA, ...DP,
    workspaces, activeWs, wsCounter: 100, focusedSid: null, started: true, refreshing: false, ghostStrike: new Map(),
    cwdBlockedSeen: new Set<string>(), panes, nodeSig: new Map(), seatAccts: new Map(), UNTITLED: "non title", T_LIST: 8000,
    ROLE_SLOT_GRACE: 240_000, root,
    pumpRoleActivity: () => {}, rpcT: (p: Promise<unknown>) => p,
    invoke: async (command: string, args: Any) => { calls.push({ command, args }); return null; },
    listTransport: { settledFor: async () => undefined, take: (sk?: string) => ({ value: { surfaces: rowsBySock[sk ?? ""] ?? [] } }) },
    makePane: async (sid: number, _t: string, sk?: string) => mkRuntime(sid, sk),
    setRoleDot: () => {}, renderUsage: () => {}, refreshSidebarStatus: async () => {},
    setFocus: (sid: number) => { calls.push({ command: "setFocus", args: { sid } }); },
    saveLayout: () => { calls.push({ command: "saveLayout", args: {} }); },
    stickyToast: () => {}, openPrivacySettings: () => {}, checkDeptFormationNotices: () => {}, updateFtRoot: async () => {},
    winWheelNotice: { forget: () => {} },
    // what render() mounts: a marker that names the tab the host belongs to
    renderNode: (tree: Any) => ({ kind: "tree", tree }),
    renderDeptPending: (w: Any) => ({ kind: "pending", id: w.id }),
    renderIdleWorkspace: (w: Any) => ({ kind: "idle", id: w.id }),
    renderWsTabs: () => { calls.push({ command: "renderWsTabs", args: {} }); },
    resyncViewport: () => {}, requestAnimationFrame: () => {}, fitPane: () => {},
    ...(extra.defs ?? {}),
  };
  const fns = ["refreshPaneTitles", "render", "removeDeadPane", "holdRolePane", "detachPane", "reanchorAuto", "forgetDaemonEpoch",
    "pruneHoleUntil", "destroyPaneRuntime", "collectSids", "replaceNode", ...(extra.fns ?? [])];
  const { api, target, missing } = build(defs, fns, ["paneKey", "holeUntil", "holeShownFor", "current", ...(extra.decls ?? [])]);
  return {
    api, target, missing, calls, root, panes,
    ws: () => target.workspaces as Any[],
    active: () => (target.workspaces as Any[])[target.activeWs as number],
    /** id of the tab whose host render() mounted last (a tree host or an idle/pending panel) */
    mounted: (): number | null => {
      const c = root.children[0];
      if (!c) return null;
      if (c.kind === "tree") return (target.workspaces as Any[]).find((w) => w.tree === c.tree)?.id ?? -1;
      return c.id;
    },
    mountedKind: (): string | null => root.children[0]?.kind ?? null,
    noSetupFaults() { expect(missing).toEqual([]); },
  };
}

// ================================================================ harness 2: chips (buildTab), close, group delete, save
function chipHarness(workspaces: Any[], activeWs = 0, groups: Any[] = [], realFns: string[] = [], more: Record<string, unknown> = {}) {
  const calls: { command: string; args: Any }[] = [];
  const toasts: string[] = [];
  const menus: { label: string }[][] = [];
  const storage = new Map<string, string>();
  const runtimes = new Map<string, Any>();
  const mkRuntime = (sid: number, sk?: string) => {
    const rt = { sid, socket: sk, el: new FakeEl("div"), observer: { disconnect() {} }, unlisten: [], term: { dispose() {} }, titleEl: { textContent: "" } };
    runtimes.set(key(sid, sk), rt);
    return rt;
  };
  for (const w of workspaces) for (const s of sidsOf(w.tree)) mkRuntime(s, w.socket);
  let scripted: (c: string, a: Any) => Any = () => undefined;
  const defs: Record<string, unknown> = {
    ...DL, ...more,
    workspaces, activeWs, groups, groupCounter: 1, wsCounter: 100, layoutLoaded: true, focusedSid: null, panes: runtimes,
    nodeSig: new Map(), seatAccts: new Map(), UNTITLED: "non title", T_REG: 8000, T_STOP: 8000, pendingApprovals: 0,
    rotatingDaemon: false, purgingDept: false, ccOpen: false, ccTab: "feed",
    requestApprovalRefresh: (includeBoard: boolean, supersede: boolean) => {
      calls.push({ command: "requestApprovalRefresh", args: { includeBoard, supersede } });
      return { done: Promise.resolve() };
    },
    WS_COLORS: ["#000"], SIG_STALE_MS_UI: 1000, wsAcctIdxForRender: null, winWheelNotice: { forget: () => {} },
    document: { createElement: (t: string) => new FakeEl(t), getElementById: () => null },
    localStorage: { getItem: (k: string) => storage.get(k) ?? null, setItem: (k: string, v: string) => { storage.set(k, v); }, removeItem: (k: string) => { storage.delete(k); } },
    deptPlaceholderLabel: (w: Any) => w.name, alertsQuiet: () => true, buildWsAcctLine: () => null,
    summarizeWsSigsSafe: () => ({ dot: "gray", title: "", worst: 0 }), wsSubBits: () => [],
    startWsDrag: (_e: unknown, id: number) => { calls.push({ command: "startWsDrag", args: { id } }); },
    wsGroupCtxItems: () => [{ label: "그룹 항목" }],
    showCtxMenu: (_x: number, _y: number, items: { label: string }[]) => { menus.push(items); },
    purgeDept: async (w: Any) => { calls.push({ command: "purgeDept", args: { socket: w.socket } }); },
    confirmModal: async () => true, purgeConfirmModal: async () => true, daemonActionBlocked: () => false,
    rpcT: (p: Promise<unknown>) => p,
    toast: (...a: unknown[]) => { toasts.push(a.join(" | ")); },
    stickyToast: () => {}, dismissToast: () => {},
    render: () => { calls.push({ command: "render", args: {} }); },
    renderWsTabs: () => { calls.push({ command: "renderWsTabs", args: {} }); },
    setFocus: (sid: number) => { calls.push({ command: "setFocus", args: { sid } }); },
    liveWsNameLabel: () => null, beginInlineRename: () => {}, restorePaneFocusAfterRename: () => {},
    window: { getSelection: () => null },
    setTimeout: (_fn: () => void, _ms: number) => 1, clearTimeout: () => {},
    addWorkspace: async () => {
      // a stand-in for the real addWorkspace: an ordinary, empty tab becomes the active one (the real one also does that)
      const w = { id: (target.wsCounter as number)++, name: "non title", tree: null };
      (target.workspaces as Any[]).push(w);
      target.activeWs = (target.workspaces as Any[]).length - 1;
      calls.push({ command: "addWorkspace", args: {} });
      return w;
    },
  };
  const target0 = defs;
  defs.invoke = async (command: string, args: Any = {}) => {
    calls.push({ command, args });
    const o = scripted(command, args);
    if (o instanceof Error) throw o;
    if (o !== undefined) return await o;
    switch (command) {
      case "close_surface": case "dept_tombstone_by_socket": case "stop_dept_daemon_by_socket": case "purge_dept_daemon_by_socket": return null;
      case "dept_purge_preview_by_socket": return { name: "dept-x", size_bytes: 1, mtime_secs: 1, is_last: false, exists: true };
      case "list_depts": return { depts: {} };
      default: throw new Error(`SETUP: unscripted invoke ${command}`);
    }
  };
  const fns = ["buildTab", "closePane", "confirmDeleteGroup", "markClosing", "isClosingSid", "detachPane", "destroyPaneRuntime",
    "collectSids", "replaceNode", "normalizeWorkspaces", "normalizeGroups", "saveLayout", ...realFns];
  const decls = ["paneKey", "closingSids", "groupDeleteArm", "LAYOUT_KEY", "csoSideDone", "current", "bareSeat"];
  const { api, target, missing } = build(target0, fns, decls, "armGroup: (id) => { groupDeleteArm = id; }");
  return {
    api, target, missing, calls, toasts, menus, storage, runtimes,
    script: (fn: (c: string, a: Any) => Any) => { scripted = fn; },
    ws: () => target.workspaces as Any[],
    count: (command: string, pred: (a: Any) => boolean = () => true) => calls.filter((c) => c.command === command && pred(c.args)).length,
    chip: (w: Any) => {
      const tab = api.buildTab(w) as FakeEl;
      const titleRow = tab.children[0];
      const close = titleRow.children.find((c) => c.className === "ws-close");
      return { tab, titleRow, close };
    },
    noSetupFaults() { expect(missing).toEqual([]); },
  };
}

// ================================================================ harness 3: actionNew / actionSplit
function actionHarness(workspaces: Any[], activeWs: number, focusedSid: number | null) {
  const calls: { command: string; args: Any }[] = [];
  const gates: Array<ReturnType<typeof deferred<number>>> = [];
  let nextSid = 90;
  let hold = false;
  const defs: Record<string, unknown> = {
    ...SL, workspaces, activeWs, focusedSid, wsCounter: 100,
    daemonActionBlocked: () => false,
    newSurface: async (_cwd: unknown, socket?: string) => {
      calls.push({ command: "newSurface", args: { socket } });
      const sid = nextSid++;
      if (hold) { const g = deferred<number>(); gates.push(g); return g.promise.then(() => sid); }
      return sid;
    },
    render: () => { calls.push({ command: "render", args: {} }); },
    renderWsTabs: () => { calls.push({ command: "renderWsTabs", args: {} }); },
    saveLayout: () => { calls.push({ command: "saveLayout", args: {} }); },
    closePane: async (sid: number, socket?: string) => { calls.push({ command: "closePane", args: { sid, socket } }); },
    destroyPaneRuntime: (sid: number, socket?: string) => { calls.push({ command: "destroyPaneRuntime", args: { sid, socket } }); },
    setFocus: (sid: number) => { calls.push({ command: "setFocus", args: { sid } }); target.focusedSid = sid; },
  };
  const { api, target, missing } = build(defs, ["actionNew", "actionSplit", "collectSids", "replaceNode"], ["bareSeat", "current"]);
  return {
    api, target, missing, calls, gates,
    holdNewSurface: () => { hold = true; },
    ws: () => target.workspaces as Any[],
    noSetupFaults() { expect(missing).toEqual([]); },
  };
}

// ================================================================ F1 — D major 1: group deletion must not reach a seat's department
describe("F1 group deletion with a seat tab (D major 1)", () => {
  test("F1a [R] a seat tab whose ordinary owner is OUTSIDE the group: zero tombstone/stop/close RPCs for the seat's department, the seat survives", async () => {
    const owner = dept(1, X, split(pane(11, "master"), pane(12, "worker")));
    // the reader's scenario: the seat tab is (wrongly) a member of group 7 — a stale groupId, as D's reviewer injected it
    const seatTab = seat(2, X, 13, { groupId: 7 });
    const other = dept(3, Y, pane(31, "master"), { groupId: 7 });
    const h = chipHarness([owner, seatTab, other], 0, [{ id: 7, name: "G" }]);
    h.api.armGroup(7);
    await h.api.confirmDeleteGroup({ id: 7, name: "G" });
    h.noSetupFaults();
    expect(h.count("dept_tombstone_by_socket", (a) => a.socket === X)).toBe(0);
    expect(h.count("stop_dept_daemon_by_socket", (a) => a.socket === X)).toBe(0);
    expect(h.count("close_surface", (a) => a.socket === X)).toBe(0);
    expect(h.ws().includes(seatTab)).toBe(true);
    expect(sidsOf(seatTab.tree)).toEqual([13]);
    expect(h.runtimes.has(key(13, X))).toBe(true);
    expect(h.ws().includes(owner)).toBe(true);
    // the group's genuine ordinary member is still deleted (the wall is not a switch-off)
    expect(h.count("dept_tombstone_by_socket", (a) => a.socket === Y)).toBe(1);
  });

  test("F1b [R] deleting a department by its group takes its seat tab down with it and still stops the daemon (stillUsed counts ordinary tabs only)", async () => {
    const owner = dept(1, X, split(pane(11, "master"), pane(12, "worker")), { groupId: 7 });
    const seatTab = seat(2, X, 13);
    const keep = dept(3, Y, pane(31, "master"));
    const h = chipHarness([owner, seatTab, keep], 0, [{ id: 7, name: "G" }]);
    h.api.armGroup(7);
    await h.api.confirmDeleteGroup({ id: 7, name: "G" });
    h.noSetupFaults();
    expect(h.count("dept_tombstone_by_socket", (a) => a.socket === X)).toBe(1);
    expect(h.count("stop_dept_daemon_by_socket", (a) => a.socket === X)).toBe(1);
    expect(h.count("close_surface", (a) => a.socket === X && a.surfaceId === 13)).toBe(1);
    expect(h.ws().some((w) => w.socket === X)).toBe(false);
    expect(h.runtimes.has(key(13, X))).toBe(false); // no terminal is left behind without a tab
    expect(h.ws().includes(keep)).toBe(true);
    expect(h.count("stop_dept_daemon_by_socket", (a) => a.socket === Y)).toBe(0);
  });

  test("F1b2 [R] closing the department chip takes its seat tab with it and still stops the daemon", async () => {
    const owner = dept(1, X, split(pane(11, "master"), pane(12, "worker")));
    const seatTab = seat(2, X, 13);
    const keep = dept(3, Y, pane(31, "master"));
    const h = chipHarness([owner, seatTab, keep], 0);
    const { close } = h.chip(owner);
    expect(close).not.toBeUndefined();
    await close!.fire("click");
    h.noSetupFaults();
    expect(h.count("dept_tombstone_by_socket", (a) => a.socket === X)).toBe(1);
    expect(h.count("stop_dept_daemon_by_socket", (a) => a.socket === X)).toBe(1);
    expect(h.count("close_surface", (a) => a.socket === X && a.surfaceId === 13)).toBe(1);
    expect(h.ws().some((w) => w.socket === X)).toBe(false);
  });

  test("F1c1 [R] a seat chip has no close control (its click handler is the department tombstone + stop + close chain)", () => {
    const h = chipHarness([dept(1, X, pane(11, "master")), seat(2, X, 13)], 0);
    const { close } = h.chip(h.ws()[1]);
    h.noSetupFaults();
    expect(close).toBeUndefined();
  });

  test("F1c2 [R] a seat chip's right-click menu offers rename only: no purge of the department", async () => {
    const h = chipHarness([dept(1, X, pane(11, "master")), seat(2, X, 13)], 0);
    const { tab } = h.chip(h.ws()[1]);
    await tab.fire("contextmenu", { preventDefault() {}, clientX: 1, clientY: 2 });
    h.noSetupFaults();
    expect(h.menus.length).toBe(1);
    expect(h.menus[0].map((i) => i.label)).toEqual(["이름 변경"]);
  });

  test("F1c3 [G] an ordinary department chip keeps its close control and its purge entry", async () => {
    const h = chipHarness([dept(1, X, pane(11, "master")), seat(2, X, 13)], 0);
    const { tab, close } = h.chip(h.ws()[0]);
    await tab.fire("contextmenu", { preventDefault() {}, clientX: 1, clientY: 2 });
    h.noSetupFaults();
    expect(close).not.toBeUndefined();
    expect(h.menus[0].map((i) => i.label)).toContain("완전 삭제(부활 차단)");
  });
});

// ================================================================ F2 — D major 2: no End-seat control; absence is asserted (class N)
describe("F2 no End-seat control (D major 2, closed by absence)", () => {
  const code = SRC.split("\n").filter((l) => !/^\s*\/\//.test(l)).join("\n");
  test("F2a [G tripwire] main.ts has no End-seat control: no endSeat function, no End-seat label, no end-seat close option", () => {
    expect(/endSeat\s*\(/.test(code)).toBe(false);
    expect(/End[ -]seat/i.test(code)).toBe(false);
    expect(/via\s*:\s*["']end-seat["']/.test(code)).toBe(false);
  });
  const enclosing = (idx: number): string => {
    const re = /^(?:async )?function (\w+)\(/gm;
    let name = "(top level)", m: RegExpExecArray | null;
    while ((m = re.exec(code)) && m.index < idx) name = m[1];
    return name;
  };
  const callers = (needle: RegExp): string[] => {
    const out = new Set<string>();
    for (const m of code.matchAll(needle)) out.add(enclosing(m.index!));
    return [...out].sort();
  };
  test("F2b [G tripwire] one daemon call closes a surface (inside closePane) and closePane is called only from the base's pane-level and department-root functions", () => {
    expect((code.match(/invoke\(\s*["']close_surface["']/g) ?? []).length).toBe(1);
    expect(callers(/invoke\(\s*["']close_surface["']/g)).toEqual(["closePane"]);
    expect(callers(/\bclosePane\(/g).filter((n) => n !== "closePane")).toEqual(
      ["actionClose", "awaitHandoffAck", "buildTab", "confirmDeleteGroup", "makePane", "transferCrossDept"]);
  });
  test("F2d [G tripwire] the department-ending commands (tombstone, daemon stop, purge) are invoked only from the base's department-root functions: a seat tab adds no root", () => {
    expect(callers(/invoke\(\s*["']dept_tombstone_by_socket["']/g)).toEqual(["buildTab", "confirmDeleteGroup"]);
    expect(callers(/invoke\(\s*["']stop_dept_daemon_by_socket["']/g)).toEqual(["addDeptWorkspace", "buildTab", "confirmDeleteGroup", "start"]);
    expect(callers(/invoke\(\s*["']purge_dept_daemon_by_socket["']/g)).toEqual(["purgeDept"]);
  });
  test("F2c [G tripwire] every confirmation that leads to a close reads the sids AFTER the confirmation, from the live tree (nothing captured before an agent re-registration)", () => {
    const tabClose = SRC.slice(SRC.indexOf("close.addEventListener(\"click\""), SRC.indexOf("return tab;", SRC.indexOf("close.addEventListener(\"click\"")));
    expect(tabClose.indexOf("await confirmModal(")).toBeGreaterThan(0);
    expect(tabClose.indexOf("collectSids(ws.tree)")).toBeGreaterThan(tabClose.indexOf("await confirmModal("));
    const group = fnText("confirmDeleteGroup");
    expect(group.indexOf("collectSids(ws.tree)")).toBeGreaterThan(group.indexOf("groupDeleteArm = null"));
  });
});

// ================================================================ F3 — DM major 1: the emptied selected seat tab and what is mounted
describe("F3 an emptied selected seat tab leaves, and the mounted host follows (DM major 1)", () => {
  const D = () => dept(1, X, split(pane(11, "master"), pane(12, "worker")));
  const holeSeat = () => ({ id: 2, name: "reviewer-codex", socket: X, seat: true, tree: pane(-1, "reviewer-codex") });
  const rows = (): Record<string, Row[]> => ({ [X]: [row(11, "master", "claude"), row(12, "worker", "claude")] });

  const expiry = async () => {
    const d = D(), sTab = holeSeat();
    const h = tickHarness([d, sTab], 1, rows());
    h.api.holeUntil.set(key(-1, X), Date.now() - 1000); // the hole's deadline is over
    await h.api.refreshPaneTitles(); // the real tick: list, hole hygiene, render
    h.noSetupFaults();
    return { d, sTab, h };
  };
  test("F3a1 [R] the hole of the SELECTED seat tab expires in the tick: the emptied seat tab is gone from the list", async () => {
    const { sTab, h } = await expiry();
    expect(h.ws().includes(sTab)).toBe(false);
  });
  test("F3a2 [R] ... and the active tab is the department tab", async () => {
    const { d, h } = await expiry();
    expect(h.active()).toBe(d);
  });
  test("F3a3 [R] ... and the mounted terminal host is that tab's (selection and mount agree after the event)", async () => {
    const { d, h } = await expiry();
    expect(h.mountedKind()).toBe("tree");
    expect(h.mounted()).toBe(d.id);
  });

  test("F3b [R] the selected seat tab's only pane exits (deliberate close, no hole kept): same end state, through removeDeadPane", () => {
    const d = D(), s = seat(2, X, 13);
    const h = tickHarness([d, s], 1, rows());
    h.api.removeDeadPane(13, X, false);
    h.noSetupFaults();
    expect(h.ws().includes(s)).toBe(false);
    expect(h.active()).toBe(d);
    expect(h.mounted()).toBe(d.id);
  });

  test("F3c [G] a hole that has NOT expired keeps the seat tab selected and mounted", async () => {
    const d = D(), s = holeSeat();
    const h = tickHarness([d, s], 1, rows());
    h.api.holeUntil.set(key(-1, X), Date.now() + 60_000);
    await h.api.refreshPaneTitles();
    h.api.render(); // the tick draws only on a change: mount explicitly, then read what is mounted
    h.noSetupFaults();
    expect(h.ws().includes(s)).toBe(true);
    expect(h.active()).toBe(s);
    expect(h.mountedKind()).toBe("tree");
    expect(h.mounted()).toBe(s.id); // fix round (carry): the name says "mounted", so the mounted host is asserted
  });

  test("F3d [G] a seat tab with a live pane is never removed by the tick or render", async () => {
    const d = D(), s = seat(2, X, 13);
    const h = tickHarness([d, s], 1, { [X]: [row(11, "master", "claude"), row(12, "worker", "claude"), row(13, "reviewer-codex", "codex")] });
    await h.api.refreshPaneTitles();
    h.api.render();
    h.noSetupFaults();
    expect(h.ws().includes(s)).toBe(true);
    expect(h.active()).toBe(s);
    expect(h.mounted()).toBe(s.id);
  });

  test("F3f [G] the tab-bar-only path (renderWsTabs) never removes a tab and never moves the selection (R1: removal happens before the render decision, not after it)", () => {
    const d = D(), s = holeSeat();
    const bar = new FakeEl("div");
    const defs: Record<string, unknown> = {
      workspaces: [d, s], activeWs: 1, groups: [], wsAcctIdxForRender: null, wsAcctIndex: () => null,
      document: { getElementById: () => bar, activeElement: null, hasFocus: () => true },
      renameBlocksRebuild: () => false, buildGroupSection: () => new FakeEl("div"), buildTab: () => new FakeEl("div"),
    };
    const { api, target, missing } = build(defs, ["renderWsTabs"]);
    api.renderWsTabs();
    expect(missing).toEqual([]);
    expect((target.workspaces as Any[]).length).toBe(2);
    expect(target.activeWs).toBe(1);
  });

  test("F3e [G] an ordinary tab that lost its only pane stays (only SEAT tabs remove themselves)", () => {
    const d = D(), s = seat(2, X, 13), o = dept(3, undefined, pane(21));
    const h = tickHarness([d, s, o], 2, { [X]: rows()[X], "": [] });
    h.api.removeDeadPane(21, undefined, false);
    h.noSetupFaults();
    expect(h.ws().includes(o)).toBe(true);
  });
});

// ================================================================ F4 — DM major 2: the default daemon's last ordinary tab, beside a seat tab
describe("F4 default daemon: last ordinary tab closed beside a live Codex seat tab (DM major 2)", () => {
  const scenario = () => {
    const ord = { id: 1, name: "hq", socket: undefined, tree: pane(21) };
    const st = { id: 2, name: "reviewer-codex", socket: undefined, seat: true, tree: pane(22, "reviewer-codex") };
    return { ord, st };
  };
  test("F4a [R] close the last ordinary tab beside the seat tab, save, reload: the seat tab keeps id, name, order and flag, and an ordinary tab exists", async () => {
    const { ord, st } = scenario();
    const h = chipHarness([ord, st], 0);
    const { close } = h.chip(ord);
    await close!.fire("click");
    expect(h.count("dept_tombstone_by_socket")).toBe(0);
    expect(h.count("stop_dept_daemon_by_socket")).toBe(0);
    expect(h.count("close_surface", (a) => a.surfaceId === 22)).toBe(0);
    expect(h.ws().includes(st)).toBe(true);
    expect(h.ws().some((w) => !w.seat)).toBe(true); // the baseline adds a tab only when the whole list is empty
    const liveOrder = h.ws().map((w) => w.id);
    h.api.saveLayout();
    const reloaded = h.api.normalizeWorkspaces(JSON.parse([...h.storage.values()][0]).workspaces) as Any[];
    h.noSetupFaults();
    expect(reloaded.map((w) => w.id)).toEqual(liveOrder);
    const s2 = reloaded.find((w) => w.id === 2);
    expect(s2.name).toBe("reviewer-codex");
    expect(s2.seat).toBe(true);
    expect(reloaded.some((w) => !w.seat)).toBe(true);
  });

  test("F4c [G] an orphan seat tab (no ordinary tab of its socket) is NOT demoted by the normalizer: it keeps id, name, seat flag", () => {
    const { st } = scenario();
    const h = chipHarness([st], 0);
    const out = h.api.normalizeWorkspaces([st]) as Any[];
    h.noSetupFaults();
    expect(out.length).toBe(1);
    expect(out[0].id).toBe(2);
    expect(out[0].seat).toBe(true);
    expect(out[0].name).toBe("reviewer-codex");
  });

  test("F4c2 [G] the same for a seat tab of a department socket whose department tab is gone: not demoted, flag and id kept", () => {
    const st = { id: 5, name: "reviewer-codex", socket: X, seat: true, tree: pane(22, "reviewer-codex") };
    const h = chipHarness([st], 0);
    const out = h.api.normalizeWorkspaces([st]) as Any[];
    h.noSetupFaults();
    expect(out.length).toBe(1);
    expect(out[0].seat).toBe(true);
    expect(out[0].id).toBe(5);
  });

  test("F4d [R] the startup presence check counts ORDINARY tabs only: a seat tab alone does not satisfy the default daemon", () => {
    const { st } = scenario();
    const missing = missingKnownWorkspaces([st as Any], [], new Set(), () => null);
    expect(missing).toEqual([{}]); // the head tab (socket undefined) is missing and must be created
  });

  test("F4e [R] the same for a department: a seat tab alone does not satisfy a registered department", () => {
    const st = { id: 2, name: "reviewer-codex", socket: X, seat: true, tree: pane(22) };
    const hq = { id: 1, name: "hq", socket: undefined, tree: null };
    const missing = missingKnownWorkspaces([hq as Any, st as Any], [{ socket: X, label: "dept-x" }], new Set(), () => "dept-x");
    expect(missing.map((m) => m.socket)).toEqual([X]);
  });
});

// ================================================================ P — the unit itself (positive tests)
describe("P the unit: a Codex seat is not in the split; it has its own seat tab", () => {
  const dTree = () => split(pane(11, "master"), split(pane(12, "worker"), pane(14, "reviewer-gemini")));

  test("P1 [R] a new labelled Codex row lands in its own seat tab, the department split is not touched, the selection stays", async () => {
    const d = dept(1, X, dTree());
    const h = tickHarness([d], 0, { [X]: [row(11, "master", "claude"), row(12, "worker", "claude"), row(14, "reviewer-gemini", "gemini"), row(13, "reviewer-codex", "codex")] });
    await h.api.refreshPaneTitles();
    h.noSetupFaults();
    expect(sidsOf(d.tree).sort((a, b) => a - b)).toEqual([11, 12, 14]); // the split holds exactly the seats it held
    const st = h.ws().find((w) => w !== d);
    expect(st).not.toBeUndefined();
    expect(st.seat).toBe(true);
    expect(st.socket).toBe(X);
    expect(sidsOf(st.tree)).toEqual([13]);
    expect(st.groupId).toBeUndefined();
    expect(h.active()).toBe(d);
  });

  test("P2 [R, carried from D r3 major 3; head may strike] a labelled Codex row WITHOUT a role also gets a seat tab (the rule is the label, not the role)", async () => {
    const d = dept(1, X, dTree());
    const h = tickHarness([d], 0, { [X]: [row(11, "master", "claude"), row(12, "worker", "claude"), row(14, "reviewer-gemini", "gemini"), row(15, null, "codex")] });
    await h.api.refreshPaneTitles();
    h.noSetupFaults();
    const st = h.ws().find((w) => w !== d);
    expect(st).not.toBeUndefined();
    expect(st.seat).toBe(true);
    expect(sidsOf(st.tree)).toEqual([15]);
    expect(sidsOf(d.tree).includes(15)).toBe(false);
  });

  test("P3 [G] a row that is not exactly agent === codex stays where the base puts it (no seat tab)", async () => {
    for (const agent of ["claude", "gemini", "Codex", "codex-cli", null]) {
      const d = dept(1, X, dTree());
      const h = tickHarness([d], 0, { [X]: [row(11, "master", "claude"), row(12, "worker", "claude"), row(14, "reviewer-gemini", "gemini"), row(16, "worker", agent as string | null)] });
      await h.api.refreshPaneTitles();
      h.noSetupFaults();
      expect(h.ws().length).toBe(1);
      expect(sidsOf(d.tree).includes(16)).toBe(true);
    }
  });

  test("P4 [R] a second pane never enters a seat tab: a new worker goes to the department tab even when the seat tab comes first and the department has no master", async () => {
    const s = seat(2, X, 13);
    const d = dept(1, X, split(pane(12, "worker"), pane(14, "reviewer-gemini")));
    const h = tickHarness([s, d], 0, { [X]: [row(13, "reviewer-codex", "codex"), row(12, "worker", "claude"), row(14, "reviewer-gemini", "gemini"), row(17, "worker", "claude")] });
    await h.api.refreshPaneTitles();
    h.noSetupFaults();
    expect(sidsOf(s.tree)).toEqual([13]);
    expect(sidsOf(d.tree).includes(17)).toBe(true);
  });

  test("P5 [R] save/load keeps a seat tab beside its department tab (one-per-socket applies to ordinary tabs only)", () => {
    const d = dept(1, X, dTree());
    const s = seat(2, X, 13);
    const h = chipHarness([d, s], 0);
    const out = h.api.normalizeWorkspaces([d, s]) as Any[];
    h.noSetupFaults();
    expect(out.map((w) => w.id)).toEqual([1, 2]);
    expect(out[1].seat).toBe(true);
  });

  test("P6 [R] New with a seat tab selected puts the new shell in the department tab and selects it; the seat tab keeps exactly its one pane", async () => {
    const d = dept(1, X, pane(11, "master"));
    const s = seat(2, X, 13);
    const h = actionHarness([d, s], 1, 13);
    await h.api.actionNew();
    h.noSetupFaults();
    expect(h.calls.find((c) => c.command === "newSurface")!.args.socket).toBe(X);
    expect(sidsOf(s.tree)).toEqual([13]);
    expect(sidsOf(d.tree).includes(90)).toBe(true);
    expect(h.ws()[h.target.activeWs as number]).toBe(d);
  });

  test("P7 [R] Split with a seat pane focused does the same: no second pane in the seat tab", async () => {
    const d = dept(1, X, pane(11, "master"));
    const s = seat(2, X, 13);
    const h = actionHarness([d, s], 1, 13);
    await h.api.actionSplit("row");
    h.noSetupFaults();
    expect(sidsOf(s.tree)).toEqual([13]);
    expect(sidsOf(d.tree).includes(90)).toBe(true);
  });

  test("P8 [R] placement is bound to the INITIATING socket: a selection change during the await cannot move the new pane to another daemon's tab", async () => {
    const a = dept(1, X, pane(11, "master"));
    const b = dept(2, Y, pane(31, "master"));
    const h = actionHarness([a, b], 0, 11);
    h.holdNewSurface();
    const pending = h.api.actionNew();
    await Promise.resolve();
    h.target.activeWs = 1; // the owner clicks the other department while the surface is being created
    h.gates[0].resolve(90);
    await pending;
    h.noSetupFaults();
    expect(h.calls.find((c) => c.command === "newSurface")!.args.socket).toBe(X);
    expect(sidsOf(a.tree).includes(90)).toBe(true);
    expect(sidsOf(b.tree)).toEqual([31]);
  });
});

// ================================================================ ADDENDUM 1 (second tests-only commit)
// harness 4: the pure tree edits on the workspace list (startup move, orphan sweep). Every runtime function is a counted stub:
// a call to one of them is a failure of the "no runtime function is called" rule, not a silent success.
function listHarness(workspaces: Any[], activeWs: number, need: string[]) {
  const calls: { command: string; args: Any }[] = [];
  const rec = (command: string) => (...a: unknown[]) => { calls.push({ command, args: a }); };
  const defs: Record<string, unknown> = {
    ...SL, workspaces, activeWs, wsCounter: 100, focusedSid: null, holeUntil: new Map<string, number>(),
    makePane: rec("makePane"), destroyPaneRuntime: rec("destroyPaneRuntime"), detachPane: rec("detachPane"), closePane: rec("closePane"),
    invoke: rec("invoke"), setFocus: rec("setFocus"), render: rec("render"), saveLayout: rec("saveLayout"),
  };
  const { api, target, missing } = build(defs, ["collectSids", "replaceNode", ...need], ["paneKey", "current"]);
  return { api, target, missing, calls, ws: () => target.workspaces as Any[], active: () => (target.workspaces as Any[])[target.activeWs as number] };
}

describe("S startup move of a Codex seat that already sits in a saved split (head ADDENDUM 1, answer 2)", () => {
  const savedDept = () => dept(1, X, split(pane(11, "master"), split(pane(12, "worker"), pane(13, "reviewer-codex"))));
  const liveRows = (agent13: string | null = "codex", extra: Partial<Row> = {}) =>
    new Map<string | undefined, Row[]>([[X, [row(11, "master", "claude"), row(12, "worker", "claude"), row(13, "reviewer-codex", agent13, extra)]]]);

  test("S1a [N] a saved split holding a live agent === 'codex' sid: after the start pass the sid is in a seat tab and the split keeps its other seats", () => {
    const d = savedDept();
    const h = listHarness([d], 0, ["extractCodexToSeatTabs"]);
    const moved = h.api.extractCodexToSeatTabs(liveRows());
    expect(h.missing).toEqual([]);
    expect(moved).toBe(1);
    expect(h.ws().length).toBe(2);
    expect(h.ws()[0]).toBe(d);
    const st = h.ws()[1];
    expect(st.seat).toBe(true);
    expect(st.socket).toBe(X);
    expect(st.groupId).toBeUndefined();
    expect(sidsOf(st.tree)).toEqual([13]);
    expect(sidsOf(d.tree).sort((a, b) => a - b)).toEqual([11, 12]);
  });

  test("S1b [N] ... no runtime function is called (makePane / destroy / detach / close counted 0), no invoke is sent, the selection is unchanged", () => {
    const d = savedDept(), other = dept(2, Y, pane(31, "master"));
    const h = listHarness([d, other], 1, ["extractCodexToSeatTabs"]); // the owner had the OTHER department selected
    h.api.extractCodexToSeatTabs(liveRows());
    expect(h.missing).toEqual([]);
    expect(h.calls).toEqual([]); // not one runtime function, not one invoke, not one render or focus change
    expect(h.active()).toBe(other); // the new tab went in between; the selection followed the tab, not the index
    expect(h.ws().map((w) => w.id)).toEqual([1, 100, 2]); // right after the department tab block
  });

  test("S2 [N] a second run changes nothing (the sid already sits in a seat tab)", () => {
    const d = savedDept();
    const h = listHarness([d], 0, ["extractCodexToSeatTabs"]);
    h.api.extractCodexToSeatTabs(liveRows());
    const after = JSON.stringify(h.ws());
    const again = h.api.extractCodexToSeatTabs(liveRows());
    expect(h.missing).toEqual([]);
    expect(again).toBe(0);
    expect(JSON.stringify(h.ws())).toBe(after);
    expect(h.calls).toEqual([]);
  });

  test("S3a [N] a sid that is not exactly agent === 'codex' (claude, gemini, 'Codex', 'codex-cli', none) is not moved", () => {
    for (const agent of ["claude", "gemini", "Codex", "codex-cli", null]) {
      const d = savedDept();
      const before = JSON.stringify([d]);
      const h = listHarness([d], 0, ["extractCodexToSeatTabs"]);
      const moved = h.api.extractCodexToSeatTabs(liveRows(agent));
      expect(h.missing).toEqual([]);
      expect(moved).toBe(0);
      expect(JSON.stringify(h.ws())).toBe(before);
    }
  });

  test("S3b [N] an exited Codex row is not moved", () => {
    const d = savedDept();
    const before = JSON.stringify([d]);
    const h = listHarness([d], 0, ["extractCodexToSeatTabs"]);
    const moved = h.api.extractCodexToSeatTabs(liveRows("codex", { exited: true }));
    expect(h.missing).toEqual([]);
    expect(moved).toBe(0);
    expect(JSON.stringify(h.ws())).toBe(before);
  });

  test("S3c [N] a Codex row of ANOTHER socket never moves a pane of this department's split (pane keys are socket-bound)", () => {
    const d = savedDept();
    const before = JSON.stringify([d]);
    const h = listHarness([d], 0, ["extractCodexToSeatTabs"]);
    const moved = h.api.extractCodexToSeatTabs(new Map<string | undefined, Row[]>([[Y, [row(13, "reviewer-codex", "codex")]]]));
    expect(h.missing).toEqual([]);
    expect(moved).toBe(0);
    expect(JSON.stringify(h.ws())).toBe(before);
  });
});

describe("W start() wiring of the unit (source pins: start() is one 800-line function and cannot be cut out)", () => {
  const startText = SRC.slice(SRC.indexOf("async function start() {"), SRC.indexOf("async function pullUpdateAttemptReport"));
  test("W1 [N] the startup move runs after the merge loop and before the layout pass and the first render", () => {
    const merge = startText.indexOf("for (const sk of sockets) {\n    const lb = liveBySock.get(sk);");
    const call = startText.indexOf("extractCodexToSeatTabs(");
    const cso = startText.indexOf("let csoSideLeft");
    const render = startText.indexOf("  render();\n  const first = collectSids(current().tree)[0];");
    expect(merge).toBeGreaterThan(0);
    expect(call).toBeGreaterThan(merge);
    expect(call).toBeLessThan(cso);
    expect(cso).toBeLessThan(render);
  });
  test("W2 [N] the merge loop adopts only into ordinary tabs (a seat tab never receives an adopted row)", () => {
    expect(/const cands = [^;\n]*\.filter\(\(w\) => !w\.seat\)[^;\n]*;/.test(startText)).toBe(true);
  });
  test("W3 [N] the empty-tab fill and the fallback shell skip a seat tab (a hole-only seat tab never gets a plain shell)", () => {
    expect(startText.includes("if (ws.seat || collectSids(ws.tree).length")).toBe(true);
    expect(startText.includes("if (!current().seat && !collectSids(current().tree).length)")).toBe(true);
  });
  test("W4 [N] the daemon-ensure loop walks ordinary department tabs only (a seat tab never starts a second launch of its socket)", () => {
    expect(startText.includes("const deptWsList = workspaces.filter((w) => w.socket && !w.seat);")).toBe(true);
  });
  test("W5 [N] after the ghost department drop, seat tabs left without any ordinary tab of their socket are swept", () => {
    const ghost = startText.indexOf("if (ghosts.size) workspaces = workspaces.filter((w) => !ghosts.has(w.id));");
    const sweep = startText.indexOf("dropOrphanSeatTabs();");
    expect(ghost).toBeGreaterThan(0);
    expect(sweep).toBeGreaterThan(ghost);
  });
});

describe("O seat tabs whose socket has no ordinary tab (item 3 of the addendum)", () => {
  test("O1 [N] the sweep removes a seat tab of a socket with no ordinary tab, keeps every other tab, and keeps the selection on the same tab", () => {
    const hq = { id: 1, name: "hq", socket: undefined, tree: pane(21) };
    const seatDefault = { id: 2, name: "reviewer-codex", socket: undefined, seat: true, tree: pane(22, "reviewer-codex") };
    const d = dept(3, X, pane(11, "master"));
    const seatX = seat(4, X, 13);
    const orphan = seat(5, Y, 41); // department Y has no ordinary tab
    const h = listHarness([hq, seatDefault, d, seatX, orphan], 2, ["dropOrphanSeatTabs"]);
    const n = h.api.dropOrphanSeatTabs();
    expect(h.missing).toEqual([]);
    expect(n).toBe(1);
    expect(h.ws().map((w) => w.id)).toEqual([1, 2, 3, 4]);
    expect(h.active()).toBe(d);
    expect(h.calls.map((c) => c.command)).toEqual(["detachPane"]); // the runtime of the removed tab's pane goes through the one existing helper
    expect(h.calls[0].args).toEqual([41, Y]);
  });
  test("O2 [N] ... and when the selected tab is the orphan, the selection falls to a tab that exists", () => {
    const d = dept(3, X, pane(11, "master"));
    const orphan = seat(5, Y, 41);
    const h = listHarness([d, orphan], 1, ["dropOrphanSeatTabs"]);
    h.api.dropOrphanSeatTabs();
    expect(h.missing).toEqual([]);
    expect(h.ws()).toEqual([d]);
    expect(h.target.activeWs).toBe(0);
  });
  test("O3 [N] the sweep never removes an ordinary tab, even an empty one", () => {
    const d = dept(3, X, null);
    const e = { id: 6, name: "non title", socket: Y, tree: null };
    const h = listHarness([d, e], 0, ["dropOrphanSeatTabs"]);
    const n = h.api.dropOrphanSeatTabs();
    expect(h.missing).toEqual([]);
    expect(n).toBe(0);
    expect(h.ws()).toEqual([d, e]);
  });
});

describe("X cascade and guards added with the second tests-only commit", () => {
  test("X1 [R] purging a department takes its seat tab with it (the base removes the department tab only and leaves the seat tab on a stopped daemon)", async () => {
    const owner = dept(1, X, split(pane(11, "master"), pane(12, "worker")));
    const seatTab = seat(2, X, 13);
    const keep = dept(3, Y, pane(31, "master"));
    const h = chipHarness([owner, seatTab, keep], 0, [], ["purgeDept"]);
    await h.api.purgeDept(owner);
    expect(h.missing).toEqual([]);
    expect(h.count("purge_dept_daemon_by_socket", (a) => a.socket === X)).toBe(1);
    expect(h.ws().some((w) => w.socket === X)).toBe(false);
    expect(h.runtimes.has(key(13, X))).toBe(false);
    expect(h.ws().includes(keep)).toBe(true);
    expect(h.count("close_surface")).toBe(0); // purge itself ends the daemon: no close RPC to a stopped daemon
  });
  test("X2 [G] closing the head tab while a department tab and NO seat tab remain adds nothing (the base adds a tab only for an empty list)", async () => {
    const hq = { id: 1, name: "hq", socket: undefined, tree: pane(21) };
    const d = dept(2, X, pane(11, "master"));
    const h = chipHarness([hq, d], 0);
    const { close } = h.chip(hq);
    await close!.fire("click");
    expect(h.missing).toEqual([]);
    expect(h.count("addWorkspace")).toBe(0);
    expect(h.ws()).toEqual([d]);
  });
  test("X3 [R] a failed stop keeps the department tab AND its seat tab out of 'deleting' afterwards, and no seat tab is removed while the daemon still runs", async () => {
    const owner = dept(1, X, pane(11, "master"));
    const seatTab = seat(2, X, 13);
    const h = chipHarness([owner, seatTab], 0);
    h.script((c) => (c === "stop_dept_daemon_by_socket" ? new Error("stop refused") : undefined));
    const { close } = h.chip(owner);
    await close!.fire("click");
    expect(h.missing).toEqual([]);
    expect(h.count("stop_dept_daemon_by_socket", (a) => a.socket === X)).toBe(1); // the base never tries: the seat tab counts as a user of the daemon
    expect(h.ws().includes(owner)).toBe(true); // the tab stays as the retry handle
    expect(h.ws().includes(seatTab)).toBe(true); // its seat tab is not removed before the daemon is confirmed stopped
    expect(owner.deleting).toBeUndefined();
    expect(seatTab.deleting).toBeUndefined(); // the guard flag the cascade sets is released on every exit
  });
  test("P8b [R] the owner moved to another department during the await: the new shell is in the INITIATING tab, and the owner's selection is not pulled back", async () => {
    const a = dept(1, X, pane(11, "master"));
    const b = dept(2, Y, pane(31, "master"));
    const h = actionHarness([a, b], 0, 11);
    h.holdNewSurface();
    const pending = h.api.actionNew();
    await Promise.resolve();
    h.target.activeWs = 1;
    h.gates[0].resolve(90);
    await pending;
    expect(h.missing).toEqual([]);
    expect(sidsOf(a.tree).includes(90)).toBe(true);
    expect(sidsOf(b.tree)).toEqual([31]);
    expect(h.target.activeWs).toBe(1);
  });
});

describe("X4 drag onto a tab chip (the base's own transfer path) respects the seat tab", () => {
  test("X4 [R] a pane is never transferred INTO a seat tab, and a seat tab's pane never leaves it", async () => {
    const d = dept(1, X, split(pane(11, "master"), pane(12, "worker")));
    const st = seat(2, X, 13);
    const h = chipHarness([d, st], 0, [], ["transferPaneToWs"], { ...TR });
    await h.api.transferPaneToWs(12, 2); // department pane dropped on the seat chip
    expect(h.missing).toEqual([]);
    expect(sidsOf(st.tree)).toEqual([13]);
    expect(sidsOf(d.tree).sort((a, b) => a - b)).toEqual([11, 12]);
    h.target.activeWs = 1; // the seat tab is selected; its pane dropped on the department chip
    await h.api.transferPaneToWs(13, 1);
    expect(sidsOf(st.tree)).toEqual([13]);
    expect(sidsOf(d.tree).sort((a, b) => a - b)).toEqual([11, 12]);
  });
});

// ================================================================ ADDENDUM 3 - the ONE fix round (third tests-only commit)
// Verdict round/_reviews/P17-0156-code-codex.json (27e0b1130b21538d) on 454344d4: three majors, three carries. Each test below drives the
// real function or the real click handler of main.ts; each is red at 454344d4 for the reason in its name unless it is labelled [G].
const btnOf = (host: FakeEl, text: string): FakeEl | undefined => host.children[0].children.find((c) => c.textContent === text);
const SHELL_BTN = "새 셸 열기", CLEAR_BTN = "칸 비우기";

/** the tick harness with the role-slot panel (renderRoleSlot) and the pane-close path it uses; newSurface is a gate the test opens */
function slotWorld(workspaces: Any[], activeWs: number, rows: Record<string, Row[]>) {
  const gates: Array<ReturnType<typeof deferred<number>>> = [];
  const h = tickHarness(workspaces, activeWs, rows, {
    defs: {
      document: { createElement: (t: string) => new FakeEl(t) }, T_NEW: 15000, daemonActionBlocked: () => false, toast: () => {},
      newSurface: async () => { const g = deferred<number>(); gates.push(g); return g.promise; },
    },
    fns: ["renderRoleSlot", "closePane", "markClosing"], decls: ["bareSeat", "closingSids"],
  });
  return { h, gates };
}

describe("M1 the waiting-role panel (renderRoleSlot) on a seat tab (verdict major 1)", () => {
  const waitingSeat = () => ({ id: 2, name: "reviewer-codex", socket: X, seat: true, tree: pane(-1, "reviewer-codex") });
  const deptRows = (): Row[] => [row(11, "master", "claude"), row(12, "worker", "claude")];

  test("M1a [R] a seat tab's waiting panel draws NO 'new shell' button; the 'clear slot' button stays", () => {
    const d = dept(1, X, split(pane(11, "master"), pane(12, "worker"))), st = waitingSeat();
    const { h } = slotWorld([d, st], 1, { [X]: deptRows() });
    const slot = h.api.renderRoleSlot({ sid: -1, role: "reviewer-codex" }) as FakeEl;
    expect(h.missing).toEqual([]);
    expect(btnOf(slot, SHELL_BTN)).toBeUndefined();
    expect(btnOf(slot, CLEAR_BTN)).not.toBeUndefined();
  });

  test("M1b [R] the reviewer's race: click, await pending, the tick binds the relaunched Codex to the hole, the shell resumes: the seat tab ends with exactly ONE pane", async () => {
    const d = dept(1, X, split(pane(11, "master"), pane(12, "worker"))), st = waitingSeat();
    const { h, gates } = slotWorld([d, st], 1, { [X]: [...deptRows(), row(13, "reviewer-codex", "codex")] });
    h.api.holeUntil.set(key(-1, X), Date.now() + 60_000);
    const slot = h.api.renderRoleSlot({ sid: -1, role: "reviewer-codex" }) as FakeEl;
    const shell = btnOf(slot, SHELL_BTN);
    const clicking = shell ? shell.fire("click") : Promise.resolve(); // the real click handler, if the panel offers one
    await Promise.resolve();
    await h.api.refreshPaneTitles(); // the real tick binds the relaunched Codex to the seat tab's hole
    expect(sidsOf(st.tree)).toEqual([13]); // the scenario happened: the hole is the live Codex now
    gates[0]?.resolve(90); // the shell request resumes
    await clicking;
    expect(h.missing).toEqual([]);
    expect(sidsOf(st.tree)).toEqual([13]);
  });

  const holeOrdinary = () => dept(1, X, split(pane(11, "master"), pane(-1, "worker")));
  test("M1c [R] the role-slot click skips a closed destination without automatically closing a shell", async () => {
    const d = holeOrdinary(), e = dept(2, Y, pane(31, "master"));
    const { h, gates } = slotWorld([d, e], 0, { [X]: [row(11, "master", "claude")], [Y]: [row(31, "master", "claude")] });
    const slot = h.api.renderRoleSlot({ sid: -1, role: "worker" }) as FakeEl;
    const clicking = btnOf(slot, SHELL_BTN)!.fire("click");
    await Promise.resolve();
    h.ws().splice(0, 1); // the owner closed that tab while the shell was being made
    h.target.activeWs = 0;
    gates[0].resolve(90);
    await clicking;
    expect(h.missing).toEqual([]);
    expect(sidsOf(d.tree).includes(90)).toBe(false); // nothing written into the gone tab
    expect(h.calls.filter((c) => c.command === "close_surface")).toHaveLength(0);
  });
  test("M1d [R] the role-slot click skips a deleting destination without automatically closing a shell", async () => {
    const d = holeOrdinary(), e = dept(2, Y, pane(31, "master"));
    const { h, gates } = slotWorld([d, e], 0, { [X]: [row(11, "master", "claude")], [Y]: [row(31, "master", "claude")] });
    const slot = h.api.renderRoleSlot({ sid: -1, role: "worker" }) as FakeEl;
    const clicking = btnOf(slot, SHELL_BTN)!.fire("click");
    await Promise.resolve();
    d.deleting = true;
    gates[0].resolve(90);
    await clicking;
    expect(h.missing).toEqual([]);
    expect(sidsOf(d.tree).includes(90)).toBe(false);
    expect(h.calls.filter((c) => c.command === "close_surface")).toHaveLength(0);
  });
  test("M1e [G] an ORDINARY tab whose role came back during the await: the shell still joins the split by the base's representative rule (the panel's own comment) - the destination check does not touch this", async () => {
    const d = holeOrdinary();
    const { h, gates } = slotWorld([d], 0, { [X]: [row(11, "master", "claude"), row(12, "worker", "claude")] });
    h.api.holeUntil.set(key(-1, X), Date.now() + 60_000);
    const slot = h.api.renderRoleSlot({ sid: -1, role: "worker" }) as FakeEl;
    const clicking = btnOf(slot, SHELL_BTN)!.fire("click");
    await Promise.resolve();
    await h.api.refreshPaneTitles(); // the worker comes back and takes the hole
    expect(sidsOf(d.tree).sort((a, b) => a - b)).toEqual([11, 12]);
    gates[0].resolve(90);
    await clicking;
    expect(h.missing).toEqual([]);
    expect(sidsOf(d.tree).sort((a, b) => a - b)).toEqual([11, 12, 90]);
    expect(h.calls.filter((c) => c.command === "close_surface")).toEqual([]);
  });
});

describe("M2 the default daemon's owner repair on the group-delete route, and the repair never takes the selection (verdict major 2)", () => {
  const world = (activeIdx: number, ...extraTabs: Any[]) => {
    const o = { id: 1, name: "hq", socket: undefined, tree: pane(21), groupId: 7 }; // the LAST ordinary default-daemon tab, in the group
    const st = { id: 2, name: "reviewer-codex", socket: undefined, seat: true, tree: pane(22, "reviewer-codex") }; // default-daemon seat tab, outside it
    const d = dept(3, X, pane(31, "master")); // the tab the owner is working in
    let n = 500;
    const h = chipHarness([o, st, d, ...extraTabs], activeIdx, [{ id: 7, name: "G" }], ["addWorkspace", "actionNew"], { ...SL, newSurface: async () => n++ });
    return { o, st, d, h };
  };
  const ordinaryDefault = (h: ReturnType<typeof chipHarness>) => h.ws().filter((w) => !w.pending && !w.seat && w.socket == null);
  const deleteGroup = async (h: ReturnType<typeof chipHarness>) => { h.api.armGroup(7); await h.api.confirmDeleteGroup({ id: 7, name: "G" }); };

  test("M2a [R] the real confirmDeleteGroup on the group holding the last ordinary default tab: afterwards an ordinary default tab exists and the seat tab keeps id, name and flag", async () => {
    const { st, h } = world(2);
    await deleteGroup(h);
    expect(h.missing).toEqual([]);
    expect(ordinaryDefault(h).length).toBe(1);
    expect(h.ws().includes(st)).toBe(true);
    expect([st.id, st.name, st.seat]).toEqual([2, "reviewer-codex", true]);
    expect(sidsOf(st.tree)).toEqual([22]);
  });
  test("M2b [R] ... and the owner, who is on another live tab, keeps selection and focus (the repair tab joins the list silently)", async () => {
    const { d, h } = world(2);
    await deleteGroup(h);
    expect(ordinaryDefault(h).length).toBe(1);
    expect(h.ws()[h.target.activeWs as number]).toBe(d);
    expect(h.count("setFocus")).toBe(0);
  });
  test("M2c [R] ... and New from the seat tab works afterwards: the shell goes to the repaired ordinary default tab, the seat tab keeps its one pane", async () => {
    const { st, h } = world(2);
    await deleteGroup(h);
    h.target.activeWs = h.ws().indexOf(st);
    await h.api.actionNew();
    expect(h.missing).toEqual([]);
    const repaired = ordinaryDefault(h)[0];
    expect(repaired).not.toBeUndefined();
    expect(sidsOf(repaired.tree).length).toBe(2); // the repair tab's own shell + the new one
    expect(sidsOf(st.tree)).toEqual([22]);
  });
  test("M2d [R] the chip-close route: closing the last ordinary default tab from another selected tab: the repair tab exists, the seat tab is intact, and the owner's selection and focus do not move", async () => {
    const { o, st, d, h } = world(2);
    const { close } = h.chip(o);
    await close!.fire("click");
    expect(h.missing).toEqual([]);
    expect(ordinaryDefault(h).length).toBe(1);
    expect(h.ws().includes(st)).toBe(true);
    expect(h.ws()[h.target.activeWs as number]).toBe(d);
    expect(h.count("setFocus")).toBe(0);
  });
  for (const route of ["chip close", "group delete"] as const) {
    test(`M2f [R] a pending department launch cannot stand in for the last default-daemon owner (${route})`, async () => {
      const pending = { id: 4, name: "…", tree: null, pending: true };
      const { o, st, d, h } = world(2, pending);
      if (route === "chip close") await h.chip(o).close!.fire("click");
      else await deleteGroup(h);
      h.noSetupFaults();
      expect(h.ws()).not.toContain(o);
      expect(h.ws()).toContain(pending);
      expect(pending.pending).toBe(true);
      expect(h.ws()[h.target.activeWs as number]).toBe(d);
      expect(h.count("setFocus")).toBe(0);
      expect(h.ws()).toContain(st);
      expect([st.id, st.seat, ...sidsOf(st.tree)]).toEqual([2, true, 22]);
      expect(ordinaryDefault(h)).toHaveLength(1);

      const [repaired] = ordinaryDefault(h);
      expect(sidsOf(repaired.tree)).toEqual([500]);
      await h.chip(st).tab.fire("mousedown", { button: 0 });
      await h.api.actionNew();
      h.noSetupFaults();
      expect(sidsOf(repaired.tree)).toEqual([500, 501]);
      expect(sidsOf(st.tree)).toEqual([22]);
    });
  }
  test("M2g [G] a genuine surviving ordinary default owner needs no repair", async () => {
    const survivor = dept(4, undefined, pane(41));
    const { h } = world(2, survivor);
    await deleteGroup(h);
    h.noSetupFaults();
    expect(ordinaryDefault(h)).toEqual([survivor]);
  });
  test("M2e [G] closing the ONLY tab (nothing left to select) still creates the new tab AND selects and focuses it (the base's rule: the list had no selected live tab)", async () => {
    const o = { id: 1, name: "hq", socket: undefined, tree: pane(21) };
    let n = 500;
    const h = chipHarness([o], 0, [], ["addWorkspace"], { ...SL, newSurface: async () => n++ });
    const { close } = h.chip(o);
    await close!.fire("click");
    expect(h.missing).toEqual([]);
    expect(h.ws().length).toBe(1);
    expect(h.ws()[0]).not.toBe(o);
    expect(h.target.activeWs).toBe(0);
    expect(h.count("setFocus")).toBe(1);
  });
});

describe("M3 a hidden arrival or a finished New/Split never re-mounts the tab the owner is typing in (verdict major 3)", () => {
  const dX = () => dept(1, X, split(pane(11, "master"), pane(12, "worker")));
  const eY = () => dept(2, Y, pane(31, "master"));
  const base = (): Row[] => [row(11, "master", "claude"), row(12, "worker", "claude")];
  /** mount the active tab once, then zero the counters: what follows is measured against that mounted host */
  const mountThenReset = (h: ReturnType<typeof tickHarness>) => {
    h.api.render();
    for (const rt of h.panes.values()) rt.el.removed = false;
    h.calls.length = 0;
    return { host: h.root.children[0], clears: h.root.clears };
  };
  const hiddenArrival = async (codexRow: Row, activeIsOther: boolean) => {
    const d = dX(), e = eY();
    const h = tickHarness([d, e], activeIsOther ? 1 : 0, { [X]: [...base(), codexRow], [Y]: [row(31, "master", "claude")] });
    h.target.focusedSid = activeIsOther ? 31 : 11; // the owner's pane has a valid focus
    const m = mountThenReset(h);
    await h.api.refreshPaneTitles();
    expect(h.missing).toEqual([]);
    expect(h.ws().some((w) => w.seat && sidsOf(w.tree).includes(codexRow.surface_id))).toBe(true); // the arrival happened
    const activeSid = activeIsOther ? 31 : 11, activeSock = activeIsOther ? Y : X;
    expect(h.root.children[0]).toBe(m.host); // the very same mounted host object
    expect(h.root.clears).toBe(m.clears); // render() was not called
    expect(h.panes.get(key(activeSid, activeSock)).el.removed).toBe(false); // the owner's terminal element was not detached
    expect(h.calls.some((c) => c.command === "setFocus")).toBe(false);
    expect(h.calls.some((c) => c.command === "renderWsTabs")).toBe(true); // tab bar + save only
    expect(h.calls.some((c) => c.command === "saveLayout")).toBe(true);
  };
  test("M3a [R] a role-less Codex row arrives on the tick while ANOTHER department's tab is active: same mounted host, no render(), tab bar + save only", async () => {
    await hiddenArrival(row(15, null, "codex"), true);
  });
  test("M3a2 [R] the same for a labelled Codex row (role reviewer-codex)", async () => {
    await hiddenArrival(row(13, "reviewer-codex", "codex"), true);
  });
  test("M3a3 [R] the same when the active tab is the department's own ordinary tab (the Codex pane is not in its split)", async () => {
    await hiddenArrival(row(15, null, "codex"), false);
  });
  test("M3g [R] hidden Codex arrival during an A-to-B tab switch keeps B's mounted terminal", async () => {
    const a = dX();
    const b = eY();
    const entered = deferred<void>();
    const reply = deferred<void>();
    const rows: Record<string, Row[]> = {
      [X]: [...base(), row(15, null, "codex")],
      [Y]: [row(31, "master", "claude")],
    };
    const h = tickHarness([a, b], 0, rows, {
      defs: {
        listTransport: {
          settledFor: (socket: string) => {
            if (socket !== X) return Promise.resolve();
            entered.resolve();
            return reply.promise;
          },
          take: (socket: string) => ({ value: { surfaces: rows[socket] } }),
        },
        document: { createElement: (tag: string) => new FakeEl(tag) },
        WS_COLORS: ["#000"], pendingApprovals: 0, SIG_STALE_MS_UI: 1,
        deptPlaceholderLabel: (ws: Any) => ws.name,
        summarizeWsSigsSafe: () => ({ dot: "gray" }),
        alertsQuiet: () => true, wsSubBits: () => [], buildWsAcctLine: () => null,
        startWsDrag: () => {},
        setFocus: (sid: number) => {
          h.target.focusedSid = sid;
          h.calls.push({ command: "setFocus", args: { sid } });
        },
      },
      fns: ["buildTab"],
    });
    h.api.render();
    const tick = h.api.refreshPaneTitles();
    expect(await Promise.race([entered.promise.then(() => "waiting"), tick.then(() => "finished")])).toBe("waiting");
    await (h.api.buildTab(b) as FakeEl).fire("mousedown", { button: 0 });
    expect(h.mounted()).toBe(b.id);
    expect(h.target.focusedSid).toBe(31);
    const host = h.root.children[0];
    const clears = h.root.clears;
    const terminal = h.panes.get(key(31, Y)).el;
    terminal.removed = false;
    h.calls.length = 0;

    reply.resolve();
    await tick;
    h.noSetupFaults();
    const arrivingTabs = h.ws().filter((w) => w.seat && w.socket === X);
    expect(arrivingTabs).toHaveLength(1);
    expect(sidsOf(arrivingTabs[0].tree)).toEqual([15]);
    expect(h.panes.has(key(15, X))).toBe(true);
    expect(h.active()).toBe(b);
    expect(h.root.clears).toBe(clears);
    expect(h.root.children[0]).toBe(host);
    expect(terminal.removed).toBe(false);
    expect(h.calls.some((c) => c.command === "setFocus")).toBe(false);
    expect(h.calls.some((c) => c.command === "renderWsTabs")).toBe(true);
    expect(h.calls.some((c) => c.command === "saveLayout")).toBe(true);
  });
  test("M3b [G] control: an ORDINARY arrival into the ACTIVE tab still renders (its tree changed)", async () => {
    const d = dX();
    const h = tickHarness([d], 0, { [X]: [...base(), row(18, "worker", "claude")] });
    h.target.focusedSid = 11;
    const m = mountThenReset(h);
    await h.api.refreshPaneTitles();
    expect(h.missing).toEqual([]);
    expect(sidsOf(d.tree).includes(18)).toBe(true);
    expect(h.root.clears).toBeGreaterThan(m.clears);
  });
  test("M3b2 [G] control: the relaunched Codex binding the hole of the ACTIVE seat tab still renders (the active tab's tree changed)", async () => {
    const d = dX(), st = { id: 2, name: "reviewer-codex", socket: X, seat: true, tree: pane(-1, "reviewer-codex") };
    const h = tickHarness([d, st], 1, { [X]: [...base(), row(13, "reviewer-codex", "codex")] });
    h.api.holeUntil.set(key(-1, X), Date.now() + 60_000);
    const m = mountThenReset(h);
    await h.api.refreshPaneTitles();
    expect(h.missing).toEqual([]);
    expect(sidsOf(st.tree)).toEqual([13]);
    expect(h.root.clears).toBeGreaterThan(m.clears);
    expect(h.mounted()).toBe(st.id);
  });
  test("M3c [R] actionNew finishing after the owner left the initiating tab: the shell is in the initiating tab, the owner's tab is NOT re-mounted (no render(); tab bar + save only)", async () => {
    const a = dept(1, X, pane(11, "master")), b = dept(2, Y, pane(31, "master"));
    const h = actionHarness([a, b], 0, 11);
    h.holdNewSurface();
    const pending = h.api.actionNew();
    await Promise.resolve();
    h.target.activeWs = 1;
    h.gates[0].resolve(90);
    await pending;
    expect(h.missing).toEqual([]);
    expect(sidsOf(a.tree).includes(90)).toBe(true);
    expect(h.target.activeWs).toBe(1);
    expect(h.calls.filter((c) => c.command === "render")).toEqual([]);
    expect(h.calls.some((c) => c.command === "renderWsTabs")).toBe(true);
    expect(h.calls.some((c) => c.command === "saveLayout")).toBe(true);
    expect(h.calls.some((c) => c.command === "setFocus")).toBe(false);
  });
  test("M3d [G] control: actionNew with the owner still on the tab renders once and focuses the new shell", async () => {
    const a = dept(1, X, pane(11, "master"));
    const h = actionHarness([a], 0, 11);
    await h.api.actionNew();
    expect(h.missing).toEqual([]);
    expect(h.calls.filter((c) => c.command === "render").length).toBe(1);
    expect(h.calls.filter((c) => c.command === "setFocus").map((c) => c.args.sid)).toEqual([90]);
  });
  test("M3e [R] actionSplit finishing after the owner left the tab: the split is in that tab, the owner's tab is NOT re-mounted", async () => {
    const a = dept(1, X, split(pane(11, "master"), pane(12, "worker"))), b = dept(2, Y, pane(31, "master"));
    const h = actionHarness([a, b], 0, 12);
    h.holdNewSurface();
    const pending = h.api.actionSplit("row");
    await Promise.resolve();
    h.target.activeWs = 1;
    h.gates[0].resolve(90);
    await pending;
    expect(h.missing).toEqual([]);
    expect(sidsOf(a.tree).includes(90)).toBe(true);
    expect(h.calls.filter((c) => c.command === "render")).toEqual([]);
    expect(h.calls.some((c) => c.command === "setFocus")).toBe(false);
  });
});

describe("C carries: New / Split re-check their destination after the await without automatic cleanup", () => {
  const cleanupCalls = (h: ReturnType<typeof actionHarness>) =>
    h.calls.filter((c) => c.command === "closePane" || c.command === "destroyPaneRuntime");
  test("C1 [R] actionNew does not close a shell or attach it to another daemon's tab if its destination closed", async () => {
    const a = dept(1, X, pane(11, "master")), b = dept(2, Y, pane(31, "master"));
    const h = actionHarness([a, b], 0, 11);
    h.holdNewSurface();
    const pending = h.api.actionNew();
    await Promise.resolve();
    h.ws().splice(0, 1);
    h.target.activeWs = 0;
    h.gates[0].resolve(90);
    await pending;
    expect(h.missing).toEqual([]);
    expect(cleanupCalls(h)).toHaveLength(0);
    expect(sidsOf(b.tree)).toEqual([31]);
  });
  test("C2 [R] actionNew skips a deleting destination without automatic cleanup if it has no same-socket fallback", async () => {
    const a = dept(1, X, pane(11, "master"));
    const h = actionHarness([a], 0, 11);
    h.holdNewSurface();
    const pending = h.api.actionNew();
    await Promise.resolve();
    a.deleting = true;
    h.gates[0].resolve(90);
    await pending;
    expect(h.missing).toEqual([]);
    expect(cleanupCalls(h)).toHaveLength(0);
    expect(sidsOf(a.tree)).toEqual([11]);
  });
  test("C2b [R] ... with ANOTHER ordinary tab of the same socket alive, the shell goes there instead of the dying tab", async () => {
    const a = dept(1, X, pane(11, "master")), a2 = { id: 3, name: "second", socket: X, tree: pane(41, "worker") };
    const h = actionHarness([a, a2], 0, 11);
    h.holdNewSurface();
    const pending = h.api.actionNew();
    await Promise.resolve();
    a.deleting = true;
    h.gates[0].resolve(90);
    await pending;
    expect(h.missing).toEqual([]);
    expect(sidsOf(a2.tree).includes(90)).toBe(true);
    expect(sidsOf(a.tree)).toEqual([11]);
    expect(cleanupCalls(h)).toHaveLength(0);
  });
  test("C3 [R] actionSplit skips a closed destination without automatic cleanup or a focus change", async () => {
    const a = dept(1, X, split(pane(11, "master"), pane(12, "worker"))), b = dept(2, Y, pane(31, "master"));
    const h = actionHarness([a, b], 0, 12);
    h.holdNewSurface();
    const pending = h.api.actionSplit("row");
    await Promise.resolve();
    h.ws().splice(0, 1);
    h.target.activeWs = 0;
    h.gates[0].resolve(90);
    await pending;
    expect(h.missing).toEqual([]);
    expect(cleanupCalls(h)).toHaveLength(0);
    expect(sidsOf(a.tree).sort((x, y) => x - y)).toEqual([11, 12]);
    expect(h.calls.some((c) => c.command === "setFocus")).toBe(false);
  });
  test("C4 [R] actionSplit skips a deleting destination without automatic cleanup", async () => {
    const a = dept(1, X, split(pane(11, "master"), pane(12, "worker")));
    const h = actionHarness([a], 0, 12);
    h.holdNewSurface();
    const pending = h.api.actionSplit("row");
    await Promise.resolve();
    a.deleting = true;
    h.gates[0].resolve(90);
    await pending;
    expect(h.missing).toEqual([]);
    expect(cleanupCalls(h)).toHaveLength(0);
    expect(sidsOf(a.tree).sort((x, y) => x - y)).toEqual([11, 12]);
  });
});

describe("S sibling entry points (verdict: look for the SAME class at every other writer of a tab's tree)", () => {
  test("X4b [G] a pane dropped on a seat chip of ANOTHER department is refused before the cross-department route starts", async () => {
    const d = dept(1, X, split(pane(11, "master"), pane(12, "worker")));
    const st = seat(2, Y, 41);
    const h = chipHarness([d, st], 0, [], ["transferPaneToWs"], { ...TR });
    await h.api.transferPaneToWs(12, 2);
    expect(h.missing).toEqual([]); // transferCrossDept (not in the harness) was never reached
    expect(sidsOf(st.tree)).toEqual([41]);
    expect(sidsOf(d.tree).sort((a, b) => a - b)).toEqual([11, 12]);
  });

  const code = SRC.split("\n").filter((l) => !/^\s*\/\//.test(l)).join("\n");
  const enclosing = (idx: number): string => {
    const re = /^(?:async )?function (\w+)\(/gm;
    let name = "(top level)", m: RegExpExecArray | null;
    while ((m = re.exec(code)) && m.index < idx) name = m[1];
    return name;
  };
  const callers = (needle: RegExp, self: string): string[] => {
    const out = new Set<string>();
    for (const m of code.matchAll(needle)) out.add(enclosing(m.index!));
    out.delete(self);
    return [...out].sort();
  };
  test("F5a [G tripwire] a daemon surface is created only by these functions; a new one must be checked against the seat tab before this list changes", () => {
    expect(callers(/\bnewSurface\(/g, "newSurface")).toEqual(
      ["actionNew", "actionSplit", "addWorkspace", "renderIdleWorkspace", "renderRoleSlot", "start", "transferCrossDept"]);
  });
  test("F5b [G tripwire] a pane is added to a tab's tree only by these functions (placeSeatSafe / adoptSeat / fillHole callers)", () => {
    expect(callers(/\bplaceSeatSafe\(/g, "placeSeatSafe")).toEqual(["actionNew", "renderIdleWorkspace", "renderRoleSlot", "start", "transferCrossDept"]);
    expect(callers(/\badoptSeat\(/g, "adoptSeat")).toEqual(["refreshPaneTitles", "start"]);
    expect(callers(/\bfillHole\(/g, "fillHole")).toEqual(["placeCodexSeat", "renderRoleSlot"]);
  });
});

describe("M3f the role-slot click is a third finisher of the same class (found in the self-review of the fix round)", () => {
  test("M3f [R] the slot's 'new shell' click finishing after the owner left the tab: the shell is in that tab, the owner's tab is NOT re-mounted and his focus is not taken", async () => {
    const d = dept(1, X, split(pane(11, "master"), pane(-1, "worker"))), e = dept(2, Y, pane(31, "master"));
    const { h, gates } = slotWorld([d, e], 0, { [X]: [row(11, "master", "claude")], [Y]: [row(31, "master", "claude")] });
    h.target.focusedSid = 11;
    const slot = h.api.renderRoleSlot({ sid: -1, role: "worker" }) as FakeEl;
    h.api.render();
    h.calls.length = 0;
    const clears = h.root.clears;
    const clicking = btnOf(slot, SHELL_BTN)!.fire("click");
    await Promise.resolve();
    h.target.activeWs = 1; // the owner clicked the other department while the shell was being made
    gates[0].resolve(90);
    await clicking;
    expect(h.missing).toEqual([]);
    expect(sidsOf(d.tree).includes(90)).toBe(true); // placed in the tab the click started in
    expect(h.root.clears).toBe(clears); // the owner's tab was not re-mounted
    expect(h.calls.some((c) => c.command === "setFocus")).toBe(false);
    expect(h.calls.some((c) => c.command === "renderWsTabs")).toBe(true);
    expect(h.calls.some((c) => c.command === "saveLayout")).toBe(true);
  });
});

// ================================================================ P17 merged UI, round 1 (head ruling HEAD-RULING-P17-MERGED-UI-684.md, U1-U4)
describe("U1 a pane that turns Codex after it was attached leaves the split in the tick (codex major 2)", () => {
  /** focus as the real setFocus keeps it: the focused sid is the one the harness records here */
  const world = (tree: Any, rows: Record<string, Row[]>) => {
    const ref: { t?: Any } = {};
    const d = dept(1, X, tree);
    const h = tickHarness([d], 0, rows, { defs: { setFocus: (sid: number) => { ref.t!.focusedSid = sid; } } });
    ref.t = h.target;
    return { d, h };
  };

  test("U1a [R] a reviewer row listed first with agent null joins the split; when a later list says agent codex, the tick moves it to its own seat tab: same runtime object, the split keeps the others", async () => {
    const rows = { [X]: [row(11, "master", "claude"), row(12, "worker", "claude"), row(13, "reviewer-codex", null)] };
    const { d, h } = world(split(pane(11, "master"), pane(12, "worker")), rows);
    await h.api.refreshPaneTitles();
    expect(sidsOf(d.tree).includes(13)).toBe(true); // the base: a role row without the Codex label joins the split
    const rt = h.panes.get(key(13, X));
    expect(rt).not.toBeUndefined();
    rows[X][2] = row(13, "reviewer-codex", "codex"); // the agent label arrives with the next list
    await h.api.refreshPaneTitles();
    h.noSetupFaults();
    const st = h.ws().find((w) => w.seat);
    expect(st).not.toBeUndefined();
    expect(st.socket).toBe(X);
    expect(sidsOf(st.tree)).toEqual([13]);
    expect(h.panes.get(key(13, X))).toBe(rt); // the same terminal: moved, not made again
    expect(sidsOf(d.tree).sort((a, b) => a - b)).toEqual([11, 12]);
    expect(h.active()).toBe(d); // the selection stays
  });

  test("U1b [R] Codex started in a plain shell that is already in the split: the tick moves that pane to its own seat tab, same runtime object", async () => {
    const rows = { [X]: [row(11, "master", "claude"), row(20, null, null)] };
    const { d, h } = world(split(pane(11, "master"), pane(20)), rows);
    const rt = h.panes.get(key(20, X));
    await h.api.refreshPaneTitles();
    expect(sidsOf(d.tree).sort((a, b) => a - b)).toEqual([11, 20]); // a plain shell stays where it is
    rows[X][1] = row(20, null, "codex"); // the owner typed codex in that shell
    await h.api.refreshPaneTitles();
    h.noSetupFaults();
    const st = h.ws().find((w) => w.seat);
    expect(st).not.toBeUndefined();
    expect(sidsOf(st.tree)).toEqual([20]);
    expect(h.panes.get(key(20, X))).toBe(rt);
    expect(sidsOf(d.tree)).toEqual([11]);
  });

  test("U1c [G] the owner's focus was in the pane that moved: afterwards the focused pane is a pane of the MOUNTED tab", async () => {
    const rows = { [X]: [row(11, "master", "claude"), row(13, "reviewer-codex", null)] };
    const { d, h } = world(pane(11, "master"), rows);
    await h.api.refreshPaneTitles();
    h.target.focusedSid = 13;
    rows[X][1] = row(13, "reviewer-codex", "codex");
    await h.api.refreshPaneTitles();
    h.noSetupFaults();
    expect(h.mounted()).toBe(d.id);
    expect(sidsOf(d.tree).includes(h.target.focusedSid as number)).toBe(true);
  });

  test("U1d [G] only a pane that has a runtime is moved by the tick (a saved leaf without a runtime is LATE-LIST-NO-PANE, carried to 0.15.8)", async () => {
    const { d, h } = world(split(pane(11, "master"), pane(13, "reviewer-codex")), { [X]: [row(11, "master", "claude"), row(13, "reviewer-codex", "codex")] });
    h.panes.delete(key(13, X));
    await h.api.refreshPaneTitles();
    h.noSetupFaults();
    expect(h.ws().some((w) => w.seat)).toBe(false);
    expect(sidsOf(d.tree).sort((a, b) => a - b)).toEqual([11, 13]);
  });
});

describe("U2 a waiting seat tab holds no focus: close and the file tree's insertion reach no hidden pane (codex major 3)", () => {
  const world = () => {
    const d = dept(1, X, pane(11, "master"));
    const st = { id: 2, name: "reviewer-codex", socket: X, seat: true, tree: pane(-1, "reviewer-codex") }; // Codex 13 exited: a waiting slot
    const closed: Any[] = [], sent: Any[] = [], toasts: string[] = [], menus: Any[][] = [];
    const h = tickHarness([d, st], 0, { [X]: [row(11, "master", "claude")] }, {
      fns: ["actionClose", "ftContextMenu"],
      defs: {
        closePane: async (sid: number, socket?: string) => { closed.push({ sid, socket }); },
        injectRawToPane: async (rt: Any, text: string) => { sent.push({ sid: rt.sid, text }); },
        injectPathsToPane: async (rt: Any, paths: string[]) => { sent.push({ sid: rt.sid, paths }); },
        toast: (...a: unknown[]) => { toasts.push(a.join(" | ")); },
        showCtxMenu: (_x: number, _y: number, items: Any[]) => { menus.push(items); },
        copyPath: () => {}, openPathChecked: async () => {}, setFtRoot: () => {}, shellQuote: (s: string) => `'${s}'`,
        navigator: { userAgent: "Macintosh" },
      },
    });
    h.api.holeUntil.set(key(-1, X), Date.now() + 60_000); // the slot is still waiting
    h.target.focusedSid = 11; // the owner worked in the live master
    h.api.render();
    /** what the tab chip's mousedown does (buildTab): select, render, focus the first pane if there is one */
    const choose = (i: number) => {
      h.target.activeWs = i;
      h.api.render();
      const first = sidsOf(h.api.current().tree)[0];
      if (first != null) h.target.focusedSid = first;
    };
    const cdItem = () => {
      h.api.ftContextMenu({ clientX: 0, clientY: 0 }, "/fixture/dir", true);
      return menus[menus.length - 1].find((it: Any) => it.label === "cd 텍스트 삽입(전송 없음)");
    };
    return { d, st, h, closed, sent, toasts, choose, cdItem };
  };

  test("U2a [R] the waiting Codex tab is chosen with live master 11 focused before: no pane is focused, the mounted host is the waiting tab's", () => {
    const { st, h, choose } = world();
    choose(1);
    h.noSetupFaults();
    expect(h.mounted()).toBe(st.id);
    expect(h.target.focusedSid).toBeNull();
  });

  test("U2b [R] ... then close (Cmd-W): no close request at all (the hidden master 11 stays)", async () => {
    const { h, closed, choose } = world();
    choose(1);
    await h.api.actionClose();
    h.noSetupFaults();
    expect(closed).toEqual([]);
  });

  test("U2c [R] ... then the file tree's 'cd' insertion: nothing is sent to any pane", () => {
    const { h, sent, choose, cdItem } = world();
    choose(1);
    const it = cdItem();
    expect(it).not.toBeUndefined();
    it.action();
    h.noSetupFaults();
    expect(sent).toEqual([]);
  });

  test("U2d [G] on the department tab with its live master focused, close still closes that pane and the insertion still reaches it", async () => {
    const { h, closed, sent, cdItem } = world();
    cdItem().action();
    await h.api.actionClose();
    h.noSetupFaults();
    expect(sent.map((s: Any) => s.sid)).toEqual([11]);
    expect(closed).toEqual([{ sid: 11, socket: X }]);
  });
});

describe("R2-M1 the idle panel's 'new shell' ends on a tab nobody looks at (codex P17 round 2, major 1; HEAD-RULING-P17-R2-684.md)", () => {
  /** The real renderIdleWorkspace with a create the test opens, the real render, actionClose and ftContextMenu. setFocus does what the real one
   *  does to the state (focusedSid = sid) and records the call; the rest of it is DOM. Base tabs have no socket: their panel is the shell panel. */
  const world = (workspaces: Any[], activeWs: number, rows: Record<string, Row[]>) => {
    const gates: Array<ReturnType<typeof deferred<number>>> = [];
    const closed: Any[] = [], sent: Any[] = [], focus: number[] = [], menus: Any[][] = [];
    let tgt: Any = null;
    const h = tickHarness(workspaces, activeWs, rows, {
      defs: {
        document: { createElement: (t: string) => new FakeEl(t) }, T_NEW: 15000, toast: () => {},
        newSurface: async () => { const g = deferred<number>(); gates.push(g); return g.promise; },
        setFocus: (sid: number) => { tgt.focusedSid = sid; focus.push(sid); },
        closePane: async (sid: number, socket?: string) => { closed.push({ sid, socket }); },
        injectRawToPane: async (rt: Any, text: string) => { sent.push({ sid: rt.sid, socket: rt.socket, text }); },
        injectPathsToPane: async (rt: Any, paths: string[]) => { sent.push({ sid: rt.sid, socket: rt.socket, paths }); },
        showCtxMenu: (_x: number, _y: number, items: Any[]) => { menus.push(items); },
        copyPath: () => {}, openPathChecked: async () => {}, setFtRoot: () => {}, shellQuote: (s: string) => `'${s}'`,
        navigator: { userAgent: "Macintosh" },
      },
      fns: ["renderIdleWorkspace", "actionClose", "ftContextMenu"], decls: ["bareSeat"],
    });
    tgt = h.target;
    /** what the tab chip's mousedown does (buildTab): select, render, focus the first pane if there is one */
    const choose = (i: number) => {
      h.target.activeWs = i;
      h.api.render();
      const first = sidsOf(h.api.current().tree)[0];
      if (first != null) h.target.focusedSid = first;
    };
    /** the panel's button, clicked; the create waits until the test resolves gates[0] */
    const click = (w: Any): Promise<void> => {
      const host = h.api.renderIdleWorkspace(w) as FakeEl;
      const btn = host.children[0].children.find((c) => c.tag === "button");
      if (!btn) throw new Error("SETUP: the idle panel draws no button");
      return btn.fire("click");
    };
    const settle = async () => { for (let i = 0; i < 50; i++) await Promise.resolve(); }; // the tick the handler starts runs out
    const cdItem = () => {
      h.api.ftContextMenu({ clientX: 0, clientY: 0 }, "/fixture/dir", true);
      return menus[menus.length - 1].find((it: Any) => it.label === "cd 텍스트 삽입(전송 없음)");
    };
    return { h, gates, closed, sent, focus, choose, click, settle, cdItem };
  };
  const baseTab = (id: number, tree: Any = null): Any => ({ id, name: "non title", tree });

  test("R2-M1a [R] base tab A shows its idle panel, 'new shell' is clicked, the owner selects the Codex tab B before the shell exists: the shell is in A, focus stays on B's pane, Cmd-W and the insertion reach nothing of A", async () => {
    const a = baseTab(1), b = seat(2, undefined, 13);
    const w = world([a, b], 0, { "": [row(13, "reviewer-codex", "codex"), row(90, null)] });
    const clicking = w.click(a);
    await Promise.resolve();
    w.choose(1);
    w.gates[0].resolve(90);
    await clicking;
    await w.settle();
    w.h.noSetupFaults();
    expect(sidsOf(a.tree)).toEqual([90]); // the shell went where it was asked for
    expect(w.focus).not.toContain(90); // no focus for a pane on a tab nobody looks at
    expect(w.h.target.focusedSid).toBe(13);
    expect(w.h.mounted()).toBe(b.id);
    w.cdItem()?.action();
    await w.h.api.actionClose();
    expect(w.closed.map((c: Any) => c.sid)).not.toContain(90);
    expect(w.sent.map((s: Any) => s.sid)).not.toContain(90);
  });

  test("R2-M1b [R] the same with a department tab on ANOTHER socket shown, which holds the number the new base shell gets: focus stays on the owner's pane there, Cmd-W and the insertion go to that pane only", async () => {
    const a = baseTab(1), d = dept(3, Y, split(pane(31, "master"), pane(13, "worker")));
    const w = world([a, d], 0, { "": [row(13, null)], [Y]: [row(31, "master", "claude"), row(13, "worker", "claude")] });
    const clicking = w.click(a);
    await Promise.resolve();
    w.choose(1); // the owner's pane: master 31 on socket Y
    w.gates[0].resolve(13); // the base daemon numbers its new shell 13, as Y numbers its worker
    await clicking;
    await w.settle();
    w.h.noSetupFaults();
    expect(sidsOf(a.tree)).toEqual([13]);
    expect(w.focus).not.toContain(13);
    expect(w.h.target.focusedSid).toBe(31);
    w.cdItem()?.action();
    await w.h.api.actionClose();
    expect(w.closed).toEqual([{ sid: 31, socket: Y }]); // not Y's worker 13, which the owner did not choose
    expect(w.sent.map((s: Any) => [s.sid, s.socket])).toEqual([[31, Y]]);
  });

  test("R2-M1c [R] a focus that names a pane outside the shown tab, however it came there: Cmd-W closes nothing and the insertion sends nothing", async () => {
    const a = baseTab(1, pane(90)), b = seat(2, undefined, 13);
    const w = world([a, b], 1, { "": [row(13, "reviewer-codex", "codex"), row(90, null)] });
    w.h.api.render(); // the Codex tab B is shown
    w.h.target.focusedSid = 90; // a later write of the focus, after render() checked it
    w.cdItem()?.action();
    await w.h.api.actionClose();
    w.h.noSetupFaults();
    expect(w.closed).toEqual([]);
    expect(w.sent).toEqual([]);
  });

  test("R2-M1d [R] the idle panel of a seat tab (drawn only when every tab is a seat tab): its 'new shell' puts no shell into the seat tab", async () => {
    const st = { id: 2, name: "reviewer-codex", seat: true, tree: null };
    const w = world([st], 0, { "": [row(90, null)] });
    const clicking = w.click(st);
    await Promise.resolve();
    w.gates[0]?.resolve(90); // a create may not even be asked for
    await clicking;
    await w.settle();
    w.h.noSetupFaults();
    expect(sidsOf(st.tree)).toEqual([]);
    expect(w.focus).not.toContain(90);
  });
});

describe("U3 the start's fallback shell goes to the tab it was made for (codex major 4)", () => {
  /** start() is one long function: the fallback block (from the end of the empty-tab fill loop to the first render) is cut out
   *  by two text anchors and run as its own async function, so the real code runs with a delayed create. */
  const startText = SRC.slice(SRC.indexOf("async function start() {"), SRC.indexOf("async function pullUpdateAttemptReport"));
  const fallbackSrc = () => {
    const fill = startText.indexOf("if (ws.seat || collectSids(ws.tree).length");
    const from = fill < 0 ? -1 : startText.indexOf("\n  }\n", fill);
    const to = startText.indexOf("\n  render();\n  const first = collectSids(current().tree)[0];");
    if (fill < 0 || from < 0 || to < from) throw new Error("SETUP: the fallback block of start() is not where the anchors say");
    return `async function __startFallback(info) {\n${startText.slice(from + 5, to)}\n}`;
  };
  const world = (workspaces: Any[], activeWs: number, failFirst = false) => {
    const created: Any[] = [];
    const gates: Array<ReturnType<typeof deferred<number>>> = [];
    const defs: Record<string, unknown> = {
      ...SL, workspaces, activeWs, T_NEW: 8000,
      startHaltedByReset: () => false,
      newSurface: async (_cwd: unknown, socket?: string) => {
        created.push({ socket });
        if (failFirst && created.length === 1) throw new Error("the department daemon does not answer");
        const g = deferred<number>();
        gates.push(g);
        return g.promise;
      },
    };
    const { api, target, missing } = build(defs, ["collectSids", "replaceNode"], ["bareSeat", "current"], "__startFallback", fallbackSrc());
    const until = async (f: () => boolean) => { for (let i = 0; i < 100 && !f(); i++) await Promise.resolve(); };
    return { api, target, missing, created, gates, until };
  };

  test("U3a [R] the create for the empty department tab A is pending, the owner selects Codex seat tab B, the create ends: the shell is in A, B keeps exactly its one pane, B stays selected", async () => {
    const a = dept(1, undefined, null), b = seat(2, X, 13);
    const w = world([a, b], 0);
    const run = w.api.__startFallback({});
    await w.until(() => w.gates.length === 1);
    w.target.activeWs = 1; // the owner clicked the seat tab while the shell was being made
    w.gates[0].resolve(90);
    await run;
    expect(w.missing).toEqual([]);
    expect(sidsOf(a.tree)).toEqual([90]);
    expect(sidsOf(b.tree)).toEqual([13]);
    expect(w.target.activeWs).toBe(1);
  });

  test("U3b [R] the same with B holding the SAME number as the new shell: B's pane is not doubled", async () => {
    const a = dept(1, undefined, null), b = seat(2, X, 13);
    const w = world([a, b], 0);
    const run = w.api.__startFallback({});
    await w.until(() => w.gates.length === 1);
    w.target.activeWs = 1;
    w.gates[0].resolve(13);
    await run;
    expect(w.missing).toEqual([]);
    expect(sidsOf(a.tree)).toEqual([13]);
    expect(sidsOf(b.tree)).toEqual([13]);
  });

  test("U3c [R] tab A left the list during the create: the shell is attached to no other tab", async () => {
    const a = dept(1, undefined, null), b = seat(2, X, 13);
    const w = world([a, b], 0);
    const run = w.api.__startFallback({});
    await w.until(() => w.gates.length === 1);
    (w.target.workspaces as Any[]).splice(0, 1);
    w.target.activeWs = 0; // B is now first and selected
    w.gates[0].resolve(90);
    await run;
    expect(w.missing).toEqual([]);
    expect(sidsOf(b.tree)).toEqual([13]);
  });

  test("U3d [R] the default daemon's second try (the first create failed) is bound to A the same way", async () => {
    const a = dept(1, undefined, null), b = seat(2, X, 13);
    const w = world([a, b], 0, true);
    const run = w.api.__startFallback({});
    await w.until(() => w.gates.length === 1);
    w.target.activeWs = 1;
    w.gates[0].resolve(91);
    await run;
    expect(w.missing).toEqual([]);
    expect(w.created.map((c) => c.socket)).toEqual([undefined, undefined]);
    expect(sidsOf(a.tree)).toEqual([91]);
    expect(sidsOf(b.tree)).toEqual([13]);
  });

  test("U3e [G] no tab change: the shell is in A (the base's own path)", async () => {
    const a = dept(1, undefined, null), b = seat(2, X, 13);
    const w = world([a, b], 0);
    const run = w.api.__startFallback({});
    await w.until(() => w.gates.length === 1);
    w.gates[0].resolve(90);
    await run;
    expect(w.missing).toEqual([]);
    expect(sidsOf(a.tree)).toEqual([90]);
    expect(w.target.activeWs).toBe(0);
  });
});

describe("U4 the department's name never comes from a renamed seat tab (codex major 6)", () => {
  const nameOf = (workspaces: Any[], socket: string, registry: string) => {
    const { api, missing } = build({ ...WR, workspaces }, ["ownerNamedDept"]);
    const out = api.ownerNamedDept(socket, registry);
    expect(missing).toEqual([]);
    return out;
  };

  test("U4a [R] the owner renamed only the Codex seat tab, which comes first: the department keeps its registry name", () => {
    const s = seat(2, X, 13, { name: "Night review", nameByUser: true }), d = dept(1, X, pane(11, "master"));
    expect(nameOf([s, d], X, "dept-x")).toBe("dept-x");
  });

  test("U4b [R] both renamed, seat tab first: the department's own name", () => {
    const s = seat(2, X, 13, { name: "Night review", nameByUser: true }), d = dept(1, X, pane(11, "master"), { name: "Ops", nameByUser: true });
    expect(nameOf([s, d], X, "dept-x")).toBe("Ops");
  });

  test("U4c [G] the department tab renamed alone: its name (the base's rule)", () => {
    const d = dept(1, X, pane(11, "master"), { name: "Ops", nameByUser: true }), s = seat(2, X, 13);
    expect(nameOf([d, s], X, "dept-x")).toBe("Ops");
  });
});
