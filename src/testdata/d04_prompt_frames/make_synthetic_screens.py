#!/usr/bin/env python3
"""make_synthetic_screens.py [--check] - writes the four D-04 prompt-frame specimens next to this file.

The specimens are SYNTHETIC. They keep the shape of four idle codex / gemini terminal frames: line count, display width of
every line, the class of every cell, blank rows, borders, status rows and the composer rows the tests look for. A row is
('~', shape): H = a wide Korean letter, a / A / 9 = an ASCII lowercase letter / capital / digit, every other character
(spaces, box drawing, interface glyphs, symbols, list numbers) stands for itself; ('=', text) is written as it is: fixed
interface lines of the CLI; ('+', prefix, shape) keeps the interface prefix and fills the shape after it.
Reader: src/bin/cysd/governance.rs (D04_* tests). Deterministic: no clock, no input. UTF-8, LF, one newline at the end.
"""
import os
import sys

HANGUL = "가나다라마바사아자차카타파하"
LOWER = "abcdefghijklmnopqrstuvwxyz"
UPPER = "ABCDEFGHIJKLMNOPQRSTUVWXYZ"
DIGITS = "0123456789"

SCREENS = {
    'd04-codex-a.txt': [
        ('~', '  aaa/aaa/aaaa/'),
        ('~', '  aaaaaaaaaa.aa:9999,'),
        ('~', '  Aaaaaaa/AAAaaaaa/'),
        ('~', '  _aaaaaaaaa/aaa-'),
        ('~', '  aaaaaaaa-aaaaa-aaaaaa/'),
        ('~', '  aaa/aaa/aaaa/'),
        ('~', '  aaaaaaaa.aa:9999.'),
        ('~', ''),
        ('~', '  [HHH] A9·A9H HH'),
        ('~', '  HHH HHHHH. H'),
        ('~', '  HH HH HHHH, H'),
        ('~', '  H AAA HH·AAA HH·'),
        ('~', '  HHH HH HHH H'),
        ('~', '  HHH HHHHH.'),
        ('~', ''),
        ('~', '  [HH HH HH] aaaaa'),
        ('~', '  HHH HH HHH H'),
        ('~', '  HHH HH·HH HH'),
        ('~', '  H HH HHH HHH'),
        ('~', '  H HHH. HH·HHH'),
        ('~', '  ·HH HH HH'),
        ('~', '  aaaaaaa AAAAH HHH'),
        ('~', '  H, aaaaaa HHH HH'),
        ('~', '  HHHHHH.'),
        ('~', ''),
        ('=', '  Worked for 1m 2s ·'),
        ('=', '  done 1:38 PM'),
        ('~', ' '),
        ('~', ' '),
        ('=', '» Ask Codex to do anyth'),
        ('~', ' '),
        ('=', '  gpt-6-astra ultra · ~…'),
    ],
    'd04-codex-b.txt': [
        ('+', '• Ran ', 'aaa aaaaaaaa'),
        ('+', '  └ ', '{'),
        ('~', '      "aaaaaa": {'),
        ('=', '    … +7 lines (ctrl + t to view transcript)'),
        ('~', '      "aaaaaaa": "9.99.99"'),
        ('~', '    }'),
        ('~', ''),
        ('+', '• Ran ', "aaaaaa9 - <<'AA'"),
        ('+', '  │ ', 'aaaaaa aa, aaaaaaa'),
        ('+', '  │ ', "aaaaa = aa.aaaaaaa.aaa('AAA_AAAA_AAAAA')"),
        ('=', '  │ … +7 lines'),
        ('+', '  └ ', 'HH HHH'),
        ('~', ''),
        ('+', '• Ran ', "aaaaaa9 - <<'AA'"),
        ('+', '  │ ', 'aaaaaa aaaaaaaa, aaaa, aaaaaaa, aaaaaaaaaa'),
        ('+', '  │ ', "aaaa = aaaaaaa.Aaaa('/Aaaaa/aaaa/Aaaaaaa/AAAaaaaa/"),
        ('=', '  │ … +77 lines'),
        ('+', '  └ ', '{'),
        ('~', '      "aaaa_aaa": "99999999A999999A",'),
        ('=', '    … +77 lines (ctrl + t to view transcript)'),
        ('~', '    aaaaaaaa-aaaaa-aaaaaaa-99999999/'),
        ('~', '    aaaaaaaaaaa-aaaaaaaa-99999999A999999A.aaaa'),
        ('~', ''),
        ('~', '• [HH] HHHHHH HHH②(aaaaaaaa-aaaaa)HHH — H'),
        ('~', '  H HH'),
        ('~', ''),
        ('=', '  done 1:38 AM'),
        ('~', ' '),
        ('~', ' '),
        ('=', '» Ask Codex to do anything'),
        ('~', ' '),
        ('+', '  gpt-6-astra ultra · ~ · ', 'AAA A9 HH HHHH HHHH'),
    ],
    'd04-gemini-a.txt': [
        ('~', '  ### [HHH]'),
        ('~', ''),
        ('~', '  A-9H HHH'),
        ('~', '  HHHHH/AAA'),
        ('~', '  HHHH HH HH'),
        ('~', '  H HHHH HH H'),
        ('~', '  \\a HH HHH HH'),
        ('~', '  HH HH HHH,'),
        ('~', '  HH HH HHHH'),
        ('~', '  HHHHH HH'),
        ('~', '  HHH HHHHH.'),
        ('~', ''),
        ('~', '  ### [HH HH     '),
        ('~', '  HH]'),
        ('~', ''),
        ('~', '  1. H A HHH HH'),
        ('~', '  HHH HH'),
        ('~', '  HHHH HHHHH'),
        ('~', '  H HHH'),
        ('~', '  HH(AAAAAA)H'),
        ('~', '  HHHHH.'),
        ('~', '  2. HHH HH HH'),
        ('~', '  H HHHH HH H'),
        ('~', '  HH HHH HH'),
        ('~', '  HHHH HHHH'),
        ('~', '  HHHHH'),
        ('~', '  HHHHHH.'),
        ('~', ''),
        ('~', '────────────────────────'),
        ('=', '>'),
        ('~', '────────────────────────'),
        ('=', '? for shortcuts'),
    ],
    'd04-gemini-b.txt': [
        ('~', '      HHHHHH "HHHH HH HH"HHH HHH'),
        ('~', '      HH H HH.'),
        ('~', '      • HH H HHH HHH:'),
        ('~', '      HHHH AAA HH(HH A-9)H HH HHH HH'),
        ('~', "      HH(A9)H A-A(HHH) HHHH HHH 'H"),
        ('~', "      HH(HH HH, HH HH)'H HHH"),
        ('~', '      HHHHHH, A9/A9 HHH HHHH H A9H'),
        ('~', "      HHHH 'HHH HH' HHH HHHHH"),
        ('~', '      HHHH HHH HHH HH HH HHHH HH'),
        ('~', '      HH HHH HHH H.'),
        ('~', ''),
        ('~', '  ──────'),
        ('~', '  ### [HH HH HH] (Aaaaaaaaaa Aaaaaa aaa Aaaa ⑦  '),
        ('~', '  HH)'),
        ('~', ''),
        ('~', '  1. HH HH HH HH: H HHHH AAA HHH H'),
        ('~', '  HHH 9HHH HHH HHHHHHH, HHHH'),
        ('~', '  aaaaaaaa HH HH ⑦ HH(HH HH HH) HHH'),
        ('~', '  HHH H.'),
        ('~', '  2. HH HH HH HH: aaaaaaaaa.aaaaH A-999~A-999'),
        ('~', '  HHHH HH HH HH HH(aaaaaaaa-aaaaaaaa.aa)H'),
        ('~', '  HH HH(aaaaaa-aaaa)H H.'),
        ('~', '  3. aaa-aaaaaaa-aaaaaa HHH HH HH: aaaaaa'),
        ('~', '  HHHH HHHHH HHH'),
        ('~', '  A-99999999-99_AAHHHHH.aaa (99H) H aaaa(H 9H'),
        ('~', '  99H)H HHHHHHH, HH HH HH HHHH HH'),
        ('~', '  HHH H.'),
        ('~', ''),
        ('~', '─────────────────────────────────────────────────────────'),
        ('=', '>'),
        ('~', '─────────────────────────────────────────────────────────'),
        ('=', '? for shortcuts                   Gemini 3.8 Flash · hig'),
    ],
}


def render(rows):
    used = {"H": 0, "a": 0, "A": 0, "9": 0}
    pool = {"H": HANGUL, "a": LOWER, "A": UPPER, "9": DIGITS}

    def fill(shape):
        cells = []
        for c in shape:
            if c in pool:
                cells.append(pool[c][used[c] % len(pool[c])])
                used[c] += 1
            else:
                cells.append(c)
        return "".join(cells)

    out = []
    for row in rows:
        if row[0] == "=":
            out.append(row[1])
        elif row[0] == "+":
            out.append(row[1] + fill(row[2]))
        else:
            out.append(fill(row[1]))
    return ("\n".join(out) + "\n").encode("utf-8")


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
