// U7-B (row 40a): the "restore done" and "daemon rotated" toasts say only what the app measured.
// The app knows that a restore COMMAND ended without an error and that the daemon was rotated. It does not
// know that the seats came up (a seat command that was typed into a shell with no agent CLI also counts as
// done), so a success toast that says "복귀 완료" / "✅" after a restore whose seats never started is a wrong
// result shown. Failures the app can see keep their own warning toasts (control below).
import { describe, it, expect } from "bun:test";
import { readFileSync } from "node:fs";

declare const Bun: { Transpiler: new (o: { loader: "ts" }) => { transformSync(s: string): string } };
const main = readFileSync(new URL("./main.ts", import.meta.url), "utf-8");

function region(from: string, to: string): string {
  const a = main.indexOf(from);
  if (a < 0) throw new Error(`region start missing: ${from}`);
  const b = main.indexOf(to, a);
  if (b < a) throw new Error(`region end missing: ${to}`);
  return main.slice(a, b);
}

// the real restore-progress listener body
const restoreListener = region('await listen("restore-progress"', "// (T4) init-pack");

describe("U7-B the restore-progress toasts", () => {
  it("the done toast does not claim the seats are back", () => {
    expect(restoreListener).not.toContain("✅ 직원 복귀 완료");
    expect(restoreListener).not.toContain("노드 세션 복원 완료");
    expect(restoreListener).toContain("복원이 보고된 실패 없이 끝났습니다");
    expect(restoreListener).toContain("확인하지 못했습니다");
  });

  // The count was a wrong claim too (codex read of u7/toast, section 4): a department whose daemon was only
  // launched counts as ok without a finished restore command, and a skipped department is no failure, so
  // "(부서 N)" says more than the app knows. The toast says only that the procedure ended with no reported failure.
  it("the done toast carries no department count", () => {
    const done = restoreListener.split("\n").find((l) => l.includes('toast("watchdog", "직원 복원')) ?? "";
    expect(done === "").toBe(false);
    expect(done).not.toContain("${ok}");
    expect(done).not.toContain("(부서");
  });

  it("the failures the app can see keep their warning toasts", () => {
    for (const keep of ["⚠ 본부 복원 실패 포함", "⚠ 직원 복귀 일부 실패", '"복원 실패"', "직원 복귀 일부 보류"]) {
      expect(restoreListener).toContain(keep);
    }
  });
});

// Drive the real registered callback with the producer's result event. No application window or daemon.
const restoreListenerJs = new Bun.Transpiler({ loader: "ts" }).transformSync(restoreListener);
async function restoreResultToast(payload: Record<string, unknown>): Promise<[string, string, string]> {
  const notices: [string, string, string][] = [];
  const run = new Function("listen", "toast", "dismissToast", "stickyToast", "factoryResetting", "resetCompleted",
    `return (async () => { ${restoreListenerJs} })();`);
  await run(
    (_name: string, callback: (e: { payload: unknown }) => void) => { callback({ payload }); },
    (...args: [string, string, string]) => { notices.push(args); },
    () => {}, () => {}, false, false,
  );
  expect(notices).toHaveLength(1);
  return notices[0]!;
}

describe("row 21 organization restore results", () => {
  it("keeps a failed attempt separate from an unverified department", async () => {
    const [kind, title, body] = await restoreResultToast({
      phase: "done", hq_ok: true, ok: 1, fail: 1, hq_result: "command-completed", unverified: 1,
    });
    expect(kind).toBe("health");
    expect(title).toContain("실패");
    expect(body).toContain("실패 1");
    expect(body).toContain("미확인 1");
    expect(body).not.toContain("성공");
  });

  it("reports an explicitly unverified HQ result without calling it a failure", async () => {
    const [kind, title, body] = await restoreResultToast({
      phase: "done", hq_ok: false, hq_result: "unverified", fail: 0, unverified: 0,
    });
    expect(kind).toBe("watchdog");
    expect(title).toContain("미확인");
    expect(body).toContain("본부");
    expect(body).not.toContain("실패");
  });

  it("keeps a known HQ attempt failure visible alongside an unverified department", async () => {
    const [kind, title, body] = await restoreResultToast({
      phase: "done", hq_ok: false, ok: 1, hq_result: "failed", fail: 0, unverified: 1,
    });
    expect(kind).toBe("health");
    expect(title).toContain("본부");
    expect(body).toContain("실패");
    expect(body).toContain("미확인 1");
    expect(body).not.toContain("성공");
  });
});

// the real rotation function, run with the same rig style as rotationprobe.test.ts
const begin = main.indexOf("let verSkewBadge:");
const end = main.indexOf("async function promptPackInstall", begin);
if (begin < 0 || end < begin) throw new Error("rotation function region missing");
const js = new Bun.Transpiler({ loader: "ts" }).transformSync(main.slice(begin, end));

type Call = { cmd: string; args?: Record<string, unknown> };
function rig(restoreOk: boolean) {
  const calls: Call[] = [];
  const notices: unknown[][] = [];
  const scope = {
    rotatingDaemon: false, purgingDept: false, factoryResetting: false, resetCompleted: false,
    document: {
      getElementById: () => ({ appendChild: () => {} }),
      createElement: () => ({ textContent: "", title: "", isConnected: true, remove() { this.isConnected = false; } }),
    },
    invoke: async (cmd: string, args?: Record<string, unknown>) => {
      calls.push({ cmd, args });
      if (cmd === "app_version") return "0.15.4";
      if (cmd === "drain_verify") return { all_saved: true, nodes: [], pending_loss_warning: [] };
      return { restore_ok: restoreOk };
    },
    toast: (...args: unknown[]) => notices.push(args),
    stickyToast: () => {}, dismissToast: () => {},
    confirmModal: async () => true,
    daemonActionBlocked: () => false,
    daemonActionBlockedMsg: () => "busy",
    classifyDrainVerifyFallback: () => null,
    drainVerifyFallbackToast: () => ({ title: "fallback", body: "fallback" }),
    drainVerifyUnresponsiveLines: () => [],
  };
  const api = new Function("scope", `with (scope) { ${js}\nreturn { manualRotateSkewed }; }`)(scope) as {
    manualRotateSkewed(v: string, main: boolean, depts: { name: string; socket: string }[]): Promise<void>;
  };
  return { api, calls, notices };
}

describe("U7-B the rotation toast", () => {
  it("a rotation whose restore command ended well says the daemon rotated and that seats were not checked", async () => {
    const r = rig(true);
    await r.api.manualRotateSkewed("0.15.4", true, [{ name: "first", socket: "s1" }]);
    expect(r.calls.some((c) => c.cmd === "rotate_dept_daemon")).toBe(true);
    const last = r.notices.at(-1) as [string, string, string];
    expect(last === undefined).toBe(false);
    const [, title, body] = last;
    expect(title).not.toContain("✅");
    expect(title).not.toContain("완료");
    expect(body).toContain("v0.15.4로 교대됐습니다");
    expect(body).toContain("확인하지 못했습니다");
    expect(body).not.toContain("복원이 진행됩니다");
  });

  it("a rotation whose department restore failed keeps its warning toast", async () => {
    const r = rig(false);
    await r.api.manualRotateSkewed("0.15.4", true, [{ name: "first", socket: "s1" }]);
    const last = r.notices.at(-1) as [string, string, string];
    expect(last[0]).toBe("health");
    expect(last[1]).toContain("교대 후 부서 복원 실패");
  });
});
