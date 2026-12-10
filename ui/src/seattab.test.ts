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
import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import * as SL from "./seatlayout";
import * as WR from "./wsreconcile";
import * as PT from "./panetitle";
import * as RA from "./roleactivity";
import * as FA from "./folderaccess";
import * as DP from "./deptprogress";
import * as DL from "./deptlabel";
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

/** A scope in which an unknown name is a loud setup fault, not a silent undefined (product catch blocks swallow errors). */
function build(defs: Record<string, unknown>, fns: string[], decls: string[] = [], extraReturn = "") {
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
  const body = TS.transformSync(decls.map(declaration).join("\n") + "\n" + fns.map(fnText).join("\n"));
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

function tickHarness(workspaces: Any[], activeWs: number, rowsBySock: Record<string, Row[]>) {
  const root = {
    children: [] as Any[],
    set innerHTML(_v: string) { this.children = []; },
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
  };
  const fns = ["refreshPaneTitles", "render", "removeDeadPane", "holdRolePane", "detachPane", "reanchorAuto", "forgetDaemonEpoch",
    "pruneHoleUntil", "destroyPaneRuntime", "collectSids", "replaceNode"];
  const { api, target, missing } = build(defs, fns, ["paneKey", "holeUntil", "holeShownFor", "current"]);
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
function chipHarness(workspaces: Any[], activeWs = 0, groups: Any[] = []) {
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
    ...DL,
    workspaces, activeWs, groups, groupCounter: 1, wsCounter: 100, layoutLoaded: true, focusedSid: null, panes: runtimes,
    nodeSig: new Map(), seatAccts: new Map(), UNTITLED: "non title", T_REG: 8000, T_STOP: 8000, pendingApprovals: 0,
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
      case "list_depts": return { depts: {} };
      default: throw new Error(`SETUP: unscripted invoke ${command}`);
    }
  };
  const fns = ["buildTab", "closePane", "confirmDeleteGroup", "markClosing", "isClosingSid", "detachPane", "destroyPaneRuntime",
    "collectSids", "replaceNode", "normalizeWorkspaces", "normalizeGroups", "saveLayout"];
  const decls = ["paneKey", "closingSids", "groupDeleteArm", "LAYOUT_KEY", "csoSideDone", "current"];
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
    expect(close).toBeDefined();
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
    expect(close).toBeDefined();
    expect(h.menus[0].map((i) => i.label)).toContain("완전 삭제(부활 차단)");
  });
});

// ================================================================ F2 — D major 2: no End-seat control; absence is asserted (class N)
describe("F2 no End-seat control (D major 2, closed by absence)", () => {
  const code = SRC.split("\n").filter((l) => !/^\s*\/\//.test(l)).join("\n");
  test("F2a [N] main.ts has no End-seat control: no endSeat function, no End-seat label, no end-seat close option", () => {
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
  test("F2b [N] one daemon call closes a surface (inside closePane) and closePane is called only from the base's pane-level and department-root functions", () => {
    expect((code.match(/invoke\(\s*["']close_surface["']/g) ?? []).length).toBe(1);
    expect(callers(/invoke\(\s*["']close_surface["']/g)).toEqual(["closePane"]);
    expect(callers(/\bclosePane\(/g).filter((n) => n !== "closePane")).toEqual(
      ["actionClose", "awaitHandoffAck", "buildTab", "confirmDeleteGroup", "makePane", "transferCrossDept"]);
  });
  test("F2d [N] the department-ending commands (tombstone, daemon stop, purge) are invoked only from the base's department-root functions: a seat tab adds no root", () => {
    expect(callers(/invoke\(\s*["']dept_tombstone_by_socket["']/g)).toEqual(["buildTab", "confirmDeleteGroup"]);
    expect(callers(/invoke\(\s*["']stop_dept_daemon_by_socket["']/g)).toEqual(["addDeptWorkspace", "buildTab", "confirmDeleteGroup", "start"]);
    expect(callers(/invoke\(\s*["']purge_dept_daemon_by_socket["']/g)).toEqual(["purgeDept"]);
  });
  test("F2c [N] every confirmation that leads to a close reads the sids AFTER the confirmation, from the live tree (nothing captured before an agent re-registration)", () => {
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
    h.noSetupFaults();
    expect(h.ws().includes(s)).toBe(true);
    expect(h.active()).toBe(s);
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
    expect(st).toBeDefined();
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
    expect(st).toBeDefined();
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
