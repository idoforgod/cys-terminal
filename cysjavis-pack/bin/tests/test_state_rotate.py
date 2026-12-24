#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_state_rotate.py — 상태 파일 회전기 회귀 (결재 10).

무엇을 막는가: 손 이관이 만든 **사본-원본 경쟁 상태**(2026-09-17 20:08 · 사본 64,666B 대 원본 64,886B).
회전기가 ①사본 무결 ②자르기 직전 재확인(경쟁 시 무변경 exit 9) ③축소 보장 ④머리글·체크박스 보존을
지키는지 고정하고, 회전 결과가 **상한 게이트(CSO_TODO_CAP 64KiB) 아래**로 내려오는지 함께 본다.
"""
import os, subprocess, sys, tempfile

BIN = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
MOD = os.path.join(BIN, "javis_state_rotate.py")
sys.path.insert(0, BIN)
import javis_state_rotate as R  # noqa: E402

CAP = 64 * 1024
fails = []


def ck(name, cond, detail=""):
    print("%s %s%s" % ("PASS" if cond else "FAIL", name, (" — " + detail) if detail else ""))
    if not cond:
        fails.append(name)


r = subprocess.run([sys.executable, MOD, "--self-test"], capture_output=True, text=True)
ck("모듈 self-test 8종 통과", r.returncode == 0, r.stdout[-200:])

d = tempfile.mkdtemp(prefix="rotgate-")
p = os.path.join(d, "CSO_TODO.md")
head = "<!-- javis:todo v1 owner=cso -->\n# CSO_TODO\n- [ ] 살아있는 항목\n"
open(p, "w", encoding="utf-8").write(head + "".join("기록 줄 %d %s\n" % (i, "가" * 60) for i in range(900)))
before = os.path.getsize(p)
ck("픽스처가 상한을 넘는다(회전 대상)", before > CAP, "%dB" % before)
rc, msg, info = R.rotate(p, target=48 * 1024)
after = os.path.getsize(p)
ck("회전 exit 0", rc == 0, msg)
ck("★회전 결과가 상한 게이트 아래(64KiB)", after < CAP, "%dB → %dB" % (before, after))
ck("★체크박스 보존(진행% 집계 불변)", "- [ ] 살아있는 항목" in open(p, encoding="utf-8").read())
ck("사본이 원본 전체 바이트 보존", os.path.getsize(info["archive"]) == before)
ck("재실행은 회전 불요(exit 2 · 멱등)", R.rotate(p, target=48 * 1024)[0] == 2)

# ── 0156-ROSTER (B-165): the restore card stands at the top of the same file, so "oldest first" took its content and left its headings.
import javis_restore_card as RC  # noqa: E402

STAMP = "2026-12-22T23:59:59Z"
card = "\n".join([RC.BEGIN_FMT % STAMP, "## RESTORE CARD"]
                 + ["### %d SECTION\nwhat only the card says, part %d %s" % (n, n, "가" * 80) for n in range(1, 10)] + [RC.END_LINE]) + "\n"
prev = "\n".join([RC.PREV_FMT % "2026-12-22T20:00:00Z", "the card before it %s" % ("나" * 80), RC.PREV_END]) + "\n"
top = "<!-- javis:todo v1 owner=worker -->\n# WORKER_TODO\n"      # the order of a real file: declaration, title, card, the rest
notes = "- [ ] 살아있는 항목\n" + "".join("기록 줄 %d %s\n" % (i, "가" * 60) for i in range(900))


def rotated(text):
    q = os.path.join(tempfile.mkdtemp(prefix="rotcard-"), "WORKER_TODO.md")
    with open(q, "w", encoding="utf-8") as f:
        f.write(text)
    code, said, got = R.rotate(q, target=48 * 1024)
    with open(q, encoding="utf-8") as f:
        return code, said, f.read(), got.get("archive")


rc, msg, left, arch = rotated(top + card + notes + prev)
ck("★복원 카드(두 표지 사이)는 한 바이트도 잘리지 않는다", rc == 0 and card in left,
   "%s · 카드 %dB 중 남은 줄 %d/%d" % (msg, len(card.encode()), sum(x in left for x in card.splitlines()), len(card.splitlines())))
ck("★카드가 있어도 상한 게이트 아래로 줄고 본문은 오래된 것부터 버린다",
   len(left.encode()) < CAP and "기록 줄 0 " not in left and "기록 줄 899 " in left, "%dB" % len(left.encode()))
ck("사본이 카드까지 원본 전체를 보존", open(arch, encoding="utf-8").read() == top + card + notes + prev)
ck("읽는 쪽(javis_restore_card)이 회전 뒤에도 같은 카드를 맨 위에서 읽는다",
   RC.split_file(left)[1:3] == (card.rstrip("\n").split("\n"), True), repr(RC.split_file(left)[2]))
rc, msg, left, arch = rotated(top + card.replace(RC.END_LINE + "\n", "") + notes)
ck("대조: 끝 표지가 없는 카드는 파일 전체를 붙잡지 않는다(종전대로 줄어든다)", rc == 0 and len(left.encode()) < CAP, msg)

print("\n=== %d/%d PASS ===" % (12 - len(fails), 12))
sys.exit(1 if fails else 0)
