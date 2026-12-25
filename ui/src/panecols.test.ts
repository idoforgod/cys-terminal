// 0157-PANES (the owner, 2026-12-24: the contexts in the panes do not fit the pane window by themselves) — the numbers.
// Replaces the MINCOLS cases of 0.15.6 (at least 80 columns; which wheel turn moves the pane sideways): they demanded the wrong picture.
import { describe, it, expect } from "bun:test";
import * as panecols from "./panecols";

// eslint-disable-next-line @typescript-eslint/no-explicit-any
const m = panecols as any;

describe("cellsHeld — the whole cells a length holds, no floor", () => {
  for (const [room, cell, least, held] of [[156, 7.8125, 2, 19], [396, 7.8125, 2, 50], [64, 8, 2, 8], [464, 8, 2, 58], [632, 8, 2, 79], [640, 8, 2, 80], [1120, 8, 2, 140], [639.9, 8, 2, 79]]) {
    it(`${room} pixels, a cell of ${cell}: ${held}`, () => expect(m.cellsHeld?.(room, cell, least)).toBe(held));
  }
  it("never fewer than xterm takes (2 columns, 1 row)", () => {
    expect([m.cellsHeld?.(3, 8, 2), m.cellsHeld?.(0, 16, 1)]).toEqual([2, 1]);
  });
  it("the floor of 80 and the sideways wheel are gone", () => {
    expect(["PANE_MIN_COLS", "paneCols", "withColumnFloor", "sidewaysWheel"].filter((n) => n in m)).toEqual([]);
  });
});
