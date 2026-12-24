import { describe, it, expect } from "bun:test";
import { SILENT_LOOKS, deptRow, nextSilence, restartQuestion, restartResult, seatsBack, type DeptFacts, type DeptSeat, type Silence } from "./deptrestart";
import * as D from "./deptrestart";

const ok: DeptFacts = { answer: "ok", version: "0.15.6", appVersion: "0.15.6", looks: 0 };
const seat = (role: string, alive: boolean | null = true, working: boolean | null = false): DeptSeat => ({ role, alive, working });

describe("A4578 S7: one department's row", () => {
  it("runs: its version and the button; a version other than the app's is said neutrally; a version not read is said (F6)", () => {
    expect(deptRow(ok)).toEqual({ text: "v0.15.6", button: "다시 시작" });
    expect(deptRow({ ...ok, version: "0.15.5" })).toEqual({ text: "v0.15.5 · 앱과 버전이 다릅니다", button: "다시 시작" });
    expect(deptRow({ ...ok, version: "0.15.7" })).toEqual({ text: "v0.15.7 · 앱과 버전이 다릅니다", button: "다시 시작" });
    expect([deptRow({ ...ok, version: undefined }), deptRow({ ...ok, appVersion: "" })]).toEqual([{ text: "버전 확인 안 됨", button: "다시 시작" }, { text: "버전 확인 안 됨", button: "다시 시작" }]);
  });
  it("down: it can be started; being restarted: the step and no button; a refusal: one Korean sentence first, the tool's own line small below it, never 'failed', and no button", () => {
    expect(deptRow({ ...ok, answer: "gone" })).toEqual({ text: "꺼져 있습니다", button: "켜기" });
    expect(deptRow({ ...ok, step: "직원들의 창을 닫는 중입니다. 최대 1분." })).toEqual({ text: "직원들의 창을 닫는 중입니다. 최대 1분.", button: null });
    const tool = "[cys-dept] dept-9 is being deleted: not started; try again when it has left the list.";
    expect(deptRow({ ...ok, deleting: tool } as any) as any).toEqual({ text: "지우는 중입니다. 다시 시작할 수 없습니다.", small: tool, button: null }); // F4 method: deleting is its own state (Q1)
    const other = deptRow({ ...ok, refusal: "[cys-dept] dept-9 데몬 미응답(ping 실패)" }) as any;
    expect([other.text, other.small, other.button]).toEqual(["지금은 다시 시작할 수 없습니다. 이 부서는 그대로 두었습니다.", "[cys-dept] dept-9 데몬 미응답(ping 실패)", "다시 시작"]);
  });
  it("a department being deleted whose daemon is already down: the same 지우는 중 sentence, the tool's line small, no button, never 켜기; a plain failure keeps 켜기", () => {
    const tool = "[cys-dept] dept-9 is being deleted: not started; try again when it has left the list.";
    expect(deptRow({ ...ok, answer: "gone", deleting: tool } as any) as any).toEqual({ text: "지우는 중입니다. 다시 시작할 수 없습니다.", small: tool, button: null }); // F4 method: deleting is its own state (Q1)
    expect(deptRow({ ...ok, answer: "gone", failed: "[cys-dept] rotate 재기동 실패" }).button).toBe("켜기");
  });
  it("a failed call: only a connection failure (no socket, refused) is down; a timeout is no answer; anything else is not known and has no button (F4e)", () => {
    const kind = (D as any).failKind as ((e: string) => string) | undefined;
    const errors = ["timeout", "cannot connect to cysd at /s/d.sock: No such file or directory (os error 2)", "cannot connect to cysd at /s/d.sock: Connection refused (os error 61)",
      "cannot connect to cysd pipe: 지정된 파일을 찾을 수 없습니다. (os error 2)", "cannot connect to cysd at /s/d.sock: Permission denied (os error 13)", "connection closed", "unknown method"];
    expect(errors.map((e) => kind?.(e))).toEqual(["silent", "gone", "gone", "gone", "unknown", "unknown", "unknown"]);
    expect(deptRow({ ...ok, answer: "unknown" } as any)).toEqual({ text: "상태를 확인하지 못했습니다.", button: null });
  });
  it("after an error whose outcome was not measured: 결과를 확인하지 못했습니다 (and 부서는 지금 응답합니다 when it answers, ADD1), the tool's line small, a button only as the state itself gives it (F4d)", () => {
    const tool = "[cys-dept] dept-9 rotate: result not known";
    expect(deptRow({ ...ok, uncertain: tool } as any)).toEqual({ text: "결과를 확인하지 못했습니다. 부서는 지금 응답합니다.", small: tool, button: "다시 시작" });
    expect(deptRow({ ...ok, answer: "unknown", uncertain: tool } as any)).toEqual({ text: "결과를 확인하지 못했습니다.", small: tool, button: null });
    expect([deptRow({ ...ok, answer: "silent", looks: 1, uncertain: tool } as any).button, deptRow({ ...ok, answer: "unknown", uncertain: tool } as any).button]).toEqual([null, null]);
    expect(deptRow({ ...ok, answer: "unknown", deleting: "[cys-dept] dept-9 is being deleted: not started" } as any).text).toBe("지우는 중입니다. 다시 시작할 수 없습니다."); // F4 method: deleting is its own state (Q1)
  });
  it("no answer: wait first, no button; after 6 looks in a row a start is offered", () => {
    const early = deptRow({ ...ok, answer: "silent", looks: SILENT_LOOKS - 1 }), late = deptRow({ ...ok, answer: "silent", looks: SILENT_LOOKS });
    expect([early.text.includes("바쁜 중일 수 있습니다"), early.button, late.button]).toEqual([true, null, "켜기"]);
  });
  it("the 6 looks are counted in looks, each at most 15 s after the last: after a sleep of the Mac the count starts anew, an answer ends it", () => {
    let s: Silence | undefined;
    for (let i = 0; i < 6; i++) s = nextSilence(s, false, 100 + i * 15);
    expect(s!.looks).toBe(6);
    expect(nextSilence(s, false, 175 + 3600).looks).toBe(1);
    expect(nextSilence(s, false, 175 + 16).looks).toBe(1);
    expect(nextSilence(s, true, 180).looks).toBe(0);
  });
});

