// 0156-MINCOLS (CEO A7430b): a narrow pane no longer makes a narrow terminal — what main.ts really sends to the daemon.
// The lines of main.ts are cut out and run as they are (the way of b230scroll.test.ts). The fit addon is a stand-in with the rules of
// @xterm/addon-fit 0.10.0: fit() asks this.proposeDimensions(), does nothing without numbers, and resizes only when a number changed.
// Limit: the look (the left part shown, the sideways turn, no last row covered) needs a browser engine; it is not proven here.
import { describe, it, expect } from "bun:test";
import { readFileSync } from "node:fs";
import * as panecols from "./panecols";

declare const Bun: { Transpiler: new (o: { loader: "ts" }) => { transformSync(code: string): string } };

const SRC = readFileSync(new URL("./main.ts", import.meta.url), "utf-8");
const CSS = readFileSync(new URL("./style.css", import.meta.url), "utf-8");
const tr = new Bun.Transpiler({ loader: "ts" });

/** The one piece of main.ts from `head` to the first `end` behind it. */
function cut(head: string, end: string): string {
  const a = SRC.indexOf(head);
  expect({ head, found: a >= 0, once: SRC.indexOf(head, a + 1) < 0 }).toEqual({ head, found: true, once: true });
  const b = SRC.indexOf(end, a);
  expect({ head, end: b > a }).toEqual({ head, end: true });
  return SRC.slice(a, b + end.length);
}
// eslint-disable-next-line @typescript-eslint/no-explicit-any
type Any = any;
function run(code: string, ret: string, scope: Record<string, unknown>): Any {
  return new Function("__scope", `with (__scope) {\n${tr.transformSync(code)}\nreturn ${ret};\n}`)(Object.assign(Object.create(null), scope));
}

const CELL = { w: 8, h: 16 };
function pane(columns: number, rows = 40, o: { send?: () => Promise<void> } = {}) {
  const sent: { rows: number; cols: number }[] = [];
  const resized: string[] = [];
  const term = { rows: 35, cols: 120, resize(c: number, r: number) { resized.push(`${c}x${r}`); term.cols = c; term.rows = r; } };
  const termHost = { offsetWidth: columns * CELL.w, offsetHeight: rows * CELL.h };
  class FitAddon {
    proposeDimensions() { return { cols: Math.max(2, Math.floor(termHost.offsetWidth / CELL.w)), rows: Math.max(1, Math.floor(termHost.offsetHeight / CELL.h)) }; }
    fit() {
      const d = this.proposeDimensions();
      if (!d || isNaN(d.cols) || isNaN(d.rows)) return;
      if (term.rows !== d.rows || term.cols !== d.cols) term.resize(d.cols, d.rows);
    }
  }
  const fit = run(cut("  const fit = ", ";\n"), "fit", { ...panecols, FitAddon });
  const order: string[] = [];
  const rt = {
    termHost, term, fit, socket: "sock", sid: 7,
    keepReadingLine: (change: () => void) => { order.push("keep"); change(); order.push("kept"); },
    snapToBottom: () => order.push("snap"),
  };
  const invoke = (cmd: string, a: { rows: number; cols: number }) => { order.push(cmd); sent.push({ rows: a.rows, cols: a.cols }); return (o.send ?? (() => Promise.resolve()))(); };
  const fitPane = run(cut("function fitPane(", "\n}\n"), "fitPane", { invoke }) as (rt: Any, ...more: Any[]) => void;
  /** The real observer lines of makePane; `turn(columns)` = the pane got this width and the 60 ms are over. */
  let fire = () => {}, due: (() => void) | undefined;
  run(cut("  let resizeTimer: number | undefined;", "observer.observe(termHost);\n"), "observer", {
    rt, termHost, fitPane, clearTimeout: () => { due = undefined; },
    window: { setTimeout: (f: () => void, ms: number) => { expect(ms).toBe(60); due = f; return 1; } },
    ResizeObserver: class { constructor(f: () => void) { fire = f; } observe() {} },
  });
  const width = (c: number) => { termHost.offsetWidth = c * CELL.w; };
  return { rt, sent, resized, order, fitPane: () => fitPane(rt), width, turn: (c: number) => { width(c); fire(); due?.(); due = undefined; } };
}

