// A4578 S7 wiring (HEAD-RULING-S7-DESIGN-697.md; ORDER-S7-702-697.md; head 707 2026-12-17): one department's row in the list 「작업」 and its restart.
// It runs the REAL functions of main.ts (cut from the source, as a4578-a5-toast.test.ts does) in a plain scope: a name the scope does not give
// throws, it is never a silent stand-in. A function main.ts does not have yet is an empty one, so each row fails on its own expectation.
import { describe, it, expect } from "bun:test";
import { readFileSync } from "node:fs";
import { SILENT_LOOKS, deptRow, nextSilence, restartQuestion, restartResult, seatsBack } from "./deptrestart";
import { taskSeatIsWorking, taskSeatView } from "./seatsig";
import * as D from "./deptrestart"; // names the module does not export yet: a missing named import would fail the whole file

declare const Bun: { Transpiler: new (o: { loader: "ts" }) => { transformSync(s: string): string } };
declare function setImmediate(cb: (...a: never[]) => void): unknown; // bun's global; tsconfig.check.json has "types": [] (head 707 on R1-RUN-706.md, 2)
const LINES = readFileSync(new URL("./main.ts", import.meta.url), "utf-8").split("\n");
/** A top-level declaration from column 0 to its end: a column-0 "}" for a function, the first line ending in ";" for a const. */
function cut(name: string, fn: boolean): string | undefined {
  const head = fn ? new RegExp(`^(async )?function ${name}\\(`) : new RegExp(`^const ${name}\\b`);
  const at = LINES.findIndex((l) => head.test(l));
  if (at < 0) return undefined;
  const end = LINES.findIndex((l, i) => i >= at && (fn ? l === "}" : l.endsWith(";")));
  return LINES.slice(at, end + 1).join("\n");
}
const FNS = ["renderTasks", "refreshTasks", "applyFleet", "lookAtDepts", "writeLook", "measureDept", "restartOneDept", "deptSeats", "daemonActionBlocked", "showSkewBadge", "askOverListedSeats"];
const CONSTS = ["ccEsc", "deptLooks", "deptOrder", "identOf", "askDept"];
const SRC = new Bun.Transpiler({ loader: "ts" }).transformSync(
  [...CONSTS.map((n) => cut(n, false) ?? ""), ...FNS.map((n) => cut(n, true) ?? `function ${n}() {}`)].join("\n"),
);

const seat = (id: number, role: string, alive: boolean | null, state = "idle") =>
  ({ surface_id: id, role, agent_alive: alive ?? undefined, exited: false, status: { state, task: "", age_secs: 1 } });
function fleet() {
  return {
    departments: [
      { name: "_hq", display_name: "본부 · CEO", socket: "s0", socket_slug: "s0", surfaces: [seat(1, "master", true)] },
      { name: "dept-1", display_name: "부서이름1", socket: "s1", socket_slug: "s1", surfaces: [seat(2, "master", true, "working"), seat(3, "worker", true)] },
      { name: "dept-2", display_name: "부서이름2", socket: "s2", socket_slug: "s2", error: "cannot connect to cysd at s2: No such file or directory (os error 2)", surfaces: [] as unknown[] },
      { name: "dept-3", display_name: "부서이름3", socket: "s3", socket_slug: "s3", surfaces: [seat(4, "master", true)] },
    ] as any[],
  };
}
type Call = { cmd: string; args: any };
function rig(answers: Record<string, (args: any) => unknown> = {}, opts: { confirm?: boolean[]; hold?: boolean; late?: boolean; button?: boolean } = {}) {
  let clock = 1_000_000;
  const f = fleet();
  const calls: Call[] = [];
  const asked: { title: string; body: string }[] = [];
  const holds: ((v: boolean) => void)[] = [];
  const toasts: string[] = [];
  const opened: string[] = [];
  const rotations: unknown[][] = [];
  const host = { innerHTML: "", querySelectorAll: () => [] };
  const scope: Record<string, unknown> = {
    rotatingDaemon: false, purgingDept: false, factoryResetting: false, resetCompleted: false, promptBinaryPatchBusy: false,
    DEPT_BUTTON: opts.button ?? true, // the button's rows run with the switch on (CEO A5004: held for 0.15.6, its tests kept); the shipped value has its own row
    tasksForwardersEnsured: true, lastFleet: f, HOLLOW_GRACE_UI: { quietSecs: 0, minAgeSecs: 0 },
    Date: { now: () => clock },
    // a timer under 3 s guards against a daemon that never answers; every stub here answers at once, so it never fires (and moves no clock). The press's bound
    // (3 min or more, R4 C) fires only in a row that lets it (late)
    setTimeout: (cb: () => void, ms: number) => (ms < 3000 || (ms >= 180_000 && !opts.late) ? 0 : setImmediate(() => ((clock += ms), cb()))),
    document: {
      getElementById: (id: string) => (id === "cc-tasks-depts" ? host : null),
      createElement: () => ({ className: "", textContent: "", title: "", onclick: null, isConnected: true, remove() {} }),
    },
    verSkewBadge: null, ccOpen: false, rotationIsBlocked: () => false,
    setCcOpen: (open: boolean) => opened.push(open ? "open" : "close"),
    setCcTab: (tab: string) => opened.push(tab),
    manualRotateSkewed: (...a: unknown[]) => rotations.push(a), // the old click: restarted all
    invoke: async (cmd: string, args?: any) => {
      calls.push({ cmd, args });
      if (answers[cmd]) return answers[cmd](args);
      if (cmd === "org_fleet") return f;
      if (cmd === "app_version") return "0.15.6";
      if (cmd === "daemon_status") return { version: "0.15.6", daemon_pid: 100, started_at: 1 }; // system.identify: the daemon's identity
      if (cmd === "ensure_dept_forwarders" || cmd === "rotate_dept_daemon" || cmd === "launch_dept_daemon") return {};
      if (cmd === "drain_verify") return { all_saved: true, nodes: [] };
      if (cmd === "org_status") return { surfaces: f.departments.find((d) => d.socket === args?.socket)?.surfaces ?? [] };
      throw `no stub: ${cmd}`; // a Tauri command rejects with its Err string
    },
    confirmModal: (title: string, body: string) => {
      asked.push({ title, body });
      return opts.hold ? new Promise<boolean>((r) => holds.push(r)) : Promise.resolve(opts.confirm?.shift() ?? true);
    },
    toast: (_c: string, title: string) => toasts.push(title),
    stickyToast: () => {}, dismissToast: () => {},
    notifyBinaryPatchBusy: () => toasts.push("update busy"),
    daemonActionBlockedMsg: () => "busy",
    ownerNamedDept: (_s: string, n: string) => n,
    alertsQuiet: () => false,
    taskRow: () => "<row/>",
    drainVerifyReportText: () => "UNSAVED-LIST",
    taskSeatIsWorking, taskSeatView, SILENT_LOOKS, deptRow, nextSilence, restartQuestion, restartResult, seatsBack, failKind: (D as any).failKind,
    allowedAction: (D as any).allowedAction, outcomeAfterError: (D as any).outcomeAfterError, sameDaemon: (D as any).sameDaemon, hasId: (D as any).hasId, otherDaemon: (D as any).otherDaemon,
    fullId: (D as any).fullId, shownKeys: (D as any).shownKeys, // TICKET-BUTTON 2 and 4 (absent before the fix: the press does not call them yet)
  };
  const fn = new Function("scope", `with (scope) { ${SRC}\nreturn {${FNS.join(",")}}; }`)(scope) as Record<string, (...a: any[]) => any>;
  const settle = async () => { for (let i = 0; i < 400; i++) await new Promise((r) => setImmediate(r)); };
  const look = async (ms = 10_000) => { clock += ms; await fn.refreshTasks(); await settle(); };
  /** One department's block of the list, by the name the owner knows (the R4 note above the list is no department's block). */
  const block = (shown: string) => host.innerHTML.split('<div class="cc-section cc-tasks-dept">').slice(1).find((b) => b.includes(shown)) ?? "";
  const used = (cmd: string) => calls.filter((c) => c.cmd === cmd);
  /** A look that is started, not awaited: its answers may wait (held). */
  const tick = (ms = 10_000) => { clock += ms; return fn.refreshTasks(); };
  return { fn, scope, f, calls, asked, holds, toasts, opened, rotations, host, settle, look, tick, block, used };
}
type Waiting = { args: any; go: (v?: unknown) => void; no: (e: string) => void };
/** Answers that wait while hold(args) says so: each waiting call is kept with its arguments and answered by hand, so a row controls the list answers and the
 *  identify answers apart and counts them (codex r2 minor 7; HEAD-RULING-S7-R2-METHOD-707.md c). */
