#!/usr/bin/env python3
"""make_synthetic_screens.py [--check] - writes the three labelled-border screen specimens next to this file.

The specimens are SYNTHETIC. Each row below is a shape: H = a wide Korean letter, a / A / 9 = an ASCII lowercase letter /
capital / digit, every other character (spaces, box drawing, interface glyphs, symbols) stands for itself. Rows marked "="
are written as they are: the composer row the tests name and the fixed interface lines of the CLI. Line count, display
width of every line, borders, composer rows and the byte class of every cell are what the reading tests depend on.
Readers: src/readiness.rs (QB_S595_*) and src/bin/cysd/governance.rs (s1_queueblock_*). Deterministic: no clock, no input.
UTF-8, LF, no newline after the last line.
"""
import os
import sys

HANGUL = "가나다라마바사아자차카타파하"
LOWER = "abcdefghijklmnopqrstuvwxyz"
UPPER = "ABCDEFGHIJKLMNOPQRSTUVWXYZ"
DIGITS = "0123456789"

SCREENS = {
    's595-0935-empty-62x152.txt': [
        ('~', '  a HH HHH H HHH HHHHHa AAAAAAaAAAAAAAaAAAAAaaaH HH·HHHH·aaa99H HHHH HHH HH HHHHa H HHH H HHH HHH HH'),
        ('~', '    HHHHHHa'),
        ('~', '  a HHH HHH HHHH H HHH HHHHa HH HH aaaaaaaaaaaaaaa99a99H aHH HH HHH ★9HHH H HHH HHHH HH HH HH HHHHaH'),
        ('~', '    HH HH H HH HHH HH HHa aaaaaaaaaaaaaaa999H a9H · HHH HHaHH HHHa H HHH 99·999·999HH HH HH HH HHHH AAAHH'),
        ('~', '    HHH HH HHHHa'),
        ('~', '  a HHH HH HH HHH HH HHHHHa H HHH aaAaaaaaaaAAAaaaaaaaaaaaaaaaAaaaaaH HH aaaaa9H aAaaaa HHH HHHHHHa'),
        ('~', '  a HHH H HHa 9999a99a99H HHHH HH aHH HHaH HHH HHHHHH H HHHH HHH HH HHHHHaH HHH 999HH HH HHaa HHH'),
        ('~', '    aHHH HHaH HH HHHHH HHHHa'),
        ('~', ' '),
        ('~', '  HH H H HHH H H HHHHHa HH HHHH HHHH HHH HHH HH HH HHHH 9HH HHHa HHH HH aHHaHH HHHH HH HH'),
        ('~', '  HH HH HH HHHHHHHa'),
        ('~', ''),
        ('~', '  99a99 HHHa AAA HHH H aaaaaa9H HH HHH aaaaaaaaaa HHH HHHaH HHH HHH HHH HHH HHHHHa HH HH'),
        ('~', '  aaaaaaaaaaaaaaaaa9999H HHH 99a99 AAAH H HHHH H H HHHHa HHH aHH AAA Haaa a aaaaa a HH HHaH HHHa HH HHH H HH'),
        ('~', '  HHHHa H HH HH H HHHH HHH HHHaH HHHHHa'),
        ('~', ''),
        ('~', '  aaaaaaa HHHH AAA HH HHH HH — HH HHH H HHHH HHaaaa99 999a999999a9a999aHH HHH HHH HH HHaaaaaaaaaaaaaaaa99a99aH'),
        ('~', '  HHHH HH H HHHH HH HH·HH HHHa HHHHH 99a99 HHHH HH HH aaaaaaaaaaaaaaaaa9999a99a99 AAAaHH HH'),
        ('~', ' '),
        ('~', '✻ Aaaaéaa aaa 9a 99a · aaaa HH 9a99'),
        ('~', ''),
        ('~', '❯ aaaaaaaaaaaaaa aaaaaaaa999aaaaaaaa9a aaaaa9999999999a999a9 aaa9 — aaaaa HH HH · HHH HH · aaa 9 · 99H · HH aaaaaaaa999 · HHa aaaaaa 9a9a '),
        ('~', '  HHH — HHHH HH a HH HHHaH HHa                                                                                                         '),
        ('~', ' '),
        ('~', '⏺ aaaaaaa9 HHH HHH HHHHHHaaaa9a aaaaa HH HH·HHH HHa 99Haa HHH aHHaH HHH HHH HHHHH HHH HHHHa HH HH'),
        ('~', '  HHaHH HHH·AAAA HHaHH HHH HHHHHa'),
        ('~', ' '),
        ('~', '  Aaa 9 aaaaa aaaaaaaa '),
        ('~', ' '),
        ('~', '⏺ HHa HHH HHH HH HHaaaa 9a aa 9a 99HaH HHHHa HHH HHHH HH HH H HH HHHH AAAA HHH HHH HHHHHHa HHH'),
        ('~', '  a999HHH HHa9a999a999→9a999a999aa'),
        ('~', ''),
        ('~', '  aaaaaaa9 HHH HH — HH HH'),
        ('~', ' '),
        ('~', '  HHH aaaaaaa9aHH 999a HHH HHH HHHHHa HH 9999999999a999a9a aaa9a aaaaa HH HHa HHHHH HH HHHH H HH HHH HHHa 99H'),
        ('~', '  HHa'),
        ('~', ''),
        ('~', '  HHH H H 9H HHa99a99a99aH HHHHHa'),
        ('~', ''),
        ('~', '  a HH HHa HHHH HHa aaaa 9HaHHH HH HHH Haa H 9Ha HH HHa'),
        ('~', '  a AAAA HHHa AAAAAAa9aAAAAaaaH 99a99a99H HH HHHHHa9a999→9a999 Aaa HH HH 9HHH HHaH HH aaa99 999999a99999a99aa HH 99a99a99a'),
        ('~', '    AAAAAAAaA999aH HH HH HH HHH HHH HHHHHa'),
        ('~', '  a HH HHa HHH HHHH → HH 9 → Aaaa H HH 9H H AAAAA → HHH·aaaaaaaaa → HH HH HH·H HH → AA HH·HHHa'),
        ('~', '  '),
        ('~', '  aaaaaaa9H HHH HH HHH HH HHHH HHH HH HH HHHH HHHHHa HH HHHH HHH HHHa HH HHH aaaaaaa9H H HH'),
        ('~', '  HHHHHa'),
        ('~', '  '),
        ('~', '  A9aAAA9 HHHH 99aa99a99aHHHaHH 99aa 99a99aa HH 9HH A9a·A9a·A9·A99·A99·A99·A99a·A99HHHa HHH HH H HH HHH HHH AAAHHHa'),
        ('~', ' '),
        ('~', '  aaaaaaa aaaaaaa9 HHH aaa9 HH H HH HHaHH·aaaa 9·H 9a AAAAH HH HHHH HHHHaa A9aAAA9 HHH 99aa99a99aH HH — HH HH HH'),
        ('~', '  HH HH HH HH'),
        ('~', '     '),
        ('~', '✻ Aaaaaaaaa aaa 99a · aaaa HH 9a99'),
        ('~', '  '),
        ('~', '※ aaaaaa HHH 99a99 HH 9HHaHH 9H·HH 9HaH HH HHHa HH A9aAAAAAAA 99aa A9aAAA9 99aH H HHH HH HHHHa HHH HHH HH HHH'),
        ('~', '  HH HH HHH HHHH HHHHa aaaaa aaa aaaaaa aa aaaaaaaa'),
        ('~', ''),
        ('~', '─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────── HHH HHH HH ─'),
        ('=', '❯\xa0'),
        ('~', '────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────'),
        ('=', '  Model 0.0 · CTX 00% · 7d 00%'),
        ('=', '  ⏵⏵ bypass permissions on (shift+tab to cycle)'),
    ],
    's595-1842-empty-62x117.txt': [
        ('~', '    HH H HH HHa HHHH HHHH HH HHHH H HH HH HH 9HH HHHHHa HH HHHH HH HHH'),
        ('~', '    HHHHa'),
        ('~', '  a 9·9HH HHHHHa'),
        ('~', ''),
        ('~', '  HH HH HHHH HH H HH HHH HHHHHa HHH H AAAAAAH H HH H H HH HHHHHa'),
        ('~', ''),
        ('~', '  aaaaaaa HHHH HH aaaaaa HH AAAAAAaHH 9·HH 9·HH 9a HH·HH — HH HH 99H HH HHH HH HH 9a'),
        ('~', '  HH HHH HHa HH H HHH aaHHaa HH 9HH HH HHH HH HHHH HHa HHH HH HH HHH HH'),
        ('~', '  HH HHH HH'),
        ('~', ''),
        ('~', '✻ Aaaaaa aaa 9a 99a · aaaa HH 99a99'),
        ('~', ''),
        ('~', '❯ aaaaaaaa9 A9aAAAAAAAAAa Aaaaaa aaaaaaaaa Aaaaaaa 99a aa aaa aaaaaa aaa aaaaaa aaa aaaa aaaaaa Aaaaaaaa aaaa        '),
        ('~', '  aaaaaaaa aAaaaaaaaaaaaa9aaaaaaaaaa aa a9a99a9a aa aaaaaaaa Aaaaaaa aaaaaa                                        '),
        ('~', '  aAaaaaaaaaaaaaaaaaaaaaaaaaaaa9aaaaaaaaaaaaaaaaaaaaaaaaaaa9a99999999A999999AaAAAAAAAaaa aaaaa aaaaaaaa a AAAaa    '),
        ('~', '  Aaaaaa aaaaa aa aaaa aaaaaaaaaaa aaaa AAAAAAAaaaa A aaaaaa aaaa 9 aaaaa aAAAAAAaa                                  '),
        ('~', ''),
        ('~', '⏺ aaaaaaa9H HHHH 99aHH HH HHH HHHH HHHH HHHH HHHHHHaH HHHHH a9a99a9 HHHa HH'),
        ('~', '  HHa HH HH HH HHaa HHH HHH HHHH HHHHHa'),
        ('~', ''),
        ('~', '  Aaa 9 aaaaa aaaaaaa '),
        ('~', ''),
        ('~', '⏺ HHHH HHH HHH HHHHa HH HH HH HHH HH HHHH HHHHHHHa ·\xa0aaaaaaa'),
        ('~', ''),
        ('~', '  Aaa 9 aaaaa aaaaaaa '),
        ('~', ''),
        ('~', '⏺ HHa HHHH HHH aaaHHa HH HHH HHH HH HHHHa HHH HHH HHHH 99aHHaH HHHHHHa'),
        ('~', ''),
        ('~', '  aaaaaaa9 HHH HH — HH HH HH H HHHH HH'),
        ('~', ''),
        ('~', '  aaaaaaa9H HH HH HHH HHHH HHHHH 99aHH HH HHH HHH HHHHH HHHH HHHHHHa'),
        ('~', ''),
        ('~', '  HHH H'),
        ('~', '  a H HHHH aAaaaaaaaaaaaa9aaaaaaaaaaH a9a99a9 HHHHHHaHHH a9aaaaaaaaaaa HH 9Ha HH 9Haa HH'),
        ('~', '    HHHH HHH HH HHH HHHHHa'),
        ('~', '  a HH HHH HHH HHHHa HH HHH HH HHH HHHHa HHH HH HHH aHHHH HH HHH HH'),
        ('~', '    HHH HHaHH HHH HH HHHHa'),
        ('~', '  a HH 9Ha HHHHH 99aHHHHa'),
        ('~', ''),
        ('~', '  HHa HH HH HHH HH HHHH HHHHHHHaaaa 9aa HHH H HH HHHa HHHH aaaaaaa9H HH 9aHH'),
        ('~', '  HH HHaHH HHHHHa'),
        ('~', ''),
        ('~', '  HHHH HHH aaHHaa HH HHH HHH HHH H H aaaaaaa9HH HHHHa'),
        ('~', ''),
        ('~', '  aaaaaaa aaaaaaa9H HHH HHH HH HHaHHHH a9a99a9 HHH·HH 9a HH HH HHa H HH HHaaaa 9a —'),
        ('~', '  HH H HH HH HH 9HH HH HH'),
        ('~', ''),
        ('~', '✻ Aaaaaaaaa aaa 99a · aaaa HH 99a99'),
        ('~', ''),
        ('~', '  9a9 aaaaa aaaa · 9 aa aaaaaaaa'),
        ('~', '  ◼ 9a HH HH HH — HH HH 9HH aA9aAAAAAAAAAa 9a99a9a'),
        ('~', '  ✔ 9a HHHH aaaaaaa — HH A9aaA99a9a9'),
        ('~', '  ✔ 9a HH — aaaaaaaaaa HHH HH'),
        ('~', '  ✔ 9a HH HH aHHH HHa'),
        ('~', '  ✔ 9a 9H HH HH HH'),
        ('~', '  … a9 aaaaa aaaaaa'),
        ('~', '                                                                             aaa aaaaa aaaaaa aa aaaa 999a9a aaaaaa'),
        ('~', '──────────────────────────────────────────────────────────────────────────────────────────────── HHH HHH HH ─'),
        ('=', '❯\xa0'),
        ('~', '─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────'),
        ('=', '  Model 0.0 · CTX 00% · 7d 00%'),
        ('=', '  ⏵⏵ bypass permissions on (shift+tab to cycle) · ctrl+t to hide tasks'),
    ],
    's595-2212-suggestion-56rows.txt': [
        ('~', '  a HHH HH HHa HH HHH AaaaaaHH HHH HHH AAAH 99a99a99H HH HHHHHa'),
        ('~', '  a Aaaaa HHa HHH HH H H HHH aaaaaaH Aaaaa HHH HH HHHHa'),
        ('~', '  a HHHH HHa aaaaaaa9H HH HHH HHH HHH HHHHa'),
        ('~', ''),
        ('~', '  HH H HH'),
        ('~', '  a HHH HHHH H H HHHHHHa AAAH 99a99H HHHHHa HH HHH H HH HH HHaHH'),
        ('~', '    HH HHHHHHa 999H HH HH HHHHHHa aaaaaH HHHH HHH H HHH HHHHHHa H'),
        ('~', '    HHHHH 99aHHHa AAAH HHHH HHHHa H HH HH H HHH HHHHH HH HHH HH'),
        ('~', '    HHHHHHa'),
        ('~', '  a aaaaaaa9H HHHHH 99aHHHa HH HHH 9HH H HaaH HH HHH HHaaHHH HHH HH'),
        ('~', '    HH HHHHa HH HHH HH HHHHa'),
        ('~', '    '),
        ('~', '  HH H H Ha HH HHH HH·HHHH HHHHHa HH HHH HH Aaaaaaa HHH HHa H HHHH'),
        ('~', '  HH HHH HHH HHHHHa HHH HHH 99a99H HHHHHHa'),
        ('~', '   '),
        ('~', '  aaaaaaa 99a99 HHH — HH HH HHH HH HH H HHH HHH HHa HHHH HH HHH HHH'),
        ('~', '  HHa aaa9·HH 9HHH HH HH Ha H HH HHH 9HHH HHHa HH 9Ha HHH HHHH HH'),
        ('~', '  HH HHHH 9H HHH HHH HHaHHHH 99aa'),
        ('~', ''),
        ('~', '✻ Aaaaaa aaa 9a 99a · aaaa HH 9a99'),
        ('~', ''),
        ('~', '❯ aAAAAAa HHHH HH HH HHa ① HHH HH HHH HHHH HH HH HHHH — H H H HH     '),
        ('~', '  HH HHaHH AAAA·HH AAAAAAAaAAAAAaH HH HH HHHHH HHHHHaHH HH HH·HHH       '),
        ('~', '  HHH·HH HH HHaa HH H HHH HHHH HHH HHHH HHHa                               '),
        ('~', '  aAaaaaaaaaaaaaaaaaaaaaaaaaaaa9aaaaaaaaaaaaaaaaaaaaaaaaaaa99999999A9999AaAAAAAAAaaa ① HH HH H   '),
        ('~', '  HH HH HH aaaaa H HH AAAAAaAAAAA H HHHHa                                                 '),
        ('~', ''),
        ('~', '  Aaa 9 aaaaa aaaaaaa '),
        ('~', ''),
        ('~', '⏺ AAAAAaAAAAA'),
        ('~', ''),
        ('~', '✻ Aaaaaa aaa 99a · aaaa HH 9a99'),
        ('~', ''),
        ('~', '※ aaaaaa HHH 9a99a9 HHHH 9HH HHHH HHHHa HHH H HHH HH HH HH HHH HH '),
        ('~', '  HH HHH HHH HHHH HHHHHHa HHH HHH HHH HH H HHH HHH HH HH HHH '),
        ('~', '  HHH HHHHa'),
        ('~', ''),
        ('~', '❯ aaaaaaaaaaaaaa aaaaaaaa999aaaaaaaa9a aaaaa9999999999a999a99 aaa9 — aaaaa HH HH · HHH HH ·    '),
        ('~', '  aaa 9 · 99H · HH aaaaaaaa999 · HHa aaaaaa 9a9a HHH — HHHH HH a HH HHHaH HHa     '),
        ('~', ' '),
        ('~', '⏺ aaaaaaa9 HHHaaaa 9aH HH HHHHHa 99a99H HH HHH HHHaaa 9a 99Ha HH H HHHH HH'),
        ('~', '  HH HH Haa HH HHH HHHHa HH HHH HH HH HHH HHHHHa'),
        ('~', ''),
        ('~', '  HHH HHHH HH HHH HH HHHHHa HH HHH HH HHH HHH AAAAAaAAAAAH'),
        ('~', '  HHHHHHa HH HHH HHHHH H HHH HHH HHHHHa '),
        ('~', ''),
        ('~', '  aaaaaaa aaaaaaa9 HHHaaaa 9a HH HHH HH HHH HHH HH HH HH — HHH HHHH HH'),
        ('~', '  HH HH H HH HH HH H'),
        ('~', ''),
        ('~', '✻ Aaaaaa aaa 9a · aaaa HH 9a99'),
        ('~', ''),
        ('~', '─────────────────────────────────────────────────────────────────────────────────── HHH HHH HH ─'),
        ('=', '❯\xa0진행률 보고'),
        ('~', '────────────────────────────────────────────────────────────────────────────────────────────────────────'),
        ('=', '  Model 0.0 · CTX 00% · 7d 00%'),
        ('=', '  ⏵⏵ bypass permissions on (shift+tab to cycle)'),
    ],
}


def render(rows):
    used = {"H": 0, "a": 0, "A": 0, "9": 0}
    pool = {"H": HANGUL, "a": LOWER, "A": UPPER, "9": DIGITS}
    out = []
    for kind, row in rows:
        if kind == "=":
            out.append(row)
            continue
        cells = []
        for c in row:
            if c in pool:
                cells.append(pool[c][used[c] % len(pool[c])])
                used[c] += 1
            else:
                cells.append(c)
        out.append("".join(cells))
    return "\n".join(out).encode("utf-8")


def main():
    here = os.path.dirname(os.path.abspath(__file__))
    check = "--check" in sys.argv[1:]
    bad = []
    for name, rows in sorted(SCREENS.items()):
        path, data = os.path.join(here, name), render(rows)
        if check:
            with open(path, "rb") as fh:
                if fh.read() != data:
                    bad.append(name)
        else:
            with open(path, "wb") as fh:
                fh.write(data)
    print(("differs: %s" % " ".join(bad)) if bad else "%d specimens %s" % (len(SCREENS), "match" if check else "written"))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
