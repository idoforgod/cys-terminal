# A9421 step 9, trial only (goes into no release): the new Rust rows are red on the old code BY NAME and green on the new one. Runs on GitHub's machine only; it changes the checked-out copy there.
#   P2, src/bin/cysd/usage.rs: the old line | the first draft of the mend (CEO A9559: the row of the share's root must be red on it) | the mend
#   P3, src-tauri: main.rs without the call (0.15.9) | a set_aside that says nothing | his file under the title of the filled ones (my first form) | the mend
import os, re, subprocess, sys, tempfile
for o in (sys.stdout, sys.stderr): o.reconfigure(encoding="utf-8", errors="replace")
def lay(f, text): open(f, "w", encoding="utf-8", newline="\n").write(text)
assert os.environ.get("GITHUB_ACTIONS") == "true", "only on GitHub's machine"
U, W, M = "src/bin/cysd/usage.rs", "src-tauri/src/init_pack_words.rs", "src-tauri/src/main.rs"; new = {f: open(f, encoding="utf-8").read() for f in (U, W, M)}
def cut(f, a, b, put):  # everything from the first text up to the end of the second one is replaced
    t = new[f]; assert t.count(a) == 1, (f, a); i = t.index(a); j = t.index(b, i) + len(b); return t[:i] + put + t[j:]
own = ("    let own = top_cwd().is_some_and(|c| {\n", "\n    });\n")
OLD2 = cut(U, *own, "    let own = top_cwd().is_some_and(|c| project == Some(cys::claude_project_component(&c).as_str()));\n")
DRAFT = cut(U, *own, "    let own = top_cwd().is_some_and(|c| {\n        let c = c.strip_suffix('\\\\').filter(|s| !s.starts_with('/') && !s.ends_with(':')).unwrap_or(&c);\n        project == Some(cys::claude_project_component(c).as_str())\n    });\n")
OLD3 = cut(M, "    let pack = cys::pack::pack_dir();\n    tell_update_done(app, said, init_pack_words::set_aside(", "current));\n", "    tell_update_done(app, said, None);\n")
TITLE = cut(M, "push_onboard_notice(app, init_pack_words::UPDATE_FAILED, aside", ");", "push_onboard_notice(app, \"rules-filled\", aside);")
SILENT = cut(W, "    (!files.is_empty()).then(|| format!(\"내용이 바뀌어", ", files.join(\"\\n\")))\n", "    let _ = files;\n    None\n")
ROW2, ROW3, PLACE = "a9421_a_windows_folder_with_a_backslash_at_its_end_is_the_same_folder", "a9421_a_replaced_file_of_the_user_is_told_once_with_the_place_of_his_copy", "a6682_the_sentences_and_the_places"
ROW4 = "a9421_the_replaced_file_is_a_notice_of_its_own_beside_the_filled_ones"
bad = []
def run(name, f, text, args, red):  # red = the tests that must fail; every other one must pass
    for g in new: lay(g, new[g])
    if text: lay(f, text)
    p = subprocess.run(["cargo", "test", *args, "--", "--test-threads=1"], env=dict(os.environ, CYS_PACK_DIR=tempfile.mkdtemp()), stdout=subprocess.PIPE, stderr=subprocess.STDOUT); o = p.stdout.decode("utf-8", "replace")
    got = {n.split("::")[-1]: r for n, r in re.findall(r"^test (\S+) \.\.\. (?:.*?)(ok|FAILED)$", o, re.M)}; failed = sorted(n for n, r in got.items() if r == "FAILED")
    ok = bool(got) and failed == sorted(red) and (p.returncode != 0) == bool(red); print("ROW" if ok else "WRONG", name, "| ran", len(got), "| red:", failed, "| wanted red:", red, "| rc", p.returncode, flush=True)
    for l in o.splitlines():
        if "asked" in l or "Claude's folder" in l or "not in its place" in l or "the user is told" in l or "side by side" in l or l.startswith("error"): print("     ", l[:260], flush=True)
    if not ok: bad.append(name); print(o[-3500:], flush=True)
D, A = ["--bin", "cysd"], ["-p", "cys-app", "--bins"]
part = sys.argv[1]
if part == "p2":
    run("P2 old line", U, OLD2, D + ["a9421_"], [ROW2]); run("P2 first draft", U, DRAFT, D + ["a9421_"], [ROW2]); run("P2 mend", None, None, D + ["a9421_"], [])  # the proofs of before (a5877_) run whole in mac-tests on the same commit
else:
    run("P3 without the call", M, OLD3, A + ["a6682_the_sentences"], [PLACE]); run("P3 silent", W, SILENT, A + ["a9421_"], [ROW3]); run("P3 title of the filled files", M, TITLE, A + ["a9421_"], [ROW4]); run("P3 mend", None, None, A + ["a9421_"], []); run("P3 mend, the words of before", None, None, A + ["a6682_"], [])
for g in new: lay(g, new[g])
print("::notice title=rust rows %s::%s" % (part, "WRONG: " + ", ".join(bad) if bad else "red on the old code by name, green on the mend")); sys.exit(1 if bad else 0)
