//! CEO A5977 and A5978. The names are the ones of round/_evidence/A5977/RED-TEXTS-717.tsv.
use super::*;
use crate::refusing_checks as checks;

const HOME: &str = "/Users/x";

fn whats(text: &str) -> Vec<String> {
    outside(text, HOME).into_iter().map(|a| a.what).collect()
}
/// A scratch folder with one script in it; also the pack and the home of the test.
fn scratch(name: &str, script: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("cys-script-{name}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let d = std::fs::canonicalize(d).unwrap();
    std::fs::write(d.join("x.sh"), script).unwrap();
    d
}
fn ask_of(d: &Path, command: &str, yes: &[String]) -> Result<(), String> {
    judge(d, d, d, "worker", command, |w| yes.iter().any(|y| y == w))
}
fn counted(d: &Path, outcome: &str) -> Vec<String> {
    checks::read(d).0.into_iter().filter(|r| r.check == SCRIPT_OUTSIDE && r.outcome == outcome).map(|r| r.name).collect()
}

#[test]
fn a5977_what_a_script_sends_outside_is_found_by_its_command_words() {
    for (text, want) in [
        ("cd /tmp\ngit push origin main\n", "git push"),
        ("R=origin\nif true; then git -C /a/b push \"$R\"; fi", "git push"),
        ("git remote set-url origin https://example.org/x", "git remote set-url"),
        ("gh release create v1 -R a/b", "gh release create"),
        ("gh -R a/b pr merge 3", "gh pr merge"),
        ("H=web@host.example\nscp a.html \"$H:/var/www/\"", "scp"),
        ("sftp host.example < list", "sftp"),
        ("rsync -a dist/ web:/srv/", "rsync"),
        ("npm publish", "npm publish"),
        ("curl -sS -XPOST https://example.org/api", "curl (upload)"),
        ("curl --data @f https://example.org", "curl (upload)"),
        ("OUT=$(ssh web.example 'rm -rf old')", "ssh web.example"),
        ("echo \"size: $(ssh web.example du -s .)\"", "ssh web.example"),
        ("timeout -k 5 60 nice -n 10 git push", "git push"),
        ("rm -rf ~/dev/project", "rm -r (공용 저장소 또는 프로젝트 폴더 전체)"),
        ("uv cache clean --force", "uv cache --force"),
    ] {
        assert_eq!(whats(text), [want], "A5977-1 {text}");
    }
}

#[test]
fn a5977_data_quotes_comments_and_reading_are_no_sending() {
    for text in [
        "echo 'git push'",
        "grep -n 'ssh host | sh' notes.txt",
        "grep -E \"a|git push\" log",
        "# git push\ntrue",
        "cat <<'EOF'\ngit push\nscp a b:c\nEOF\ntrue",
        "case \"$1\" in push) echo git;; esac",
        "git status; git log --oneline; git remote -v",
        "git push --dry-run",
        "curl -G --data-urlencode q=x https://example.org",
        "curl -d '{}' http://127.0.0.1:8080/x",
        "curl -sSfL https://example.org -o page.html",
        "rsync -a a/ b/",
        "scp a.txt /tmp/b.txt",
        "rm -rf /tmp/x ~/dev/project/target",
        "n=$(( 1 + 2 )); echo ok 2>&1 > out.txt",
        "ssh -V; ssh -G web.example; ssh -O check web.example",
    ] {
        assert_eq!(whats(text), Vec::<String>::new(), "A5977-2 {text}");
    }
}

#[test]
fn a5977_a_case_pattern_and_a_waiting_time_are_no_sending() {
    for text in ["case \"$1\" in\n  sftp) echo a;;\n  x|scp) echo b;;\nesac", "wget -T 10 https://example.org/a", "curl -sSH 'Accept: x' https://example.org/a", "curl -d'{}' http://localhost:8080/x", "cat <<EOF\n$(echo \"a; git push x\")\nEOF"] {
        assert_eq!(whats(text), Vec::<String>::new(), "A5977-23 {text}");
    }
}

#[test]
fn a5977_the_everyday_forms_of_an_upload_are_found() {
    for text in [
        "curl -d'{}' https://example.org/a", "curl -Ffile=@a.txt https://example.org/a", "curl -Ta.txt https://example.org/a", "curl -sSd a https://example.org/a", "curl --upload-file=a.txt https://example.org/a",
        "curl --json={} https://example.org/a", "curl -d a -H 'Host: localhost' https://example.org/a", "curl -d a https://localhost@example.org/a", "wget --post-file=a https://example.org/a",
    ] {
        assert_eq!(whats(text).len(), 1, "A5977-24 {text}");
    }
}

#[test]
fn a5977_after_a_case_and_a_heredoc_the_reading_goes_on() {
    for text in [
        "cat <<EOF\n$(git push)\nEOF", "case $1 in\n  a) git push;;\nesac", "case $1 in\n  a) :;;\nesac\ngit push", "(case $1 in a) :;; esac; git push)", "if true; then case $1 in a|b) :;; esac; fi; git push",
        "cat <<EOF\r\nx\r\nEOF\r\ngit push\r\n", "cat <<EOF\r\nx\r\nEOF\ngit push\n", "echo case a in; git push",
        "cat <<EOF\nsay \\\" it's $(git push)\nEOF",
    ] {
        assert_eq!(whats(text), ["git push"], "A5977-25 {text}");
    }
}

#[test]
fn a5978_ssh_passes_only_with_one_reading_command_of_the_exact_list() {
    for remote in ["ls -la /srv", "cat /srv/index.html", "sha256sum /srv/a /srv/b", "curl -sI https://example.org/x", "'ls /srv'"] {
        assert_eq!(whats(&format!("ssh -o BatchMode=yes -p 22 web@h.example {remote}")), Vec::<String>::new(), "A5978-3 {remote}");
    }
    for remote in [
        "'ls; rm x'", "'cat a | sh'", "'cat a > b'", "'ls && true'", "'cat $(id)'", "'cat `id`'", "touch x", "bash -s", "sudo ls", "env ls", "'ls\nrm x'", "curl -o x https://example.org",
        "curl -d a https://example.org", "curl ftp.example.org", "lsof", "/bin/ls",
    ] {
        assert_eq!(whats(&format!("ssh web@h.example {remote}")), ["ssh web@h.example"], "A5978-4 {remote}");
    }
    // what is fed in is a command for the other side; an option may run something by itself
    for text in ["echo id | ssh h.example", "ssh h.example <<EOF\nid\nEOF", "ssh h.example < job.txt", "ssh -o ProxyCommand=./x h.example ls", "ssh -F other h.example ls", "ssh h.example -p 22 touch x"] {
        assert_eq!(whats(text), ["ssh h.example"], "A5978-5 {text}");
    }
}

/// CEO A6010: the forms of seven days of real calls that only read on the server.
#[test]
fn a6010_a_chain_of_reading_links_passes() {
    for remote in [
        "'ls -la ~/domains/; ls -la ~/domains/a 2>&1 | head -30'",
        "'cd ~/site && pwd -P && find . -type f -exec sha256sum {} + | sort -k2; ls -d ~/stage* ~/old*'",
        "'cd ~/site && find . -type f ! -name .htaccess -exec sha256sum {} + | sort -k2; '",
        "'cd ~/site; diff -r ~/copy . ; echo \"diff rc=$?\"; find . -type f | wc -l; ls -d ~/site/*'",
        "'ls -la --time-style=full-iso a.php; grep -oiE \"<title>[^<]*\" a.php | head -2; grep -c \"<?php\" a.php'",
        "'cd ~/site; sha256sum a; find . -type f -exec sha256sum {} + | sort -k2 > /dev/stderr'",
        "'pwd; echo $HOME; find ~ -maxdepth 3 -name \"old*\" 2>/dev/null || echo none'",
        "'curl -sf https://example.org/a | sha256sum'",
    ] {
        assert_eq!(whats(&format!("ssh web@h.example {remote}")), Vec::<String>::new(), "A6010-1 {remote}");
    }
}

#[test]
fn a6010_one_link_that_may_do_more_than_read_is_asked() {
    for remote in [
        // the six of the CEO's order; `ssh -o` stands in the next test
        "'ls\ntouch x'", "'ls; $X a'", "\"ls; $X a\"", "\"ls $X\"", "'ls; bash -c ls'", "'ls && sudo ls'", "'ls; ssh other.example ls'",
        // written or run by a reading program
        "'ls > a'", "'ls >> a'", "'ls 2> a'", "'ls &> a'", "'cat < a'", "'find . -delete'", "'find . -exec rm {} +'", "'find . -execdir sha256sum {} +'", "'find . -fprint a'", "'find . -ok sha256sum {} +'",
        "'sort -o a b'", "'sort -no a b'", "'sort --output=a b'", "'sort --compress-program=x b'", "'sort {-o,a} b'", "'grep --filter=x a b'", "'diff -l a b'",
        // curl that is no plain GET
        "'ls; curl -d a https://example.org'", "'ls; curl -F a=b https://example.org'", "'ls; curl -T a https://example.org'", "'ls; curl -X POST https://example.org'", "'ls; curl -so a https://example.org'",
        // the shell around the links
        "'ls & touch x'", "'ls; `id`'", "'echo \"$(id)\"'", "'echo \"`id`\"'", "'ls; (touch x)'", "'A=b ls'", "'ls; . ./a'", "'ls | xargs rm'", "'ls | tee a'", "'ls | sh'", "'ls; l\\s'", "'ls;; rm a'", "'echo \"a'",
    ] {
        assert_eq!(whats(&format!("ssh web@h.example {remote}")), ["ssh web@h.example"], "A6010-2 {remote}");
    }
}

#[test]
fn a6010_an_ssh_option_that_runs_something_is_asked_with_and_without_a_command() {
    for option in ["ProxyCommand=./x", "'ProxyCommand ./x'", "LocalCommand=./x", "PermitLocalCommand=yes", "KnownHostsCommand=./x"] {
        assert_eq!(whats(&format!("ssh -o {option} h.example 'ls; pwd'")), ["ssh h.example"], "A6010-3 {option}");
        assert_eq!(whats(&format!("ssh -o {option} h.example")), ["ssh h.example"], "A6010-4 {option}");
    }
    assert_eq!(whats("ssh -o BatchMode=yes h.example"), Vec::<String>::new(), "A6010-5");
}

#[test]
fn a5977_a_script_with_an_outside_word_waits_for_a_yes_bound_to_its_bytes() {
    let d = scratch("sum", "#!/bin/sh\nset -e\ngit push origin main\n");
    let say = ask_of(&d, "sh x.sh", &[]).expect_err("A5977-6 the script ran without a question");
    let words = script_words(&d.join("x.sh"), &std::fs::read(d.join("x.sh")).unwrap());
    assert!(say.contains("3번째 줄 git push") && say.contains(&format!("cys approval sign --prefix '{words}' --ttl 1800")) && say.contains("스크립트를 고치면 다시 받습니다"), "A5977-6 {say}");
    let file = d.join("x.sh").display().to_string();
    assert_eq!(counted(&d, "refused"), [file.clone()], "A5977-6");
    // every way to start it is the same script
    for command in ["bash ./x.sh a b", "zsh -x x.sh", "cd / && sh \"$D\"/x.sh", ". ./x.sh", "./x.sh", "nohup sh x.sh > out.txt 2>&1 &", "true; (sh x.sh)"] {
        let command = format!("D='{}'; {command}", d.display());
        assert!(ask_of(&d, &command, &[]).is_err(), "A5977-7 {command}");
    }
    assert!(ask_of(&d, "sh x.sh", std::slice::from_ref(&words)).is_ok(), "A5977-8");
    assert_eq!(counted(&d, "allowed"), [file], "A5977-8");
    std::fs::write(d.join("x.sh"), "git push origin other\n").unwrap();
    assert!(ask_of(&d, "sh x.sh", &[words, "sh x.sh".to_string()]).is_err(), "A5977-9 a script changed after its yes ran");
}

#[test]
fn a5978_one_yes_for_a_host_covers_the_job_typed_and_in_scripts() {
    let d = scratch("host", "ssh web@h.example 'cd /srv; mkdir new'\nssh web@h.example touch new/x\n");
    let yes = ["ssh web@h.example".to_string()];
    let typed = "ssh web@h.example 'touch a; touch b'";
    let say = ask_of(&d, typed, &[]).expect_err("A5978-10 ssh with a remote command ran without a question");
    assert!(say.contains("--prefix 'ssh web@h.example'"), "A5978-10 {say}");
    for command in [typed, "sh x.sh"] {
        assert!(ask_of(&d, command, &yes).is_ok(), "A5978-11 {command}");
        assert!(ask_of(&d, command, &["ssh web@other.example".to_string()]).is_err(), "A5978-12 {command}");
    }
    // an address the text does not hold: the yes names the variables, and the shell must not fill them in on the way
    let hidden = "ssh $WHO@$WHERE touch x";
    let say = ask_of(&d, hidden, &yes).expect_err("A5978-20");
    assert!(say.contains("--prefix 'ssh $WHO@$WHERE'"), "A5978-20 {say}");
    assert!(ask_of(&d, hidden, &["ssh $WHO@$WHERE".to_string()]).is_ok(), "A5978-20");
    std::fs::write(d.join("x.sh"), "ssh web@h.example touch x\ngit push\n").unwrap();
    assert!(ask_of(&d, "sh x.sh", &yes).is_err(), "A5978-13 the yes for a host opened a push");
}

/// CEO A6026, one closed list: what publishes or sends and was asked only inside a script. `git push`, `gh release`, scp, rsync and an upload
/// typed as they are stay with the words of guard.sh.
#[test]
fn a6026_a_publishing_word_is_asked_typed_and_in_a_script() {
    let d = scratch("typed", "true\n");
    for (typed, yes) in [
        ("sftp web@h.example", "ssh web@h.example"), ("echo put x | sftp -q -P 22 -b - web@h.example", "ssh web@h.example"), ("sftp -oBatchMode=yes web@h.example", "ssh web@h.example"),
        ("sftp -i/tmp/key.pub web@h.example", "ssh web@h.example"), ("npm publish", "npm publish"), ("pnpm publish --access public", "pnpm publish"),
        ("yarn publish", "yarn publish"), ("yarn npm publish", "yarn publish"), ("cargo publish -p x", "cargo publish"), ("cargo +nightly publish", "cargo publish"), ("twine upload dist/*", "twine upload"),
        ("pnpm --filter app publish", "pnpm publish"), ("cargo publish --manifest-path a/Cargo.toml", "cargo publish"), ("python3 -m twine upload dist/a", "twine upload"),
        ("gh gist create a.txt", "gh gist create"), ("gh repo create x --public", "gh repo create"),
    ] {
        let say = ask_of(&d, typed, &[]).expect_err(&format!("A6026-1 {typed} ran without a question"));
        assert!(say.contains(&format!("--prefix '{yes}'")), "A6026-2 {typed}: {say}");
        assert!(ask_of(&d, typed, &[yes.to_string()]).is_ok(), "A6026-3 {typed}");
        std::fs::write(d.join("x.sh"), format!("{typed}\n")).unwrap();
        assert!(ask_of(&d, "sh x.sh", &[]).is_err(), "A6026-4 {typed}");
    }
}

#[test]
fn a6026_a_dry_run_and_the_reading_verbs_pass() {
    let d = scratch("dry", "true\n");
    for typed in [
        "npm publish --dry-run", "pnpm publish --dry-run", "cargo publish --dry-run", "cargo publish -n", "npm run build", "yarn install", "twine check dist/a", "gh gist list", "gh repo view", "echo npm publish",
        "git commit -m 'npm publish'", "man sftp", "which sftp",
    ] {
        assert!(ask_of(&d, typed, &[]).is_ok(), "A6026-5 {typed}");
        std::fs::write(d.join("x.sh"), format!("{typed}\n")).unwrap();
        assert!(ask_of(&d, "sh x.sh", &[]).is_ok(), "A6026-6 {typed}");
    }
}

/// 710's case (A5222/apply/guard-case): a move typed as a command was refused, the same move inside a script passed.
#[test]
fn a5977_a_move_of_a_whole_project_inside_a_script_is_asked_and_a_move_of_its_own_files_is_not() {
    let d = scratch("move", "mv ~/dev/project /tmp/away\n");
    assert!(ask_of(&d, "sh x.sh", &[]).is_err(), "A5977-14 a whole project was moved away");
    std::fs::write(d.join("x.sh"), "mv out.tmp out.txt\nrm -f old\n").unwrap();
    assert!(ask_of(&d, "sh x.sh", &[]).is_ok(), "A5977-15");
}

/// The user's work lies in ~/Desktop/cysjavis, one folder for one piece of work; ~/dev is the habit of those who write programs.
#[test]
fn a5977_a_whole_piece_of_work_of_the_user_is_asked_and_one_file_of_it_is_not() {
    let home = scratch("work", "true\n");
    std::fs::create_dir_all(home.join("Desktop/cysjavis/shop")).unwrap();
    std::fs::write(home.join("Desktop/cysjavis/note.txt"), "x").unwrap();
    let h = home.to_str().unwrap();
    for text in ["mv ~/Desktop/cysjavis/shop /tmp/away\n", "rm -rf \"$HOME/Desktop/cysjavis/shop/\"\n", "rm -rf ~/Desktop/cysjavis\n", "rm -rf ~/Desktop/CYSjavis\n"] {
        assert_eq!(outside(text, h).len(), 1, "A5977-21 not asked: {text}");
    }
    for text in ["mv ~/Desktop/cysjavis/note.txt /tmp/away\n", "rm -rf ~/Desktop/cysjavis/shop/build\n", "ls ~/Desktop/cysjavis\n"] {
        assert!(outside(text, h).is_empty(), "A5977-22 asked: {text}");
    }
}

#[test]
fn a5977_what_cannot_be_read_runs_and_is_counted_by_name() {
    let d = scratch("unread", "true\n");
    std::fs::write(d.join("big.sh"), "true\n".repeat(60_000)).unwrap();
    for (command, name) in [("sh \"$SOMEWHERE/x.sh\"", "$SOMEWHERE/x.sh"), ("sh big.sh", "big.sh"), ("sh gone.sh", "gone.sh")] {
        assert!(ask_of(&d, command, &[]).is_ok(), "A5977-16 {command}");
        assert!(counted(&d, "unread").iter().any(|n| n == name), "A5977-16 {name} is not on record");
    }
    for command in ["sh -n x.sh", "sh x.sh", "ls x.sh", "cat x.sh | wc -l"] {
        assert!(ask_of(&d, command, &[]).is_ok(), "A5977-17 {command}");
    }
    assert_eq!((counted(&d, "unread").len(), counted(&d, "refused").len()), (3, 0), "A5977-17");
}

#[test]
fn a5977_the_text_behind_sh_c_is_a_script_too() {
    let d = scratch("words", "true\n");
    let say = ask_of(&d, "bash -lc 'cd /x && git push'", &[]).expect_err("A5977-18 the words behind -c were not read");
    assert!(say.contains("git push") && say.contains("script -c sha256 "), "A5977-18 {say}");
    assert!(ask_of(&d, "bash -lc 'git status'", &[]).is_ok(), "A5977-19");
}
