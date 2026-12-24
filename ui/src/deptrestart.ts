// A4578 S7: restart ONE department from the app (HEAD-RULING-S7-DESIGN-697.md; S7-DESIGN-702.md, -ADD1). Pure: what a department's row says, what the question says, when
// its seats count as back. Nothing here starts or stops anything.
export type DeptSeat = { role: string; alive: boolean | null; working: boolean | null; at?: string }; // null = could not be read; at = its surface id (TICKET-BUTTON 1)
/** refusal = the tool said no and the same daemon still answers (left as it was); failed = it said no and nothing listens any more (down after the stop);
 *  uncertain = it said no and whether the daemon is the one of before could not be measured. unknown = a call failed in a way that says nothing. */
export type DeptFacts = { answer: "ok" | "silent" | "gone" | "unknown"; version?: string; appVersion: string; looks: number; step?: string; refusal?: string; failed?: string; uncertain?: string; deleting?: string; deletingOf?: Ident | null };
/** small = the tool's own line, under the sentence for the owner. */
export type DeptRow = { text: string; small?: string; button: "다시 시작" | "켜기" | null };
/** Looks in a row without an answer. A look more than 15 s after the last one starts at one: the Mac slept, and a daemon that just woke up is not silent. */
export type Silence = { looks: number; at: number };
export const SILENT_LOOKS = 6;
/** A failed call (A4578 S7 F4e): down only when nothing listens (no socket file, connection refused: the app's connect error); a timeout is no answer. */
export const failKind = (e: string): DeptFacts["answer"] =>
  e === "timeout" ? "silent" : /^cannot connect to cysd.*\(os error (2|61|111)\)$/.test(e) ? "gone" : "unknown";
export const nextSilence = (before: Silence | undefined, answered: boolean, now: number): Silence =>
  ({ looks: answered ? 0 : before && before.looks > 0 && now - before.at <= 15 ? before.looks + 1 : 1, at: now });

export type Ident = { pid?: number; started?: number }; // a daemon's identity from system.identify (daemon_pid, started_at); a failed identify is none (F4 method)
export const hasId = (a: Ident | null | undefined): boolean => a?.pid != null || a?.started != null;
/** TICKET-BUTTON 2: a restart needs the daemon's whole identity, both fields (every supported daemon gives both; a missing one = not measured). */
export const fullId = (a: Ident | null | undefined): boolean => a?.pid != null && a?.started != null;
/** The same daemon, compared on the fields both carry; undefined = no field both carry: nothing measured, never taken as the same one or another. Another daemon
 *  (otherDaemon): measured different, or one with an identity where a had none (head 707 Q1: a new daemon ends a deletion). */
export function sameDaemon(a: Ident | null | undefined, b: Ident | null | undefined): boolean | undefined {
  const k = (["pid", "started"] as const).filter((f) => a?.[f] != null && b?.[f] != null);
  return k.length ? k.every((f) => a![f] === b![f]) : undefined;
}
export const otherDaemon = (a: Ident | null | undefined, b: Ident | null | undefined): boolean => sameDaemon(a, b) === false || (!hasId(a) && hasId(b));
/** The state from the CURRENT measure (R2-METHOD-DESIGN-706.md 1): ok = its daemon answered the list. deleting is the one state from an earlier tool line: it only
 *  takes a button away, and ends when the department leaves the list or another daemon answers (head 707 Q1). busy = this app restarts it now. allowedAction is
 *  the one rule for the button, at render and at the press (design 2): the current state alone; the texts of earlier outcomes never decide it. */
export type DeptState = DeptFacts["answer"] | "deleting" | "busy";
export const deptState = (f: DeptFacts): DeptState => (f.step ? "busy" : f.deleting ? "deleting" : f.answer);
export const allowedAction = (s: DeptState, looks: number): "restart" | "start" | null => (s === "ok" ? "restart" : s === "gone" || (s === "silent" && looks >= SILENT_LOOKS) ? "start" : null);
/** After the tool's error (design 4, step 5): the daemon measured now (its identity, or how the call failed) against the confirmed one. A restart counts when another
 *  daemon answers on a field both carry; a start only after a confirmed absence, never after silence. null = it happened: its seats are awaited. */
export function outcomeAfterError(start: boolean, at: { state: DeptFacts["answer"]; id: Ident | null }, now: Ident | Exclude<DeptFacts["answer"], "ok">, tool: string): Partial<DeptFacts> | null {
  const fail = typeof now === "string" ? now : undefined, id = typeof now === "string" ? null : now;
  // codex r3 4: else S1's daemon. TICKET-BUTTON 3 (codex r4 m1): an identify without either field is unknown, not another daemon: S1's stays; only gone is absence
  if (tool.includes("is being deleted")) return { deleting: tool, deletingOf: hasId(id) ? id : fail === "gone" ? null : at.id, answer: fail ?? "ok" };
  if (fail === "gone") return { failed: tool, answer: "gone" };
  const same = sameDaemon(at.id, id);
  if (!start && same !== undefined) return same ? { refusal: tool, answer: "ok" } : null;
  if (start && at.state === "gone" && !fail) return null;
  return { uncertain: tool, answer: fail ?? "ok" };
}
/** TICKET-BUTTON 4: what the owner is shown of a save report (main.ts drainVerifyReportText): each seat not saved by its surface, each department that did not
 *  answer as dept:<name>. "Restart anyway" carries these; the acting side (anyway_refusal) refuses a seat not saved that is not among them. */