describe("A4578 S7: the F4 method - one rule for the button, the outcome after a tool error (HEAD-RULING-S7-R2-METHOD-707.md; R2-METHOD-DESIGN-706.md 2 and 4)", () => {
  const allowed = (D as any).allowedAction as ((s: string, looks: number) => string | null) | undefined;
  const outcome = (D as any).outcomeAfterError as ((start: boolean, at: { state: string; id: unknown }, now: unknown, tool: string) => unknown) | undefined;
  it("allowedAction: the current state alone; not known, an early silence, being deleted and busy give nothing", () => {
    const table: [string, number, string | null][] = [["ok", 0, "restart"], ["gone", 0, "start"], ["silent", SILENT_LOOKS - 1, null], ["silent", SILENT_LOOKS, "start"], ["unknown", SILENT_LOOKS, null], ["deleting", 0, null], ["busy", 0, null]];
    expect(table.map(([s, n]) => allowed?.(s, n) ?? "none")).toEqual(table.map(([, , a]) => a ?? "none"));
  });
  it("the button is the state's: a kept refusal, failure or uncertain outcome is text only and never gives one", () => {
    const rows = [{ ...ok, answer: "unknown", refusal: "x" }, { ...ok, answer: "unknown", failed: "x" }, { ...ok, answer: "silent", looks: 1, failed: "x" }, { ...ok, answer: "silent", looks: SILENT_LOOKS, refusal: "x" },
      { ...ok, refusal: "x" }, { ...ok, answer: "gone", failed: "x" }, { ...ok, answer: "gone", uncertain: "x" }];
    expect(rows.map((f) => deptRow(f as DeptFacts).button)).toEqual([null, null, null, "켜기", "다시 시작", "켜기", "켜기"]);
  });
  it("after a tool error: the daemon now against the confirmed one, on the fields both carry; a start counts only from a confirmed absence, never from silence", () => {
    const at = { state: "ok", id: { pid: 100, started: 1 } }, t = "[cys-dept] x";
    const cases: [boolean, { state: string; id: unknown }, unknown][] = [
      [false, at, { pid: 100, started: 1 }], // the same daemon answers: refused, left as it was
      [false, { state: "ok", id: { pid: 100 } }, { pid: 100, started: 5 }], // pid only at the press: compared on the pid
      [false, at, { pid: 200, started: 2 }], // another daemon: it was restarted
      [false, { state: "ok", id: {} }, { pid: 100, started: 1 }], // no field at the press: nothing to compare
      [false, at, "gone"],
      [false, at, "unknown"],
      [true, { state: "gone", id: null }, {}], // confirmed absent before, a daemon answers now: started
      [true, { state: "silent", id: null }, { pid: 100, started: 1 }], // silent before: the old daemon may have woken up
      [true, { state: "gone", id: null }, "silent"],
    ];
    expect(cases.map(([s, a, n]) => outcome?.(s, a, n, t))).toEqual([
      { refusal: t, answer: "ok" }, { refusal: t, answer: "ok" }, null, { uncertain: t, answer: "ok" }, { failed: t, answer: "gone" }, { uncertain: t, answer: "unknown" },
      null, { uncertain: t, answer: "ok" }, { uncertain: t, answer: "silent" },
    ]);
    const del = "[cys-dept] dept-9 is being deleted: not started";
    expect([outcome?.(false, at, { pid: 100, started: 1 }, del), outcome?.(true, { state: "gone", id: null }, "gone", del)]).toEqual([
      { deleting: del, deletingOf: { pid: 100, started: 1 }, answer: "ok" }, { deleting: del, deletingOf: null, answer: "gone" },
    ]);
  });
  it("the tool's deletion line and an identify after it that fails: the daemon confirmed at the press is the one being deleted; none only when confirmed gone (codex r3 4)", () => {
    const at = { state: "ok", id: { pid: 100, started: 1 } }, del = "[cys-dept] dept-9 is being deleted: not started";
    expect([outcome?.(false, at, "silent", del), outcome?.(false, at, "gone", del)]).toEqual([
      { deleting: del, deletingOf: { pid: 100, started: 1 }, answer: "silent" }, { deleting: del, deletingOf: null, answer: "gone" },
    ]);
  });
});

