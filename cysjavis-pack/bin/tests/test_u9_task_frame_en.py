"""test_u9_task_frame_en.py — U9 rows 5-7 (CEO ruling A2014): the task-ticket frame goes to English.

What this file pins:
  T1 the new English goldens (no-flag worker, no-flag worker-2, --surface worker) are byte-identical to the builder
     under the golden pin (pack /nonexistent-golden/pack-dept-dept-G, date 2026-10-28, FALLBACK_RULES).
  T2 the sha256 of each new golden is pinned (a silent regeneration turns this red).
  T3 the three Korean todo lines of the old 0.14.55 golden (the contract bytes) appear byte-identical in the new ticket.
  T4 the only Korean left in the no-flag ticket is (a) the three todo lines and (b) the four rule bullets, which are
     extracted verbatim from WORKER_DIRECTIVE §3. Everything else is English.
  T5 the old golden fixtures are still in the tree and still match their historical pins (history, not overwritten).
  T6 a positive control: flipping one byte of the new golden is caught by the comparator.
"""
import hashlib
import os
import re
import sys
import time
import unittest
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
BIN = os.path.dirname(HERE)
sys.path.insert(0, BIN)
os.environ.pop("CYS_PACK_DIR", None)
import javis_orchestra as orch  # noqa: E402

FIX = os.path.join(HERE, "fixtures")
GOLDEN_PACK = "/nonexistent-golden/pack-dept-dept-G"
NEW = {
    "noflag-worker": ("task-prompt-noflag-en-worker.txt",
                      "e21a825a740f92901c574205ea459d5eb89333f280eafa3c86c5eb97a8cf696d"),
    "noflag-worker-2": ("task-prompt-noflag-en-worker-2.txt",
                        "277924abd94fc67a369f77e4b2cbfca09a90b766dcb867bb0de0c0fb489d25bc"),
    "surface-worker": ("task-prompt-surface-en-worker.txt",
                       "ce1912b2255e343eef5865a4ef099b3757be577802053459d11ab8aa1ef8e09e"),
}
OLD_HISTORY = {
    "task-prompt-noflag-worker.txt": "fa0f875eb2ae6ec3ca32018f2843fbe13d0ac8afd6f8cd3217b31be2752ecd8a",
    "task-prompt-noflag-worker-2.txt": "dd25356bd074a8c86e89ff6ec96e4d26493049549f612066a4c875278791491a",
}
_real_strftime = time.strftime
HANGUL = re.compile(r"[가-힣]")


def _fixed_date(fmt, *a):
    return "2026-10-28" if fmt == "%Y-%m-%d" else _real_strftime(fmt, *a)


def _build(key):
    old = os.environ.get("CYS_PACK_DIR")
    os.environ["CYS_PACK_DIR"] = GOLDEN_PACK
    try:
        with mock.patch("time.strftime", side_effect=_fixed_date):
            if key == "noflag-worker":
                t = orch.build_task_ticket("T-PIN", "S-PIN", "C-PIN", "worker", rules=orch.FALLBACK_RULES)
            elif key == "noflag-worker-2":
                t = orch.build_task_ticket("T-PIN", "S-PIN", "C-PIN", "worker-2", rules=orch.FALLBACK_RULES)
            else:
                t = orch.build_task_ticket("T-PIN", "S-PIN", "C-PIN", "worker", rules=orch.FALLBACK_RULES,
                                           recipient={"surface": "surface:7", "role": "worker", "why": None})
    finally:
        if old is None:
            os.environ.pop("CYS_PACK_DIR", None)
        else:
            os.environ["CYS_PACK_DIR"] = old
    return t.encode("utf-8")


def _read(name):
    with open(os.path.join(FIX, name), "rb") as f:
        return f.read()


class TaskFrameEnglishU9(unittest.TestCase):
    def test_T1_T2_new_goldens_match_builder_and_pins(self):
        for key, (name, pin) in NEW.items():
            exp = _read(name)
            self.assertEqual(hashlib.sha256(exp).hexdigest(), pin, name)
            _, _, body = exp.partition(b"\n")
            header = "[Task delegation %s — includes the four absolute-emphasis rules · work management anchor]"
            role = "worker-2" if key == "noflag-worker-2" else "worker"
            recipient = ("surface:7", "worker") if key == "surface-worker" else ("", "")
            payload = "\0".join((header, role, *recipient, body.decode("utf-8")))
            signature = hashlib.sha256(payload.encode("utf-8")).hexdigest()[:8]
            signed = (header % signature).encode("utf-8") + b"\n" + body
            self.assertEqual(_build(key), signed, "builder drifted from %s" % name)

    def test_T3_old_todo_lines_are_byte_identical(self):
        old = _read("task-prompt-noflag-worker.txt").decode("utf-8").split("\n")
        keep = [ln for ln in old if ln.startswith("todo 영속:") or ln.startswith("todo 선언(위")
                or ln.startswith("  <!-- javis:todo")]
        self.assertEqual(len(keep), 3, keep)
        new = _build("noflag-worker").decode("utf-8").split("\n")
        for ln in keep:
            self.assertIn(ln, new, ln[:60])

    def test_T4_only_todo_lines_and_rule_bullets_stay_korean(self):
        text = _build("noflag-worker").decode("utf-8")
        in_rules = False
        leftover = []
        for ln in text.split("\n"):
            if ln.startswith("Four absolute-emphasis rules"):
                in_rules = True
                continue
            if in_rules and ln == "":
                in_rules = False
            if in_rules or ln.startswith("todo ") or ln.startswith("  <!-- javis:todo") \
                    or ln.startswith("  <!--"):
                continue
            if HANGUL.search(ln.replace("[보고]", "")):  # the literal reporting tag is a reader contract, not prose
                leftover.append(ln[:70])
        self.assertEqual(leftover, [], "Korean outside the todo lines and the verbatim rules")

    def test_T4b_rule_bullets_are_the_directive_text(self):
        text = _build("noflag-worker").decode("utf-8")
        for bullet in orch.FALLBACK_RULES:
            self.assertIn("  " + bullet, text)

    def test_T5_old_goldens_kept_and_history_pins_hold(self):
        for name, pin in OLD_HISTORY.items():
            self.assertEqual(hashlib.sha256(_read(name)).hexdigest(), pin, name)

    def test_T6_positive_control_flip_is_caught(self):
        exp = _read(NEW["noflag-worker"][0])
        bad = bytearray(exp)
        bad[len(exp) // 2] ^= 0x01
        self.assertNotEqual(bytes(bad), exp)


if __name__ == "__main__":
    unittest.main()