export const shownKeys = (r: { nodes?: { outcome: string; surface?: string }[]; unreachable?: { kind: string; dept: string }[] }): string[] => [
  ...(r.nodes ?? []).filter((n) => n.outcome !== "saved" && n.surface != null).map((n) => String(n.surface)),
  ...(r.unreachable ?? []).filter((u) => u.kind === "unresponsive").map((u) => `dept:${u.dept}`),
];
export function deptRow(f: DeptFacts): DeptRow {
  const a = allowedAction(deptState(f), f.looks), button = a === "restart" ? "다시 시작" : a === "start" ? "켜기" : null; // the texts below never decide it
  if (f.step) return { text: f.step, button };
  if (f.deleting) return { text: "지우는 중입니다. 다시 시작할 수 없습니다.", small: f.deleting, button };
  if (f.failed && f.answer !== "ok") return { text: "다시 켜지 못했습니다. 지금 이 부서는 꺼져 있거나 응답하지 않습니다.", small: f.failed, button };
  if (f.uncertain) return { text: `결과를 확인하지 못했습니다.${f.answer === "ok" ? " 부서는 지금 응답합니다." : ""}`, small: f.uncertain, button }; // ADD1
  if (f.refusal) return { text: "지금은 다시 시작할 수 없습니다. 이 부서는 그대로 두었습니다.", small: f.refusal, button };
  if (f.answer === "gone") return { text: "꺼져 있습니다", button };
  if (f.answer === "silent") return { text: f.looks < SILENT_LOOKS ? "응답이 없습니다. 바쁜 중일 수 있습니다. 잠시 기다려 주십시오." : "응답이 계속 없습니다.", button };
  if (f.answer === "unknown") return { text: "상태를 확인하지 못했습니다.", button };
  if (!f.version || !f.appVersion) return { text: "버전 확인 안 됨", button };
  return { text: `v${f.version}${f.version === f.appVersion ? "" : " · 앱과 버전이 다릅니다"}`, button };
}

export function restartQuestion(name: string, seats: readonly DeptSeat[], down: boolean, silent: boolean): string {
  if (silent) return `${name}이(가) 응답하지 않습니다. 다시 켜 볼까요?\n아직 일하고 있으면 그대로 둡니다. 멈춰 있으면 새로 켭니다.\n다른 부서는 그대로 일합니다.`;
  if (down) return `${name}을(를) 켤까요?\n다른 부서는 그대로 일합니다.`;
  // one seat that cannot be read makes the number unknown: never a lower one
  const working = seats.some((s) => s.working === null) ? "모름" : `${seats.filter((s) => s.working).length}명`;
  return `${name}을(를) 다시 시작할까요?\n닫았다가 다시 여는 직원: ${seats.map((s) => s.role).join(", ") || "없음"}\n지금 일하는 직원: ${working}\n하던 일을 저장하게 한 뒤 닫습니다. 다른 부서는 그대로 일합니다.`;
}

/** The roles that lived before (each counted once), against the department's own list now: each must be there once and alive. */
export function seatsBack(before: readonly string[], now: readonly DeptSeat[]): { back: string[]; missing: string[]; twice: string[] } {
  const roles = [...new Set(before)], alive = (r: string) => now.filter((s) => s.role === r && s.alive === true).length;
  return { back: roles.filter((r) => alive(r) === 1), missing: roles.filter((r) => alive(r) === 0), twice: roles.filter((r) => alive(r) > 1) };
}

/** now = null: the last look at the list failed. unread = roles whose seat could not be read before the restart. */
export function restartResult(name: string, before: readonly string[], now: readonly DeptSeat[] | null, unread: readonly string[] = []): string {
  const also = unread.length ? ` 다시 시작 전에 상태를 알 수 없던 직원: ${[...new Set(unread)].join(", ")}.` : "", roles = [...new Set(before)];
  if (!now) return `${name}: 직원들이 돌아왔는지 확인하지 못했습니다.${also}`;
  if (!roles.length) return `${name}: 켜졌습니다.${also}`;
  const { back, missing, twice } = seatsBack(roles, now);
  if (back.length === roles.length) return `${name}: ${roles.length}명 모두 돌아왔습니다.${also}`;
  return `${name}: ${roles.length}명 중 ${back.length}명이 돌아왔습니다.${missing.length ? ` 아직: ${missing.join(", ")}. 5분 더 기다리십시오. 그래도 없으면 이 줄의 「다시 시작」 단추를 한 번 더 누르십시오.` : ""}${twice.length ? ` 같은 직원이 두 개: ${twice.join(", ")}. 둘 중 한 창을 닫으십시오.` : ""}${also}`;
}
