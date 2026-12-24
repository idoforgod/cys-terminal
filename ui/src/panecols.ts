// panecols.ts — how many columns a terminal gets (0156-MINCOLS · CEO A7430b). Pure: no DOM, no xterm import.
//
// A side pane used to make a terminal of 8 to 58 columns. There Claude wraps its frame, title and footer, and the daemon misses
// questions and reads titles as drafts. Now the terminal keeps PANE_MIN_COLS columns: a narrower pane shows the left part and is
// scrolled sideways (`.term-host` in style.css). Rows stay as fitted; a pane at or above the floor is as before.

/** The floor. Measured: every Claude window is read right at 60, 70, 80 and 100 columns, 40 loses the footer. */
export const PANE_MIN_COLS = 80;

/** The number of columns a pane's terminal gets when its width holds `fitted` columns (NaN, not laid out, stays NaN). */
export function paneCols(fitted: number): number {
  return Math.max(fitted, PANE_MIN_COLS);
}

/** The fit addon with the floor in its proposal, so its own fit() resizes once and to the right number. */
export function withColumnFloor<F extends { proposeDimensions(): { cols: number; rows: number } | undefined }>(fit: F): F {
  const proposed = fit.proposeDimensions.bind(fit);
  fit.proposeDimensions = () => {
    const d = proposed();
    return d && { cols: paneCols(d.cols), rows: d.rows };
  };
  return fit;
}

/** Is this wheel turn meant sideways? (Shift with an ordinary wheel is, too.) */
export function sidewaysWheel(e: { deltaX: number; deltaY: number; shiftKey: boolean }): boolean {
  return e.shiftKey || Math.abs(e.deltaX) > Math.abs(e.deltaY);
}
