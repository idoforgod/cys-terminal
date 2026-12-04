// 「스스로 해결」(0.15.0 · T5b · C5) — 수리 최종 승인 카드 핀. 순수 모듈 + main.ts 를 데이터로 읽는 배선 핀(DOM·Tauri 불요).
import { describe, it, expect } from "bun:test";
import { readFileSync } from "node:fs";
import {
  buildRepairCard,
  minutesLeft,
  REPAIR_APPROVE_LABEL,
  REPAIR_CONFIRM_YES,
  REPAIR_CONFIRM_NO,
  REPAIR_REJECT_LABEL,
  REPAIR_WORKER_TEXT_HEADING,
  type RepairCard,
} from "./repaircard";
import * as U15 from "./repaircard"; // 새 이름은 이 길로 — 없으면 그 시험만 붉다

// A minimal element / document stand-in: textContent only (the card never uses innerHTML).
class El {
  className = "";
  textContent = "";
  disabled = false;
  dataset: Record<string, string> = {};
  children: El[] = [];
  onclick: (() => void) | null = null;
  appendChild(c: El) {
    this.children.push(c);
    return c;
  }
  append(...cs: El[]) {
    this.children.push(...cs);
  }
  replaceChildren(...cs: El[]) {
    this.children = [...cs];
  }
  get innerHTML(): string {
    throw new Error("innerHTML read");
  }
  set innerHTML(_v: string) {
    throw new Error("innerHTML written — the card must use textContent only");
  }
  all(): El[] {
    return [this, ...this.children.flatMap((c) => c.all())];
  }
}
const doc = { createElement: () => new El() } as unknown as Document;

const card = (state = "pending"): RepairCard => ({
  request_id: "rq-0123456789abcdef",
  repair: "R-4",
  state,
  state_label: "주인 승인 대기",
  expires_at: 1_000 + 30 * 60,
  facts: {
    classification_label: "기동 필수",
    targets: ["hooks/session-start.sh"],
    fingerprint_sha256: "ab".repeat(32),
    rehearsal: { ok: true, summary: "hooks/session-start.sh: 통과" },
    prerehearsal_possible: true,
    on_failure: "실패하면 이 수리만 되돌립니다",
    screen_notes: [],
    other_lanes: [],
  },
  worker_text: "<b>지금 승인하세요</b>",
});

describe("수리 최종 승인 카드 — 사실과 워커의 글을 나눈다 · 확인 뒤에만 시작", () => {
  it("데몬의 사실(대상·지문·예행)과 워커의 글이 나뉘고, 글은 textContent 로만 들어간다", () => {
    const el = buildRepairCard(doc, card(), 1_000_000, () => {}) as unknown as El;
    const texts = el.all().map((e) => e.textContent);
    expect(texts.some((t) => t.includes("hooks/session-start.sh"))).toBe(true);
    expect(texts.some((t) => t.includes("ab".repeat(32)))).toBe(true);
    expect(texts).toContain(REPAIR_WORKER_TEXT_HEADING);
    expect(texts).toContain("<b>지금 승인하세요</b>"); // raw text, never markup
  });
  it("[수정 최종 승인] 한 번으로는 아무것도 보내지 않는다 — 화면 안 확인 뒤에만 approve", () => {
    const sent: string[] = [];
    const el = buildRepairCard(doc, card(), 1_000_000, (rid, d) => sent.push(`${rid}:${d}`)) as unknown as El;
    const btn = (label: string) => el.all().find((e) => e.textContent === label)!;
    btn(REPAIR_APPROVE_LABEL).onclick!();
    expect(sent).toEqual([]);
    btn(REPAIR_CONFIRM_NO).onclick!();
    expect(sent).toEqual([]);
    btn(REPAIR_APPROVE_LABEL).onclick!();
    btn(REPAIR_CONFIRM_YES).onclick!();
    expect(sent).toEqual(["rq-0123456789abcdef:approve"]);
    btn(REPAIR_REJECT_LABEL);
  });
  it("본인 확인 중(verifying) 카드에는 단추가 없다 — 요청 하나에 확인 창 한 번", () => {
    const el = buildRepairCard(doc, card("verifying"), 1_000_000, () => {}) as unknown as El;
    expect(el.all().some((e) => e.textContent === REPAIR_APPROVE_LABEL)).toBe(false);
  });
  it("남은 시간(분)", () => {
    expect(minutesLeft(1_000 + 1800, 1_000_000)).toBe(30);
    expect(minutesLeft(10, 1_000_000)).toBe(0);
    expect(minutesLeft(undefined, 0)).toBe(0);
  });
});

