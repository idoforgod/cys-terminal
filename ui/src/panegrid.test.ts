// 0157-PANES part 2 (the owner, 2026-12-24): at most three panes stand side by side: three from 240 columns on (80 each), two from 120 (60 each), else one, and the rest goes
// into rows of equal height: the master keeps the left column alone, every other seat has a cell of its own. A Codex seat therefore shares nothing
// with gemini or the CSO, and it stands INSIDE the workspace of its own department (0.15.6 gave it an entry of its own in the list, P17).
// The pure part is seatlayout.ts; the wiring is cut out of main.ts and run as it is (the way of seattab.test.ts and csosidewiring.test.ts).
import { describe, expect, test as bunTest } from "bun:test";
import { readFileSync } from "node:fs";
import * as SL from "./seatlayout";
import type { LNode, RoleOf } from "./seatlayout";

declare const Bun: { Transpiler: new (o: { loader: "ts" }) => { transformSync(s: string): string } };
// eslint-disable-next-line @typescript-eslint/no-explicit-any
type Any = any;
const sl = SL as Any; // new names are read from the module object, so the file also loads on the old code
const SRC = readFileSync(new URL("./main.ts", import.meta.url), "utf-8");
const TS = new Bun.Transpiler({ loader: "ts" });
const S = "/fixture/dept-x/cys.sock";
/** every test begins and ends with three across */
const test = (name: string, body: () => void | Promise<void>) => bunTest(name, async () => { try { await body(); } finally { sl.setAcross?.(3); } });

// ---------- the picture (as renderNode draws it: a waiting place that is not shown gives its room to its neighbour) ----------
type Rect = { x: number; y: number; w: number; h: number };
const round = (n: number) => Math.round(n * 10000) / 10000;
const has = (t: LNode): boolean => (t.type === "pane" ? t.sid > 0 : has(t.a) || has(t.b));
function picture(t: LNode | null, holes = false, r: Rect = { x: 0, y: 0, w: 1, h: 1 }, out: Record<number, Rect> = {}): Record<number, Rect> {
  if (!t) return out;
  if (t.type === "pane") { out[t.sid] = { x: round(r.x), y: round(r.y), w: round(r.w), h: round(r.h) }; return out; }
  if (!holes && has(t) && !has(t.a)) return picture(t.b, holes, r, out);
  if (!holes && has(t) && !has(t.b)) return picture(t.a, holes, r, out);
  const q = t.ratio ?? 0.5;
  picture(t.a, holes, t.dir === "row" ? { ...r, w: r.w * q } : { ...r, h: r.h * q }, out);
  picture(t.b, holes, t.dir === "row" ? { ...r, x: r.x + r.w * q, w: r.w * (1 - q) } : { ...r, y: r.y + r.h * q, h: r.h * (1 - q) }, out);
  return out;
}
const box = (x: number, y: number, w: number, h: number): Rect => ({ x: round(x), y: round(y), w: round(w), h: round(h) });
const pane = (sid: number, role?: string): Any => ({ type: "pane", sid, ...(role ? { role } : {}) });
const row = (a: Any, b: Any, ratio?: number): Any => ({ type: "split", dir: "row", ...(ratio === undefined ? {} : { ratio }), a, b });
const col = (a: Any, b: Any, ratio?: number): Any => ({ type: "split", dir: "col", ...(ratio === undefined ? {} : { ratio }), a, b });
const thinnest = (t: LNode | null) => Math.min(...Object.values(picture(t)).map((r) => r.w));
function perms<T>(xs: T[]): T[][] {
  return xs.length <= 1 ? [xs] : xs.flatMap((x, i) => perms([...xs.slice(0, i), ...xs.slice(i + 1)]).map((p) => [x, ...p]));
}

// 1 master · 2 worker · 3 gemini · 4 CSO · 5 reviewer-codex · 6 a Codex worker
const ROLE: Record<number, string> = { 1: "master", 2: "worker", 3: "reviewer-gemini", 4: "cso", 5: "reviewer-codex", 6: "worker-codex" };
const roleOf: RoleOf = (s) => ROLE[s] ?? null;
const f = 1 / 3;
/** the owner's own team of five on his screen */
const FIVE: Record<number, Rect> = { 1: box(0, 0, f, 1), 2: box(f, 0, f, 0.5), 3: box(2 * f, 0, f, 0.5), 5: box(f, 0.5, f, 0.5), 4: box(2 * f, 0.5, f, 0.5) };
const arrive = (order: number[], manual = false, start: LNode | null = null): LNode => {
  let t = start;
  const here = new Set<number>(start ? Object.keys(picture(start)).map(Number) : []);
  for (const s of order) { here.add(s); t = SL.placeSeatSafe(t, s, (x) => (here.has(x) ? (ROLE[x] ?? `worker-${x}`) : undefined), manual); }
  return t as LNode;
};