function held(answer: (a: any) => unknown) {
  const waiting: Waiting[] = [];
  const h: { hold: (a: any) => boolean; waiting: Waiting[]; stub: (a: any) => unknown } = {
    hold: () => false, waiting,
    stub: (a) => (h.hold(a) ? new Promise((ok, no) => waiting.push({ args: a, go: (v) => ok(v ?? answer(a)), no })) : answer(a)),
  };
  return h;
}
const ID = () => ({ version: "0.15.6", daemon_pid: 100, started_at: 1 });

describe("A4578 S7 wiring: the department's row in the list", () => {
  it("each department but the base gets its line and button; start_notice and the base's lane note stand escaped below; absent fields draw nothing; no toast", async () => {
    const r = rig({
      daemon_status: (a) => (a?.socket === "s0" ? { version: "0.15.6", lane_notes: { "dept-1": 'held: "x" & waiting' } }
        : a?.socket === "s1" ? { version: "0.15.5", start_notice: "<b>new</b> started in place" } : { version: "0.15.6" }),
    });
    await r.look();
    const base = r.block("본부 · CEO");
    expect(base).toContain("cc-tasks-dept-name"); // the base's block was found, so the check below can fail (F8)
    expect(base).not.toContain("cc-dept-restart");
    const d1 = r.block("부서이름1");
    expect(d1).toContain("v0.15.5 · 앱과 버전이 다릅니다"); // F6
    expect(d1).toContain('<button class="cc-dept-restart" data-sock="s1">다시 시작</button>');
    expect(d1).toContain('<div class="cc-dept-note">&lt;b&gt;new&lt;/b&gt; started in place</div>');
    expect(d1).toContain('<div class="cc-dept-note">held: &quot;x&quot; &amp; waiting</div>');
    expect(r.block("부서이름2")).toContain("꺼져 있습니다");
    expect(r.block("부서이름2")).toContain(">켜기</button>");
    expect(r.block("부서이름3")).toContain("v0.15.6");
    expect(r.block("부서이름3")).not.toContain("cc-dept-note");
    expect(r.used("daemon_status").map((c) => c.args?.socket).sort()).toEqual(["s0", "s1", "s3"]);
    expect(r.toasts).toEqual([]);
  });

  it(`does not answer: wait, no button; looks at most every 10 s; after ${SILENT_LOOKS} looks in a row it offers 켜기`, async () => {
    const r = rig();
    r.f.departments[3].error = "timeout";
    for (let i = 1; i < SILENT_LOOKS; i++) await r.look();
    expect(r.block("부서이름3")).toContain("응답이 없습니다. 바쁜 중일 수 있습니다. 잠시 기다려 주십시오.");
    expect(r.block("부서이름3")).not.toContain("cc-dept-restart");
    await r.look(5_000);
    expect(r.block("부서이름3")).not.toContain("cc-dept-restart");
    await r.look(5_000);
    expect(r.block("부서이름3")).toContain("응답이 계속 없습니다.");
    expect(r.block("부서이름3")).toContain('data-sock="s3">켜기</button>');
  });
});

