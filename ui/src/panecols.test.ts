// 0156-MINCOLS (CEO A7430b): a narrow pane no longer makes a narrow terminal — the numbers.
import { describe, it, expect } from "bun:test";
import * as panecols from "./panecols";

// eslint-disable-next-line @typescript-eslint/no-explicit-any
const m = panecols as any;

describe("paneCols — at least 80 columns, whatever the pane shows", () => {
  for (const [fitted, cols] of [[2, 80], [8, 80], [18, 80], [58, 80], [79, 80], [80, 80], [81, 81], [140, 140], [500, 500]]) {
    it(`a pane of ${fitted} columns: a terminal of ${cols}`, () => expect(panecols.paneCols(fitted)).toBe(cols));
  }
  it("no number (the pane is not laid out) stays no number: the fit addon then does nothing, as before", () => {
    expect(Number.isNaN(panecols.paneCols(NaN))).toBe(true);
  });
  it("the floor is one constant, 80 (FLOOR-CHECK.md: every window is read right from 60 on, 40 loses the footer)", () => {
    expect(m.PANE_MIN_COLS).toBe(80);
  });
});

describe("sidewaysWheel — which wheel turn moves the pane sideways", () => {
  const w = (deltaX: number, deltaY: number, shiftKey = false) => m.sidewaysWheel?.({ deltaX, deltaY, shiftKey });
  it("a sideways push, also with a little up or down in it, and Shift with an ordinary wheel", () => {
    expect([w(30, 0), w(-30, 0), w(-30, 4), w(0, 53, true), w(0, -53, true)]).toEqual([true, true, true, true, true]);
  });
  it("up and down stay with the terminal", () => {
    expect([w(0, 53), w(0, -53), w(4, -30), w(0, 0)]).toEqual([false, false, false, false]);
  });
});
