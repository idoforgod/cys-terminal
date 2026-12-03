// B12d (0.15.3): the Claude auto-start scheduler must not drop a completion that arrives while a check is in flight.
// Runs the PRODUCTION body of claudeAutostartSoon (main.ts, via Bun's transpiler, as closecallbacks.test.ts does) with
// a scripted backend and a manual timer. The backend model mirrors src/autostart_run.rs as the UI sees it: while the
// install result is 'running' the reply is not-waiting and nothing starts; once finished, the first check starts Claude
// and every later check is refused by the exclusive typed marker. Decisions stay in Rust - the model only counts.
import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";

declare const Bun: { Transpiler: new (o: { loader: "ts" }) => { transformSync(s: string): string } };
// eslint-disable-next-line @typescript-eslint/no-explicit-any
type Any = any;
const SRC = readFileSync(new URL("./main.ts", import.meta.url), "utf-8");

// The scheduler region: from its first state declaration to the end of the function.
function schedulerText(): string {
  const start = SRC.indexOf("\nlet claudeAutostartBusy = false;");
  const fn = SRC.indexOf("\nasync function claudeAutostartSoon(", start);
  if (start < 0 || fn < 0) throw new Error("SETUP: claudeAutostartSoon anchors changed; not a semantic red");
  const end = SRC.indexOf("\n}\n", fn);
  if (end < 0) throw new Error("SETUP: claudeAutostartSoon end missing");
  return SRC.slice(start + 1, end + 2);
}

type Pending = { resolve: (v: unknown) => void; reject: (e: unknown) => void; held: boolean; settled: boolean };

function rig() {
  const timers: Array<() => void> = [];
  const calls: Pending[] = [];
  const st = { installDone: false, marker: false, starts: 0, invocations: 0, holdNext: false, failNext: false };
  const invoke = (cmd: string): Promise<unknown> => {
    if (cmd !== "claude_autostart") throw new Error("unexpected command " + cmd);
    st.invocations++;
    // The reply is computed when the backend reads the files, i.e. at call time (the stale-reply case).
    let reply: Any;
    if (!st.installDone) reply = { typed: false, waiting_for_terminal: false, lines: ["install running"] };
    else if (st.marker) reply = { typed: false, waiting_for_terminal: false, lines: ["typed marker present"] };
    else { st.marker = true; st.starts++; reply = { typed: true, waiting_for_terminal: false, lines: ["typed"] }; }
    const fail = st.failNext; st.failNext = false;
    const held = st.holdNext; st.holdNext = false;
    return new Promise((resolve, reject) => {
      const p: Pending = { resolve: () => resolve(reply), reject: () => reject(new Error("invoke failed")), held, settled: false };
      if (fail) { p.resolve = p.reject; }
      calls.push(p);
    });
  };
  const setTimeout = (fn: () => void, _ms: number) => { timers.push(fn); return timers.length; };
  const quiet = { info: () => {}, warn: () => {} };
  const body = new Bun.Transpiler({ loader: "ts" }).transformSync(schedulerText());
  const make = new Function("invoke", "setTimeout", "stickyToast", "stickyToasts", "console",
    `${body}\nreturn { soon: claudeAutostartSoon };`);
  const api = make(invoke, setTimeout, () => {}, new Map(), quiet) as { soon: () => Promise<void> };

  const flush = async () => { for (let i = 0; i < 50; i++) await Promise.resolve(); };
  const settle = (p: Pending) => { p.settled = true; p.resolve(undefined); };
  // Drive until nothing is runnable: fire timers, answer every non-held invoke. A bound catches an unbounded loop.
  async function drive(): Promise<number> {
    for (let step = 0; step < 200; step++) {
      await flush();
      const open = calls.find((c) => !c.settled && !c.held);
      if (open) { settle(open); continue; }
      const t = timers.shift();
      if (t) { t(); continue; }
      return step;
    }
    throw new Error("scheduler did not go quiet in 200 steps (unbounded loop)");
  }
  async function release(i: number) { const c = calls[i]; c.held = false; settle(c); await flush(); }
  return { api, st, timers, calls, drive, release, flush };
}

describe("B12d claudeAutostartSoon keeps a completion that arrives while a check is busy", () => {
  test("(1) completion BEFORE the stale reply: a second check runs and starts Claude", async () => {
    const r = rig();
    r.st.holdNext = true;
    void r.api.soon(); // app start
    await r.drive(); // 3 s sleep fires, invoke #1 reads 'running' and is held (stale reply not handled yet)
    expect(r.st.invocations).toBe(1);
    r.st.installDone = true;
    void r.api.soon(); // agent-install-done listener while busy
    await r.release(0); // the stale not-waiting reply arrives
    await r.drive();
    expect({ invocations: r.st.invocations, starts: r.st.starts, timers: r.timers.length })
      .toEqual({ invocations: 2, starts: 1, timers: 0 });
  });

  test("(2) completion AFTER the reply: unchanged - two checks, one start", async () => {
    const r = rig();
    void r.api.soon();
    await r.drive();
    r.st.installDone = true;
    void r.api.soon();
    await r.drive();
    expect({ invocations: r.st.invocations, starts: r.st.starts, timers: r.timers.length })
      .toEqual({ invocations: 2, starts: 1, timers: 0 });
  });

  test("(3) three completions while busy: exactly ONE extra check, one start, quiet afterwards", async () => {
    const r = rig();
    r.st.holdNext = true;
    void r.api.soon();
    await r.drive();
    r.st.installDone = true;
    void r.api.soon(); void r.api.soon(); void r.api.soon();
    await r.release(0);
    await r.drive();
    expect({ invocations: r.st.invocations, starts: r.st.starts, timers: r.timers.length })
      .toEqual({ invocations: 2, starts: 1, timers: 0 });
  });

  test("(4) the in-flight check fails: the retained request still runs once (rule: an error does not drop it)", async () => {
    const r = rig();
    r.st.holdNext = true;
    r.st.failNext = true;
    void r.api.soon();
    await r.drive();
    r.st.installDone = true;
    void r.api.soon();
    await r.release(0); // rejects
    await r.drive();
    expect({ invocations: r.st.invocations, starts: r.st.starts, timers: r.timers.length })
      .toEqual({ invocations: 2, starts: 1, timers: 0 });
  });

  test("control: an error with nothing retained ends quietly (no retry loop)", async () => {
    const r = rig();
    r.st.failNext = true;
    void r.api.soon();
    await r.drive();
    expect({ invocations: r.st.invocations, starts: r.st.starts, timers: r.timers.length })
      .toEqual({ invocations: 1, starts: 0, timers: 0 });
  });
});
