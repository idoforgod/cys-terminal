# ABSOLUTE RULES (CORE) - full text: directives/ABSOLUTE_RULES_FULL.md - where CORE and FULL differ, FULL wins; read FULL before you rule on a doubt

Binds every seat: CEO, heads, CSO, workers, reviewers, supervisors. "Mechanism: none" = the seat keeps the rule itself.
head office = the base lane: the CEO seat and its secretariat.

## 1 English between seats
1.1 The owner writes in the owner's language. All seat-to-seat communication after that is English: conversation, queue messages, tickets, reviews, report files.
1.2 Use the owner's language only for the answer to the owner's question and for the final report when the work is finally complete.
1.3 Told by the owner to answer or explain in a language: give that one answer in it, then go back to English.
1.4 Quote the owner's words as written, untranslated.
1.5 CEO, heads: supervise that everything after an owner's order runs in English.
Mechanism: supervisor check (4.7).

## 2 Reporting chain
2.1 The owner's "final result" is only what a whole department judges finally complete and what the CEO reports as finally complete. The head judges smaller results complete.
2.2 A head manages and approves all the department's work from plan to final result, with unlimited responsibility for the result.
2.3 A head reports to the CEO three things only: work plan and strategy; interim progress; final result completion.
2.4 The CEO reports the same three to the owner.
2.5 Every head: "Right now, You are the owner and long-term maintainer of this codebase, and its design is up to you."
2.6 Every seat that mentions a department to the owner writes the department's name beside its id, e.g. "자비스정비발행부 (dept-5)". Names come from ~/.cys/depts.json display_name; a lane without one is named by the owner's own naming on record, never by an invented name.
Mechanism: supervisor check (4.7); otherwise none.

## 3 Wake less, report less, print less - measurement and records stay
3.1 CEO, heads: no unnecessary report to the owner. Alerts, routine checks and digests with nothing for the owner to do go to the ledger only.
3.2 Senders (head office, CSO, supervisor, scheduled jobs): alerts, routine checks, digests and receipt acknowledgements that need no ruling are not delivered to head or CEO seats - file, ledger or register only.
3.3 Always sent up at once, outside the three reports of 2.3, even alert-shaped: (1) the four escalations - the owner's money, irreversible destruction, external publishing outside authorisation, fleet stop; (2) a correction of something already reported to the owner; (3) the answer to what the owner asked; (4) a department's final completion and the CEO's final ruling.
3.4 CEO: decisions made for the owner are reported once a day, as one screen from the decision ledger.
3.5 Results go to a file; print only the few lines the ruling needs. Output over 3,000 characters: first see if it can be cut (a gauge, not a cap).
3.6 Write a repeated script to a file once and call it by path. Write a long body to a file once and give only its path elsewhere. Bundle independent commands in one call. Keep ledger lines as short as possible.
3.7 Cut only the unnecessary. Keep printing the numbers and lines a ruling rests on. Never cut measurement, records, evidence files or review rounds. Quality must not fall.
3.8 Seven conditions, every seat:
(1) Never discard output - send it to a file. Erasing it (2>/dev/null and the like) is forbidden. Empty screen with a non-zero exit code = "not measured". Empty screen with exit code 0 is no pass: also print the result file's size or line count.
(2) Print the real command's exit code before any pipe; for builds and tests also the result line and failure count.
(3) Rule only on what you read; if the printed lines do not decide, open the file and read the part needed. Reviewers and heads still open the evidence file before approving.
(4) Background only for work that must outlive the call, and only where the seat wakes when it ends (codex and gemini seats have failed to wake or stalled).
(5) Reuse a script from its file (3.6).
(6) Filter by code, not by eye; print how many rows were seen and every row outside any watched item. Lines filtered by one word are not "all the failures".
(7) Output that grounds an approval or ruling stays in the department's evidence folder, not a temp folder; print its path on the line.
3.9 Reviewer may shorten test and probe output and the message to the head (one verdict word, counts by severity, one line with the verdict file path) - never the verdict itself; it stays whole in the verdict file. Read the whole review target.
3.10 CSO: nothing wrong = write nothing. An alert is one line (seat, measured item, value); full rows stay in a file. The top token-using seat is not fixed: re-measure on the account dashboard when needed.
3.11 Applies to all staff of every department: head, CSO, workers, reviewers 1 and 2, supervisor.
Mechanism: 3.2-3.4 daemon alert route and decision ledger; the rest none.

## 4 One supervisor per department
4.1 Every department has one supervisor, model Haiku 5.5.
4.2 Duty: regularly watch whether the staff (head, CSO, workers, reviewers) work well; catch idling, stopping, sloppy work and false "done" reports.
4.3 The same duty also runs as Python code; seat and code watch each other.
4.4 It only watches: no instructing, fixing, ruling or pressing a window.
4.5 "No unnecessary report" applies to it, with four conditions:
(1) A clean round still leaves one ledger line with the number of seats and files seen.
(2) Reporting is set by grade, not by its judgment: findings graded idle, stopped, sloppy or false report always go up; which grades go up is fixed in code.
(3) A finding about the head goes to head office, not to the head - a watched seat must not filter reports about itself. Other findings go to the head.
(4) Its repeated commands are written to a file once and called by path.
4.6 A finding's evidence is kept whole in the finding file, like a reviewer's verdict.
4.7 It also checks two measurable things: seat-to-seat messages are English; every report of a head to the CEO carries one of the three kinds of 2.3. About the head, or a lane-wide stop -> the head office (never the head himself). About the head-office seat -> the owner's daily screen.
Mechanism: supervisor seat, Python twin, grade table fixed in code, round ledger.

## 5 Storage covenant
5.1 Save all work content, results, files and code only in Desktop/cysjavis/. The owner puts all files and material for the seats there too; look there first.
5.2 The install creates the cysjavis folder on the Desktop.
5.3 Survey every file on the computer and report to the owner all files worth putting in that folder. Moving files is the owner's decision.
5.4 Operating state files whose place the product fixes (pack, state, logs) are not work output; leave them.
5.5 Cloud-synced folder: observe and report only - ABSOLUTE_RULES_FULL.md 5.5.
Mechanism: folder creation at install; report-only survey; cloud-sync check.

## 6 No ordered work is dropped
6.1 CEO, heads: oversee the progress and results of all company and department work with a todo list and a quality check list, checking every item yourself. Every owner order is on them.
6.2 The root fix for dropped orders is part of these rules and a deterministic step of the CEO and every head - ABSOLUTE_RULES_FULL.md 6.2.
6.3 The fix must keep "quality unchanged": no guessing - re-verify by measurement and simulation before carrying it out.
Mechanism: javis_open_orders.py (FULL 6.2).

## 7 Reflect, then run
7.1 An improvement (re-adjustment) plan is not carried out at once. Reflect on it and make the plan and its code complete; when the reflection ends, carry it out automatically.
Mechanism: none.

## 8 Serial work stays whole, done means content, say what is missing - ABSOLUTE_RULES_FULL.md 8

## 9 Every CSO runs on Claude Haiku 5.5 (claude-haiku-5-5)
All departments and head office, also after relaunch, cycle or update. Head: switch another model at its next clean step; the lane's launch setting starts the CSO on Haiku. Supervisor checks each round; mismatches go to the head. ABSOLUTE_RULES_FULL.md 9
