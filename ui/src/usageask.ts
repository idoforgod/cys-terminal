// 0156-USAGEASK (row 82): the one question whether the renewal of the rules may use his Claude login. The words come from the daemon
// (src/living_rules/renewal/usage.rs), which takes yes and no from the app alone. Nothing here answers for him: only a click on a button,
// or Y (the same key gives ㅛ on a Korean keyboard) while the card itself is chosen.

/** The kind of the card: `usage::KIND` of the daemon (usageask.test.ts compares the two). */
export const USAGE_ASK_KIND = "rules-usage";
export const USAGE_YES_LABEL = "[Y] 네, 써도 됩니다";
export const USAGE_NO_LABEL = "아니요";

/** Enter, Esc, Space and a key held together with another one are no yes. */
export function isYesKey(e: { key: string; ctrlKey?: boolean; metaKey?: boolean; altKey?: boolean; repeat?: boolean }): boolean {
  return !e.ctrlKey && !e.metaKey && !e.altKey && !e.repeat && (e.key === "y" || e.key === "Y" || e.key === "ㅛ");
}

/** The two buttons, wired to `answer`. While an answer is on its way the card takes no second one. */
export function usageAskActions(doc: Document, card: HTMLElement, answer: (decision: "yes" | "no") => Promise<void>): HTMLElement {
  const actions = doc.createElement("div");
  actions.className = "fi-actions";
  const buttons: HTMLButtonElement[] = [];
  let sent = false;
  const send = async (decision: "yes" | "no") => {
    if (sent) return;
    sent = true;
    buttons.forEach((b) => (b.disabled = true));
    try {
      await answer(decision);
    } finally {
      sent = false;
      buttons.forEach((b) => (b.disabled = false));
    }
  };
  for (const [label, decision, cls] of [[USAGE_YES_LABEL, "yes", "allow"], [USAGE_NO_LABEL, "no", "deny"]] as const) {
    const b = doc.createElement("button");
    b.className = cls;
    b.textContent = label;
    b.addEventListener("click", () => void send(decision));
    // a button that has the focus is pressed by Enter and Space: here that would be a yes nobody meant
    b.addEventListener("keydown", (e) => {
      if (e.key === "Enter" || e.key === " ") e.preventDefault();
    });
    b.addEventListener("keyup", (e) => {
      if (e.key === " ") e.preventDefault();
    });
    buttons.push(b);
    actions.appendChild(b);
  }
  card.tabIndex = 0;
  card.addEventListener("keydown", (e) => {
    if (!isYesKey(e)) return;
    e.preventDefault();
    void send("yes");
  });
  return actions;
}