describe("G the grid", () => {
  test("G1 the team of five, three across: the master alone in the left third, four seats of one third by one half; Codex shares its cell with nobody", () => {
    expect(picture(SL.roleLayout([4, 1, 3, 5, 2], roleOf))).toEqual(FIVE);
  });
  test("G2 the five arrive in any of the 120 orders: the same picture as 「정렬」", () => {
    const wrong = perms([1, 2, 3, 4, 5]).filter((o) => JSON.stringify(picture(arrive(o))) !== JSON.stringify(FIVE));
    expect(wrong).toEqual([]);
  });
  test("G3 two across: the master's third and one column for all others, equal heights", () => {
    sl.setAcross(2);
    expect(picture(SL.roleLayout([4, 1, 3, 5, 2], roleOf))).toEqual({ 1: box(0, 0, f, 1), 2: box(f, 0, 2 * f, 0.25), 3: box(f, 0.25, 2 * f, 0.25), 5: box(f, 0.5, 2 * f, 0.25), 4: box(f, 0.75, 2 * f, 0.25) });
  });
  test("G4 one across: the master's third and one column beside it; without a master one column, everybody the full width", () => {
    sl.setAcross(1);
    expect(picture(SL.roleLayout([4, 1, 3], roleOf))).toEqual({ 1: box(0, 0, f, 1), 3: box(f, 0, 2 * f, 0.5), 4: box(f, 0.5, 2 * f, 0.5) });
    expect(picture(SL.roleLayout([4, 2, 3], roleOf))).toEqual({ 2: box(0, 0, 1, f), 3: box(0, f, 1, f), 4: box(0, 2 * f, 1, f) });
  });
  test("G5 a department of eleven: five rows of equal height, nobody under one third, the master still alone", () => {
    const p = picture(arrive([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]));
    expect(p[1]).toEqual(box(0, 0, f, 1));
    expect(Object.entries(p).filter(([s, r]) => s !== "1" && (r.w !== round(f) || r.h !== 0.2))).toEqual([]);
    expect(Object.keys(p).length).toBe(11);
  });
  test("G6 a row that is not full spreads over the whole right part; the rows keep equal heights", () => {
    const p = picture(arrive([1, 2, 6, 3]));
    expect([p[2], p[6], p[3]]).toEqual([box(f, 0, f, 0.5), box(2 * f, 0, f, 0.5), box(f, 0.5, 2 * f, 0.5)]);
  });
  test("G7 a tab without a master (the owner's own shells): the same grid over the whole width, never a chain of halves", () => {
    let t: LNode | null = null;
    for (const s of [21, 22, 23, 24, 25]) { t = SL.placeSeatSafe(t, s, () => null, false); expect(thinnest(t)).toBeGreaterThanOrEqual(round(f)); }
    expect(picture(t)).toEqual({ 21: box(0, 0, f, 0.5), 22: box(f, 0, f, 0.5), 23: box(2 * f, 0, f, 0.5), 24: box(0, 0.5, 0.5, 0.5), 25: box(0.5, 0.5, 0.5, 0.5) });
  });
  test("G8 a seat dies: its waiting place borrows half a neighbour's cell; hidden, the four that live stand as four do; the seat that comes back completes the five again", () => {
    const held = SL.anchorHeadSafe(SL.holdPane(SL.roleLayout([1, 2, 3, 4, 5], roleOf), 5, -1), roleOf) as LNode;
    expect(picture(held)).toEqual({ 1: box(0, 0, f, 1), 2: box(f, 0, f, 0.5), 3: box(2 * f, 0, f, 0.5), 4: box(f, 0.5, 2 * f, 0.5) });
    expect(picture(held, true)[-1]).toEqual(box(2 * f, 0.25, f, 0.25));
    const back: RoleOf = (s) => (s === 15 ? "reviewer-codex" : roleOf(s));
    const plan = SL.adoptSeat([{ socket: S, tree: held, layoutManual: false }], S, 15, "reviewer-codex", back)!;
    expect(plan.boundHole).toBe(-1);
    const { 15: again, ...rest } = picture(plan.tree);
    expect({ ...rest, 5: again }).toEqual(FIVE);
  });
  test("G9 after a restart of the service every place waits: the places stand in the grid as the seats would", () => {
    const wait: Any = JSON.parse(JSON.stringify(SL.roleLayout([1, 2, 3, 4, 5], roleOf)).replace(/"sid":(\d)/g, '"sid":-$1'));
    const p = picture(SL.anchorHeadSafe(wait, () => undefined), true);
    expect(Object.fromEntries(Object.entries(p).map(([s, r]) => [-Number(s), r]))).toEqual(FIVE);
  });
  test("G10 a tree that stands right comes back as the same object (nothing to draw)", () => {
    const t = SL.roleLayout([1, 2, 3, 4, 5], roleOf);
    expect(SL.anchorHeadSafe(t, roleOf)).toBe(t);
    expect(SL.anchorHeadSafe(t, () => undefined)).toBe(t);
  });
});

describe("N how many stand side by side: three with 80 columns each, two with 60 each, else one", () => {
  /** the widths renderNode gives k panes side by side (row(1/k, a, row(1/(k-1), b, …)), a divider of 1 px in every split, 2 px of padding on both sides of a terminal) */
  const columns = (px: number, k: number, cell: number): number[] => {
    if (k === 1) return [Math.floor((px - 4) / cell)];
    const room = px - 1;
    return [Math.floor((room / k - 4) / cell), ...columns(room - room / k, k - 1, cell)];
  };
  test("N1 every width from 100 to 4200 px at three cell widths: nobody of three gets under 80 columns, nobody of two under 60, and one more would not have fitted", () => {
    const bad: string[] = [];
    for (const cell of [6.02, 7.8, 9.63]) for (let px = 100; px <= 4200; px++) {
      const k = sl.acrossFor(px, cell);
      const need = (n: number) => (n > 2 ? 80 : 60);
      if (k > 1 && Math.min(...columns(px, k, cell)) < need(k)) bad.push(`${px}/${cell}: ${k} across is too many`);
      if (k < 3 && Math.min(...columns(px - 6, k + 1, cell)) >= need(k + 1)) bad.push(`${px}/${cell}: ${k + 1} would fit`);
    }
    expect(bad).toEqual([]);
  });
  test("N2 the owner's screen of 249 columns: three; 200 and half of his screen: two; under 120: one; a wall of screens: still three", () => {
    expect([sl.acrossFor(249 * 7.8, 7.8), sl.acrossFor(200 * 7.8, 7.8), sl.acrossFor(125 * 7.8, 7.8), sl.acrossFor(119 * 7.8, 7.8), sl.acrossFor(1000 * 7.8, 7.8)]).toEqual([3, 2, 2, 1, 3]);
  });
  test("N3 no width yet (a hidden window, no font): no answer, and what was known stays", () => {
    for (const [px, cell] of [[0, 7.8], [900, 0], [NaN, 7.8], [900, NaN]]) expect(sl.acrossFor(px, cell)).toBe(0);
    expect([sl.setAcross(2), sl.setAcross(2), sl.setAcross(0), sl.setAcross(7)]).toEqual([true, false, false, false]);
    expect(picture(SL.roleLayout([2, 3, 5], roleOf))[2].w).toBe(0.5); // two across, a tab without a master
  });
});