describe("A4578 S7 wiring: restartOneDept", () => {
  it("during an app update, while another restart runs, and on a second press: nothing is asked, nothing started", async () => {
    const r = rig({}, { hold: true });
    await r.look();
    r.scope.promptBinaryPatchBusy = true;
    await r.fn.restartOneDept(r.f.departments[1]);
    expect(r.toasts).toEqual(["update busy"]);
    r.scope.promptBinaryPatchBusy = false;
    const first = r.fn.restartOneDept(r.f.departments[1]);
    await r.settle();
    expect(r.asked.length).toBe(1);
    expect(r.scope.rotatingDaemon).toBe(true);
    await r.fn.restartOneDept(r.f.departments[1]);
    expect(r.asked.length).toBe(1);
    expect(r.toasts).toEqual(["update busy", "실행 불가"]);
    r.holds[0](false);
    await first;
    expect(r.scope.rotatingDaemon).toBe(false);
    expect(r.calls.filter((c) => /drain_verify|rotate_dept_daemon|launch_dept_daemon/.test(c.cmd))).toEqual([]);
  });

  it("the question names the department as the owner knows it and its seats; a seat that cannot be read makes the number 모름", async () => {
    const r = rig({}, { confirm: [false, false] });
    await r.look();
    await r.fn.restartOneDept(r.f.departments[1]);
    expect(r.asked[0]?.body).toContain("부서이름1을(를) 다시 시작할까요?");
    expect(r.asked[0]?.body).toContain("닫았다가 다시 여는 직원: master, worker");
    r.f.departments[1].surfaces[1].agent_alive = undefined;
    await r.fn.restartOneDept(r.f.departments[1]);
    expect(r.asked[1]?.body).toContain("지금 일하는 직원: 모름");
  });

  it("the save check runs in the acting side, on this department's live seats; unsaved: the list and a second question; no = nothing more (R4 B; changed row)", async () => {
    const r = rig({ rotate_dept_daemon: () => { throw 'unsaved:{"all_saved":false,"nodes":[{}]}'; } }, { confirm: [true, false] });
    await r.look();
    await r.fn.restartOneDept(r.f.departments[1]);
    expect(r.used("drain_verify")).toEqual([]);
    expect(r.asked[1]?.body).toBe("UNSAVED-LIST");
    expect(r.used("rotate_dept_daemon").length).toBe(1);
    expect(r.scope.rotatingDaemon).toBe(false);
  });

  it("A5834 u3 (gemini minor on e9514661f): a department with a listed AND an unsaved seat asks about the listed seats ONCE per press", async () => {
    const listed = "listed_seats:1\nw2: a restore would bring back S2, but the seat writes /x/S3.jsonl.";
    const r = rig({ rotate_dept_daemon: (a: any) => {
      if (!a.listedOk) throw listed;
      if (!a.anyway) throw 'unsaved:{"all_saved":false,"nodes":[{}]}';
      return {};
    } }, { confirm: [true, true, true] });
    await r.look();
    r.calls.length = 0;
    await r.fn.restartOneDept(r.f.departments[1]);
    expect(r.used("rotate_dept_daemon").map((c) => [c.args.listedOk, c.args.anyway])).toEqual([[false, false], [true, false], [true, true]]);
    expect(r.asked.filter((q) => q.title === "이전 대화로 돌아갈 좌석").length).toBe(1);
    expect(r.asked.filter((q) => q.body === "UNSAVED-LIST").length).toBe(1);
  });

  it("saved: this department only is rotated (force, no second drain), then its own list until each role is back once: all back, in the row", async () => {
    const r = rig();
    await r.look();
    r.calls.length = 0;
    await r.fn.restartOneDept(r.f.departments[1]);
    expect(r.used("rotate_dept_daemon").map((c) => c.args)).toEqual([ // R4 A + B (changed row): what the owner confirmed goes with the press; the save check is the tool's
      { name: "dept-1", force: true, skipDrain: false, confirmed: { pid: 100, started: 1, roster: ["master@2", "worker@3"], unread: [] }, anyway: false, listedOk: false }, // TICKET-BUTTON 1: seats
    ]);
    expect(r.used("org_status").length).toBeGreaterThan(0);
    expect(r.calls.every((c) => [undefined, "dept-1"].includes(c.args?.name) && [undefined, "s1"].includes(c.args?.socket))).toBe(true);
    expect(r.block("부서이름1")).toContain("부서이름1: 2명 모두 돌아왔습니다.");
    expect(r.scope.rotatingDaemon).toBe(false);
  });

  it("a seat that is not back within 180 s: who is missing and what to do, in the row", async () => {
    const r = rig({ org_status: () => ({ surfaces: [seat(5, "master", true)] }) });
    await r.look();
    await r.fn.restartOneDept(r.f.departments[1]);
    expect(r.block("부서이름1")).toContain("부서이름1: 2명 중 1명이 돌아왔습니다. 아직: worker.");
    expect(r.used("org_status").length).toBeGreaterThan(20);
    expect(r.used("org_status").length <= 61).toBe(true); // toBeLessThanOrEqual is not in the Matchers type tsc sees
    expect(r.scope.rotatingDaemon).toBe(false);
  });

  it("down or silent: one question, then a start; no save check, no rotate", async () => {
    const r = rig();
    r.f.departments[3].error = "timeout";
    for (let i = 0; i < SILENT_LOOKS; i++) await r.look();
    await r.fn.restartOneDept(r.f.departments[2]);
    expect(r.asked[0]?.body).toContain("부서이름2을(를) 켤까요?");
    await r.fn.restartOneDept(r.f.departments[3]);
    expect(r.asked[1]?.body).toContain("부서이름3이(가) 응답하지 않습니다. 다시 켜 볼까요?");
    // R4 A (changed row): what S1 measured goes with the start (dept-3's fixture row keeps its seat beside the error); the tool refuses if a daemon answers now
    expect(r.used("launch_dept_daemon").map((c) => c.args)).toEqual([
      { name: "dept-2", confirmed: { roster: [], unread: [] } }, { name: "dept-3", confirmed: { roster: ["master@4"], unread: [] } }, // TICKET-BUTTON 1: seats
    ]);
    expect(r.used("drain_verify")).toEqual([]);
    expect(r.used("rotate_dept_daemon")).toEqual([]);
  });

  it("refused before the stop: one Korean sentence, the tool's line small, 그대로 두었습니다; being deleted: the reason, no button; never a failure toast", async () => {
    const line = "[cys-dept] dept-1 비정형 등재 — kill 미수행(데몬 불변)";
    const r = rig({ rotate_dept_daemon: () => { throw line; } });
    await r.look();
    await r.fn.restartOneDept(r.f.departments[1]);
    expect(r.block("부서이름1")).toContain("지금은 다시 시작할 수 없습니다. 이 부서는 그대로 두었습니다.");
    expect(r.block("부서이름1")).toContain(`<small>${line}</small>`);
    const g = rig({ rotate_dept_daemon: () => { throw "dept-1 is being deleted"; } });
    await g.look();
    await g.fn.restartOneDept(g.f.departments[1]);
    expect(g.block("부서이름1")).toContain("지우는 중입니다. 다시 시작할 수 없습니다.");
    expect(g.block("부서이름1")).not.toContain("cc-dept-restart");
    expect([...r.toasts, ...g.toasts]).toEqual([]);
  });

  it("failed AFTER the stop (it no longer answers): down, its own sentence and 켜기, never 그대로 두었습니다; gone once it answers again", async () => {
    let stopped = false;
    const r = rig({
      rotate_dept_daemon: () => { stopped = true; throw "[cys-dept] ERROR: dept-1 rotate 재기동 실패"; },
      daemon_status: (a) => { if (stopped && a?.socket === "s1") throw "cannot connect to cysd at s1: Connection refused (os error 61)"; return { version: "0.15.6", daemon_pid: 100, started_at: 1 }; },
    });
    await r.look();
    await r.fn.restartOneDept(r.f.departments[1]);
    expect(r.block("부서이름1")).toContain("다시 켜지 못했습니다.");
    expect(r.block("부서이름1")).toContain('data-sock="s1">켜기</button>');
    expect(r.block("부서이름1")).not.toContain("그대로 두었습니다");
    r.f.departments[1].error = "cannot connect to cysd at s1: Connection refused (os error 61)";
    await r.look();
    expect(r.block("부서이름1")).toContain("다시 켜지 못했습니다.");
    delete r.f.departments[1].error;
    await r.look();
    expect(r.block("부서이름1")).not.toContain("다시 켜지 못했습니다.");
  });

  it("the save check gives no answer: a second question before any stop; no = nothing more (F3; R4 B, changed row: the check is the tool's)", async () => {
    const r = rig({ rotate_dept_daemon: () => { throw "unsaved_unknown:drain --verify: no answer"; } }, { confirm: [true, false] });
    await r.look();
    await r.fn.restartOneDept(r.f.departments[1]);
    expect(r.asked[1]?.body).toBe("저장 여부를 확인하지 못했습니다. 그래도 다시 시작할까요?");
    expect(r.used("rotate_dept_daemon").length).toBe(1);
    expect(r.scope.rotatingDaemon).toBe(false);
  });

  it("a look's identify asked before a restart and answered after it writes nothing: the restart's result and the identity measured at the press stay (F4a; codex r2 minor 7: the one held identify is counted)", async () => {
    const idf = held(() => ID());
    const r = rig({ daemon_status: idf.stub });
    await r.look();
    idf.hold = (a) => a?.socket === "s1";
    const second = r.tick(); // 10 s later: its identify of dept-1 waits
    await r.settle();
    expect(idf.waiting.map((w) => w.args?.socket)).toEqual(["s1"]);
    idf.hold = () => false;
    await r.fn.restartOneDept(r.f.departments[1]);
    idf.waiting[0]!.go({ version: "0.15.5", daemon_pid: 50, started_at: 0 }); // the older answer
    await second;
    await r.settle();
    expect(idf.waiting.length).toBe(1);
    expect(r.block("부서이름1")).toContain("부서이름1: 2명 모두 돌아왔습니다.");
    expect(r.block("부서이름1")).toContain("v0.15.6");
    expect(r.block("부서이름1")).not.toContain("0.15.5");
  });

  it("at the press, after the question, it is measured once more: changed meanwhile, or gone from the list = nothing started, one sentence (F4c)", async () => {
    const r = rig({}, { hold: true });
    await r.look();
    const up = r.fn.restartOneDept(r.f.departments[2]);
    await r.settle();
    delete r.f.departments[2].error; // it came up while the question was open
    r.holds[0](true);
    await up;
    expect(r.used("launch_dept_daemon")).toEqual([]);
    expect(r.block("부서이름2")).toContain("상태가 바뀌었습니다. 목록을 다시 확인해 주십시오.");
    const gone = r.fn.restartOneDept(r.f.departments[3]);
    await r.settle();
    r.f.departments.splice(3, 1); // deleted and out of the list while the question was open
    r.holds[1](true);
    await gone;
    expect(r.used("rotate_dept_daemon")).toEqual([]);
  });

  it("an error from the tool, then the daemon compared with the one at the press (daemon_pid, started_at): another one = restarted, its seats awaited; no answer = 결과를 확인하지 못했습니다, no 켜기 (F4d)", async () => {
    let pid = 100;
    const r = rig({
      rotate_dept_daemon: () => { pid = 200; throw "[cys-dept] ERROR: dept-1 새 데몬 확인 시간 초과"; },
      daemon_status: () => ({ version: "0.15.6", daemon_pid: pid, started_at: pid }),
    });
    await r.look();
    await r.fn.restartOneDept(r.f.departments[1]);
    expect(r.block("부서이름1")).toContain("부서이름1: 2명 모두 돌아왔습니다.");
    expect(r.block("부서이름1")).not.toContain("그대로 두었습니다");
    let after = false;
    const u = rig({
      rotate_dept_daemon: () => { after = true; throw "[cys-dept] ERROR: dept-1 rotate result not known"; },
      daemon_status: (a) => { if (after && a?.socket === "s1") throw "connection closed"; return { version: "0.15.6", daemon_pid: 100, started_at: 1 }; },
    });
    await u.look();
    await u.fn.restartOneDept(u.f.departments[1]);
    expect(u.block("부서이름1")).toContain("결과를 확인하지 못했습니다.");
    expect(u.block("부서이름1")).not.toContain('data-sock="s1">켜기</button>');
    expect(u.block("부서이름1")).not.toContain("그대로 두었습니다");
    // ADD1: a daemon whose identify carries neither daemon_pid nor started_at, answering after the error: honest, never "그대로 두었습니다". Changed for
    // TICKET-BUTTON 2: the press needs the whole identity, so the fields go missing only after the error
    let erred = false;
    const o = rig({ rotate_dept_daemon: () => { erred = true; throw "[cys-dept] ERROR: dept-1 rotate result not known"; }, daemon_status: () => (erred ? { version: "0.15.6" } : ID()) });
    await o.look();
    await o.fn.restartOneDept(o.f.departments[1]);
    expect(o.block("부서이름1")).toContain("결과를 확인하지 못했습니다. 부서는 지금 응답합니다.");
    expect(o.block("부서이름1")).not.toContain("그대로 두었습니다");
  });
});

