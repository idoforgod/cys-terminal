# A9421 step 9, trial only: the ROW lines of the Mac against those of Windows, word for word. rows.py <folder with the Mac's proof files> <folder with those of Windows>
# rows.py --controls <folder with the Mac's proof files>: the same files against copies of themselves, once with one ROW changed and once with one ROW gone; each must make this very program red and name that row.
# Red when one case ends otherwise, when a row stands on one side only, or when a group is missing: then nobody may say "as on the Mac". Red also when a row is not what WANT says, on either side: two equal faults are no pass.
# A last argument "same-only" leaves WANT out (for the controls).
import glob, json, os, re, shutil, subprocess, sys, tempfile
for o in (sys.stdout, sys.stderr): o.reconfigure(encoding="utf-8", errors="replace")
GROUPS = ("own", "beside", "empty", "race", "lane", "gone", "wrapper", "two")
# WANT: what each case must show (src/bin/cysd/reclaim.rs decide, hooks/session-start.sh). A text = must be equal; a list = all of it must be there; "said" = one of the hook's lines holds it; "" = the hook says nothing about the role
LOST, NEW = "역할 주소 상실", "a new window beside a living worker and a living head"
WANT = {("own", "start of the %s in its own seat" % r): {"role": r} for r in ("worker", "master", "cso")}
WANT.update({("own", "/%s of the %s" % (w, r)): {"role": r, "hook_under_25_s": True} for w in ("clear", "compact") for r in ("worker", "master", "cso")})
WANT["own", "after the restart of the service"] = {"roles": ["worker", "master", "cso"]}
for g in ("beside", "wrapper"):
    WANT[g, "what the service takes the living seats for"] = {"worker": "occupied", "head": "occupied"}
    WANT[g, NEW] = {"its_role": "none", "worker": "worker", "head": "master", "said": ""}
    WANT[g, "the same question afterwards"] = {"worker": "occupied", "head": "occupied", "the_new_window": "occupied"}
WANT["beside", "the same window after /clear"] = {"its_role": "none", "worker": "worker", "head": "master", "said": ""}
WANT.update({("beside", "a new window with CYS_ROLE=%s beside the living one" % r): {"its_role": "none", "the_living_one": r, "said": LOST} for r in ("master", "worker")})
WANT["beside", "claim-role master asked from that window by the hook's own line"] = {"answer": ["rc=7"], "its_role": "none", "head": "master"}
WANT["beside", "claim-role cso asked from that window by the hook's own line"] = {"answer": ["rc=0"], "its_role": "cso", "head": "master"}
WANT["empty", "the first new window beside an empty worker's window"] = {"its_role": "worker", "old_window": "none", "said": "역할 자동 복구"}
WANT["empty", "the second one, only the head's empty window is left"] = {"its_role": "none", "first_window": "worker", "old_head": "master", "said": "특권 역할"}
WANT["empty", "the second one after /clear"] = {"its_role": "none", "said": "특권 역할"}
WANT["race", "two windows at the same moment"] = {"workers": 1, "one_of_the_two": 1, "old_window": "none"}
WANT.update({(g, "the line that waited"): {"delivered": 1, "to": ["worker"]} for g in ("empty", "race")})
WANT["lane", "a new window of the base beside a department's empty worker"] = {"its_role": "none", "workers_in_the_base": 0, "old_window": "worker"}
WANT["lane", "a new window of the department itself"] = {"its_role": "worker", "old_window": "none", "workers_in_the_base": 0}
WANT.update({("gone", "hook alone, cys: " + m): {"rc": 0, "under_25_s": True} for m in ("no service", "ok", "norole", "hangrole")})
WANT["gone", "no service was started by it"] = {"answers": False}
WANT["two", "CYS_ROLE=worker in the window the service knows as worker-2"] = {"its_role": "worker-2", "the_worker": "worker", "said": "역할 교정"}
WANT["two", "a new window beside two empty worker windows"] = {"its_role": "none", "first": "worker", "second": "worker-2", "said": ""}
def holds(f, want, got):
    if f == "said": return not got if want == "" else any(want in l for l in got or [])
    return set(want) <= set(got or []) if isinstance(want, list) else type(want) is type(got) and want == got