describe("O layouts of 0.15.5 and 0.15.6 at the first start", () => {
  test("O1 master | worker | worker | gemini, codex, CSO in thirds (0.15.5): the grid", () => {
    const old = row(pane(1, "master"), row(pane(2, "worker"), col(pane(3, "reviewer-gemini"), col(pane(5, "reviewer-codex"), pane(4, "cso"), 0.5), f), 0.5), f);
    expect(SL.looksManual(old)).toBe(false);
    expect(picture(SL.anchorHeadSafe(old, () => undefined))).toEqual(FIVE);
  });
  test("O2 a chain of halves of plain shells (New pressed five times): the same object comes back, as in 0.15.6", () => {
    let t: LNode = pane(21);
    for (const s of [22, 23, 24, 25]) t = SL.legacyAppend(t, s);
    expect(SL.anchorHeadSafe(t, () => null)).toBe(t);
  });
  test("O3 plain shells the owner split himself: the same object comes back, however many stand side by side at the start", () => {
    for (const t of [row(pane(21), pane(22)), row(pane(21), col(pane(22), pane(23)))]) for (const n of [3, 2, 1]) {
      sl.setAcross(n);
      expect(SL.anchorHeadSafe(t, () => null)).toBe(t);
    }
  });
});

describe("H a tab the owner arranged himself stays his", () => {
  const mine = () => row(pane(1, "master"), row(pane(2, "worker"), col(pane(3, "reviewer-gemini"), pane(4, "cso"), 0.7), 0.6), 0.41);
  test("H1 a new seat takes the lower half of the largest pane that is no master; every other pane keeps its place and size", () => {
    const before = picture(mine()), p = picture(arrive([5], true, mine()));
    expect([p[1], p[3], p[4]]).toEqual([before[1], before[3], before[4]]);
    expect([p[2], p[5]]).toEqual([{ ...before[2], h: 0.5 }, { ...before[2], y: 0.5, h: 0.5 }]);
  });
  test("H2 eight seats more: nobody gets narrower than before", () => {
    expect(thinnest(arrive([5, 6, 7, 8, 9, 10, 11, 12], true, mine()))).toBe(thinnest(mine()));
  });
  test("H3 only the master stands there: the new seat gets the right part", () => {
    expect(picture(arrive([2], true, pane(1, "master")))).toEqual({ 1: box(0, 0, f, 1), 2: box(f, 0, 2 * f, 1) });
  });
  test("H4 a waiting place nobody sees is not the largest pane", () => {
    const t = arrive([5], true, row(pane(1, "master"), row(pane(-1, "worker"), pane(2, "worker"), 0.9), 0.41));
    expect(picture(t)[5]).toEqual(box(0.41, 0.5, 0.59, 0.5));
  });
});

// ---------- layouts saved by 0.15.6 ----------
const deptTree = () => row(pane(1, "master"), row(pane(2, "worker"), col(pane(3, "reviewer-gemini"), pane(4, "cso"))), f);
const dept = (extra: Any = {}): Any => ({ id: 2, name: "부서 A", socket: S, layoutManual: false, tree: deptTree(), ...extra });
const seatTab = (id: number, sid: number, extra: Any = {}): Any => ({ id, name: ROLE[sid] ?? "Codex", socket: S, seat: true, layoutManual: false, tree: pane(sid, ROLE[sid]), ...extra });
const sids = (t: LNode | null): number[] => Object.keys(picture(t, true)).map(Number).sort((a, b) => a - b);
const fnOf = (n: string) => { const i = SRC.search(new RegExp(`\\n(async )?function ${n}\\(`)); if (i < 0) throw new Error(`main.ts has no function ${n}`); return SRC.slice(i + 1, SRC.indexOf("\n}\n", i) + 2); };

/** The real lines of start() that read the saved layout, up to the counters. */
function load(saved: Any, px = 2000): { workspaces: Any[]; activeWs: number; oldTabs?: number[] } {
  const a = SRC.indexOf('  try {\n    const saved = JSON.parse(localStorage.getItem(LAYOUT_KEY) ?? "null");');
  const b = SRC.indexOf("  // 카운터 보정:", a);
  expect([a > 0, b > a]).toEqual([true, true]);
  return new Function("SL", "localStorage", "LAYOUT_KEY", "UNTITLED", "root", "cellWidth",
    `with (SL) {\n${TS.transformSync(`let workspaces, groups, activeWs, wsCounter, groupCounter, csoSideDone = false, oldTabs, layoutLoaded = false;\n${fnOf("collectSids")}\n${fnOf("normalizeWorkspaces")}\n${SRC.slice(a, b)}`)}\nreturn { workspaces, activeWs, oldTabs }; }`,
  )(SL, { getItem: () => JSON.stringify(saved) }, "cys-layout-v2", "non title", { clientWidth: px }, () => 8);
}

