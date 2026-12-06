// 0.15.4 item 3 — feed kind `owner-need` (a head asks the owner): the GUI must not draw Allow/Deny on it.
// Allow/Deny on this kind would do nothing the owner means (the record is closed by the opener or by the owner's
// [확인], decision `answered-by-owner`): the product calls such a button deceptive and gives each such kind its own class
// (cycle-verify, team-create, repair-approval). RED on the tree before the feature: the kind falls into "standard".
import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { classifyPendingFeed, isEndedSeatRequest, isOwnerCardKind } from "./feedclass";

const main = readFileSync(new URL("./main.ts", import.meta.url), "utf-8");

describe("owner-need — no deceptive Allow/Deny", () => {
  test("the kind has its own class (not 'standard')", () => {
    expect(classifyPendingFeed({ kind: "owner-need", request_id: "on-1-1" }) as string).toBe("owner-need");
    // a daemon-issued look-alike id does not change the class (the daemon refuses such ids; the class follows the kind)
    expect(classifyPendingFeed({ kind: "owner-need", request_id: "daemon-1-1", daemon_issued: true }) as string).toBe("owner-need");
  });

  test("other kinds keep their class", () => {
    expect(classifyPendingFeed({ kind: "permission", request_id: "r1" })).toBe("standard");
    expect(classifyPendingFeed({ kind: "team-create-request", request_id: "tp-1" })).toBe("team-create");
    expect(classifyPendingFeed({ kind: "cycle-verify", request_id: "r2" })).toBe("cycle-verify");
  });

  test("a dead asker stays visible: owner-need is NOT an owner-card kind, so 'the asking seat ended' is marked (ruling: no expiry)", () => {
    expect(isOwnerCardKind("owner-need")).toBe(false);
    expect(
      isEndedSeatRequest({ kind: "owner-need", request_id: "on-1-1", status: "pending", waiter: false, publisher_alive: false }),
    ).toBe(true);
  });

  test("main.ts draws a card for the class (one [확인], no Allow/Deny) and a toast that does not say 'approval request'", () => {
    expect(main).toContain('classifyPendingFeed(item) === "owner-need"');
    const at = main.indexOf('classifyPendingFeed(item) === "owner-need"');
    const card = main.slice(at, at + 3200);
    expect(card).toContain("answered-by-owner");
    expect(card).not.toContain('"Allow"');
    expect(card).not.toContain('"Deny"');
    const created = main.indexOf('if (name === "feed.item.created") {');
    expect(created).toBeGreaterThan(0);
    const toastBranch = main.slice(created, main.indexOf("refreshFeed();", created));
    expect(toastBranch).toContain("OWNER_NEED_KIND");
  });
});
