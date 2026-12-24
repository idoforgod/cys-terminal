// A4578 A5 P4 (W2 worker-5; HEAD-RULING-A5-P3-CLOSED-P4-GO-697.md point 4): one toast lives 180 s and covered the base and all
// departments together, so a restart of several departments went on with nothing on the screen. It runs the real functions of
// main.ts and the real lifetimes of toastttl.ts on a clock that moves 40 s per daemon (a 30 s stop + start).
import { describe, it, expect } from "bun:test";
import { readFileSync } from "node:fs";
import { toastTtl } from "./toastttl";

declare const Bun: { Transpiler: new (o: { loader: "ts" }) => { transformSync(s: string): string } };
const main = readFileSync(new URL("./main.ts", import.meta.url), "utf-8");
const begin = main.indexOf("let verSkewBadge:");
const end = main.indexOf("async function promptPackInstall", begin);
if (begin < 0 || end < begin) throw new Error("rotation function region missing");
const js = new Bun.Transpiler({ loader: "ts" }).transformSync(main.slice(begin, end));

const SECS = 40;
const depts = Object.fromEntries([1, 2, 3, 4, 5, 6].map((i) => [`dept-${i}`, { socket: `s${i}`, display_name: `부서이름${i}` }]));

type Seen = { who: string; until: number; at: number; text: string };
function rig() {
  let now = 0;
  const up = new Map<string, { until: number; text: string }>();
  const seen: Seen[] = [];
  const scope = {
    rotatingDaemon: false, purgingDept: false, factoryResetting: false, resetCompleted: false,
    document: { getElementById: () => null, createElement: () => ({ remove() {} }) },
    invoke: async (cmd: string, args?: { name?: string; socket?: string }) => {
      if (cmd === "app_version") return "0.15.6";
      if (cmd === "daemon_status") return { version: "0.15.5" };
      if (cmd === "list_depts") return { depts };
      if (cmd === "drain_verify") return { all_saved: true, nodes: [], pending_loss_warning: [] };
      if (cmd === "rotate_daemon" || cmd === "rotate_dept_daemon") {
        now += SECS;
        const id = ["rotate-daemon", "restart-daemon"].find((i) => up.has(i));
        const t = id ? up.get(id)! : { until: 0, text: "" };
        seen.push({ who: args?.name ?? "base", until: t.until, at: now, text: t.text });
      }
      return { restore_ok: true };
    },
    toast: () => {},
    stickyToast: (id: string, _c: string, title: string, body: string) =>
      up.set(id, { until: now + toastTtl("sticky", id).ttlMs / 1000, text: `${title} ${body}` }),
    dismissToast: (id: string) => up.delete(id),
    confirmModal: async () => true,
    daemonActionBlocked: () => false,
    daemonActionBlockedMsg: () => "",
    classifyDrainVerifyFallback: () => null,
    drainVerifyFallbackToast: () => ({ title: "", body: "" }),
    drainVerifyUnresponsiveLines: () => [],
    drainVerifyReportText: () => "",
    noteRegistryReadSkip: () => {},
  };
  const names = "detectSkew, manualRestartAllDaemons";
  const api = new Function("scope", `with (scope) { ${js}\nreturn {${names}}; }`)(scope) as {
    detectSkew(v: string): Promise<{ skewedDepts: { name: string; socket: string }[] }>;
    manualRestartAllDaemons(): Promise<void>;
  };
  return { api, seen, left: () => up.size };
}

async function check(run: (r: ReturnType<typeof rig>) => Promise<void>, verb: string) {
  const r = rig();
  await run(r);
  expect(r.seen.map((s) => s.who)).toEqual(["base", ...Object.keys(depts)]); // CONTROL: 7 daemons, 280 s
  const dark = r.seen.filter((s) => s.until < s.at).map((s) => `${s.who} at ${s.at} s`);
  expect(dark).toEqual([]); // no toast on the screen while this daemon restarted
  r.seen.forEach((s, i) => {
    const name = i === 0 ? "본부" : `부서이름${i}`;
    expect(s.text).toContain(`${name} ${verb} (${i + 1}/7)`);
    expect(s.text).toContain("최대 1분");
  });
  expect(r.left()).toBe(0);
}

describe("A4578 A5 P4: a toast stays up for every daemon of a long restart", () => {
  it("manual restart: base and six departments", () => check((r) => r.api.manualRestartAllDaemons(), "재시작 중"));
});