# END WANT
if sys.argv[1] == "--controls":
    ok = True; src = sys.argv[2]; me = lambda a, b: subprocess.run([sys.executable, __file__, a, b, "same-only"], capture_output=True)
    for what in ("nothing", "changed", "gone", "wrong on both sides"):
        d = os.path.join(tempfile.mkdtemp(), "copy"); shutil.copytree(src, d); f = sorted(glob.glob(os.path.join(d, "**", "proof-role-beside.txt"), recursive=True))[0]; ls = open(f, encoding="utf-8").read().splitlines(True)
        i = next(i for i, l in enumerate(ls) if " ROW a new window beside a living worker and a living head |" in l); assert '"its_role": "none"' in ls[i], ls[i]
        if what in ("changed", "wrong on both sides"): ls[i] = ls[i].replace('"its_role": "none"', '"its_role": "worker"')
        if what == "gone": del ls[i]
        open(f, "w", encoding="utf-8").writelines(ls); both = what.startswith("wrong"); p = subprocess.run([sys.executable, __file__, d, d], capture_output=True) if both else me(src, d); o = p.stdout.decode("utf-8", "replace"); named = ("NOT AS WANTED Mac beside " if both else "DIFFERENT beside ") + NEW in o
        good = (p.returncode, named) == ((0, False) if what == "nothing" else (1, True)); ok = ok and good; print("CONTROL", what, "| rc", p.returncode, "| the row is named:", named, "|", "as it must be" if good else "WRONG: " + o[-900:])
    print("::%s title=controls of the comparison::%s" % (("notice", "one changed row, one missing row and one row wrong on both sides each made it red") if ok else ("error", "the comparison does not see what it must see, its green says nothing"))); sys.exit(0 if ok else 1)
def rows(folder):
    d = {}
    for f in sorted(glob.glob(os.path.join(folder, "**", "proof-role-*.txt"), recursive=True)):
        g = re.search(r"proof-role-(\w+)\.txt$", f).group(1)
        for l in open(f, encoding="utf-8"):
            m = re.match(r" *[0-9.]+s ROW (.*?) \| (\{.*\})$", l.rstrip("\n"))
            if m: d[g, m.group(1)] = json.loads(m.group(2))
    return d
mac, win = rows(sys.argv[1]), rows(sys.argv[2]); bad = []
for g in GROUPS:
    for side, d in (("Mac", mac), ("Windows", win)):
        if not any(k[0] == g for k in d): bad.append("group %s: no row from %s" % (g, side))
for k in list(mac) + [k for k in win if k not in mac]:
    a, b = mac.get(k), win.get(k)
    if a == b: print("SAME     ", *k, "|", json.dumps(a, ensure_ascii=False)); continue
    bad.append("%s: %s" % k); print("DIFFERENT", *k)
    if a is None or b is None: print("    only on", "Windows" if a is None else "the Mac", json.dumps(b if a is None else a, ensure_ascii=False)); continue
    for f in sorted(set(a) | set(b)):
        if a.get(f) != b.get(f): print("    %s\n        Mac:     %s\n        Windows: %s" % (f, json.dumps(a.get(f), ensure_ascii=False), json.dumps(b.get(f), ensure_ascii=False)))
for side, d in (("Mac", mac), ("Windows", win)) if sys.argv[-1] != "same-only" else ():
    for k, w in WANT.items():
        off = ["no such row"] if k not in d else ["%s wanted %s, got %s" % (f, json.dumps(x, ensure_ascii=False), json.dumps(d[k].get(f), ensure_ascii=False)) for f, x in w.items() if not holds(f, x, d[k].get(f))]
        if off: bad.append("%s, not as wanted: %s: %s" % (side, *k)); print("NOT AS WANTED", side, *k, "|", "; ".join(off)[:900])
word = "%d rows, Windows ends as the Mac does, and every row as wanted" % len(mac) if not bad else "%d of %d not the same: %s" % (len(bad), len(set(mac) | set(win)), "; ".join(bad))
print("::%s title=roles, Windows against the Mac::%s" % ("error" if bad else "notice", word)); sys.exit(1 if bad else 0)