describe("A4578 S7 wiring: the F4 method against codex r2's interleavings (HEAD-RULING-S7-R2-METHOD-707.md; R2-METHOD-DESIGN-706.md; HEAD-RULING-S7-METHOD-DESIGN-707.md)", () => {
  it("a list answer asked before a restart and answered after it is dropped whole: the restart's result stays, never 꺼져 있습니다 (codex r2 1; Q3)", async () => {
    const fl = held(() => r.f);
    const r = rig({ org_fleet: fl.stub });
    await r.look();
    fl.hold = () => true;
    const old = r.tick(); // the list is asked; its answer waits
    await r.settle();
    expect(fl.waiting.length).toBe(1);
    fl.hold = () => false;
    await r.fn.restartOneDept(r.f.departments[1]);
    const down = "cannot connect to cysd at s1: Connection refused (os error 61)";
    fl.waiting[0]!.go({ departments: r.f.departments.map((d) => (d.name === "dept-1" ? { ...d, error: down, surfaces: [] } : d)) }); // dept-1 down, as when it was asked
    await old;
    await r.settle();
    expect(fl.waiting.length).toBe(1);
    expect(r.block("부서이름1")).toContain("부서이름1: 2명 모두 돌아왔습니다.");
    expect(r.block("부서이름1")).not.toContain("꺼져 있습니다");
    expect(r.block("부서이름1")).toContain('data-sock="s1">다시 시작</button>');
  });

  it("a seat that joins while the question is open: nothing is stopped; the row is drawn from the new measure: 상태가 바뀌었습니다 (codex r2 2)", async () => {
    const r = rig({}, { hold: true });
    await r.look();
    const p = r.fn.restartOneDept(r.f.departments[1]);
    await r.settle();
    expect(r.holds.length).toBe(1); // the question is open
    r.f.departments[1].surfaces.push(seat(9, "worker-2", true));
    r.holds[0]!(true);
    await p;
    expect(r.used("drain_verify").length).toBe(0); // R4 B (changed row): the app makes no save check of its own
    expect(r.used("rotate_dept_daemon")).toEqual([]);
    expect(r.block("부서이름1")).toContain("상태가 바뀌었습니다. 목록을 다시 확인해 주십시오.");
    expect(r.block("부서이름1")).toContain('data-sock="s1">다시 시작</button>'); // it answers: the button of its current state
  });

  it("a refusal kept while the state is not known: no button, and a press asks nothing and starts nothing (codex r2 3)", async () => {
    const r = rig({ rotate_dept_daemon: () => { throw "[cys-dept] dept-1 비정형 등재 — kill 미수행(데몬 불변)"; } });
    await r.look();
    await r.fn.restartOneDept(r.f.departments[1]);
    expect(r.block("부서이름1")).toContain("그대로 두었습니다");
    r.f.departments[1].error = "connection closed";
    await r.look();
    expect(r.block("부서이름1")).not.toContain("cc-dept-restart");
    const asked = r.asked.length;
    await r.fn.restartOneDept(r.f.departments[1]);
    expect(r.asked.length).toBe(asked);
    expect(r.used("launch_dept_daemon")).toEqual([]);
  });

  it("after a tool error the daemon is compared on the fields both answers carry; a start from silence is never credited (codex r2 4)", async () => {
    const s = rig({ launch_dept_daemon: () => { throw "[cys-dept] ERROR: dept-3 기동 실패"; } });
    s.f.departments[3].error = "timeout";
    for (let i = 0; i < SILENT_LOOKS; i++) await s.look();
    await s.fn.restartOneDept(s.f.departments[3]); // silent: a start; it fails, and the daemon of before answers again
    expect(s.used("launch_dept_daemon").length).toBe(1);
    expect(s.block("부서이름3")).toContain("결과를 확인하지 못했습니다.");
    expect(s.block("부서이름3")).not.toContain("돌아왔습니다");
    let after = false;
    const p = rig({
      rotate_dept_daemon: () => { after = true; throw "[cys-dept] dept-1 데몬 미응답(ping 실패)"; },
      daemon_status: () => (after ? { version: "0.15.6", daemon_pid: 100 } : { version: "0.15.6", daemon_pid: 100, started_at: 1 }),
    });
    await p.look();
    await p.fn.restartOneDept(p.f.departments[1]); // changed for TICKET-BUTTON 2 (was: pid only at the press): both at the press, the pid only after: the same daemon on the field both carry
    expect(p.block("부서이름1")).toContain("그대로 두었습니다");
    let later = false;
    const n = rig({
      rotate_dept_daemon: () => { later = true; throw "[cys-dept] ERROR: dept-1 rotate result not known"; },
      daemon_status: () => (later ? { version: "0.15.6", daemon_pid: 300, started_at: 3 } : { version: "0.15.6" }),
    });
    await n.look();
    await n.fn.restartOneDept(n.f.departments[1]); // no field at the press: changed for TICKET-BUTTON 2 (was: sent, then nothing to compare): nothing is sent
    expect(n.used("rotate_dept_daemon")).toEqual([]);
    expect(n.block("부서이름1")).toContain("상태를 확인하지 못했습니다. 목록을 다시 확인해 주십시오.");
    expect(n.block("부서이름1")).not.toContain("돌아왔습니다");
  });

  it("the identify after the question fails: 상태를 확인하지 못했습니다, no button beside it; a department gone from the new list leaves the list (codex r2 5; Q4: two sentences)", async () => {
    const idf = held(() => ID());
    const r = rig({ daemon_status: idf.stub }, { hold: true });
    await r.look();
    const p = r.fn.restartOneDept(r.f.departments[1]);
    await r.settle();
    idf.hold = (a) => a?.socket === "s1"; // the measure after the question: its identify waits
    r.holds[0]!(true);
    await r.settle();
    expect(idf.waiting.map((w) => w.args?.socket)).toEqual(["s1"]);
    idf.waiting[0]!.no("connection closed");
    await p;
    expect(r.used("rotate_dept_daemon")).toEqual([]);
    expect(r.block("부서이름1")).toContain("상태를 확인하지 못했습니다. 목록을 다시 확인해 주십시오.");
    expect(r.block("부서이름1")).not.toContain("상태가 바뀌었습니다");
    expect(r.block("부서이름1")).not.toContain("cc-dept-restart");
    const gl = held(() => g.f);
    const g = rig({ org_fleet: gl.stub }, { hold: true });
    await g.look();
    const q = g.fn.restartOneDept(g.f.departments[3]);
    await g.settle();
    gl.hold = () => true; // the list after the question waits ...
    g.holds[0]!(true);
    await g.settle();
    expect(gl.waiting.length).toBe(1);
    gl.waiting[0]!.go({ departments: g.f.departments.filter((d) => d.name !== "dept-3") }); // ... and comes without dept-3: deleted while the question was open
    await q;
    expect(g.used("rotate_dept_daemon")).toEqual([]);
    expect(g.block("부서이름3")).toBe("");
  });

  it("being deleted (the tool's line) takes the button away; it ends when another daemon answers, or when the department has left the list (head 707 Q1)", async () => {
    let pid = 100;
    const del = "[cys-dept] dept-1 is being deleted: not started";
    const r = rig({ rotate_dept_daemon: () => { throw del; }, daemon_status: () => ({ version: "0.15.6", daemon_pid: pid, started_at: 1 }) });
    await r.look();
    await r.fn.restartOneDept(r.f.departments[1]);
    await r.look(); // the same daemon: still being deleted
    expect(r.block("부서이름1")).toContain("지우는 중입니다. 다시 시작할 수 없습니다.");
    expect(r.block("부서이름1")).not.toContain("cc-dept-restart");
    pid = 300; // another daemon answers: the deletion ended or was cancelled
    await r.look();
    expect(r.block("부서이름1")).not.toContain("지우는 중입니다");
    expect(r.block("부서이름1")).toContain('data-sock="s1">다시 시작</button>');
    const g = rig({ rotate_dept_daemon: () => { throw del; } });
    await g.look();
    await g.fn.restartOneDept(g.f.departments[1]);
    expect(g.block("부서이름1")).toContain("지우는 중입니다.");
    const d1 = g.f.departments.splice(1, 1)[0];
    await g.look(); // it left the list ...
    g.f.departments.splice(1, 0, d1);
    await g.look(); // ... and is listed again: nothing of before stays
    expect(g.block("부서이름1")).not.toContain("지우는 중입니다");
  });

  it("a change measured after the question is said as a change, also when the department went down and has no identity now (Q4; a guard, not RED: the code before the method said it right)", async () => {
    // Not RED: the code before the method already said this right; it guards the method's own order (a measured change before 'could not measure'; head 707)
    const r = rig({}, { hold: true });
    await r.look();
    const p = r.fn.restartOneDept(r.f.departments[1]);
    await r.settle();
    r.f.departments[1].error = "cannot connect to cysd at s1: Connection refused (os error 61)"; // it went down while the question was open
    r.holds[0]!(true);
    await p;
    expect(r.used("rotate_dept_daemon")).toEqual([]);
    expect(r.block("부서이름1")).toContain("상태가 바뀌었습니다. 목록을 다시 확인해 주십시오.");
    expect(r.block("부서이름1")).not.toContain("상태를 확인하지 못했습니다");
    expect(r.block("부서이름1")).toContain('data-sock="s1">켜기</button>'); // drawn from the new measure: down, so 켜기
  });
});