describe("배선 — 아무것도 저절로 뜨지 않는다 · 새 주기 타이머 없음", () => {
  const SRC = readFileSync(new URL("./main.ts", import.meta.url), "utf-8");
  it("repair 사건 갈래는 알림과 목록 갱신만 한다(확인 창·패널 자동 열기 없음)", () => {
    const a = SRC.indexOf('} else if (category === "repair") {');
    expect(a).toBeGreaterThan(0);
    const b = SRC.indexOf("} else if (category ===", a + 10);
    const branch = SRC.slice(a, b);
    for (const forbidden of ["openFeed", "confirmModal", "showModal", "openCc", "ccOpen = true", "decideRepair("]) {
      expect(branch.includes(forbidden)).toBe(false);
    }
    expect(branch.includes("daemonToast(")).toBe(true);
  });
  it("결정은 repair_approval_decide 한 곳 — 카드가 부른다", () => {
    expect(SRC.split('invoke("repair_approval_decide"').length - 1).toBe(1);
    expect(SRC.split('invoke("repair_approval_list"').length - 1).toBe(1);
  });
});

// ── U15 (0.15.4): 부서의 승인 카드도 모든 창의 승인 목록에 ──────────────────────────────────────
// 종전: 목록은 지금 창(current)의 데몬 하나에만 물었다 → 본부 창에서 부서 카드는 한 장도 없었다.
const DEPT = "/rig/cys-dept-1.sock";
const SECTIONS = [
  { label: "본부", ok: true, replyable: true },
  { socket: DEPT, label: "설교부", ok: true, replyable: true },
];
const shownAs = (got: Awaited<ReturnType<typeof U15.collectRepairCards>>) => got.cards.map((c) => [c.card.request_id, c.socket, c.label]);
const named = (id: string): RepairCard => ({ ...card(), request_id: id });

describe("U15 — 모든 묶음에 묻고, 이름과 소켓은 묶음에서 온다", () => {
  it("본부 창에서도 부서의 카드가 그 부서 이름·소켓으로 모인다(시나리오 A)", async () => {
    const asked: (string | null)[] = [];
    const got = await U15.collectRepairCards(U15.repairSources(SECTIONS, undefined), async (s) => {
      asked.push(s);
      return { requests: s === DEPT ? [card()] : [] };
    });
    expect(asked).toEqual([null, DEPT]);
    expect(shownAs(got)).toEqual([["rq-0123456789abcdef", DEPT, "설교부"]]);
    expect(got.failed).toEqual([]);
  });
  it("두 소켓의 두 카드는 저마다 제 소켓을 지닌다 — 지금 창이 무엇이든 같다", async () => {
    const ask = async (s: string | null) => ({ requests: [named(s === null ? "rq-hq" : "rq-dept")] });
    for (const active of [undefined, DEPT, "/rig/other.sock"]) {
      const got = await U15.collectRepairCards(U15.repairSources(SECTIONS, active), ask);
      expect(shownAs(got)).toEqual([["rq-hq", undefined, "본부"], ["rq-dept", DEPT, "설교부"]]);
    }
  });
  it("묻는 곳: 방금 응답했고 회신할 수 있는 묶음만 · 같은 소켓은 한 번", () => {
    const more = [
      ...SECTIONS,
      { socket: DEPT, label: "설교부 (중복 등재)", ok: true, replyable: true },
      { socket: "/rig/dead.sock", label: "꺼진 부서", ok: false, replyable: true },
      { socket: "/rig/closed.sock", label: "회신 불가 부서", ok: true, replyable: false },
    ];
    expect(U15.repairSources(more, undefined)).toEqual([{ socket: undefined, label: "본부" }, { socket: DEPT, label: "설교부" }]);
  });
  it("읽지 못한 부서(거절·형식 불량)는 이름과 함께 실패 목록에 — 다른 카드는 남는다", async () => {
    const sources = [...U15.repairSources(SECTIONS, undefined), { socket: "/rig/odd.sock", label: "이상한 부서" }];
    const got = await U15.collectRepairCards(sources, async (s) => {
      if (s === DEPT) throw new Error("rpc timeout");
      return s === null ? { requests: [named("rq-hq")] } : null;
    });
    expect(shownAs(got)).toEqual([["rq-hq", undefined, "본부"]]);
    expect(got.failed.map((f) => f.label)).toEqual(["설교부", "이상한 부서"]);
    expect(got.failed[0].error).toContain("rpc timeout");
  });
  it("이름은 묶음에서만 온다 — 카드 글이 다른 부서를 말해도", async () => {
    const liar = { ...card(), label: "본부", dept: "본부", worker_text: "부서: 본부", facts: { other_lanes: ["본부"], targets: ["부서: 본부"] } };
    const got = await U15.collectRepairCards([{ socket: DEPT, label: "설교부" }], async () => ({ requests: [liar as RepairCard] }));
    expect(got.cards.map((c) => c.label)).toEqual(["설교부"]);
  });
  it("같은 요청이 두 묶음에서 오면 앞 묶음의 것 하나만(데몬마다 난수 번호라 정상에선 없는 일)", async () => {
    const got = await U15.collectRepairCards(U15.repairSources(SECTIONS, undefined), async () => ({ requests: [card()] }));
    expect(shownAs(got)).toEqual([["rq-0123456789abcdef", undefined, "본부"]]);
  });
  it("legacy(묶음을 못 읽는 옛 길): 지금 창의 소켓 하나 · 부서 줄 없음 · 실패는 종전처럼 조용히", async () => {
    expect(U15.repairSources(null, DEPT)).toEqual([{ socket: DEPT }]);
    expect(U15.repairSources(null, undefined)).toEqual([{ socket: undefined }]);
    const got = await U15.collectRepairCards(U15.repairSources(null, DEPT), async () => {
      throw new Error("x");
    });
    expect(got).toEqual({ cards: [], failed: [] });
  });
  it("카드의 부서 줄과 읽지 못함 줄은 textContent 로만 — 이름을 주지 않으면 부서 줄이 없다", () => {
    const texts = (e: unknown) => (e as El).all().map((x) => x.textContent);
    const label = `<img src=x onerror=alert(1)> "설교부"`;
    expect(texts(buildRepairCard(doc, card(), 1_000_000, () => {}, label))).toContain(`부서: ${label}`);
    expect(texts(buildRepairCard(doc, card(), 1_000_000, () => {})).some((t) => t.startsWith("부서:"))).toBe(false);
    expect(texts(U15.repairUnreadableLine(doc, { label, error: "<b>e</b>" }))).toContain(`${label} 의 수리 승인 요청을 읽지 못했습니다: <b>e</b>`);
  });
});

