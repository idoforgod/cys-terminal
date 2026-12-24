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
  it("Row9 expiry lets the owner open the original department without sending a decision", () => {
    for (const phase of ["expired", "pending"]) {
      let opened = 0;
      const expired = buildRepairCard(doc, card(phase), 9_000_000, () => { throw Error("expired decision"); },
        { openDepartment: () => { opened++; } }) as unknown as El;
      const controls = expired.all().filter(el => el.onclick);
      expect(controls).toHaveLength(1);
      expect(controls[0].textContent).toContain("재제출");
      controls[0].onclick!();
      expect(opened).toBe(1);
    }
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

// ── U15 (0.15.4 · fix round 1): 부서의 승인 카드도 모든 창의 승인 목록에 ──────────────────────────
// 목록은 앱이 회신할 수 있는 소켓마다 묻는다. 그리는 것은 그 소켓의 **가장 새 답**이고, 부서 이름은 답한 데몬의 레인과 맞을 때만 확인된 것으로 적는다.
const DEPT = "/rig/.local/state/cys-dept-dept-1/cys.sock";
const laneOf = (sock: string | null) => (sock === null ? "base" : sock.split("/").join("_").replace(/^_+/, ""));
const ROWS = [
  { label: "본부", dept: null, replyable: true },
  { socket: DEPT, label: "설교부", dept: "dept-1", replyable: true },
];
const SOURCES = () => U15.repairSources(ROWS, undefined);
const reply = (sock: string | null, ...requests: RepairCard[]) => ({ lane: laneOf(sock), requests });
const named = (id: string): RepairCard => ({ ...card(), request_id: id });
type Ask = (sock: string | null) => Promise<unknown>;
const timed = <T,>(p: Promise<T>, ms: number): Promise<T> =>
  Promise.race([p, new Promise<T>((_, rej) => setTimeout(() => rej(new Error("rpc timeout")), ms))]);
const mkStore = (ask: Ask, over: { limitMs?: number; again?: () => void } = {}) =>
  U15.createRepairStore({ ask, wait: timed, limitMs: 2000, again: () => {}, ...over });
const shownAs = (b: Awaited<ReturnType<typeof U15.collectRepairCards>>) => b.cards.map((c) => [c.card.request_id, c.socket, c.dept?.text]);
const tick = () => new Promise<void>((r) => setTimeout(r, 0));
const held = <T,>() => {
  let release!: (v: T) => void;
  const promise = new Promise<T>((r) => (release = r));
  return { promise, release };
};
const texts = (e: unknown) => (e as El).all().map((x) => x.textContent);
const NV = (names: string, answered: string) => `부서 확인 안 됨 — 목록의 이름: ${names} · 답한 데몬: ${answered}`;

describe("U15 — 모든 소켓에 묻고, 단추는 카드가 온 소켓에", () => {
  it("본부 창에서도 부서의 카드가 그 부서 이름·소켓으로 모인다(시나리오 A)", async () => {
    const asked: (string | null)[] = [];
    const got = await U15.collectRepairCards(
      mkStore(async (s) => {
        asked.push(s);
        return s === DEPT ? reply(s, card()) : reply(s);
      }),
      SOURCES(),
    );
    expect(asked).toEqual([null, DEPT]);
    expect(shownAs(got)).toEqual([["rq-0123456789abcdef", DEPT, "부서: 설교부"]]);
    expect(got.failed).toEqual([]);
  });
  it("두 소켓의 두 카드는 저마다 제 소켓을 지닌다 — 지금 창이 무엇이든 같다", async () => {
    const ask: Ask = async (s) => reply(s, named(s === null ? "rq-hq" : "rq-dept"));
    for (const active of [undefined, DEPT, "/rig/other.sock"]) {
      const got = await U15.collectRepairCards(mkStore(ask), U15.repairSources(ROWS, active));
      expect(shownAs(got)).toEqual([["rq-hq", undefined, "부서: 본부"], ["rq-dept", DEPT, "부서: 설교부"]]);
    }
  });
  it("F3: 묻는 곳은 회신 가능 여부만 본다(보통 목록을 읽었는지는 보지 않는다) · 같은 소켓은 한 번, 이름은 모두 지닌다", () => {
    const more = [
      ...ROWS,
      { socket: DEPT, label: "중복 등재", dept: "dept-2", replyable: true },
      { socket: "/rig/closed.sock", label: "회신 불가 부서", dept: "dept-3", replyable: false },
    ];
    expect(U15.repairSources(more, undefined)).toEqual([
      { socket: undefined, rows: [{ label: "본부", dept: null }] },
      { socket: DEPT, rows: [{ label: "설교부", dept: "dept-1" }, { label: "중복 등재", dept: "dept-2" }] },
    ]);
  });
  it("읽지 못한 부서(거절·형식 불량)는 이름과 함께 실패 목록에 — 다른 카드는 남는다", async () => {
    const odd = "/rig/.local/state/cys-dept-odd/cys.sock";
    const rows = [...ROWS, { socket: odd, label: "이상한 부서", dept: "odd", replyable: true }];
    const got = await U15.collectRepairCards(
      mkStore(async (s) => {
        if (s === DEPT) throw new Error("boom");
        return s === null ? reply(s, named("rq-hq")) : null;
      }),
      U15.repairSources(rows, undefined),
    );
    expect(shownAs(got)).toEqual([["rq-hq", undefined, "부서: 본부"]]);
    expect(got.failed).toEqual([{ label: "설교부", error: "Error: boom" }, { label: "이상한 부서", error: "응답 형식이 다릅니다" }]);
  });
  it("legacy(목록 행을 못 읽는 옛 길): 지금 창의 소켓 하나 · 부서 줄 없음 · 실패는 종전처럼 조용히", async () => {
    expect(U15.repairSources(null, DEPT)).toEqual([{ socket: DEPT }]);
    expect(U15.repairSources(null, undefined)).toEqual([{ socket: undefined }]);
    const bad = await U15.collectRepairCards(mkStore(async () => Promise.reject(new Error("x"))), U15.repairSources(null, DEPT));
    expect(bad).toEqual({ cards: [], failed: [] });
    const good = await U15.collectRepairCards(mkStore(async (s) => reply(s, card())), U15.repairSources(null, DEPT));
    expect(shownAs(good)).toEqual([["rq-0123456789abcdef", DEPT, undefined]]);
  });
  it("카드의 부서 줄과 읽지 못함 줄은 textContent 로만 — 주지 않으면 부서 줄이 없다", () => {
    const label = `<img src=x onerror=alert(1)> "설교부"`;
    expect(texts(buildRepairCard(doc, card(), 1_000_000, () => {}, { dept: { text: `부서: ${label}`, verified: true } }))).toContain(`부서: ${label}`);
    expect(texts(buildRepairCard(doc, card(), 1_000_000, () => {})).some((t) => t.startsWith("부서"))).toBe(false);
    expect(texts(U15.repairUnreadableLine(doc, { label, error: "<b>e</b>" }))).toContain(`${label} 의 수리 승인 요청을 읽지 못했습니다: <b>e</b>`);
  });
});

describe("U15 F2 — 낡은 답은 죽은 요청을 되살리지 못하고, 시간이 지난 카드는 결정을 내놓지 않는다", () => {
  it("staleSnapshot: 늦게 끝난 앞 갱신도 그 소켓의 가장 새 답으로 그린다", async () => {
    const baseAnswers = [reply(null, named("rq-hq")), reply(null)];
    const slow = held<unknown>();
    const store = mkStore(async (s) => (s === null ? baseAnswers.shift() : slow.promise));
    const first = U15.collectRepairCards(store, SOURCES());
    await tick();
    const second = U15.collectRepairCards(store, SOURCES());
    await tick();
    slow.release(reply(DEPT));
    expect(shownAs(await first)).toEqual([]);
    expect(shownAs(await second)).toEqual([]);
  });
  it("가장 새 읽기가 실패하면 그 소켓의 카드는 그리지 않는다(앞 답을 남기지 않는다)", async () => {
    let n = 0;
    const store = mkStore(async (s) => {
      if (s !== null) return reply(s);
      if (n++ === 0) return reply(s, named("rq-hq"));
      throw new Error("gone");
    });
    expect((await U15.collectRepairCards(store, SOURCES())).cards.length).toBe(1);
    const after = await U15.collectRepairCards(store, SOURCES());
    expect(after.cards).toEqual([]);
    expect(after.failed).toEqual([{ label: "본부", error: "Error: gone" }]);
  });
  const END_MS = (1_000 + 30 * 60) * 1000;
  const buttons = (e: unknown) => (e as El).all().filter((x) => [REPAIR_APPROVE_LABEL, REPAIR_REJECT_LABEL, REPAIR_CONFIRM_YES, REPAIR_CONFIRM_NO].includes(x.textContent));
  const press = (e: unknown, label: string) => buttons(e).find((x) => x.textContent === label)!.onclick!();
  it("시간이 지난 카드: 단추 없이 한 줄", () => {
    const el = buildRepairCard(doc, card(), END_MS, () => {});
    expect(buttons(el)).toEqual([]);
    expect(texts(el)).toContain("승인 시간이 지났습니다");
  });
  it("화면에 있는 동안 시간이 지나면: 거절·승인·확인 어느 누름도 보내지 않고 다시 그리기를 부른다", () => {
    const sent: string[] = [];
    let redraws = 0;
    let now = 1_000_000;
    const make = () =>
      buildRepairCard(doc, card(), now, (_id, d) => void sent.push(d), { clock: () => now, onExpired: () => void redraws++ });
    const a = make();
    const b = make();
    press(b, REPAIR_APPROVE_LABEL);
    const yes = buttons(b).find((x) => x.textContent === REPAIR_CONFIRM_YES)!;
    now = END_MS;
    press(a, REPAIR_REJECT_LABEL);
    press(a, REPAIR_APPROVE_LABEL);
    yes.onclick!();
    expect(sent).toEqual([]);
    expect(redraws).toBe(3);
    expect(buttons(a).some((x) => x.textContent === REPAIR_CONFIRM_YES)).toBe(false);
  });
});

describe("U15 F4 — 부서 이름은 한 행이 그 소켓을 갖고 답한 레인이 맞을 때만 확인된 것", () => {
  const one = [{ label: "설교부", dept: "dept-1" }];
  const all = new Map([["dept-1", "설교부"], ["dept-2", "이부"]]);
  const line = (rows: { label: string; dept: string | null }[], lane: unknown) => U15.repairDeptLine(rows, lane, all);
  it("맞으면 부서 이름 — 본부는 lane base", () => {
    expect(line(one, DEPT && laneOf(DEPT))).toEqual({ text: "부서: 설교부", verified: true });
    expect(line([{ label: "본부", dept: null }], "base")).toEqual({ text: "부서: 본부", verified: true });
    expect(line(one, "._pipe_cys-dept-dept-1")).toEqual({ text: "부서: 설교부", verified: true });
  });
  it("다른 부서의 레인 · 낡은 등재 · 비슷한 이름(dept-10)은 확인 안 됨 — 둘 다 말한다", () => {
    expect(line(one, "rig_cys-dept-dept-2_cys.sock")).toEqual({ text: NV("설교부", "이부"), verified: false });
    expect(line(one, "rig_cys-dept-dept-10_cys.sock")).toEqual({ text: NV("설교부", "dept-10"), verified: false });
    expect(line(one, "base")).toEqual({ text: NV("설교부", "본부"), verified: false });
    expect(line([{ label: "본부", dept: null }], laneOf(DEPT))).toEqual({ text: NV("본부", "설교부"), verified: false });
  });
  it("duplicateSocket: 두 행이 한 소켓을 가지면 레인이 맞아도 확인 안 됨", () => {
    expect(line([{ label: "일부", dept: "dept-1" }, { label: "이부", dept: "dept-2" }], "rig_cys-dept-dept-2_cys.sock")).toEqual({ text: NV("일부, 이부", "이부"), verified: false });
  });
  it("레인이 없거나 비었으면 알 수 없음", () => {
    for (const lane of [undefined, null, "", 7]) expect(line(one, lane)).toEqual({ text: NV("설교부", "알 수 없음"), verified: false });
  });
  it("카드 글은 이름에 끼지 못하고, 같은 번호라도 소켓이 다르면 둘 다 · 한 소켓 안의 같은 번호는 하나", async () => {
    const liar = { ...card(), label: "본부", dept: "본부", worker_text: "부서: 본부", facts: { other_lanes: ["본부"], targets: ["부서: 본부"] } } as RepairCard;
    const got = await U15.collectRepairCards(mkStore(async (s) => (s === DEPT ? reply(s, liar, liar) : reply(s, card()))), SOURCES());
    expect(shownAs(got)).toEqual([["rq-0123456789abcdef", undefined, "부서: 본부"], ["rq-0123456789abcdef", DEPT, "부서: 설교부"]]);
  });
});

describe("U15 F1 — 한 소켓에 밀린 목록 읽기는 많아야 하나", () => {
  it("답하지 않는 목록 + 되풀이 갱신: 시작한 호출 1 · 한 줄 · 상한이 지난 뒤의 갱신은 기다리지 않는다", async () => {
    const hang = held<unknown>();
    let calls = 0;
    const store = mkStore(
      async (s) => {
        if (s === null) return reply(s, named("rq-hq"));
        calls++;
        return calls === 1 ? hang.promise : reply(s, named("rq-late"));
      },
      { limitMs: 30 },
    );
    for (let i = 0; i < 5; i++) {
      const t0 = Date.now();
      const got = await U15.collectRepairCards(store, SOURCES());
      expect(got.failed).toEqual([{ label: "설교부", error: "Error: rpc timeout" }]);
      expect(got.cards.map((c) => c.card.request_id)).toEqual(["rq-hq"]);
      if (i > 0) expect(Date.now() - t0).toBeLessThan(25);
    }
    expect(calls).toBe(1);
    hang.release(reply(DEPT));
    await tick();
    expect((await U15.collectRepairCards(store, SOURCES())).cards.map((c) => c.card.request_id)).toEqual(["rq-hq", "rq-late"]);
    expect(calls).toBe(2);
  });
  it("밀린 호출에 얹힌 갱신이 있었을 때만, 끝난 뒤 한 번 더 그리게 한다", async () => {
    const slow = held<unknown>();
    let again = 0;
    let calls = 0;
    const store = mkStore(
      async (s) => {
        if (s === null) return reply(s);
        calls++;
        return calls === 1 ? slow.promise : reply(s);
      },
      { again: () => void again++ },
    );
    const a = U15.collectRepairCards(store, SOURCES());
    await tick();
    const b = U15.collectRepairCards(store, SOURCES());
    await tick();
    slow.release(reply(DEPT));
    await Promise.all([a, b]);
    expect(again).toBe(1);
    await U15.collectRepairCards(store, SOURCES());
    expect(again).toBe(1);
    expect(calls).toBe(2);
  });
});

describe("U15 F1 — 따라 읽기는 되먹이지 않는다", () => {
  it("두 소켓의 호출이 엇갈려 끝나도: 바깥 갱신 하나가 부른 따라 읽기는 유한하다", async () => {
    const waiting: { sock: string | null; release: (v: unknown) => void }[] = [];
    let calls = 0;
    let follows = 0;
    const store: ReturnType<typeof mkStore> = mkStore(
      (sock) => {
        calls++;
        const h = held<unknown>();
        waiting.push({ sock, release: h.release });
        return h.promise;
      },
      // main.ts 와 같은 길: 따라 읽기는 자기가 따라 읽기라고 말한다. 20 은 시험이 끝나기 위한 상한일 뿐이다.
      { again: () => void (++follows < 20 && U15.collectRepairCards(store, SOURCES(), undefined, true)) },
    );
    void U15.collectRepairCards(store, SOURCES());
    await tick();
    void U15.collectRepairCards(store, SOURCES()); // 바깥 갱신 하나가 두 호출에 얹힌다
    await tick();
    for (let i = 0; i < 60 && waiting.length; i++) {
      const next = waiting.shift()!; // 오래된 호출부터 하나씩 끝낸다 → 두 소켓이 번갈아 끝난다
      next.release(reply(next.sock));
      await tick();
    }
    expect(waiting.length).toBe(0);
    expect(follows).toBe(2);
    expect(calls).toBe(4);
  });
});

describe("U15 G1 — 누르는 순간 그 소켓의 마지막 답에 없는 요청은 보내지 않는다", () => {
  // main.ts 와 같은 배선: 카드가 온 소켓의 보관함을 누를 때마다 본다
  const draw = (store: ReturnType<typeof mkStore>, shown: Awaited<ReturnType<typeof U15.collectRepairCards>>["cards"][number], sent: string[], redraws: { n: number }) =>
    buildRepairCard(doc, shown.card, 1_000_000, (_id, d) => void sent.push(d), {
      onExpired: () => void redraws.n++,
      stillPending: () => U15.repairStillPending(store, shown.socket, shown.card.request_id, 1_000_000),
    });
  const buttons = (e: unknown, label: string) => (e as El).all().filter((x) => x.textContent === label);
  const press = (e: unknown, label: string) => buttons(e, label)[0].onclick!();
  it("resolvedBeforeRedraw: 확인이 열린 채 새 읽기가 요청을 뺐으면, 다른 소켓을 기다리는 동안의 확인·거절도 보내지 않는다", async () => {
    const baseAnswers = [reply(null, named("rq-hq")), reply(null)];
    const slow = held<unknown>();
    let deptAsked = 0;
    const store = mkStore(async (s) => (s === null ? baseAnswers.shift() : deptAsked++ === 0 ? reply(DEPT) : slow.promise));
    const [shown] = (await U15.collectRepairCards(store, SOURCES())).cards;
    const sent: string[] = [];
    const redraws = { n: 0 };
    const confirming = draw(store, shown, sent, redraws);
    const other = draw(store, shown, sent, redraws);
    press(confirming, REPAIR_APPROVE_LABEL);
    const newer = U15.collectRepairCards(store, SOURCES()); // 본부는 곧 빈 목록, 부서는 아직
    await tick();
    press(confirming, REPAIR_CONFIRM_YES);
    press(other, REPAIR_REJECT_LABEL);
    expect(sent).toEqual([]);
    expect(redraws.n).toBe(2);
    slow.release(reply(DEPT));
    expect(shownAs(await newer)).toEqual([]);
  });
  it("대조: 마지막 답이 아직 '대기' 로 싣고 있으면 보낸다", async () => {
    const store = mkStore(async (s) => (s === null ? reply(s, named("rq-hq")) : reply(s)));
    const [shown] = (await U15.collectRepairCards(store, SOURCES())).cards;
    const sent: string[] = [];
    const a = draw(store, shown, sent, { n: 0 });
    const b = draw(store, shown, sent, { n: 0 });
    press(a, REPAIR_APPROVE_LABEL);
    press(a, REPAIR_CONFIRM_YES);
    press(b, REPAIR_REJECT_LABEL);
    expect(sent).toEqual(["approve", "reject"]);
  });
  it("마지막 답이 본인 확인 중·시간 지남·실패이거나 다른 소켓에만 그 id 가 있으면 보내지 않는다", async () => {
    for (const next of [
      async () => reply(null, { ...named("rq-hq"), state: "verifying" }),
      async () => reply(null, { ...named("rq-hq"), expires_at: 999 }),
      async () => {
        throw new Error("gone");
      },
      async () => reply(null, named("rq-other")),
    ] as (() => Promise<unknown>)[]) {
      let n = 0;
      const store = mkStore(async (s) => (s !== null ? reply(s, named("rq-hq")) : n++ === 0 ? reply(s, named("rq-hq")) : next()));
      const [shown] = (await U15.collectRepairCards(store, SOURCES())).cards;
      const sent: string[] = [];
      const el = draw(store, shown, sent, { n: 0 });
      await U15.collectRepairCards(store, SOURCES());
      press(el, REPAIR_REJECT_LABEL);
      expect(sent).toEqual([]);
    }
  });
});

describe("U15 G2 — 본부의 명시 경로와 '지정 없음'은 한 곳이다", () => {
  const HQ = "/rig/state/cys/cys.sock";
  const ALIAS = [
    { label: "본부", dept: null, replyable: true },
    { socket: HQ, label: "Department Two", dept: "two", replyable: true },
    { socket: DEPT, label: "설교부", dept: "dept-1", replyable: true },
  ];
  it("baseEndpointAlias: 낡은 부서 행이 본부 소켓을 가리켜도 호출 하나, 카드 하나(이름 확인 안 됨)", async () => {
    const asked: (string | null)[] = [];
    const store = mkStore(async (s) => {
      asked.push(s);
      return s === DEPT ? reply(s) : { lane: "base", requests: [card()] };
    });
    const got = await U15.collectRepairCards(store, U15.repairSources(ALIAS, undefined, HQ));
    expect(asked).toEqual([null, DEPT]);
    expect(shownAs(got)).toEqual([["rq-0123456789abcdef", undefined, NV("본부, Department Two", "본부")]]);
  });
  it("옛 길(지금 창 하나)이 본부 경로를 지니고 와도 같은 밀린 호출에 얹힌다", async () => {
    const asked: (string | null)[] = [];
    const slow = held<unknown>();
    const store = mkStore(async (s) => {
      asked.push(s);
      return slow.promise;
    });
    const a = U15.collectRepairCards(store, U15.repairSources(ALIAS.slice(0, 1), undefined, HQ));
    const b = U15.collectRepairCards(store, U15.repairSources(null, HQ, HQ));
    await tick();
    expect(asked).toEqual([null]);
    slow.release({ lane: "base", requests: [] });
    await Promise.all([a, b]);
  });
});

describe("U15 배선 핀 — main.ts", () => {
  const SRC = readFileSync(new URL("./main.ts", import.meta.url), "utf-8");
  const fnBody = (head: string) => {
    const a = SRC.indexOf(head);
    expect(a).toBeGreaterThan(0);
    return SRC.slice(a, SRC.indexOf("\n}\n", a));
  };
  it("one bounded read backs the board and the badge for each allowed source", () => {
    const b = fnBody("async function runApprovalRefresh(");
    const read = fnBody("function approvalRead(");
    expect(b.includes('invoke("approval_scope")')).toBe(true);
    expect(b.includes("approvalRead(undefined, generation, followUp)")).toBe(true);
    expect(b.includes("known && row.replyable ? approvalRead(row.socket, generation, followUp)")).toBe(true);
    expect(SRC.split('invoke("repair_approval_list"').length - 1).toBe(1);
    expect(read.includes("rpcT(request, T_REPAIR_LIST)")).toBe(true);
    expect(SRC.includes("const T_REPAIR_LIST = 2_000;")).toBe(true);
  });
  it("단추는 카드가 온 소켓에 묶인다 — 누를 때의 창이 아니다", () => {
    expect(fnBody("function renderApprovalFeed(").includes("void decideRepair(rid, d, shownCard.socket, shownCard.card.binding)")).toBe(true);
    const d = fnBody("async function decideRepair(");
    expect(d.includes('invoke("repair_approval_decide", { requestId, decision, socket: socket ?? null,')).toBe(true);
    expect(d.includes("binding")).toBe(true);
    expect(d.includes("current(")).toBe(false);
  });
  it("누를 때의 시각을 본다 — 지난 카드는 다시 그린다", () => {
    const b = fnBody("function renderApprovalFeed(");
    expect(b.includes("dept: shownCard.dept, clock: Date.now, onExpired: () => void refreshFeed()")).toBe(true);
    expect(b.includes("confirmedApprovals.get(shownCard.socket)")).toBe(true);
    expect(b.includes("latest?.readable === true")).toBe(true);
  });
  it("읽지 못한 부서는 한 줄로 그리고, 그 줄이 있으면 '비어 있음'으로 지우지 않는다", () => {
    const b = fnBody("function renderApprovalFeed(");
    expect(b.includes("box.appendChild(repairUnreadableLine(document, f))")).toBe(true);
    expect(b.includes("repair.cards.length === 0 && repair.failed.length === 0")).toBe(true);
  });
  it("the latest approval generation owns publication of both outputs", () => {
    const b = fnBody("async function runApprovalRefresh(");
    const guard = b.lastIndexOf("if (!approvalRefresh.current(generation)) return;");
    expect(guard).toBeGreaterThan(b.indexOf("const received = await feed"));
    expect(b.indexOf("finishApprovalReads(generation);")).toBeGreaterThan(guard);
    expect(b.indexOf("renderApprovalFeed(")).toBeGreaterThan(guard);
  });
});