describe("A4578 S7 round 4: one press at a time, and the acting side does not trust the picture (HEAD-RULING-S7-R4-A4994-707.md; R4-DESIGN-706.md; CEO A4994)", () => {
  it("the second measure is the newest list: a look during the press asks nothing, and the press sends S1's seats as what was confirmed (codex r3 1)", async () => {
    const fl = held(() => r.f);
    const r = rig({ org_fleet: fl.stub }, { hold: true });
    await r.look();
    const p = r.fn.restartOneDept(r.f.departments[1]);
    await r.settle();
    fl.hold = () => true; // S1's list answer waits
    r.holds[0]!(true);
    await r.settle();
    expect(fl.waiting.length).toBe(1);
    const then = structuredClone(r.f); // the list as S1 asked it
    r.f.departments[1].surfaces.push(seat(9, "worker-2", true)); // a newer list would show worker-2
    fl.hold = () => false;
    await r.tick();
    await r.settle();
    expect(r.used("org_fleet").length).toBe(3); // the look before, S0, S1: nothing asked during the press
    fl.waiting[0]!.go(then);
    await p;
    expect(r.used("rotate_dept_daemon")[0]?.args.confirmed).toEqual({ pid: 100, started: 1, roster: ["master@2", "worker@3"], unread: [] }); // TICKET-BUTTON 1
  });

  it("an identify asked by a look and answered after a newer list writes nothing; a list that changed the state is looked at at once (codex r3 2)", async () => {
    const idh = held(ID);
    const r = rig({ daemon_status: idh.stub });
    await r.look();
    idh.hold = (q) => q?.socket === "s1"; // dept-1's identify waits; the base's (lane notes) answers
    const a = r.tick(); // the list answers; its identify waits
    await r.settle();
    expect(idh.waiting.length).toBe(1);
    r.f.departments[1] = { ...r.f.departments[1], error: "connection closed", surfaces: [] };
    await r.look(1_000); // one second later the list says it does not answer
    idh.waiting[0]!.go({ version: "0.15.5", daemon_pid: 100, started_at: 1 });
    await a;
    await r.settle();
    expect(r.block("부서이름1")).not.toContain("cc-dept-restart");
    expect(r.block("부서이름1")).not.toContain("0.15.5");
  });

  it("a start from silence: the press asks the button's rule again at S1; silence counted anew after a long question starts nothing (codex r3 3)", async () => {
    const r = rig({}, { hold: true });
    r.f.departments[3].error = "timeout";
    for (let i = 0; i < SILENT_LOOKS; i++) await r.look();
    const p = r.fn.restartOneDept(r.f.departments[3]);
    await r.settle();
    expect(r.holds.length).toBe(1); // 켤까요? is open
    r.tick(20_000); // the owner answers 20 s later
    await r.settle();
    r.holds[0]!(true);
    await p;
    expect(r.used("launch_dept_daemon")).toEqual([]);
    expect(r.block("부서이름3")).toContain("상태가 바뀌었습니다. 목록을 다시 확인해 주십시오.");
  });

  it("being deleted, and the identify after the tool's line fails: the daemon measured at the press is kept, so the same daemon does not end the deletion (codex r3 4)", async () => {
    let idFails = false;
    const del = "[cys-dept] dept-1 is being deleted: not started";
    const r = rig({ rotate_dept_daemon: () => { idFails = true; throw del; }, daemon_status: () => { if (idFails) throw "timeout"; return ID(); } });
    await r.look();
    await r.fn.restartOneDept(r.f.departments[1]);
    idFails = false;
    await r.look(); // the same daemon (100 @ 1) answers again
    expect(r.block("부서이름1")).toContain("지우는 중입니다. 다시 시작할 수 없습니다.");
    expect(r.block("부서이름1")).not.toContain("cc-dept-restart");
  });

  it("a department gone from the list at S1: nothing started, and its sentence stands once at the top of the list (codex r3 5)", async () => {
    const r = rig({}, { hold: true });
    await r.look();
    const p = r.fn.restartOneDept(r.f.departments[1]);
    await r.settle();
    r.f.departments.splice(1, 1);
    r.holds[0]!(true);
    await p;
    expect(r.used("rotate_dept_daemon")).toEqual([]);
    expect(r.host.innerHTML).not.toContain('<span class="cc-tasks-dept-name">부서이름1</span>');
    expect(r.host.innerHTML.split("부서이름1: 상태가 바뀌었습니다. 목록을 다시 확인해 주십시오.").length).toBe(2);
  });

  it("the lock: from the press to its result no look asks the list and a list answer asked before the press writes nothing; after it the list goes on (O3)", async () => {
    const fl = held(() => r.f);
    const r = rig({ org_fleet: fl.stub }, { hold: true });
    await r.look();
    fl.hold = () => true;
    const old = r.tick(); // asked before the press; its answer waits
    await r.settle();
    fl.hold = () => false;
    const p = r.fn.restartOneDept(r.f.departments[1]);
    await r.settle();
    const asked = r.used("org_fleet").length;
    await r.tick();
    await r.settle();
    expect(r.used("org_fleet").length).toBe(asked);
    fl.waiting[0]!.go({ departments: r.f.departments.map((d) => (d.name === "dept-1" ? { ...d, surfaces: [] } : d)) });
    await old;
    await r.settle();
    expect(r.block("부서이름1")).not.toContain("노드 없음");
    r.holds[0]!(false);
    await p;
    await r.look();
    expect(r.used("org_fleet").length).toBe(asked + 1);
  });

  it("the press sends what the owner confirmed; a refusal of the acting side is one sentence, nothing more, never a failure (R4 A)", async () => {
    const said: string[] = [];
    for (const [err, text] of [
      ["dept_changed:roster", "부서가 바뀌었습니다. 목록을 다시 보고 다시 눌러 주십시오."],
      ["dept_unread:live", "부서 상태를 지금 읽지 못해 아무것도 하지 않았습니다. 목록을 다시 보고 다시 눌러 주십시오."],
      ["dept_busy", "이 부서는 아직 다시 시작하는 중입니다. 아무것도 더 하지 않았습니다."],
    ]) {
      const r = rig({ rotate_dept_daemon: () => { throw err; } });
      await r.look();
      r.calls.length = 0;
      await r.fn.restartOneDept(r.f.departments[1]);
      expect(r.used("rotate_dept_daemon").length).toBe(1);
      expect(r.used("daemon_status").length).toBe(2); // S0 and S1 only: a refusal is not compared as a tool error
      expect(r.used("org_status")).toEqual([]);
      if (r.block("부서이름1").includes(text) && !r.block("부서이름1").includes("결과를 확인하지 못했습니다")) said.push(err);
    }
    expect(said).toEqual(["dept_changed:roster", "dept_unread:live", "dept_busy"]);
  });

  it("a worker joined after the question: the acting side's save check sees it; 그래도 재시작 sends the same confirmation once more with anyway, which the tool may still refuse (R4 B)", async () => {
    const sent: any[] = [];
    const r = rig({
      rotate_dept_daemon: (a) => {
        sent.push(a);
        throw a.anyway ? "dept_changed:roster" : 'unsaved:{"all_saved":false,"nodes":[{"role":"worker-2"}]}';
      },
    }, { confirm: [true, true] });
    await r.look();
    await r.fn.restartOneDept(r.f.departments[1]);
    expect(r.used("drain_verify")).toEqual([]);
    expect(r.asked.map((q) => q.title)).toEqual(["부서 다시 시작", "일부 노드 저장 미확인"]);
    expect(r.asked[1]?.body).toBe("UNSAVED-LIST");
    expect(sent.map((a) => a.anyway)).toEqual([false, true]);
    expect(sent[1]?.confirmed).toEqual(sent[0]?.confirmed);
    expect(r.block("부서이름1")).toContain("부서가 바뀌었습니다. 목록을 다시 보고 다시 눌러 주십시오.");
  });

  it("no answer from the acting side within its bound: the press ends, 결과를 알 수 없습니다, the list is read again; sent once, and its late answer writes nothing (R4 C)", async () => {
    let late: (v: unknown) => void = () => {};
    const r = rig({ rotate_dept_daemon: () => new Promise((ok) => (late = ok)) }, { late: true });
    await r.look();
    const before = r.used("org_fleet").length;
    void r.fn.restartOneDept(r.f.departments[1]);
    await r.settle();
    expect(r.scope.rotatingDaemon).toBe(false);
    expect(r.block("부서이름1")).toContain("결과를 알 수 없습니다. 목록을 다시 읽는 중입니다.");
    expect(r.used("org_fleet").length).toBe(before + 3); // S0, S1, the list read again
    expect(r.used("rotate_dept_daemon").length).toBe(1);
    late({});
    await r.settle();
    expect(r.used("org_status")).toEqual([]); // the late answer starts no wait for the seats
    expect(r.block("부서이름1")).toContain("결과를 알 수 없습니다.");
  });
});