describe("M a layout saved by 0.15.6 (seat tabs) goes back into its department at the first start", () => {
  const home = { id: 1, name: "본부", tree: pane(9, "master") };
  test("M1 the two seat tabs are gone from the list, both seats stand in the department's tab, none lost, none twice; the selected seat tab leads to that tab", () => {
    const r = load({ workspaces: [home, dept(), seatTab(3, 5), seatTab(4, 6)], active: 2 });
    expect(r.workspaces.map((w) => [w.id, w.name])).toEqual([[1, "본부"], [2, "부서 A"]]);
    expect(sids(r.workspaces[1].tree)).toEqual([1, 2, 3, 4, 5, 6]);
    expect(r.workspaces[r.activeWs].id).toBe(2);
    expect(r.workspaces.some((w) => "seat" in w)).toBe(false);
  });
  test("M2 after the layout pass of the start it is the picture of 「정렬」, also when the daemon has not answered", () => {
    const r = load({ workspaces: [home, dept(), seatTab(3, 5)], active: 0 });
    expect(picture(SL.anchorHeadSafe(r.workspaces[1].tree, () => undefined))).toEqual(FIVE);
  });
  test("M3 another tab was selected, behind the seat tabs: it stays selected", () => {
    const other = { id: 7, name: "부서 B", socket: "/fixture/dept-y/cys.sock", layoutManual: false, tree: pane(1, "master") };
    const r = load({ workspaces: [home, dept(), seatTab(3, 5), other], active: 3 });
    expect(r.workspaces[r.activeWs].id).toBe(7);
  });
  test("M4 a tab the owner arranged himself keeps his proportions; the seat takes the lower half of the largest pane", () => {
    const mine = row(pane(1, "master"), row(pane(2, "worker"), col(pane(3, "reviewer-gemini"), pane(4, "cso"), 0.7), 0.6), 0.41);
    const r = load({ workspaces: [home, dept({ layoutManual: true, tree: mine }), seatTab(3, 5)], active: 1 });
    const p = picture(r.workspaces[1].tree), before = picture(mine);
    expect([p[1], p[3], p[4], r.workspaces[1].layoutManual]).toEqual([before[1], before[3], before[4], true]);
    expect([p[5].w, p[5].h]).toEqual([before[2].w, 0.5]);
  });
  test("M5 a seat that already stands in the department is not put there twice", () => {
    const r = load({ workspaces: [home, dept({ tree: row(deptTree(), pane(5, "reviewer-codex")) }), seatTab(3, 5)], active: 0 });
    expect(sids(r.workspaces[1].tree)).toEqual([1, 2, 3, 4, 5]);
  });
  test("M6 a waiting place (the seat was not running) comes along and keeps its role; a number used twice gets a new one", () => {
    const wait = (sid: number, role: string) => ({ type: "pane", sid, role });
    const r = load({ workspaces: [home, dept({ tree: row(deptTree(), wait(-1, "worker-9")) }), seatTab(3, 5, { tree: wait(-1, "reviewer-codex") })], active: 0 });
    const holes: Any[] = [];
    (function walk(n: Any) { if (n.type === "pane") { if (n.sid < 0) holes.push([n.sid, n.role]); } else { walk(n.a); walk(n.b); } })(r.workspaces[1].tree);
    expect(holes.sort((a, b) => b[0] - a[0])).toEqual([[-1, "worker-9"], [-2, "reviewer-codex"]]);
  });
  test("M7 seat tabs without any ordinary tab of their department: the seats are not lost, they stand together in one ordinary tab", () => {
    const r = load({ workspaces: [home, seatTab(3, 5), seatTab(4, 6)], active: 2 });
    expect(r.workspaces.length).toBe(2);
    expect([r.workspaces[1].socket, r.workspaces[1].name, sids(r.workspaces[1].tree), "seat" in r.workspaces[1]]).toEqual([S, "non title", [5, 6], false]);
    expect(r.workspaces[r.activeWs].id).toBe(r.workspaces[1].id);
  });
  test("M7b ... and a name the owner typed himself stays", () => {
    const r = load({ workspaces: [home, seatTab(3, 5, { name: "Night review", nameByUser: true })], active: 0 });
    expect(r.workspaces[1].name).toBe("Night review");
  });
  test("M8 the head office (no socket) the same way: into the tab with the master", () => {
    const r = load({ workspaces: [{ id: 8, name: "다른 일", tree: pane(20) }, home, { ...seatTab(3, 5), socket: undefined }], active: 2 });
    expect(r.workspaces.map((w) => [w.id, sids(w.tree)])).toEqual([[8, [20]], [1, [5, 9]]]);
    expect(r.activeWs).toBe(1);
  });
  test("M9 an empty department tab takes the seat; a seat tab with nothing in it just goes", () => {
    const r = load({ workspaces: [home, dept({ tree: null }), seatTab(3, 5), seatTab(4, 6, { tree: null })], active: 0 });
    expect(r.workspaces.map((w) => sids(w.tree))).toEqual([[9], [5]]);
  });
  test("M10 a layout without seat tabs is read as before", () => {
    const w = [home, dept()];
    const r = load({ workspaces: w, active: 1 });
    expect(r.workspaces).toEqual(JSON.parse(JSON.stringify(w)).map((x: Any) => ({ ...x, layoutManual: false, socket: x.socket })));
    expect(r.activeWs).toBe(1);
  });
});

/** the real updateAcross and reanchorAuto over a workspace of `px` pixels and a cell of 8 */
const world = (px: number, started = true) => {
  const tabs: Any[] = [
    { id: 2, socket: S, layoutManual: false, tree: SL.roleLayout([1, 2, 3, 4, 5], roleOf) },
    { id: 3, socket: S, layoutManual: true, tree: row(pane(1, "master"), pane(2, "worker"), 0.41) },
  ];
  const root = { clientWidth: px, contains: () => true }, drawn: string[] = [];
  const api = new Function("SL", "root", "workspaces", "started", "cellWidth", "render", "focusedSid", "setFocus", "document",
    `with (SL) {\n${TS.transformSync(`${fnOf("reanchorAuto")}\n${fnOf("updateAcross")}`)}\nreturn updateAcross; }`,
  )(SL, root, tabs, started, () => 8, () => drawn.push("render"), 2, () => drawn.push("focus"), { activeElement: null });
  return { tabs, root, drawn, api };
};

