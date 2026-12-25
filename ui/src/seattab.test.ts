// Codex seats, tabs and late answers (0.15.6 P17, turned round by 0157-PANES part 2).
//
// 0.15.6 gave every Codex seat a tab of its own (a "seat tab"). The owner, 2026-12-24: wrong - a Codex seat is apart from gemini and the CSO, but
// inside the workspace of its own department. The seat tab is gone; the picture is tested in panegrid.test.ts. What stays here: the tick puts a
// Codex seat into its department's tab, and the general guards P17 brought with it (a late shell never lands on, re-mounts or focuses the wrong tab).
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

/** Helpers of main.ts that the cut-out functions call: real code, never a stub. */
const SEAT_HELPERS = ["showNewShell"];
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
/** a tab that holds one Codex seat */
const codexTab = (id: number, socket: string | undefined, sid: number, extra: Any = {}): Any =>
  ({ id, name: "Codex", socket, tree: pane(sid, "reviewer-codex"), ...extra });
/** the columns of the tab, left to right: a sid = one pane with the full height, a list = what stands beside it in rows */
const columns = (t: Any): Any[] => (t.type === "split" && t.dir === "row" ? [...columns(t.a), ...columns(t.b)] : [t.type === "pane" ? t.sid : sidsOf(t)]);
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
  const decls = ["paneKey", "closingSids", "groupDeleteArm", "LAYOUT_KEY", "csoSideDone", "oldTabs", "current", "bareSeat"];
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