describe("A4578 S7: the badge (ORDER point 4; RELEASE-PLAN-0156-LANES-684.md A and 9)", () => {
  const info = { appendChild: () => {} };
  const held = [{ name: "dept-1", socket: "s1" }, { name: "dept-3", socket: "s3" }];
  it("held departments: the ruled words; the tooltip adds the slower answers and promises no restart", () => {
    const r = rig();
    r.fn.showSkewBadge(info, "0.15.6", false, "0.15.6", held);
    const b = r.scope.verSkewBadge as any;
    expect(b?.textContent).toBe("부서 2개가 아직 이전 버전 · 하던 일이 끝나면 재시작하세요");
    expect(b?.title).toContain("그때까지 부서의 응답이 느릴 수 있습니다.");
    expect(b?.title).not.toContain("교대");
  });

  it("a click opens the list 「작업」 and restarts nothing, also after the new binary failed its check", async () => {
    const r = rig();
    r.fn.showSkewBadge(info, "0.15.6", true, "0.15.5", held);
    (r.scope.verSkewBadge as any)?.onclick?.();
    await r.settle();
    expect(r.opened).toEqual(["open", "tasks"]);
    r.scope.rotationIsBlocked = () => true;
    r.scope.ccOpen = true;
    r.fn.showSkewBadge(info, "0.15.6", true, "0.15.5", held);
    (r.scope.verSkewBadge as any)?.onclick?.();
    await r.settle();
    expect(r.opened).toEqual(["open", "tasks", "tasks"]);
    expect((r.scope.verSkewBadge as any)?.textContent).not.toContain("클릭하여 다시 확인");
    expect(r.rotations).toEqual([]);
    expect(r.asked).toEqual([]);
    expect(r.calls).toEqual([]);
  });

  it("the one notice after the update says the same and adds the slower answers", () => {
    const body = cut("checkVersionSkew", true) ?? "";
    expect(body).toContain("하던 일이 끝나면 상태바 배지를 눌러 부서마다 재시작하세요. 그때까지 부서의 응답이 느릴 수 있습니다.");
    expect(body).not.toContain("저장 후 교대하세요");
  });
});

