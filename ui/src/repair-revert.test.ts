import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";

const source = readFileSync(new URL("./main.ts", import.meta.url), "utf8");
const transpiler = new (globalThis as unknown as {
  Bun: { Transpiler: new (options: { loader: "ts" }) => { transformSync: (text: string) => string } };
}).Bun.Transpiler({ loader: "ts" });

function rig(mode: string, socket?: string) {
  const begin = source.indexOf("let revertInFlight =");
  const end = source.indexOf("// end bound revert", begin);
  expect(begin).toBeGreaterThan(0);
  expect(end).toBeGreaterThan(begin);
  const calls: { action: string; socket: string | null; reference?: string }[] = [];
  const messages: string[] = [];
  const ws = { id: 1, socket, tree: null };
  let active = ws;
  let changed = () => {};
  class Observer {
    constructor(cb: () => void) { changed = cb; }
    observe() {}
    disconnect() {}
    takeRecords() { return []; }
  }
  const invoke = async (method: string, args: typeof calls[number]) => {
    expect(method).toBe("repair_revert_bound");
    calls.push(args);
    if (args.action === "preview") {
      if (mode === "old") return { repairs: [] };
      if (mode === "switched") active = { ...ws, id: 2 };
      return { reference: "ref", department: "Dev", label: "Development", repair: "R-1",
        revision: "revision", symptom: "symptom", targets: ["hooks/a.sh"], hooks: ["settings:Start:x"] };
    }
    if (mode === "lost") throw Error("unknown");
    return { repair: "R-1", reverted: true };
  };
  const confirm = async (_title: string, info: string) => {
    messages.push(info);
    if (mode === "switch") active = { ...ws, id: 3 };
    if (mode === "away-back") changed();
    return mode !== "cancel";
  };
  const run = new Function("current", "invoke", "confirmModal", "toast", "IS_WINDOWS", "MutationObserver", "root",
    transpiler.transformSync(source.slice(begin, end)) + "\nreturn revertSelected;")(
      () => active, invoke, confirm, (...s: string[]) => messages.push(s.join(" ")), false, Observer, {}) as () => Promise<void>;
  return { run, calls, messages };
}

test("row9b no pane required, selected department or explicit HQ, one commit on double click", async () => {
  for (const socket of [undefined, "a", "b"]) {
    const r = rig("ok", socket);
    await Promise.all([r.run(), r.run()]);
    expect(r.calls.map(c => c.action)).toEqual(["preview","commit"]);
    expect(r.calls.every(c => c.socket === (socket ?? null))).toBe(true);
    expect(r.calls[1].reference).toBe("ref");
    for (const detail of ["Development","Dev","R-1","revision","symptom","hooks/a.sh","settings:Start:x"])
      expect(r.messages[0]).toContain(detail);
  }
});
test("row9b cancel or switch discards preview, old daemon never falls back", async () => {
  for (const mode of ["cancel","switched","switch","away-back","old"]) {
    const r = rig(mode,"a");
    await r.run();
    expect(r.calls.map(c => c.action)).toEqual(mode === "old" ? ["preview"] : ["preview","cancel"]);
  }
});
test("row9b uncertain reply never retries a mutation", async () => {
  const r = rig("lost","b");
  await r.run();
  expect(r.calls.map(c => c.action)).toEqual(["preview","commit"]);
  expect(r.messages.at(-1)).toContain("unknown");
});
