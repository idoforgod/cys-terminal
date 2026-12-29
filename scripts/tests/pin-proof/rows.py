# The judge of this look (goes into no release). It reads the lines "ROW <name> | <facts>" a job wrote and holds them against table.json, the table that was fixed before the run.
#   rows.py judge <job> <proof file> [mac]  = the verdict of one job, red (1) unless EVERY row of the table is there once, whole and as wanted. mac = a try on a Mac: the rows about setup and version are left out, nothing else
#   rows.py proof <job>                     = the judge itself on made-up results of that job: whole, and with every row missing, twice, wrong, empty, unheard, not arrived; each must be red by its name
#   rows.py compare <folder A> <folder B>   = the rows of two sides (A = the Mac, B = Windows) against each other and each against the table; a side that is missing is red, the other one is judged all the same
#   rows.py proof-compare <folder for made-up files>  = the same proof for the comparison
#   rows.py page                            = the table as a page
# THE LAST WORD of `judge`: PASS = every row as wanted. PROGRAM RED = a row of the new version was read and holds another value. BROKE OFF AFTER THE UPDATE = none of that, but the setup of the update was being started and something of the new version
# was not measured: it may be the program, a person reads it. JOB'S OWN FAULT = the update was not reached, or only rows of the old version are off: nothing is said about the program.
# NOT MEASURED: the row is missing, stands twice or cannot be read; a wanted or a shown field is missing or empty; the window's hook was not heard; the line did not arrive by its own way; the script broke off or said NOT MEASURED.
# WRONG: the field is there and holds another value. Both make the job red, by the name of the row.
import glob, json, os, re, subprocess, sys, tempfile
for o in (sys.stdout, sys.stderr): o.reconfigure(encoding="utf-8", errors="replace")
TABLE = json.load(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "table.json"), encoding="utf-8")); JOBS = TABLE["jobs"]
ARRIVAL = {"picture": "the picture was not taken", "arrived": "the line did not arrive by its own way", "heard": "the window's hook was not heard"}  # false here = there is no measurement behind the rest of the row
def holds(field, want, got):
    if field == "said": return not got if want == "" else any(want in line for line in got)  # "" = the hook says nothing about the role; a text = one of its lines holds it
    if field == "answer": return set(want) <= set(got)  # all of these lines are among the answer
    return type(want) is type(got) and want == got
def last_word(job, bad, seen):
    new = {r["row"] for r in JOBS[job] if r.get("new_version")} | {"the script says", "the end of the job"}
    if not bad: return "PASS"
    if any(b[0] == "WRONG" and b[1] in new for b in bad): return "PROGRAM RED"
    return "BROKE OFF AFTER THE UPDATE" if "the setup of the update is being started" in seen and any(b[1] in new or b[0] == "NOT IN THE TABLE" for b in bad) else "JOB'S OWN FAULT"
def empty(field, got): return got is None or got == "" or (got == [] and field != "said")
def judge(job, text, mac=False):
    bad, seen, rows = [], {}, [r for r in JOBS[job] if not (mac and r.get("windows_only"))]
    for l in text.splitlines():
        m = re.match(r" *[0-9.]+s (ROW|NOT MEASURED:|RESULT) ?(.*)$", l)
        if not m: continue
        if m.group(1) == "NOT MEASURED:": bad.append(("NOT MEASURED", "the script says", m.group(2)[:200])); continue
        if m.group(1) == "RESULT":
            if m.group(2).split(" ")[0] == job: seen["RESULT"] = m.group(2)
            continue
        r = re.match(r"(.*?) \| (\{.*\})$", m.group(2))
        try: name, facts = r.group(1), json.loads(r.group(2))
        except (AttributeError, ValueError): bad.append(("NOT MEASURED", m.group(2)[:80], "the line cannot be read")); continue
        seen.setdefault(name, []).append(facts)
    names = [r["row"] for r in rows]
    for r in rows:
        name, got = r["row"], seen.get(r["row"], [])
        if len(got) != 1: bad.append(("NOT MEASURED", name, "no such row" if not got else "the row stands there %d times" % len(got))); continue
        for f in list(r["want"]) + r.get("show", []):
            w, g = r["want"].get(f), got[0].get(f)
            if empty(f, g): bad.append(("NOT MEASURED", name, f + " is empty" if f in got[0] else f + " is missing"))
            elif f in ARRIVAL and g is not True: bad.append(("NOT MEASURED", name, ARRIVAL[f]))
            elif f in r["want"] and not holds(f, w, g): bad.append(("WRONG", name, "%s wanted %s, got %s" % (f, json.dumps(w, ensure_ascii=False), json.dumps(g, ensure_ascii=False)[:300])))
    for n in seen:
        if n != "RESULT" and n not in names and not (mac and any(n == r["row"] for r in JOBS[job])): bad.append(("NOT IN THE TABLE", n, "the page and the program do not agree"))
    if "RESULT" not in seen: bad.append(("NOT MEASURED", "the end of the job", "no line RESULT %s: the script broke off" % job))
    elif " STOP" in " " + seen["RESULT"]: bad.append(("WRONG", "the end of the job", seen["RESULT"][:300]))
    return bad, seen, names