describe("A4578 S7: the per-department button is held for 0.15.6 (CEO A5004 = H; HEAD-RULING-S7-HOLD-A5004-707.md; HOLD-POPULATION-706.md)", () => {
  it("TICKET-BUTTON 5 (CEO A6178; changed row: the hold is ended): the shipped value is on; each department but the base draws the button, and its press asks first", async () => {
    const shipped = LINES.map((l) => /^const DEPT_BUTTON: boolean = (true|false);$/.exec(l)?.[1]).find(Boolean);
    expect(shipped).toBe("true");
    const r = rig({}, { button: shipped === "true" });
    await r.look();
    await r.look();
    expect(r.block("부서이름1")).toContain('<button class="cc-dept-restart" data-sock="s1">다시 시작</button>');
    expect(r.block("본부 · CEO")).toContain("cc-tasks-dept-name");
    expect(r.block("본부 · CEO")).not.toContain("cc-dept-restart");
    await r.fn.restartOneDept(r.f.departments[1]);
    expect(r.asked[0]?.title).toBe("부서 다시 시작");
    expect(r.scope.rotatingDaemon).toBe(false);
  });

  it("the owner's texts are true with the shipped value: tooltip and update notice send him to 「↻ 재시작」 (all departments); switch on = today's texts", () => {
    const shipped = LINES.map((l) => /^const DEPT_BUTTON: boolean = (true|false);$/.exec(l)?.[1]).find(Boolean) === "true";
    const info = { appendChild: () => {} }, held = [{ name: "dept-1", socket: "s1" }];
    const title = (button: boolean) => {
      const r = rig({}, { button });
      r.fn.showSkewBadge(info, "0.15.6", false, "0.15.6", held);
      return String((r.scope.verSkewBadge as any)?.title);
    };
    // changed row (TICKET-BUTTON 5): the shipped value is on, so the owner is sent to each row's button; the off texts stay for the switch
    expect(title(shipped)).toContain("클릭하면 부서 목록을 엽니다. 다시 시작은 부서마다 그 줄의 단추로 합니다. 그때까지 부서의 응답이 느릴 수 있습니다.");
    expect(title(false)).toContain("클릭하면 부서 목록을 엽니다. 다시 시작은 위쪽 「↻ 재시작」 버튼으로 하며, 모든 부서를 함께 다시 시작합니다. 그때까지 부서의 응답이 느릴 수 있습니다.");
    expect(title(false)).not.toContain("부서마다");
    const notice = (cut("checkVersionSkew", true) ?? "").replace(/\s+/g, " "); // the one notice after an update, keyed on the same switch
    expect(notice).toContain(
      "DEPT_BUTTON ? `새 버전 v${appVer} 준비 — 하던 일이 끝나면 상태바 배지를 눌러 부서마다 재시작하세요. 그때까지 부서의 응답이 느릴 수 있습니다.` " +
        ": `새 버전 v${appVer} 준비 — 하던 일이 끝나면 위쪽 「↻ 재시작」 버튼으로 모든 부서를 함께 다시 시작하세요. 그때까지 부서의 응답이 느릴 수 있습니다.`",
    );
  });
  it("no user-visible text offers a click on the daemon badge as a restart, rotation or re-check (codex hold r1 M1 M2; HOLD-BADGE-TEXTS-706.md)", () => {
    for (const [p, line] of [
      ["ui/src/main.ts", "차단된 대상의 기존 데몬은 유지됩니다. 위쪽 「↻ 재시작」 버튼으로 다시 확인할 수 있습니다."],
      ["USER-MANUAL.md", "업데이트 후 스큐 배지가 떠 있으면 상단바 **[↻ 재시작]** 버튼으로 교대(배지를 누르면 작업 목록이 열립니다) |"],
      ["README.md", "남으면 상단바 [↻ 재시작] 버튼 또는 유휴 자동 교대(라이브 세션 0일 때 — 무손실)로 해소됩니다(배지를 누르면 작업 목록이 열립니다)."],
      ["README.en.md", "it resolves via the top bar's [↻ 재시작] (restart) button (the badge itself opens the task list) or"],
      ["ARCHITECTURE-AND-PHILOSOPHY.md", "배지를 띄우고(누르면 작업 목록이 열린다), 상단바 [↻ 재시작] 버튼 또는 **유휴 자동 교대**(라이브"],
    ] as const) {
      const text = readFileSync(new URL(`../../${p}`, import.meta.url), "utf-8");
      expect(text).toContain(line);
      for (const bad of ["badge-click", "클릭해 교대", "배지 클릭 교대", "클릭 교대 또는", "상태바 배지나 재시작"]) expect(text).not.toContain(bad);
    }
  });
});