describe("W the wiring in main.ts", () => {
  test("W1 there is no seat tab any more: no code makes one, asks for one or takes one away", () => {
    const code = SRC.split("\n").filter((l) => !/^\s*(\/\/|\/?\*)/.test(l)).map((l) => l.replace(/\s\/\/ .*$/, "")).join("\n");
    expect(code.match(/\w*SeatTabs?\w*|(?<!\bview)\.seat\b|\bseat: true\b|\bshellHome\b/g)?.filter((x) => x !== "mergeSeatTabs") ?? []).toEqual([]);
  });
  test("W2 「정렬」 makes the grid, out of a tab the owner arranged himself too", async () => {
    const ws = { id: 2, socket: S, tree: row(deptTree(), pane(5)), layoutManual: true } as Any;
    const run = new Function("SL", "current", "panes", "paneKey", "invoke", "render",
      `with (SL) {\n${TS.transformSync(`${fnOf("collectSids")}\n${fnOf("actionEqualize")}`)}\nreturn actionEqualize; }`,
    )(SL, () => ws, { has: () => true }, (s: number) => s, async () => ({ surfaces: [1, 2, 3, 4, 5].map((s) => ({ surface_id: s, role: ROLE[s] })) }), () => {});
    await run();
    expect([picture(ws.tree), ws.layoutManual]).toEqual([FIVE, false]);
  });
  test("W3 the window gets narrower, or the file list opens: two across; the tab the owner arranged stays; the focused pane keeps the focus", () => {
    const w = world(1400), mine = JSON.stringify(w.tabs[1].tree);
    w.api();
    expect([picture(w.tabs[0].tree)[1].w, picture(w.tabs[0].tree)[2].h, JSON.stringify(w.tabs[1].tree) === mine]).toEqual([round(f), 0.25, true]);
    expect(w.drawn).toEqual(["render", "focus"]);
    w.root.clientWidth = 2000;
    w.api();
    expect(picture(w.tabs[0].tree)).toEqual(FIVE);
  });
  test("W3b wide, narrow, wide again: a tab of plain shells keeps the split the owner made (Cmd-D)", () => {
    const w = world(2000), two = row(pane(21), pane(22)), three = row(pane(31), col(pane(32), pane(33)));
    w.tabs.push({ id: 4, layoutManual: false, tree: two }, { id: 5, layoutManual: false, tree: three });
    for (const [px, height] of [[900, 0.25], [1400, 0.25], [900, 0.25], [2000, 0.5]]) {
      w.root.clientWidth = px;
      w.api();
      expect(picture(w.tabs[0].tree)[2].h).toBe(height); // the pass did run: the department follows the width
      expect([w.tabs[2].tree, w.tabs[3].tree]).toEqual([two, three]);
    }
  });
  test("W4 the number is the same, or the window has no width: nothing is drawn", () => {
    for (const px of [2000, 2400, 0]) { const w = world(px); w.api(); expect(w.drawn).toEqual([]); }
  });
  test("W5 before the start has ended nothing happens; the start asks before it lays out, and once more at its end", () => {
    const w = world(1400, false);
    w.api();
    expect([w.drawn, sl.setAcross(3)]).toEqual([[], false]);
    const start = SRC.slice(SRC.indexOf("async function start() {"));
    const at = ["setAcross(acrossFor(root.clientWidth, cellWidth()))", "mergeSeatTabs(workspaces", "// ★U3 S5(", "started = true;", "updateAcross();"].map((x) => start.indexOf(x));
    expect([at.every((i) => i > 0), [...at].sort((a, b) => a - b)]).toEqual([true, at]);
  });
  test("W6 it is asked again when the workspace changes its width and when the letters change", () => {
    for (const fn of ["applyZoom", "applyFontFace"]) expect(fnOf(fn)).toContain("updateAcross();");
    expect(/new ResizeObserver\(\(\) => \{[^}]*updateAcross[^}]*\}\)\.observe\(root\);/.test(SRC)).toBe(true);
  });
});