describe("F1 the department chip", () => {
  test("F1c3 [G] an ordinary department chip keeps its close control and its purge entry", async () => {
    const h = chipHarness([dept(1, X, pane(11, "master")), codexTab(2, X, 13)], 0);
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
  test("F2d [G tripwire] the department-ending commands (tombstone, daemon stop, purge) are invoked only from the base's department-root functions", () => {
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

describe("F3 no tab leaves the list by itself", () => {
  const D = () => dept(1, X, split(pane(11, "master"), pane(12, "worker")));
  const holeTab = () => ({ id: 2, name: "Codex", socket: X, tree: pane(-1, "reviewer-codex") });
  const rows = (): Record<string, Row[]> => ({ [X]: [row(11, "master", "claude"), row(12, "worker", "claude")] });

  test("F3c [G] a tab with nothing but a waiting place stays selected and mounted while the wait lasts", async () => {
    const d = D(), s = holeTab();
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

  test("F3f [G] the tab-bar-only path (renderWsTabs) never removes a tab and never moves the selection", () => {
    const d = D(), s = holeTab();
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

  test("F3e [G] a tab that lost its only pane stays", () => {
    const d = D(), s = codexTab(2, X, 13), o = dept(3, undefined, pane(21));
    const h = tickHarness([d, s, o], 2, { [X]: rows()[X], "": [] });
    h.api.removeDeadPane(21, undefined, false);
    h.noSetupFaults();
    expect(h.ws().includes(o)).toBe(true);
  });
});

describe("P a Codex seat stands in its department's tab, in a cell of its own", () => {
  const dTree = () => split(pane(11, "master"), split(pane(12, "worker"), pane(14, "reviewer-gemini")));

  test("P1 [R] a new Codex row lands in the department's tab, in a cell of its own like every seat; the list of tabs and the selection stay", async () => {
    const d = dept(1, X, split(pane(11, "master"), split(pane(12, "worker"), split(pane(14, "reviewer-gemini"), pane(15, "cso"), "col"))));
    const h = tickHarness([d], 0, { [X]: [row(11, "master", "claude"), row(12, "worker", "claude"), row(14, "reviewer-gemini", "gemini"), row(15, "cso", "claude"), row(13, "reviewer-codex", "codex")] });
    await h.api.refreshPaneTitles();
    h.noSetupFaults();
    expect(h.ws()).toEqual([d]);
    expect(columns(d.tree)).toEqual([11, [12, 14, 13, 15]]);
    expect(d.tree).toEqual(SL.roleLayout([11, 12, 13, 14, 15], (x) => ({ 11: "master", 12: "worker", 13: "reviewer-codex", 14: "reviewer-gemini", 15: "cso" })[x])); // the picture of 「정렬」
    expect(h.active()).toBe(d);
  });

  test("P2 [R] two Codex seats that are no reviewers - a worker, and one WITHOUT a role (taken in because of its label): two more cells in the same tab", async () => {
    const d = dept(1, X, dTree());
    const h = tickHarness([d], 0, { [X]: [row(11, "master", "claude"), row(12, "worker", "claude"), row(14, "reviewer-gemini", "gemini"), row(16, "worker-codex", "codex"), row(15, null, "codex")] });
    await h.api.refreshPaneTitles();
    h.noSetupFaults();
    expect(h.ws()).toEqual([d]);
    expect(columns(d.tree)).toEqual([11, [12, 16, 15, 14]]);
  });

  test("P3 [G] a worker with any other label, or none, stands in the same place; a row with neither role nor the label codex is not taken in", async () => {
    for (const agent of ["claude", "gemini", "Codex", "codex-cli", null]) {
      const d = dept(1, X, dTree());
      const h = tickHarness([d], 0, { [X]: [row(11, "master", "claude"), row(12, "worker", "claude"), row(14, "reviewer-gemini", "gemini"), row(16, "worker", agent as string | null), row(17, null, agent as string | null)] });
      await h.api.refreshPaneTitles();
      h.noSetupFaults();
      expect(h.ws().length).toBe(1);
      expect(columns(d.tree)).toEqual([11, [12, 16, 14]]);
    }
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

describe("X closing a tab, and a shell that comes late", () => {
  test("X2 [G] closing the head tab while a department tab remains adds nothing (the base adds a tab only for an empty list)", async () => {
    const hq = { id: 1, name: "hq", socket: undefined, tree: pane(21) };
    const d = dept(2, X, pane(11, "master"));
    const h = chipHarness([hq, d], 0);
    const { close } = h.chip(hq);
    await close!.fire("click");
    expect(h.missing).toEqual([]);
    expect(h.count("addWorkspace")).toBe(0);
    expect(h.ws()).toEqual([d]);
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

describe("M1 the waiting-role panel (renderRoleSlot)", () => {
  test("M1a [R] the waiting place of a Codex seat offers both buttons, as every waiting place does", () => {
    const d = dept(1, X, split(pane(11, "master"), pane(-1, "reviewer-codex")));
    const { h } = slotWorld([d], 0, { [X]: [row(11, "master", "claude")] });
    const slot = h.api.renderRoleSlot({ sid: -1, role: "reviewer-codex" }) as FakeEl;
    expect(h.missing).toEqual([]);
    expect(btnOf(slot, SHELL_BTN)).not.toBeUndefined();
    expect(btnOf(slot, CLEAR_BTN)).not.toBeUndefined();
  });

  test("M1b [R] click on a waiting Codex place, the tick binds the relaunched Codex to it, the shell resumes: Codex keeps its column, the shell gets one of its own before it", async () => {
    const d = dept(1, X, split(pane(11, "master"), pane(-1, "reviewer-codex")));
    const { h, gates } = slotWorld([d], 0, { [X]: [row(11, "master", "claude"), row(13, "reviewer-codex", "codex")] });
    h.api.holeUntil.set(key(-1, X), Date.now() + 60_000);
    const slot = h.api.renderRoleSlot({ sid: -1, role: "reviewer-codex" }) as FakeEl;
    const clicking = btnOf(slot, SHELL_BTN)!.fire("click");
    await Promise.resolve();
    await h.api.refreshPaneTitles();
    expect(columns(d.tree)).toEqual([11, 13]); // the scenario happened: the place is the live Codex now
    gates[0].resolve(90);
    await clicking;
    expect(h.missing).toEqual([]);
    expect(columns(d.tree)).toEqual([11, 90, 13]);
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

describe("M2 closing the only tab", () => {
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
  const hiddenArrival = async (codexRow: Row) => {
    const d = dX(), e = eY();
    const h = tickHarness([d, e], 1, { [X]: [...base(), codexRow], [Y]: [row(31, "master", "claude")] });
    h.target.focusedSid = 31; // the owner's pane has a valid focus
    const m = mountThenReset(h);
    await h.api.refreshPaneTitles();
    expect(h.missing).toEqual([]);
    expect(columns(d.tree)).toContain(codexRow.surface_id); // the arrival happened
    expect(h.root.children[0]).toBe(m.host); // the very same mounted host object
    expect(h.root.clears).toBe(m.clears); // render() was not called
    expect(h.panes.get(key(31, Y)).el.removed).toBe(false); // the owner's terminal element was not detached
    expect(h.calls.some((c) => c.command === "setFocus")).toBe(false);
    expect(h.calls.some((c) => c.command === "renderWsTabs")).toBe(true); // tab bar + save only
    expect(h.calls.some((c) => c.command === "saveLayout")).toBe(true);
  };
  test("M3a [R] a role-less Codex row arrives on the tick while ANOTHER department's tab is active: same mounted host, no render(), tab bar + save only", async () => {
    await hiddenArrival(row(15, null, "codex"));
  });
  test("M3a2 [R] the same for a labelled Codex row (role reviewer-codex)", async () => {
    await hiddenArrival(row(13, "reviewer-codex", "codex"));
  });
  test("M3a3 [R] the department's own tab is on screen: the arriving Codex seat is drawn at once, and the owner's focus stays", async () => {
    const d = dX(), e = eY();
    const h = tickHarness([d, e], 0, { [X]: [...base(), row(15, null, "codex")], [Y]: [row(31, "master", "claude")] });
    h.target.focusedSid = 11;
    const m = mountThenReset(h);
    await h.api.refreshPaneTitles();
    expect(h.missing).toEqual([]);
    expect(columns(d.tree)).toEqual([11, 12, 15]);
    expect(h.root.clears).toBeGreaterThan(m.clears);
    expect(h.mounted()).toBe(d.id);
    expect(h.target.focusedSid).toBe(11);
  });

  test("M3a4 [R] an ordinary row that arrives in a tab the owner is not looking at does not re-mount his tab either", async () => {
    const d = dX(), e = eY();
    const h = tickHarness([d, e], 1, { [X]: [...base(), row(18, "worker", "claude")], [Y]: [row(31, "master", "claude")] });
    h.target.focusedSid = 31;
    const m = mountThenReset(h);
    await h.api.refreshPaneTitles();
    expect(h.missing).toEqual([]);
    expect(columns(d.tree)).toEqual([11, 12, 18]);
    expect(h.root.clears).toBe(m.clears);
    expect(h.calls.some((c) => c.command === "renderWsTabs")).toBe(true);
    expect(h.calls.some((c) => c.command === "saveLayout")).toBe(true);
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
    expect(h.ws()).toEqual([a, b]);
    expect(columns(a.tree)).toEqual([11, 12, 15]);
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
  test("M3b2 [G] control: the relaunched Codex binding its waiting place in the tab on screen renders (that tab's tree changed)", async () => {
    const d = dept(1, X, split(pane(11, "master"), split(pane(12, "worker"), pane(-1, "reviewer-codex"))));
    const h = tickHarness([d], 0, { [X]: [...base(), row(13, "reviewer-codex", "codex")] });
    h.api.holeUntil.set(key(-1, X), Date.now() + 60_000);
    const m = mountThenReset(h);
    await h.api.refreshPaneTitles();
    expect(h.missing).toEqual([]);
    expect(columns(d.tree)).toEqual([11, 12, 13]);
    expect(h.root.clears).toBeGreaterThan(m.clears);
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
  test("F5a [G tripwire] a daemon surface is created only by these functions", () => {
    expect(callers(/\bnewSurface\(/g, "newSurface")).toEqual(
      ["actionNew", "actionSplit", "addWorkspace", "renderIdleWorkspace", "renderRoleSlot", "start", "transferCrossDept"]);
  });
  test("F5b [G tripwire] a pane is added to a tab's tree only by these functions (placeSeatSafe / adoptSeat / fillHole callers)", () => {
    expect(callers(/\bplaceSeatSafe\(/g, "placeSeatSafe")).toEqual(["actionNew", "renderIdleWorkspace", "renderRoleSlot", "start", "transferCrossDept"]);
    expect(callers(/\badoptSeat\(/g, "adoptSeat")).toEqual(["refreshPaneTitles", "start"]);
    expect(callers(/\bfillHole\(/g, "fillHole")).toEqual(["renderRoleSlot"]);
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
describe("U1 the agent label that comes late changes nothing: the seat has its cell already", () => {
  /** focus as the real setFocus keeps it: the focused sid is the one the harness records here */
  const world = (tree: Any, rows: Record<string, Row[]>) => {
    const ref: { t?: Any } = {};
    const d = dept(1, X, tree);
    const h = tickHarness([d], 0, rows, { defs: { setFocus: (sid: number) => { ref.t!.focusedSid = sid; } } });
    ref.t = h.target;
    return { d, h };
  };

  test("U1a [R] a worker row listed first with agent null, then with codex; and codex typed in an open shell: the tree is the same object, nothing is drawn or saved", async () => {
    const rows = { [X]: [row(11, "master", "claude"), row(13, "worker-2", null), row(20, null, null)] };
    const { d, h } = world(split(pane(11, "master"), split(pane(13, "worker-2"), pane(20), "col")), rows);
    await h.api.refreshPaneTitles();
    const tree = d.tree, rt = h.panes.get(key(13, X)), clears = h.root.clears;
    h.calls.length = 0;
    rows[X][1] = row(13, "worker-2", "codex");
    rows[X][2] = row(20, null, "codex");
    await h.api.refreshPaneTitles();
    h.noSetupFaults();
    expect(h.ws()).toEqual([d]);
    expect(d.tree).toBe(tree);
    expect(h.panes.get(key(13, X))).toBe(rt);
    expect([h.root.clears, h.calls.filter((c) => c.command === "saveLayout").length]).toEqual([clears, 0]);
  });

  test("U1b3 [G] a Codex pane the owner drags into another column stays there: the tick does not pull it back", async () => {
    const rows = { [X]: [row(11, "master", "claude"), row(12, "worker", "claude"), row(13, "reviewer-codex", "codex")] };
    const { d, h } = world(split(pane(11, "master"), split(pane(12, "worker"), pane(13, "reviewer-codex"), "col")), rows);
    d.layoutManual = true;
    await h.api.refreshPaneTitles();
    await h.api.refreshPaneTitles();
    h.noSetupFaults();
    expect(columns(d.tree)).toEqual([11, [12, 13]]);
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

  test("U1d [G] a saved Codex pane without a runtime stays in its tab, once (LATE-LIST-NO-PANE, carried to 0.15.8)", async () => {
    const { d, h } = world(split(pane(11, "master"), pane(13, "reviewer-codex")), { [X]: [row(11, "master", "claude"), row(13, "reviewer-codex", "codex")] });
    h.panes.delete(key(13, X));
    await h.api.refreshPaneTitles();
    h.noSetupFaults();
    expect(h.ws()).toEqual([d]);
    expect(sidsOf(d.tree).sort((a, b) => a - b)).toEqual([11, 13]);
  });
});

describe("U2 a tab with nothing but a waiting place holds no focus: close and the file tree's insertion reach no hidden pane (codex major 3)", () => {
  const world = () => {
    const d = dept(1, X, pane(11, "master"));
    const st = { id: 2, name: "Codex", socket: X, tree: pane(-1, "reviewer-codex") }; // Codex 13 exited: a waiting slot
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
    const a = baseTab(1), b = codexTab(2, undefined, 13);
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
    const a = baseTab(1, pane(90)), b = codexTab(2, undefined, 13);
    const w = world([a, b], 1, { "": [row(13, "reviewer-codex", "codex"), row(90, null)] });
    w.h.api.render(); // the Codex tab B is shown
    w.h.target.focusedSid = 90; // a later write of the focus, after render() checked it
    w.cdItem()?.action();
    await w.h.api.actionClose();
    w.h.noSetupFaults();
    expect(w.closed).toEqual([]);
    expect(w.sent).toEqual([]);
  });

});

describe("U3 the start's fallback shell goes to the tab it was made for (codex major 4)", () => {
  /** start() is one long function: the fallback block (from the end of the empty-tab fill loop to the first render) is cut out
   *  by two text anchors and run as its own async function, so the real code runs with a delayed create. */
  const startText = SRC.slice(SRC.indexOf("async function start() {"), SRC.indexOf("async function pullUpdateAttemptReport"));
  const fallbackSrc = () => {
    const fill = startText.indexOf("if (collectSids(ws.tree).length || liveBySock");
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

  test("U3a [R] the create for the empty department tab A is pending, the owner selects the Codex tab B, the create ends: the shell is in A, B keeps exactly its one pane, B stays selected", async () => {
    const a = dept(1, undefined, null), b = codexTab(2, X, 13);
    const w = world([a, b], 0);
    const run = w.api.__startFallback({});
    await w.until(() => w.gates.length === 1);
    w.target.activeWs = 1; // the owner clicked the Codex tab while the shell was being made
    w.gates[0].resolve(90);
    await run;
    expect(w.missing).toEqual([]);
    expect(sidsOf(a.tree)).toEqual([90]);
    expect(sidsOf(b.tree)).toEqual([13]);
    expect(w.target.activeWs).toBe(1);
  });

  test("U3b [R] the same with B holding the SAME number as the new shell: B's pane is not doubled", async () => {
    const a = dept(1, undefined, null), b = codexTab(2, X, 13);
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
    const a = dept(1, undefined, null), b = codexTab(2, X, 13);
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
    const a = dept(1, undefined, null), b = codexTab(2, X, 13);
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
    const a = dept(1, undefined, null), b = codexTab(2, X, 13);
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

describe("U4 the name of a department", () => {
  const nameOf = (workspaces: Any[], socket: string, registry: string) => {
    const { api, missing } = build({ ...WR, workspaces }, ["ownerNamedDept"]);
    const out = api.ownerNamedDept(socket, registry);
    expect(missing).toEqual([]);
    return out;
  };

  test("U4c [G] the department tab renamed alone: its name (the base's rule)", () => {
    const d = dept(1, X, pane(11, "master"), { name: "Ops", nameByUser: true }), s = codexTab(2, X, 13);
    expect(nameOf([d, s], X, "dept-x")).toBe("Ops");
  });
});