describe("TICKET-BUTTON (CEO A6178; ITEM-0157 points 1-6): what the owner confirmed is held to, every new rule refuses when in doubt", () => {
  it("BUTTON 1: a seat replaced by another of its role while the question is open: nothing is sent, 상태가 바뀌었습니다", async () => {
    const r = rig({}, { hold: true });
    await r.look();
    const press = r.fn.restartOneDept(r.f.departments[1]);
    await r.settle();
    r.f.departments[1].surfaces[1] = seat(88, "worker", true); // worker 3 left, worker 88 came: the same roles
    r.holds[0]!(true);
    await press;
    expect(r.used("rotate_dept_daemon")).toEqual([]);
    expect(r.block("부서이름1")).toContain("상태가 바뀌었습니다. 목록을 다시 확인해 주십시오.");
  });

  it("BUTTON 1: the press sends seat instances, role@surface, alive and not readable apart", async () => {
    const r = rig();
    r.f.departments[1].surfaces.push(seat(9, "worker-2", null));
    await r.look();
    r.calls.length = 0;
    await r.fn.restartOneDept(r.f.departments[1]);
    expect(r.used("rotate_dept_daemon")[0]?.args.confirmed).toEqual({ pid: 100, started: 1, roster: ["master@2", "worker@3"], unread: ["worker-2@9"] });
  });

  it("BUTTON 2: no restart without the daemon's identity, both fields, at the press: nothing asked, nothing sent, the unmeasured sentence", async () => {
    for (const id of [{ version: "0.15.6" }, { version: "0.15.6", daemon_pid: 100 }, { version: "0.15.6", started_at: 1 }]) {
      const r = rig({ daemon_status: () => id });
      await r.look();
      r.calls.length = 0;
      await r.fn.restartOneDept(r.f.departments[1]);
      expect([JSON.stringify(id), r.asked.length, r.used("rotate_dept_daemon").length]).toEqual([JSON.stringify(id), 0, 0]);
      expect(r.block("부서이름1")).toContain("상태를 확인하지 못했습니다. 목록을 다시 확인해 주십시오.");
    }
  });

  it("BUTTON 2: the measure after the question gives the pid but not the start: not the same daemon proven, nothing sent", async () => {
    let n = 0;
    const r = rig({ daemon_status: (a) => (a?.socket === "s1" && ++n >= 3 ? { version: "0.15.6", daemon_pid: 100 } : ID()) }); // the look, S0, then S1
    await r.look();
    await r.fn.restartOneDept(r.f.departments[1]);
    expect([n, r.asked.length, r.used("rotate_dept_daemon").length]).toEqual([3, 1, 0]);
    expect(r.block("부서이름1")).toContain("상태를 확인하지 못했습니다. 목록을 다시 확인해 주십시오.");
  });

  it("BUTTON 4: 그래도 재시작 carries what the shown report named (seats not saved, daemons that did not answer); after a check without answer it carries none", async () => {
    const report = {
      all_saved: false, total: 2, summary: { saved: 1, timeout: 1, delivery_failed: 0, unverifiable: 0, skipped_restoring: 0 },
      nodes: [{ role: "master", surface: "surface:2", outcome: "saved", detail: "" }, { role: "worker", surface: "surface:3", outcome: "timeout", detail: "" }],
      unreachable: [{ dept: "dept-1", kind: "unresponsive" }, { dept: "dept-9", kind: "down" }],
    };
    const sent: any[] = [];
    const r = rig({ rotate_dept_daemon: (a) => { sent.push(a); if (!a.anyway) throw `unsaved:${JSON.stringify(report)}`; return {}; } }, { confirm: [true, true] });
    await r.look();
    await r.fn.restartOneDept(r.f.departments[1]);
    expect(sent.map((a) => [a.anyway, a.shown])).toEqual([[false, undefined], [true, ["surface:3", "dept:dept-1"]]]);
    const told: any[] = [];
    const r2 = rig({ rotate_dept_daemon: (a) => { told.push(a); if (!a.anyway) throw "unsaved_unknown:verify_failed: x"; return {}; } }, { confirm: [true, true] });
    await r2.look();
    await r2.fn.restartOneDept(r2.f.departments[1]);
    expect(told.map((a) => [a.anyway, a.shown])).toEqual([[false, undefined], [true, null]]);
  });

  it("BUTTON 4: the acting side refuses an anyway that does not hold any more: one sentence, nothing more", async () => {
    const said: string[] = [];
    for (const [err, text] of [
      ["dept_changed:unsaved", "부서가 바뀌었습니다. 목록을 다시 보고 다시 눌러 주십시오."],
      ["dept_unread:saves", "부서 상태를 지금 읽지 못해 아무것도 하지 않았습니다. 목록을 다시 보고 다시 눌러 주십시오."],
      ["dept_unread:identity", "부서 상태를 지금 읽지 못해 아무것도 하지 않았습니다. 목록을 다시 보고 다시 눌러 주십시오."],
      ["dept_unread:seat", "부서 상태를 지금 읽지 못해 아무것도 하지 않았습니다. 목록을 다시 보고 다시 눌러 주십시오."],
    ]) {
      const r = rig({ rotate_dept_daemon: (a) => { if (!a.anyway) throw 'unsaved:{"all_saved":false,"nodes":[]}'; throw err; } }, { confirm: [true, true] });
      await r.look();
      await r.fn.restartOneDept(r.f.departments[1]);
      if (r.used("rotate_dept_daemon").length === 2 && r.block("부서이름1").includes(text) && !r.block("부서이름1").includes("결과를 확인하지 못했습니다")) said.push(err!);
    }
    expect(said).toEqual(["dept_changed:unsaved", "dept_unread:saves", "dept_unread:identity", "dept_unread:seat"]);
  });

  it("BUTTON 6 (a guard): the button stays the owner's: the press is reached only from its click, and only the press sends a confirmation", () => {
    const press = LINES.findIndex((l) => /^async function restartOneDept\(/.test(l));
    const end = LINES.findIndex((l, i) => i > press && l === "}");
    const calls = LINES.map((l, i) => [l, i] as const).filter(([l, i]) => l.includes("restartOneDept(") && i !== press);
    expect(calls.length).toBe(1);
    expect(calls[0]![0]).toContain('addEventListener("click"');
    const sends = LINES.map((l, i) => [l, i] as const).filter(([l]) => /invoke\("(rotate|launch)_dept_daemon"/.test(l) && l.includes("confirmed"));
    expect(sends.length > 0 && sends.every(([, i]) => i > press && i < end)).toBe(true);
    for (const bad of [".click()", "dispatchEvent("]) expect(LINES.some((l) => l.includes(bad) && l.includes("cc-dept-restart"))).toBe(false);
  });
});