describe("A4578 S7: the question and the result", () => {
  it("names the department, the seats that stop and how many work; the others go on", () => {
    const q = restartQuestion("환경분석부", [seat("master", true, true), seat("worker"), seat("cso", true, true)], false, false);
    for (const part of ["환경분석부", "master, worker, cso", "지금 일하는 직원: 2명", "다른 부서는 그대로 일합니다"]) expect(q).toContain(part);
  });
  it("a seat that cannot be read makes the number unknown, never lower", () => {
    const q = restartQuestion("환경분석부", [seat("master", true, true), seat("worker", true, null)], false, false);
    expect([q.includes("지금 일하는 직원: 모름"), /: \d+명/.test(q)]).toEqual([true, false]);
  });
  it("a silent department: the question says that one which still works is left alone", () => {
    expect(restartQuestion("환경분석부", [], false, true)).toContain("아직 일하고 있으면 그대로 둡니다");
  });
  it("seats are back when each role that lived before is there once and alive", () => {
    const now = [seat("master"), seat("worker", false), seat("worker-2"), seat("worker-2"), seat("new-one")];
    expect(seatsBack(["master", "worker", "worker-2", "cso"], now)).toEqual({ back: ["master"], missing: ["worker", "cso"], twice: ["worker-2"] });
    expect(seatsBack(["master"], [seat("master", null)]).missing).toEqual(["master"]); // not read is not back
  });
  it("the result: all back, or who is missing and what to do; a role that is there twice is said", () => {
    expect(restartResult("환경분석부", ["master", "cso"], [seat("master"), seat("cso")])).toBe("환경분석부: 2명 모두 돌아왔습니다.");
    const some = restartResult("환경분석부", ["master", "worker-2", "cso"], [seat("master"), seat("cso"), seat("cso")]);
    for (const part of ["3명 중 1명이 돌아왔습니다", "아직: worker-2", "두 개: cso"]) expect(some).toContain(part);
    // the next step stands there too: how long to wait, and which button then
    for (const step of ["5분 더 기다리십시오", "이 줄의 「다시 시작」 단추를 한 번 더 누르십시오", "둘 중 한 창을 닫으십시오"]) expect(some).toContain(step);
  });
  it("seats back count each role once: two seats of one role before and one after is that role back, never two (F5)", () => {
    expect(restartResult("환경분석부", ["worker", "worker"], [seat("worker")])).toBe("환경분석부: 1명 모두 돌아왔습니다.");
    expect(seatsBack(["worker", "worker", "cso"], [seat("worker")])).toEqual({ back: ["worker"], missing: ["cso"], twice: [] });
  });
  it("a seat that could not be read before is said, not dropped; a last look that failed is 확인하지 못했습니다, never missing (F5)", () => {
    const said = (restartResult as (...a: unknown[]) => string)("환경분석부", ["master"], [seat("master")], ["worker"]);
    expect(said).toBe("환경분석부: 1명 모두 돌아왔습니다. 다시 시작 전에 상태를 알 수 없던 직원: worker.");
    expect((restartResult as (...a: unknown[]) => string)("환경분석부", ["master", "worker"], null)).toBe("환경분석부: 직원들이 돌아왔는지 확인하지 못했습니다.");
  });
});

describe("TICKET-BUTTON 3 (ITEM-0157 point 3, codex r4 m1): unknown is not absent", () => {
  const outcome = (D as any).outcomeAfterError as (start: boolean, at: { state: string; id: unknown }, now: unknown, tool: string) => unknown;
  it("an identify that answers without either field never takes the place of the identity measured at the press; only gone is absence", () => {
    const at = { state: "ok", id: { pid: 100, started: 1 } }, tool = "dept-1 is being deleted";
    expect(outcome(false, at, {}, tool)).toEqual({ deleting: tool, deletingOf: { pid: 100, started: 1 }, answer: "ok" });
    expect(outcome(false, at, { pid: undefined, started: undefined }, tool)).toEqual({ deleting: tool, deletingOf: { pid: 100, started: 1 }, answer: "ok" });
    expect(outcome(false, at, "unknown", tool)).toEqual({ deleting: tool, deletingOf: { pid: 100, started: 1 }, answer: "unknown" });
    expect(outcome(false, at, "gone", tool)).toEqual({ deleting: tool, deletingOf: null, answer: "gone" });
    expect(outcome(false, at, { pid: 200, started: 5 }, tool)).toEqual({ deleting: tool, deletingOf: { pid: 200, started: 5 }, answer: "ok" });
  });
});