def read(path):
    try: return open(path, encoding="utf-8", errors="replace").read()
    except OSError as e: return "  0.0s NOT MEASURED: no file of this job (%s)\n" % type(e).__name__
def verdict(job, text, mac=False, who=""):
    bad, seen, names = judge(job, text, mac)
    for n in names:
        off = [b for b in bad if b[1] == n]; print("%-12s %s%s | %s" % ("RED" if off else "as wanted", who, n, "; ".join("%s: %s" % (b[0], b[2]) for b in off) if off else json.dumps({k: v for k, v in seen[n][0].items() if k != "said"}, ensure_ascii=False)[:400]))
    for b in bad:
        if b[1] not in names: print("%-12s %s%s | %s: %s" % ("RED", who, b[1], b[0], b[2]))
    return bad, len(names)
def made_up(job, change=lambda i, row, facts: [facts], end=True, extra=""):  # a whole and right result of the job, as the job would write it, with one change
    out = []
    for i, r in enumerate(JOBS[job]):
        facts = {f: ([] if w == "" else ["■ 고지: %s (made up)" % w]) if f == "said" else w for f, w in r["want"].items()}; facts.update({f: "made up" for f in r.get("show", [])})
        out += [" 12.0s ROW %s | %s" % (r["row"], json.dumps(f, ensure_ascii=False, sort_keys=True)) for f in change(i, r, facts)]
    return "\n".join(["  0.0s GROUP made up"] + out + ([" 99.0s RESULT %s measured to its end" % job] if end else [])) + "\n" + extra
