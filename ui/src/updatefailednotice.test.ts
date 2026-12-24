// A6682: an update that failed must be seen. The app may fail before this window listens, so the text waits in the app's list of
// notices and is fetched once the window is there. Here the window's own lines run against a pretend app.
import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { GUIDE_TTL_MS, needsExpiryBanner, toastTtl } from "./toastttl";

declare const Bun: { Transpiler: new (o: { loader: "ts" }) => { transformSync(s: string): string }; sleep(ms: number): Promise<void> };

const SRC = readFileSync(new URL("./main.ts", import.meta.url), "utf8");
const START = SRC.indexOf("  const showOnboardNotice = ");
const BLOCK = SRC.slice(START, SRC.indexOf("\n  }\n", SRC.indexOf('const notices = await invoke("onboard_notices")', START)) + 5);
const JS = new Bun.Transpiler({ loader: "ts" }).transformSync(`async function boot(listen: any, invoke: any, stickyToast: any) {\n${BLOCK}\n}\nboot;`);
const boot = new Function(`${JS}\nreturn boot;`)() as (listen: unknown, invoke: unknown, stickyToast: unknown) => Promise<void>;

type Notice = { kind: string; message: string };
/** The app: keeps first, then sends; the failed update stays in the list until the window says that it was shown (src-tauri/src/init_pack_words.rs `shown`). */
class App {
  list: Notice[] = [];
  live: ((e: { payload: Notice }) => void) | null = null;
  push(n: Notice): void {
    this.list = [...this.list.filter((x) => x.kind !== n.kind), n];
    this.live?.({ payload: n });
  }
  /** A new window (start or reload): what it puts up, by toast id and in order. `during` = right after it listens. */
  async window(during?: () => void, answers = true): Promise<{ shown: Map<string, string>; calls: string[] }> {
    const shown = new Map<string, string>();
    const calls: string[] = [];
    this.live = null;
    await boot(
      async (_: string, f: (e: { payload: Notice }) => void) => {
        this.live = f;
        during?.();
      },
      async (command: string, args?: { message?: string }) => {
        if (command === "onboard_notice_shown") {
          this.list = this.list.filter((x) => x.kind !== "update-failed" || x.message !== args?.message);
          return;
        }
        expect(command).toBe("onboard_notices");
        if (!answers) throw new Error("the window was reloaded before the answer came");
        return this.list;
      },
      (id: string, _c: string, title: string, body: string) => {
        shown.set(id, `${title}|${body}`);
        calls.push(id);
      },
    );
    return { shown, calls };
  }
}
const FAILED = { kind: "update-failed", message: "No space left\n\n새 팩 반영(init-pack) 실패" };
const ID = "onboard-update-failed";

describe("A6682 — a failed update is seen", () => {
  test("it failed before the window was there: shown when the window comes, not again after a reload", async () => {
    const app = new App();
    app.push(FAILED);
    const first = await app.window();
    expect([...first.shown]).toEqual([[ID, `업데이트 경고|${FAILED.message}`]]);
    expect(first.calls).toEqual([ID]);
    expect((await app.window()).calls).toEqual([]);
  });

  test("it failed while the window listened: shown, not again after a reload", async () => {
    const app = new App();
    const w = await app.window();
    app.push(FAILED);
    await Bun.sleep(0);
    expect(w.calls).toEqual([ID]);
    expect((await app.window()).calls).toEqual([]);
  });

  test("it failed between listening and fetching: one toast", async () => {
    const app = new App();
    const w = await app.window(() => app.push(FAILED));
    expect([...w.shown.keys()]).toEqual([ID]);
    await Bun.sleep(0);
    expect((await app.window()).calls).toEqual([]);
  });

  test("the window reloads between the fetch and the display: the next window shows it, the one after that does not", async () => {
    const app = new App();
    app.push(FAILED);
    expect((await app.window(undefined, false)).calls).toEqual([]);
    expect((await app.window()).calls).toEqual([ID]);
    expect((await app.window()).calls).toEqual([]);
  });

  test("ten minutes on the screen, then one banner of the system: the timer of its id", () => {
    expect(toastTtl("sticky", ID).ttlMs).toBe(GUIDE_TTL_MS);
    expect(needsExpiryBanner(ID)).toBe(true);
  });

  test("a second failure is shown again, and the other notices are kept as before", async () => {
    const app = new App();
    app.push({ kind: "restored", message: "r" });
    app.push(FAILED);
    expect([...(await app.window()).shown.keys()].sort()).toEqual(["onboard-restored", ID].sort());
    const w = await app.window();
    expect(w.calls).toEqual(["onboard-restored"]);
    app.push(FAILED);
    expect(w.calls).toEqual(["onboard-restored", ID]);
  });
});