describe("fitPane — what goes to resize_surface", () => {
  for (const [columns, cols] of [[8, 80], [58, 80], [79, 80], [80, 80], [140, 140]]) {
    it(`a pane of ${columns} columns and 40 rows: ${cols} columns, rows as they fit`, () => {
      const p = pane(columns);
      p.fitPane();
      expect(p.sent).toEqual([{ rows: 40, cols }]);
      expect({ cols: p.rt.term.cols, rows: p.rt.term.rows }).toEqual({ cols, rows: 40 });
    });
  }
  it("a narrow pane goes to the floor in ONE step (never 120 -> 8 -> 80: that would wrap everything once)", () => {
    const p = pane(8);
    p.fitPane();
    expect(p.resized).toEqual(["80x40"]);
  });
  it("the reading line is still kept around the fit, then the jump to the bottom, then the daemon", () => {
    const p = pane(8);
    p.fitPane();
    expect(p.order).toEqual(["keep", "kept", "snap", "resize_surface"]);
  });
  it("a hidden pane (under 60 pixels wide or 40 high) sends nothing and keeps its terminal", () => {
    const thin = pane(7), low = pane(100, 2);
    thin.fitPane(); low.fitPane();
    expect([thin.sent, low.sent, thin.resized, low.resized]).toEqual([[], [], [], []]);
  });
});

describe("the drag of the side bar", () => {
  it("below the floor the number does not change: one resize, not one after another", () => {
    const p = pane(58);
    for (const c of [58, 50, 41, 33, 20, 9]) p.turn(c);
    expect(p.sent).toEqual([{ rows: 40, cols: 80 }]);
  });
  it("above the floor every new number goes out, the same number does not go twice", () => {
    const p = pane(140);
    for (const c of [140, 140, 120, 120, 100, 80, 70, 60, 81]) p.turn(c);
    expect(p.sent.map((s) => s.cols)).toEqual([140, 120, 100, 80, 81]);
  });
  it("the end of the drag (and every render) sends once even when nothing changed: it puts back a size that someone else gave the terminal", () => {
    const p = pane(58);
    p.turn(58); p.turn(50); p.fitPane();
    expect(p.sent).toEqual([{ rows: 40, cols: 80 }, { rows: 40, cols: 80 }]);
  });
  it("a resize that did not arrive is sent again at the next turn", async () => {
    const p = pane(58, 40, { send: () => Promise.reject(new Error("daemon away")) });
    p.turn(58);
    await Promise.resolve(); await Promise.resolve();
    p.turn(50);
    expect(p.sent.length).toBe(2);
  });
});

describe("the hidden part can be reached", () => {
  it("the host of the terminal scrolls sideways only", () => {
    const rule = /\.pane \.term-host \{([^}]*)\}/.exec(CSS)?.[1] ?? "";
    expect({ rule, sideways: /overflow:\s*auto hidden/.test(rule) }).toEqual({ rule, sideways: true });
  });
  it("a sideways turn does not reach xterm while a part is hidden (xterm cancels every turn when a full-screen program has the mouse); all else does", () => {
    const seen: { f: (e: Any) => void; o: Any }[] = [];
    const host = { scrollWidth: 640, clientWidth: 300, addEventListener: (_: string, f: (e: Any) => void, o: Any) => seen.push({ f, o }) };
    const has = SRC.includes("  // MINCOLS: sideways");
    expect({ has }).toEqual({ has: true });
    run(cut("  // MINCOLS: sideways", "{ capture: true, passive: true },\n  );\n"), "0", { ...panecols, termHost: host });
    expect(seen.map((s) => s.o)).toEqual([{ capture: true, passive: true }]);
    const stopped = (deltaX: number, deltaY: number, shiftKey = false) => { let n = 0; seen[0].f({ deltaX, deltaY, shiftKey, stopPropagation: () => { n++; } }); return n; };
    expect([stopped(30, 2), stopped(0, 53, true), stopped(0, 53), stopped(3, -40)]).toEqual([1, 1, 0, 0]);
    host.scrollWidth = 300; // nothing hidden: a pane at or above the floor
    expect([stopped(30, 2), stopped(0, 53, true)]).toEqual([0, 0]);
  });
});