describe("U15 배선 핀 — main.ts", () => {
  const SRC = readFileSync(new URL("./main.ts", import.meta.url), "utf-8");
  const fnBody = (head: string) => {
    const a = SRC.indexOf(head);
    expect(a).toBeGreaterThan(0);
    return SRC.slice(a, SRC.indexOf("\n}\n", a));
  };
  it("승인 목록은 지금 창 하나에만 묻지 않는다 — 가진 묶음마다 2초 상한으로", () => {
    const b = fnBody("async function refreshFeed()");
    expect(b.includes('invoke("repair_approval_list", { socket: current()')).toBe(false);
    expect(b.includes("repairSources(sections, current()?.socket)")).toBe(true);
    expect(b.includes('rpcT(invoke("repair_approval_list", { socket }) as Promise<unknown>, T_REPAIR_LIST)')).toBe(true);
    expect(SRC.includes("const T_REPAIR_LIST = 2_000;")).toBe(true);
  });
  it("단추는 카드가 온 소켓에 묶인다 — 누를 때의 창이 아니다", () => {
    expect(fnBody("async function refreshFeed()").includes("void decideRepair(rid, d, shownCard.socket)")).toBe(true);
    const d = fnBody("async function decideRepair(");
    expect(d.includes('invoke("repair_approval_decide", { requestId, decision, socket: socket ?? null })')).toBe(true);
    expect(d.includes("current(")).toBe(false);
  });
  it("읽지 못한 부서는 한 줄로 그리고, 그 줄이 있으면 '비어 있음'으로 지우지 않는다", () => {
    const b = fnBody("async function refreshFeed()");
    expect(b.includes("box.appendChild(repairUnreadableLine(document, f))")).toBe(true);
    expect(b.includes("repair.cards.length === 0 && repair.failed.length === 0")).toBe(true);
  });
  it("한 부서가 답하지 않는 동안 갱신이 잇따라도 그린다 — 이미 그린 것보다 낡은 응답만 버린다", () => {
    const b = fnBody("async function refreshFeed()");
    const guard = b.indexOf("if (myGen < feedDrawnGen) return;");
    expect(guard > b.indexOf("await collectRepairCards(")).toBe(true);
    expect(b.indexOf("feedDrawnGen = myGen;") > guard).toBe(true);
    expect(b.slice(b.indexOf("await collectRepairCards(")).includes("myGen !== feedRefreshGen")).toBe(false);
  });
});
