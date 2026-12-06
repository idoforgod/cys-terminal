// 0.15.4 item 3 — feed kind `owner-need` (a head asks the owner): the GUI must not draw Allow/Deny on it.
// Allow/Deny on this kind would do nothing the owner means (only the opener's role closes the record, with `answered` or
// `withdrawn`; the card is a read-only note and no owner decision word exists): the product calls such a button deceptive and
// gives each such kind its own class (cycle-verify, team-create, repair-approval). RED on the tree before the feature: the
// kind falls into "standard".
import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import {
  classifyPendingFeed,
  feedCreatedToastTitle,
  FEED_TOAST_APPROVAL_TITLE,
  isEndedSeatRequest,
  isOwnerCardKind,
  OWNER_NEED_KIND,
  parseOwnerNeedBody,
} from "./feedclass";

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

  test("main.ts draws a READ-ONLY card for the class: no button, no feed_reply, no owner decision word (CUT R1: only the opener closes)", () => {
    expect(main).toContain('classifyPendingFeed(item) === "owner-need"');
    const at = main.indexOf('classifyPendingFeed(item) === "owner-need"');
    // the card is the branch up to the next `else if (item.status === "pending"` (the generic Allow/Deny branch follows it)
    const end = main.indexOf('} else if (item.status === "pending"', at + 10);
    expect(end).toBeGreaterThan(at);
    const card = main.slice(at, end);
    expect(card).not.toContain('createElement("button")');
    expect(card).not.toContain("feed_reply");
    expect(card).not.toContain("answered-by-owner");
    expect(card).not.toContain('"Allow"');
    expect(card).not.toContain('"Deny"');
    expect(card).toContain("textContent");
  });

  test("the 'created' toast does not call it an approval request (the title comes from feedCreatedToastTitle; onDaemonEvent is untouched)", () => {
    const title = feedCreatedToastTitle("owner-need");
    expect(title).not.toBe(FEED_TOAST_APPROVAL_TITLE);
    expect(title).toContain("오너");
    expect(feedCreatedToastTitle("permission")).toBe(FEED_TOAST_APPROVAL_TITLE);
  });
});

describe("owner-need — kind literal and body reader", () => {
  test("the kind literal is the daemon's (src/owner_need.rs is the one definition)", () => {
    const rust = readFileSync(new URL("../../src/owner_need.rs", import.meta.url), "utf-8");
    expect(rust).toContain(`pub const KIND: &str = "${OWNER_NEED_KIND}";`);
    const prod = rust.slice(0, rust.indexOf("#[cfg(test)]"));
    expect(prod).not.toContain("answered-by-owner"); // CUT R1: the daemon has no owner decision word any more
  });

  test("parseOwnerNeedBody reads the daemon-built body and refuses anything else", () => {
    expect(parseOwnerNeedBody('{"v":1,"role":"master","line":"decide the window"}')).toEqual({ role: "master", line: "decide the window" });
    for (const bad of ["", "not json", '{"v":2,"role":"master","line":"x"}', '{"v":1,"role":"","line":"x"}', '{"v":1,"role":"master","line":""}', "[]", "null"]) {
      expect(parseOwnerNeedBody(bad)).toBeNull();
    }
    expect(parseOwnerNeedBody(undefined)).toBeNull();
    expect(parseOwnerNeedBody(42)).toBeNull();
  });
});