// The owner, 2026-12-24 23:38: 「현재 마스터 창은 손대지 말라. 마스터 창의 자리를 제외하고 나머지 영역에서 좁은 창 대안을 적용해야 한다.」
describe("C the master's column stays as it is at every width; the grid lives in the rest", () => {
  const HIS = box(0, 0, f, 1), WIDTHS = [90, 130, 150, 200, 249, 400]; // columns of the whole area, a letter of 8 px
  /** what is wrong in the right part: outside the right two thirds, an overlap, a gap, or two side by side under 80 columns */
  const wrong = (t: LNode | null, cols: number, head: number[] = [1]): string[] => {
    const all = Object.entries(picture(t)).filter(([s]) => !head.includes(Number(s))).map(([s, r]) => ({ s, ...r }));
    const bad = all.filter((r) => r.x < round(f) || r.x + r.w > 1.001 || r.y + r.h > 1.001).map((r) => `${r.s} is outside`);
    if (Math.abs(all.reduce((n, r) => n + r.w * r.h, 0) - 2 * f) > 0.001) bad.push("a gap or an overlap");
    for (const a of all) for (const b of all) {
      const beside = a.s !== b.s && a.y < b.y + b.h - 0.001 && b.y < a.y + a.h - 0.001;
      if (beside && a.x < b.x + b.w - 0.001 && b.x < a.x + a.w - 0.001) bad.push(`${a.s} over ${b.s}`);
      if (beside && a.w * cols < 80) bad.push(`${a.s} beside ${b.s} with ${Math.floor(a.w * cols)} columns`);
    }
    return bad;
  };
  const resize = (w: ReturnType<typeof world>, cols: number) => { w.root.clientWidth = cols * 8; w.api(); };
  test("C1 every width: his box is the left third, whole height; the others fill the right two thirds, nobody side by side under 80 columns", () => {
    for (const cols of WIDTHS) {
      const w = world(2400);
      resize(w, cols);
      expect([cols, picture(w.tabs[0].tree)[1], wrong(w.tabs[0].tree, cols)]).toEqual([cols, HIS, []]);
    }
  });
  test("C2 wide, narrow, wide again: his box never moves, and the end is the picture of the beginning", () => {
    const w = world(2400);
    for (const cols of [90, 249, 130, 400, 200, 90, 249]) { resize(w, cols); expect([cols, picture(w.tabs[0].tree)[1]]).toEqual([cols, HIS]); }
    expect(picture(w.tabs[0].tree)).toEqual(FIVE);
  });
  test("C3 a shell in his column (Cmd-D, beside him or below him): the column is the same object at every width, also when a seat arrives", () => {
    for (const head of [row(pane(1, "master"), pane(21)), col(pane(1, "master"), pane(21), 0.6)]) {
      const w = world(2400);
      w.tabs[0].tree = row(head, SL.roleLayout([2, 3, 5, 4], roleOf), f);
      for (const cols of [...WIDTHS, 90, 249]) {
        resize(w, cols);
        expect([w.tabs[0].tree.a === head, w.tabs[0].tree.ratio, wrong(w.tabs[0].tree, cols, [1, 21])]).toEqual([true, f, []]);
        const more = SL.placeSeatSafe(w.tabs[0].tree, 7, (x) => (x === 7 ? "worker-7" : roleOf(x)), false) as Any;
        expect([more.a === head, more.ratio, wrong(more, cols, [1, 21])]).toEqual([true, f, []]);
      }
    }
  });
  test("C4 the master comes back, into his waiting place or into a tab without one: the same box", () => {
    for (const cols of WIDTHS) {
      const w = world(2400);
      w.tabs[0].tree = SL.holdPane(w.tabs[0].tree, 1, -1);
      resize(w, cols);
      const back: RoleOf = (x) => (x === 11 ? "master" : roleOf(x));
      const plan = SL.adoptSeat([{ socket: S, tree: w.tabs[0].tree, layoutManual: false }], S, 11, "master", back)!;
      expect([cols, plan.boundHole, picture(plan.tree)[11], wrong(plan.tree, cols, [11])]).toEqual([cols, -1, HIS, []]);
      const fresh = arrive([2, 3, 4, 1]);
      expect([cols, picture(fresh)[1], wrong(fresh, cols)]).toEqual([cols, HIS, []]);
    }
  });
  test("C5 the first start from a layout of 0.15.6 with seat tabs, and one with the CSO in his column: the same box at every width", () => {
    const under = row(col(pane(1, "master"), pane(4, "cso"), 0.75), row(pane(2, "worker"), pane(3, "reviewer-gemini")), f);
    for (const cols of WIDTHS) for (const tree of [deptTree(), under]) {
      const r = load({ workspaces: [{ id: 1, name: "본부", tree: pane(9, "master") }, dept({ tree }), seatTab(3, 5), seatTab(4, 6)], active: 0 }, cols * 8);
      const t = SL.anchorHeadSafe(r.workspaces[1].tree, () => undefined);
      expect([cols, picture(t)[1], sids(t), wrong(t, cols)]).toEqual([cols, HIS, [1, 2, 3, 4, 5, 6], []]);
    }
  });
  test("C6 「정렬」 at every width, and a new seat in a tab he arranged where only the master stands: the same box", () => {
    for (const n of [3, 2, 1]) {
      sl.setAcross(n);
      expect([n, picture(SL.roleLayout([4, 1, 3, 5, 2], roleOf))[1]]).toEqual([n, HIS]);
      expect([n, picture(arrive([2], true, pane(1, "master")))]).toEqual([n, { 1: HIS, 2: box(f, 0, 2 * f, 1) }]);
    }
  });
  test("C7 his column with a shell: a second master stands on top of it, the CSO is taken out of it, and a master on the right comes to the left", () => {
    const head = row(pane(1, "master"), pane(21)), two: RoleOf = (x) => (x === 8 ? "master" : roleOf(x));
    for (const cols of WIDTHS) {
      sl.setAcross(sl.acrossFor(cols * 8, 8));
      const more = SL.placeSeatSafe(row(head, SL.roleLayout([2, 3, 5, 4], roleOf), f), 8, two, false) as Any;
      expect([cols, more.a.b === head, picture(more)[8], wrong(more, cols, [1, 8, 21])]).toEqual([cols, true, box(0, 0, f, 0.75), []]);
      const under = SL.anchorHeadSafe(row(col(head, pane(4, "cso"), 0.75), row(pane(2, "worker"), pane(3, "reviewer-gemini")), f), roleOf) as Any;
      expect([cols, under.a, sids(under), wrong(under, cols, [1, 21])]).toEqual([cols, head, [1, 2, 3, 4, 21], []]);
      const right = SL.anchorHeadSafe(row(head, row(pane(2, "worker"), pane(8, "master")), f), two);
      expect([cols, picture(right)[1], picture(right)[8], wrong(right, cols, [1, 8])]).toEqual([cols, box(0, 0, f, 0.75), box(0, 0.75, f, 0.25), []]);
    }
  });
});

