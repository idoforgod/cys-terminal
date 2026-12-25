// 0157-PANES (the owner, 2026-12-24: the contexts in the panes do not fit the pane window by themselves) — what main.ts really sends to
// the daemon. The MINCOLS form of this file (0.15.6: never fewer than 80 columns, the rest reached by a sideways turn) is turned round.
// The lines of main.ts are cut out and run as they are (the way of b230scroll.test.ts). The fit addon is a stand-in with the rules of
// @xterm/addon-fit 0.10.0: fit() asks this.proposeDimensions(), does nothing without numbers, and resizes only when a number changed;
// its own numbers keep 15 pixels free for a scroll bar and count the padding of the host as room.
// Limit: the look needs a browser engine; it is not proven here (0157-PANES: seen in a browser build with panes of 160 and 400 pixels).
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
  const term = {
    rows: 35, cols: 120, _core: { _renderService: { dimensions: { device: { cell: { width: CELL.w * 2, height: CELL.h * 2 } } } } },
    resize(c: number, r: number) { resized.push(`${c}x${r}`); term.cols = c; term.rows = r; },
  };
  const pad = 2, dpr = 2; // style.css: .pane .term-host { padding: 2px }
  const termHost = {
    offsetWidth: columns * CELL.w + 2 * pad, offsetHeight: rows * CELL.h + 2 * pad,
    getBoundingClientRect: () => ({ width: termHost.offsetWidth, height: termHost.offsetHeight }),
    ownerDocument: { defaultView: { devicePixelRatio: dpr, getComputedStyle: () => ({ paddingLeft: `${pad}px`, paddingRight: `${pad}px`, paddingTop: `${pad}px`, paddingBottom: `${pad}px` }) } },
  };
  class FitAddon {
    proposeDimensions() { return { cols: Math.max(2, Math.floor((termHost.offsetWidth - 15) / CELL.w)), rows: Math.max(1, Math.floor(termHost.offsetHeight / CELL.h)) }; }
    fit() {
      const d = this.proposeDimensions();
      if (!d || isNaN(d.cols) || isNaN(d.rows)) return;
      if (term.rows !== d.rows || term.cols !== d.cols) term.resize(d.cols, d.rows);
    }
  }
  const fit = run(cut("  const fit = ", ";\n"), "fit", { ...panecols, FitAddon, term, termHost });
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
  const width = (c: number) => { termHost.offsetWidth = c * CELL.w + 2 * pad; };
  return { rt, sent, resized, order, fitPane: () => fitPane(rt), width, turn: (c: number) => { width(c); fire(); due?.(); due = undefined; } };
}

describe("fitPane — what goes to resize_surface", () => {
  for (const [columns, cols] of [[8, 8], [20, 20], [50, 50], [58, 58], [79, 79], [80, 80], [140, 140]]) {
    it(`a pane that holds ${columns} columns and 40 rows: exactly ${cols} columns and 40 rows`, () => {
      const p = pane(columns);
      p.fitPane();
      expect(p.sent).toEqual([{ rows: 40, cols }]);
      expect({ cols: p.rt.term.cols, rows: p.rt.term.rows }).toEqual({ cols, rows: 40 });
    });
  }
  it("a narrow pane gets its number in ONE step", () => {
    const p = pane(8);
    p.fitPane();
    expect(p.resized).toEqual(["8x40"]);
  });
  it("the reading line is still kept around the fit, then the jump to the bottom, then the daemon", () => {
    const p = pane(8);
    p.fitPane();
    expect(p.order).toEqual(["keep", "kept", "snap", "resize_surface"]);
  });
  it("a hidden pane (under 60 pixels wide or 40 high) sends nothing and keeps its terminal", () => {
    const thin = pane(6), low = pane(100, 2);
    thin.fitPane(); low.fitPane();
    expect([thin.sent, low.sent, thin.resized, low.resized]).toEqual([[], [], [], []]);
  });
});

describe("the drag of the side bar", () => {
  it("the terminal follows the pane at every width, wide and narrow; the same number does not go twice", () => {
    const p = pane(140);
    for (const c of [140, 140, 120, 120, 100, 80, 70, 58, 58, 41, 20, 9, 81]) p.turn(c);
    expect(p.sent.map((s) => s.cols)).toEqual([140, 120, 100, 80, 70, 58, 41, 20, 9, 81]);
  });
  it("the end of the drag (and every render) sends once even when nothing changed: it puts back a size that someone else gave the terminal", () => {
    const p = pane(58);
    p.turn(58); p.turn(58); p.fitPane();
    expect(p.sent).toEqual([{ rows: 40, cols: 58 }, { rows: 40, cols: 58 }]);
  });
  it("a resize that did not arrive is sent again at the next turn", async () => {
    const p = pane(58, 40, { send: () => Promise.reject(new Error("daemon away")) });
    p.turn(58);
    await Promise.resolve(); await Promise.resolve();
    p.turn(58);
    expect(p.sent.length).toBe(2);
  });
});

describe("no hidden part", () => {
  it("the host of the terminal does not scroll", () => {
    const rule = /\.pane \.term-host \{([^}]*)\}/.exec(CSS)?.[1] ?? "";
    expect({ rule, found: rule !== "", overflow: /overflow/.test(rule) }).toEqual({ rule, found: true, overflow: false });
    expect(CSS).not.toContain(".term-host::-webkit-scrollbar");
  });
  it("no wheel turn is taken away from xterm to move the pane sideways", () => {
    expect(SRC).not.toContain("sidewaysWheel");
  });
  it("every way the pane changes its size ends in fitPane: both font changes, the end of the drag, render (tab change, start with a saved layout), the side bar", () => {
    const has = (head: string, end: string) => cut(head, end).includes("fitPane(rt)");
    expect({
      zoom: has("function applyZoom(", "\n}\n"), face: has("function applyFontFace(", "\n}\n"), drag: has("function attachDividerDrag(", "\n}\n"),
      render: has("function render() {", "\n}\n"), all: has("function refitAllPanes(", "\n}\n"),
    }).toEqual({ zoom: true, face: true, drag: true, render: true, all: true });
  });
});
