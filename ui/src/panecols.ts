// panecols.ts — how many columns and rows a pane's terminal gets (0157-PANES · the owner, 2026-12-24). No xterm import.
//
// Exactly the whole cells the pane holds, wide or narrow: nothing is cut off, nothing is scrolled sideways. 0.15.6 kept 80 columns in a
// narrower pane (MINCOLS) and showed its left part only. The fit addon alone is not exact: it keeps 15 pixels free for a scroll bar that
// style.css hides (one or two columns lost) and counts the padding of the host as room.

type Size = { cols: number; rows: number };

/** The whole cells of `cell` pixels that `room` pixels hold, never fewer than `least` (xterm's own minimum). */
export function cellsHeld(room: number, cell: number, least: number): number {
  return Math.max(least, Math.floor(room / cell));
}

/** The fit addon with the exact numbers in its proposal, so its own fit() resizes once and to the right size. */
export function withWholeCells<F extends { proposeDimensions(): Size | undefined }>(fit: F, term: unknown, host: HTMLElement): F {
  const proposed = fit.proposeDimensions.bind(fit);
  fit.proposeDimensions = () => {
    const d = proposed();
    const view = host.ownerDocument.defaultView;
    // The addon reads the same private place; `device` because the css cell is rounded over the present number of columns.
    const cell = (term as { _core?: { _renderService?: { dimensions?: { device?: { cell?: { width: number; height: number } } } } } })
      ._core?._renderService?.dimensions?.device?.cell;
    if (!d || isNaN(d.cols) || isNaN(d.rows) || !view || !cell?.width || !cell.height) return d; // not laid out, or another xterm
    const box = host.getBoundingClientRect();
    const css = view.getComputedStyle(host);
    const dpr = view.devicePixelRatio || 1;
    return {
      cols: cellsHeld(box.width - parseFloat(css.paddingLeft) - parseFloat(css.paddingRight), cell.width / dpr, 2),
      rows: cellsHeld(box.height - parseFloat(css.paddingTop) - parseFloat(css.paddingBottom), cell.height / dpr, 1),
    };
  };
  return fit;
}