// The tabs 0.15.6 saved as arranged by hand and thin: the new shape once, at the first start (0157-OLDTABS).
describe("H a hand-arranged tab of 0.15.6 with a pane under 60 columns gets the standard shape, once", () => {
  const THIN = () => row(pane(1, "master"), row(pane(2, "worker"), row(pane(3, "reviewer-gemini"), row(pane(5, "reviewer-codex"), pane(4, "cso"), 0.5), 0.2), 0.2), 0.28);
  const ok = (seats: number[]) => ({ ok: true, roles: new Map(seats.map((s) => [s, ROLE[s] ?? null])) });
  const tab = (tree: Any, more: Any = {}): Any => ({ id: 2, name: "부서 A", socket: S, layoutManual: true, tree, ...more });
  /** the real loop of start() over a layout: the way it is read, the loop, and what saveLayout writes */
  //   the area of the panes is `cols` letters of 8 wide, 216 pixels less than the window; the screen has room for `most` of them
  const boot = (saved: Any, live: Record<string, Any> = { [S]: ok([1, 2, 3, 4, 5]) }, cols = 249, most = 249): Any => {
    const r = load(structuredClone(saved), cols * 8);
    const a = SRC.indexOf("  // ★U3 S5("), b = SRC.indexOf("  // ★W-2-d: newSurface 직전", a);
    let text = "";
    new Function("SL", "workspaces", "oldTabs", "csoSideDone", "liveBySock", "root", "cellWidth", "screen", "window", "localStorage",
      `with (SL) {\n${TS.transformSync(`const layoutLoaded = true, LAYOUT_KEY = "k", activeWs = 0, wsCounter = 9, groupCounter = 1; let groups = [];\nconst normalizeWorkspaces = (w) => w, normalizeGroups = (_n, g) => g;\n${fnOf("saveLayout")}\n${SRC.slice(a, b)}\nsaveLayout();`)}\n}`,
    )(SL, r.workspaces, r.oldTabs, saved.csoSide === 1, new Map(Object.entries(live)), { clientWidth: cols * 8 }, () => 8, { availWidth: most * 8 + 216 }, { innerWidth: cols * 8 + 216 }, { setItem: (_k: string, v: string) => { text = v; } });
    return JSON.parse(text);
  };
  const old = (...workspaces: Any[]) => ({ workspaces, active: 0, counter: 9, csoSide: 1 });
  const drag = (saved: Any, i: number, tree: Any): Any => {
    // the real lines of a drag: movePane marks the tab, and the divider's `up` does the same
    const w = structuredClone(saved), ws = w.workspaces[i];
    const line = /oldTabs = oldTabs\?\.filter\([^;]*\);/.exec(SRC.slice(SRC.indexOf("function movePane(")))?.[0] ?? "";
    w.oldTabs = new Function("oldTabs", "ws", `${TS.transformSync(line)}\nreturn oldTabs;`)(w.oldTabs, ws);
    ws.layoutManual = true; ws.tree = tree;
    return w;
  };
  const THIN20 = () => row(pane(1, "master"), row(pane(2, "worker"), row(pane(3, "reviewer-gemini"), row(pane(5, "reviewer-codex"), pane(4, "cso"), 0.9), 0.5), 0.5), 0.2);
  test("H1 the owner's shape (master 0.28, thin columns): the picture of 「정렬」, the mark is off, nobody lost", () => {
    const w = boot(old(tab(THIN()))).workspaces[0];
    expect([picture(w.tree), w.layoutManual, sids(w.tree)]).toEqual([FIVE, false, [1, 2, 3, 4, 5]]);
  });
  test("H2 every pane has 60 columns or more, a waiting place too: the same tree and the same mark", () => {
    for (const t of [row(pane(1, "master"), col(pane(2, "worker"), row(pane(3, "reviewer-gemini"), pane(4, "cso"), 0.45), 0.7), 0.41), row(pane(1, "master"), row(pane(-7, "cso"), pane(2, "worker"), 0.5), 0.3)]) {
      const w = boot(old(tab(t))).workspaces[0];
      expect([w.tree, w.layoutManual]).toEqual([t, true]);
    }
    const t = row(pane(1, "master"), pane(2, "worker"), 0.41);
    expect(SL.widenOnce(t, roleOf, 2000, 8)).toBe(t);
    expect([0.2429, 0.2431].map((q) => { const x = row(pane(1, "master"), pane(2, "worker"), q); return SL.widenOnce(x, roleOf, 2000, 8) === x; })).toEqual([false, true]); // 60 columns and 6 pixels of 2000 = 0.243
  });
  test("H3 once: a tab he drags to 20 columns afterwards is left alone at the second start, also while another tab still waits for its daemon", () => {
    const T = "/x/other.sock", first = boot(old(tab(THIN()), tab(THIN(), { id: 3, socket: T })), { [S]: ok([1, 2, 3, 4, 5]), [T]: { ok: false, roles: new Map() } });
    expect([first.workspaces[0].layoutManual, first.workspaces[1].tree, first.workspaces[1].layoutManual, first.oldTabs]).toEqual([false, THIN(), true, [3]]);
    const second = boot(drag(first, 0, THIN20()), { [S]: ok([1, 2, 3, 4, 5]), [T]: ok([1, 2, 3, 4, 5]) });
    expect([second.workspaces[0].tree, second.workspaces[0].layoutManual]).toEqual([THIN20(), true]);
    expect([picture(second.workspaces[1].tree), second.workspaces[1].layoutManual, second.oldTabs]).toEqual([FIVE, false, []]);
    const mine = boot(drag(first, 1, THIN20()), { [S]: ok([1, 2, 3, 4, 5]), [T]: ok([1, 2, 3, 4, 5]) }); // he drags the waiting tab himself
    expect([mine.workspaces[1].tree, mine.workspaces[1].layoutManual, mine.oldTabs]).toEqual([THIN20(), true, []]);
  });
  test("H4 not to be told now (the daemon silent, a role not known, no width yet): untouched and still to do", () => {
    const bare = row(pane(1), row(pane(2), pane(3), 0.1), 0.28);
    for (const [t, live, cols] of [[THIN(), { ok: false, roles: new Map() }, 249], [bare, ok([1, 2]), 249], [THIN(), ok([1, 2, 3, 4, 5]), 0]] as [Any, Any, number][]) {
      const s = boot(old(tab(t)), { [S]: live }, cols);
      expect([s.workspaces[0].tree, s.workspaces[0].layoutManual, s.oldTabs]).toEqual([t, true, [2]]);
    }
  });
  test("H5 waiting places keep their memory, and the living stand as 「정렬」 puts them", () => {
    const t = row(pane(-9, "reviewer-codex"), row(pane(1, "master"), row(pane(2, "worker"), row(pane(-8, "worker-codex"), row(pane(3, "reviewer-gemini"), pane(4, "cso"), 0.5), 0.2), 0.2), 0.3), 0.1);
    const w = boot(old(tab(t))).workspaces[0];
    expect([picture(w.tree), sids(w.tree), w.layoutManual]).toEqual([picture(SL.roleLayout([1, 2, 3, 4], roleOf)), [-9, -8, 1, 2, 3, 4], false]);
  });
  test("H8 the first start after an update, all seats still waiting: the new shape at once, every place keeps its memory, and the seats come back into it in any order", () => {
    const thin = row(pane(-1, "master"), row(pane(-2, "worker"), row(pane(-3, "reviewer-gemini"), row(pane(-5, "reviewer-codex"), pane(-4, "cso"), 0.5), 0.2), 0.2), 0.28);
    const s = boot(old(tab(thin)), { [S]: ok([]) }), w = s.workspaces[0];
    expect([sids(w.tree), w.layoutManual, s.oldTabs]).toEqual([[-5, -4, -3, -2, -1], false, []]);
    for (const order of [[4, 2, 1, 5, 3], [1, 2, 3, 4, 5], [5, 4, 3, 2, 1]]) {
      let t = w.tree as LNode;
      for (const x of order) t = SL.adoptSeat([{ socket: S, tree: t, layoutManual: false }], S, x, ROLE[x], roleOf)!.tree;
      expect(picture(t)).toEqual(FIVE);
    }
    const some = boot(old(tab(row(pane(1, "master"), row(pane(-7, "cso"), pane(2, "worker"), 0.1), 0.3)))).workspaces[0]; // the living are wide, the waiting one would be thin
    expect([picture(some.tree), sids(some.tree), some.layoutManual]).toEqual([{ 1: box(0, 0, f, 1), 2: box(f, 0, 2 * f, 1) }, [-7, 1, 2], false]);
  });
  test("H9 judged at the widest the panes can have on this screen, not in the window as it opens (1280 pixels, 1064 for the panes, on a screen of 1512)", () => {
    for (const t of [row(pane(1, "master"), pane(2, "worker"), 0.41), row(pane(21), pane(22), 0.4)]) {
      const s = boot(old(tab(t)), { [S]: { ok: true, roles: new Map<number, string | null>([[1, "master"], [2, "worker"], [21, null], [22, null]]) } }, 133, 162);
      expect([s.workspaces[0].tree, s.workspaces[0].layoutManual, s.oldTabs]).toEqual([t, true, []]);
    }
    const w = boot(old(tab(THIN())), undefined, 133, 162).workspaces[0]; // thin on the whole screen too
    expect([picture(w.tree)[1], w.layoutManual, sids(w.tree)]).toEqual([box(0, 0, f, 1), false, [1, 2, 3, 4, 5]]);
  });
  test("H10 judged as it stands after the CSO's own move: a tab that is thin only then gets the standard shape too", () => {
    const s = boot({ ...old(tab(row(col(pane(1, "master"), pane(4, "cso"), 0.75), pane(2, "worker"), 0.55))), csoSide: undefined }, { [S]: ok([1, 2, 4]) }), w = s.workspaces[0];
    expect([picture(w.tree)[1], w.layoutManual, sids(w.tree), s.csoSide]).toEqual([box(0, 0, f, 1), false, [1, 2, 4], 1]);
  });
  test("H6 the CSO's own move still happens once for a tab that stays arranged by hand", () => {
    const t = row(col(pane(1, "master"), pane(4, "cso"), 0.75), pane(3, "reviewer-gemini"), 0.41);
    const first = boot({ ...old(tab(t)), csoSide: undefined }, { [S]: ok([1, 3, 4]) });
    expect([first.workspaces[0].tree, first.workspaces[0].layoutManual, first.csoSide]).toEqual([row(pane(1, "master"), col(pane(3, "reviewer-gemini"), pane(4, "cso"), 0.5), 0.41), true, 1]);
    const back = drag(first, 0, t);
    expect(boot(back, { [S]: ok([1, 3, 4]) }).workspaces[0].tree).toEqual(t);
  });
  test("H7 both places where he arranges a tab by hand take it off the list; a new layout and one of 0.15.6 have none", () => {
    for (const [from, to] of [["function movePane(", "\n}\n"], ["      if (dragged) {", "saveLayout();"]]) { const i = SRC.indexOf(from); expect(SRC.slice(i, SRC.indexOf(to, i)).includes("oldTabs = oldTabs?.filter(")).toBe(true); }
    expect(load(old(tab(THIN()))).oldTabs).toBe(undefined);
    expect(load({ ...old(tab(THIN())), oldTabs: [2] }).oldTabs).toEqual([2]);
  });
});