def other(f, w): return (["■ 고지: something else"] if w == "" else []) if f == "said" else ["something else"] if isinstance(w, list) else (not w) if isinstance(w, bool) else w + 1 if isinstance(w, int) else "something else"
def proof(job):
    cases, wrong = 0, []
    def case(what, text, kind, name, inside=""):
        nonlocal cases; cases += 1; bad, _, _ = judge(job, text); ok = not bad if kind is None else len(bad) >= 1 and all(b[1] == name for b in bad) and any(b[0] == kind and inside in b[2] for b in bad)
        if not ok: wrong.append(what); print("NOT SEEN AS IT MUST:", what, "|", bad[:3])
    case("whole", made_up(job), None, "")
    for i, r in enumerate(JOBS[job]):
        n = r["row"]; at = lambda f: lambda j, row, facts: f(facts) if j == i else [facts]
        case("row missing: " + n, made_up(job, at(lambda x: [])), "NOT MEASURED", n, "no such row"); case("row twice: " + n, made_up(job, at(lambda x: [x, x])), "NOT MEASURED", n, "2 times"); case("row without any answer: " + n, made_up(job, at(lambda x: [{}])), "NOT MEASURED", n, "missing")
        for f, w in r["want"].items():
            case("wrong value: %s, %s" % (n, f), made_up(job, at(lambda x: [dict(x, **{f: other(f, w)})])), "NOT MEASURED" if f in ARRIVAL else "WRONG", n, ARRIVAL.get(f, f + " wanted"))
        for f in list(r["want"]) + r.get("show", []):
            case("empty: %s, %s" % (n, f), made_up(job, at(lambda x: [dict(x, **{f: None})])), "NOT MEASURED", n, f + " is empty"); case("left out: %s, %s" % (n, f), made_up(job, at(lambda x: [{k: v for k, v in x.items() if k != f}])), "NOT MEASURED", n, f + " is missing")
    case("a row the table does not know", made_up(job, extra=' 98.0s ROW something new | {"a": 1}\n'), "NOT IN THE TABLE", "something new"); case("broke off before its end", made_up(job, end=False), "NOT MEASURED", "the end of the job"); case("the script says NOT MEASURED", made_up(job, extra=" 98.0s NOT MEASURED: made up\n"), "NOT MEASURED", "the script says")
    started = next(i for i, r in enumerate(JOBS[job]) if r["row"] == "the setup of the update is being started")  # the last word: for each row a wrong value and a missing row, and four ways to break off
    def word(what, text, want):
        nonlocal cases; cases += 1; bad, seen, _ = judge(job, text); got = last_word(job, bad, seen)
        if got != want: wrong.append("last word: " + what); print("ANOTHER LAST WORD:", what, "| wanted", want, "| got", got)
    word("whole", made_up(job), "PASS"); word("broke off before the update", made_up(job, lambda i, r, f: [f] if i < started else [], end=False), "JOB'S OWN FAULT"); word("broke off right after the setup began", made_up(job, lambda i, r, f: [f] if i <= started else [], end=False), "BROKE OFF AFTER THE UPDATE")
    word("every row there, no end", made_up(job, end=False), "BROKE OFF AFTER THE UPDATE"); word("an empty file", "", "JOB'S OWN FAULT")
    for i, r in enumerate(JOBS[job]):
        new = r.get("new_version"); hard = [f for f in r["want"] if f not in ARRIVAL]
        if hard: word("wrong value: " + r["row"], made_up(job, lambda j, q, f: [f if j != i else dict(f, **{hard[0]: other(hard[0], r["want"][hard[0]])})]), "PROGRAM RED" if new else "JOB'S OWN FAULT")
        word("row missing: " + r["row"], made_up(job, lambda j, q, f: [f] if j != i else []), "BROKE OFF AFTER THE UPDATE" if new else "JOB'S OWN FAULT")
    d = tempfile.mkdtemp(); first = JOBS[job][0]["row"]  # and the program as the workflow calls it, by its exit code and its printed line
    for what, text, rc in (("whole", made_up(job), 0), ("one row missing", made_up(job, lambda i, r, f: [f] if i else []), 1), ("one row wrong", made_up(job, lambda i, r, f: [f] if i else [{k: other(k, v) if k in r["want"] else v for k, v in f.items()}]), 1), ("one empty answer", made_up(job, lambda i, r, f: [f] if i else [dict.fromkeys(f)]), 1), ("an empty file", "", 1), ("no file", None, 1)):
        p = os.path.join(d, what.replace(" ", "-") + ".txt"); cases += 1
        if text is not None: open(p, "w", encoding="utf-8").write(text)
        r = subprocess.run([sys.executable, "-X", "utf8", os.path.abspath(__file__), "judge", job, p], capture_output=True); o = r.stdout.decode("utf-8", "replace"); ok = r.returncode == rc and (rc == 0 or re.search(r"^RED +" + re.escape(first), o, re.M))
        print("PROGRAM", what, "| rc", r.returncode, "| as it must be" if ok else "| WRONG: " + o[-600:] + r.stderr.decode("utf-8", "replace")[-600:]); ok or wrong.append("program: " + what)
    print("::%s title=%s, the judge itself::%d made-up results, wrong %d%s" % ("error" if wrong else "notice", job, cases, len(wrong), ": " + "; ".join(wrong)[:600] if wrong else "")); return 1 if wrong else 0
def compare(a, b):
    bad = []
    for job in JOBS:
        side = {w: (glob.glob(os.path.join(d, "**", "proof-%s.txt" % job), recursive=True) or [None])[0] for w, d in (("the Mac", a), ("Windows", b))}
        if side["the Mac"] is None and side["Windows"] is None: bad.append("%s: NOT MEASURED, no file from either side" % job); print("RED         ", bad[-1]); continue
        got = {}
        for w, p in side.items():
            if p is None: bad.append("%s: NOT MEASURED, no file from %s" % (job, w)); print("RED         ", bad[-1]); continue
            off, _ = verdict(job, read(p), w == "the Mac", w + ", " + job + ": "); bad += ["%s, %s: %s, %s" % (w, job, x[1], x[0]) for x in off]; got[w] = judge(job, read(p), w == "the Mac")[1]
        if len(got) < 2: continue
        for r in JOBS[job]:
            x, y = [(got[w].get(r["row"]) or [None])[0] for w in ("the Mac", "Windows")]
            if r.get("windows_only") or x is None or y is None: continue  # missing rows are named above
            for f in sorted(set(x) | set(y)):
                if f not in r.get("show", []) and x.get(f) != y.get(f): bad.append("%s: %s, %s differs" % (job, r["row"], f)); print("DIFFERENT    %s: %s | %s\n        the Mac: %s\n        Windows: %s" % (job, r["row"], f, json.dumps(x.get(f), ensure_ascii=False), json.dumps(y.get(f), ensure_ascii=False)))
    print("COMPARED | red: %d%s" % (len(bad), "" if not bad else " | " + "; ".join(bad))); return 1 if bad else 0
