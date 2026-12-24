// Row 82: the card that asks whether his Claude login may be used. No DOM is needed: a small stand-in is enough.
import { describe, it, expect } from "bun:test";
import { readFileSync } from "node:fs";
import { USAGE_ASK_KIND, USAGE_NO_LABEL, USAGE_YES_LABEL, isYesKey, usageAskActions } from "./usageask";
import { classifyPendingFeed, isBulkConfirmable, isConfirmableNotice, isEndedSeatRequest } from "./feedclass";

type Heard = { key: string; preventDefault: () => void; repeat?: boolean };
class El {
  className = "";
  textContent = "";
  tabIndex = -1;
  disabled = false;
  children: El[] = [];
  on: Record<string, ((e: Heard) => void)[]> = {};
  addEventListener(name: string, f: (e: Heard) => void) {
    (this.on[name] ??= []).push(f);
  }
  appendChild(c: El) {
    this.children.push(c);
    return c;
  }
  /** true = the page would still do what this key does by itself (Enter presses a button) */
  fire(name: string, key = ""): boolean {
    let own = true;
    for (const f of this.on[name] ?? []) f({ key, preventDefault: () => (own = false) });
    return own;
  }
}
function card(answer: (d: "yes" | "no") => Promise<void>) {
  const el = new El();
  const doc = { createElement: () => new El() } as unknown as Document;
  const actions = usageAskActions(doc, el as unknown as HTMLElement, answer) as unknown as El;
  return { el, yes: actions.children[0], no: actions.children[1] };
}

describe("row 82: the question on his Claude usage", () => {
  const item = { kind: USAGE_ASK_KIND, request_id: "daemon-1-0", daemon_issued: true, waiter: false, publisher_alive: null };

  it("has a class of its own: the palette, 'confirm all' and the mark of an ended seat never touch it", () => {
    expect(classifyPendingFeed(item)).toBe("usage-ask");
    expect(isConfirmableNotice(item)).toBe(false);
    expect(isBulkConfirmable(item)).toBe(false);
    expect(isEndedSeatRequest({ ...item, daemon_issued: false, publisher_alive: false })).toBe(false);
  });

  it("the kind is the daemon's", () => {
    const rust = readFileSync(new URL("../../src/living_rules/renewal/usage.rs", import.meta.url), "utf8");
    expect(rust).toContain(`pub const KIND: &str = "${USAGE_ASK_KIND}";`);
  });

  it("Y and ㅛ are a yes; Enter, Esc, Space, a held key and a shortcut are none", () => {
    for (const key of ["y", "Y", "ㅛ"]) expect(isYesKey({ key })).toBe(true);
    for (const key of ["Enter", "Escape", " ", "n", "ㅜ", "Tab", "yes"]) expect(isYesKey({ key })).toBe(false);
    for (const held of ["ctrlKey", "metaKey", "altKey", "repeat"]) expect(isYesKey({ key: "y", [held]: true })).toBe(false);
  });

  it("only a click on a button or Y on the card answers", () => {
    const said: string[] = [];
    const never = () => new Promise<void>(() => {});
    const { el, yes, no } = card((d) => (said.push(d), never()));
    expect([yes.textContent, no.textContent]).toEqual([USAGE_YES_LABEL, USAGE_NO_LABEL]);
    for (const key of ["Enter", "Escape", " "]) el.fire("keydown", key);
    el.fire("click");
    expect(yes.fire("keydown", "Enter")).toBe(false);
    expect(yes.fire("keydown", " ") || yes.fire("keyup", " ")).toBe(false);
    expect(yes.fire("keydown", "Tab")).toBe(true);
    expect(said).toEqual([]);
    el.fire("keydown", "ㅛ");
    expect(said).toEqual(["yes"]);
    no.fire("click");
    expect(said).toEqual(["yes"]);
    expect(yes.disabled && no.disabled).toBe(true);
  });

  it("after a refusal he can answer again", async () => {
    let n = 0;
    const { yes, no } = card(async () => {
      n += 1;
    });
    no.fire("click");
    await new Promise((r) => setTimeout(r, 0));
    expect(yes.disabled || no.disabled).toBe(false);
    yes.fire("click");
    expect(n).toBe(2);
  });

  it("the app draws it before the general Allow and Deny, and answers the daemon the card came from", () => {
    const main = readFileSync(new URL("./main.ts", import.meta.url), "utf8");
    const own = main.indexOf('classifyPendingFeed(item) === "usage-ask"');
    const general = main.indexOf('[["Allow", "allow", "allow"], ["Deny", "deny", "deny"]] as const');
    expect(own).toBeGreaterThan(0);
    expect(general).toBeGreaterThan(own);
    const branch = main.slice(own, main.indexOf("} else if (", own));
    expect(branch).toContain('invoke("feed_reply", { requestId: item.request_id, decision, socket: sock })');
  });
});
