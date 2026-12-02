import { describe, it, expect } from "bun:test";
import {
  BTN_INSTALL,
  BTN_NOT_NOW,
  defaultTicks,
  disclosureLines,
  failedDetailLines,
  installEnabled,
  needsRetry,
  runDone,
  runSummary,
  selectedKeys,
  toggleTick,
  verdictLabel,
  shouldOpenAtStart,
  retryKeys,
  type CliInfo,
  type InstallView,
  type RunSnapshot,
  type Verdict,
} from "./agentinstall";

const cli = (key: CliInfo["key"], present = false): CliInfo => ({
  key,
  display: key,
  vendor: "v",
  source_url: "https://example.invalid/install.sh",
  command: "curl -fsSL https://example.invalid/install.sh | bash",
  terms: ["https://example.invalid/terms"],
  present,
  path: present ? `/h/.local/bin/${key}` : null,
  version: present ? "1.0" : null,
});

describe("consent screen state", () => {
  it("agree all: every missing CLI is ticked by default and the install button is on", () => {
    const clis = [cli("claude"), cli("codex"), cli("agy")];
    const t = defaultTicks(clis);
    expect(t).toEqual({ claude: true, codex: true, agy: true });
    expect(selectedKeys(clis, t)).toEqual(["claude", "codex", "agy"]);
    expect(installEnabled(clis, t)).toBe(true);
  });

  it("agree some: unticking one removes only that CLI, order stays fixed", () => {
    const clis = [cli("claude"), cli("codex"), cli("agy")];
    const t = toggleTick(toggleTick(defaultTicks(clis), "codex"), "codex");
    expect(selectedKeys(clis, toggleTick(t, "codex"))).toEqual(["claude", "agy"]);
    expect(selectedKeys(clis, toggleTick(toggleTick(t, "claude"), "codex"))).toEqual(["agy"]);
  });

  it("nothing ticked: the install button is off (not now is the only way forward)", () => {
    const clis = [cli("claude"), cli("codex"), cli("agy")];
    const none = toggleTick(toggleTick(toggleTick(defaultTicks(clis), "claude"), "codex"), "agy");
    expect(installEnabled(clis, none)).toBe(false);
    expect(selectedKeys(clis, none)).toEqual([]);
  });

  it("reopen: a CLI that is already present is unticked and never selected, even if ticked", () => {
    const clis = [cli("claude", true), cli("codex"), cli("agy")];
    const t = defaultTicks(clis);
    expect(t).toEqual({ claude: false, codex: true, agy: true });
    expect(selectedKeys(clis, { claude: true, codex: false, agy: false })).toEqual([]);
    const allThere = [cli("claude", true), cli("codex", true), cli("agy", true)];
    expect(installEnabled(allThere, defaultTicks(allThere))).toBe(false);
  });

  it("the plain-words disclosure carries every sentence the owner order requires", () => {
    const text = disclosureLines().join("\n");
    expect(text).toContain("제3자");
    expect(text).toContain("약관");
    expect(text).toContain("직접 합니다"); // sign-in is done by the user afterwards
    expect(text).toContain("--dangerously-skip-permissions");
    expect(text).toContain("경고");
    expect(text).toContain("아무것도 설치하지 않고");
    expect(BTN_INSTALL).toBe("선택한 항목 설치");
    expect(BTN_NOT_NOW).toBe("나중에");
  });
});

describe("progress and failure", () => {
  const all: Verdict[] = ["present", "installed", "failed", "timed_out", "declined", "pending", "running"];

  it("every verdict has a label and only failed/timed_out ask for a retry", () => {
    for (const v of all) expect(verdictLabel(v).length).toBeGreaterThan(0);
    expect(all.filter(needsRetry)).toEqual(["failed", "timed_out"]);
  });

  it("failure detail keeps the last 12 non-empty lines and cuts long lines", () => {
    const lines = Array.from({ length: 20 }, (_, i) => `line ${i + 1}`);
    const out = failedDetailLines(`\n${lines.join("\n")}\n\n`);
    expect(out).toHaveLength(12);
    expect(out[0]).toBe("line 9");
    expect(out[11]).toBe("line 20");
    expect(failedDetailLines("x".repeat(400))[0]).toHaveLength(301);
    expect(failedDetailLines(null)).toEqual([]);
    expect(failedDetailLines("")).toEqual([]);
  });

  it("a run is done only when the file says done", () => {
    const snap = (state: "running" | "done"): RunSnapshot => ({ schema: 1, state, run_id: "r", clis: {} });
    expect(runDone(null)).toBe(false);
    expect(runDone(snap("running"))).toBe(false);
    expect(runDone(snap("done"))).toBe(true);
  });

  it("the summary skips declined CLIs", () => {
    const run: RunSnapshot = {
      schema: 1,
      state: "done",
      run_id: "r",
      clis: {
        claude: { selected: true, verdict: "installed", path: "/p", version: "1", detail: null },
        codex: { selected: false, verdict: "declined", path: null, version: null, detail: null },
        agy: { selected: true, verdict: "failed", path: null, version: null, detail: "boom" },
      },
    };
    expect(runSummary(run)).toBe("claude 설치 완료 · agy 설치 실패");
  });
});

describe("startup and retry decisions", () => {
  const view = (over: Partial<InstallView>): InstallView => ({
    os: "unix",
    auto_show: true,
    running: false,
    consent: { state: "absent" },
    clis: [cli("claude"), cli("codex"), cli("agy")],
    result: null,
    ...over,
  });
  it("opens at start only when the backend says so, no other modal is open and no install runs", () => {
    expect(shouldOpenAtStart(view({}), false)).toBe(true);
    expect(shouldOpenAtStart(view({}), true)).toBe(false);
    expect(shouldOpenAtStart(view({ auto_show: false }), false)).toBe(false);
    expect(shouldOpenAtStart(view({ running: true }), false)).toBe(false);
  });
  it("retry is offered only for failed and timed-out CLIs, in fixed order", () => {
    const run: RunSnapshot = {
      schema: 1,
      state: "done",
      run_id: "r",
      clis: {
        agy: { selected: true, verdict: "timed_out", path: null, version: null, detail: "x" },
        claude: { selected: true, verdict: "installed", path: "/p", version: "1", detail: null },
        codex: { selected: true, verdict: "failed", path: null, version: null, detail: "y" },
      },
    };
    expect(retryKeys(run)).toEqual(["codex", "agy"]);
    expect(retryKeys(null)).toEqual([]);
    expect(retryKeys({ ...run, state: "running" })).toEqual([]);
  });
});