def proof_compare(where):
    wrong, n = [], 0
    def side(name, texts): d = os.path.join(where, name); os.makedirs(d); [open(os.path.join(d, "proof-%s.txt" % j), "w", encoding="utf-8").write(t) for j, t in texts.items()]; return d
    jobs = list(JOBS); whole = {j: made_up(j) for j in jobs}; a = side("a", whole); row = next(r["row"] for r in JOBS[jobs[0]] if not r.get("windows_only")); at = lambda f: lambda i, r, x: f(x) if r["row"] == row else [x]
    for what, texts, rc, inside in (("both whole", whole, 0, "red: 0"), ("one side missing for one job", {j: t for j, t in whole.items() if j != jobs[0]}, 1, "%s: NOT MEASURED, no file from Windows" % jobs[0]), ("one row missing", dict(whole, **{jobs[0]: made_up(jobs[0], at(lambda x: []))}), 1, row + ", NOT MEASURED"),
                                    ("one row wrong", dict(whole, **{jobs[0]: made_up(jobs[0], at(lambda x: [{k: other(k, v) for k, v in x.items()}]))}), 1, row + ", role differs"), ("one empty answer", dict(whole, **{jobs[0]: made_up(jobs[0], at(lambda x: [dict.fromkeys(x)]))}), 1, row + ", NOT MEASURED")):
        n += 1; b = side("b%d" % n, texts); p = subprocess.run([sys.executable, "-X", "utf8", os.path.abspath(__file__), "compare", a, b], capture_output=True); o = p.stdout.decode("utf-8", "replace"); last = (o.splitlines() or [""])[-1]; still = all("as wanted    the Mac, " + j in o for j in jobs); ok = p.returncode == rc and inside in last and still
        print("COMPARISON", what, "| rc", p.returncode, "| named:", inside in last, "| the other side was judged:", still, "| as it must be" if ok else "| WRONG: " + last[:500] + p.stderr.decode("utf-8", "replace")[-500:]); ok or wrong.append(what)
    for what, gone in (("one group missing on both sides", jobs[:1]), ("two empty folders", jobs)):
        n += 1; less = {j: t for j, t in whole.items() if j not in gone}; p = subprocess.run([sys.executable, "-X", "utf8", os.path.abspath(__file__), "compare", side("a%d" % n, less), side("b%d" % n, less)], capture_output=True); last = p.stdout.decode("utf-8", "replace").splitlines()[-1]; ok = p.returncode == 1 and "red: %d |" % len(gone) in last and all("%s: NOT MEASURED, no file from either side" % j in last for j in gone)
        print("COMPARISON", what, "| rc", p.returncode, "| as it must be" if ok else "| WRONG: " + last[:500]); ok or wrong.append(what)
    print("cases", n, "wrong", len(wrong)); return 1 if wrong else 0
def page():
    show = lambda v: json.dumps(v, ensure_ascii=False).replace("|", "\\|"); print(TABLE["head"] + "\n")
    for job, rows in JOBS.items():
        print("## %s, %d rows\n%s\n\n| row | wanted | WRONG when | NOT MEASURED when | shown beside it |\n|---|---|---|---|---|" % (job, len(rows), TABLE["what"][job]))
        for r in rows:
            plain = [f for f in r["want"] if f not in ARRIVAL]; none = ["the row is missing or stands twice", "one of its fields is empty"] + [ARRIVAL[f] for f in r["want"] if f in ARRIVAL]
            print("| %s | %s | %s | %s | %s |" % (r["row"], "; ".join("%s = %s" % (f, show(w)) if w != "" else "said = nothing about the role" for f, w in r["want"].items()), "another value in: " + ", ".join(plain) if plain else "cannot be wrong, only not measured", "; ".join(none), ", ".join(r.get("show", [])) or "-"))
        print()
    return 0
if __name__ == "__main__":
    a = sys.argv[1:]
    if a[0] == "judge":
        bad, n = verdict(a[1], read(a[2]), a[3:] == ["mac"]); names = sorted({"%s (%s)" % (b[1], b[0]) for b in bad}); print("::%s title=%s::%s" % ("error" if bad else "notice", a[1], "%d rows, every one there and as wanted" % n if not bad else "RED: " + "; ".join(names)[:1500])); print("THE LAST WORD:", w := last_word(a[1], bad, judge(a[1], read(a[2]), a[3:] == ["mac"])[1])); print("::%s title=the last word::%s" % ("error" if bad else "notice", w)); sys.exit(1 if bad else 0)
    sys.exit(proof(a[1]) if a[0] == "proof" else compare(a[1], a[2]) if a[0] == "compare" else proof_compare(a[1]) if a[0] == "proof-compare" else page())
