"""Receipt-bound rollback on an enrolled, exclusively held fixture lease."""
from contextlib import ExitStack
import os
import stat


STATE = "ROLLBACK-STATE"
DIRECTORY = "ROLLBACK-DIRECTORY"


def build_rollback(fwd, record, switch, start):
    private = record["private_paths"]
    rows = []

    def add(op, dst, src=None, before=None, after=None):
        rows.append({"seq": start + len(rows), "phase": "rollback", "op": op,
                     "src": src, "dst": dst, "before_sha256": before, "after_sha256": after})

    loc = fwd.locator
    add("journal_append", loc("workspace", private["journal"]))
    for root, children in (("rollback_stage", ("downloads", "pages")),
                           ("trash", ("rolled-back-new-assets",))):
        add("mkdir", loc("workspace", private[root]))
        for child in children:
            add("mkdir", loc(root, child))

    old = [("downloads/" + name, "downloads/" + name, record["before_assets"][name], None)
           for name in switch.versioned_names(record["previous"])]
    replace = [("downloads/" + name, "downloads/" + name,
                record["before_assets"][name], record["assets"][name])
               for name in switch.VERSIONLESS_ORDER]
    replace += [(rel, "pages/" + flat, record["pages"][rel]["pre"], record["pages"][rel]["want"])
                for rel, flat in switch.PAGES_ORDER]
    for name, staged, previous, _ in old + replace:
        add("stage_copy", loc("rollback_stage", staged), loc("backup", name), after=previous)
    for name, staged, previous, candidate in old + replace:
        add("link_unlink" if candidate is None else "replace", loc("docroot", name),
            loc("rollback_stage", staged), candidate, previous)
    for name in switch.versioned_names(record["version"]):
        add("link_unlink", loc("trash", "rolled-back-new-assets/" + name),
            loc("docroot", "downloads/" + name), after=record["assets"][name])
    return rows


def closed_rollback(fwd, record, switch, start):
    rows = build_rollback(fwd, record, switch, start)
    fwd.require(record["operations"][start - 1:] == rows, "ROLLBACK-CONTRACT")
    return rows[1:]


def key(loc):
    return loc["root"], loc["path"]


class RollbackRun:
    def __init__(self, module, transaction):
        self.module = module
        self.transaction = transaction
        self.paths = transaction.paths
        self.operations = closed_rollback(module, transaction.receipt, transaction.switch,
                                          len(transaction.operations) + 1)
        self.state = {key(row["dst"]): None for row in self.operations if row["op"] != "mkdir"}
        self.previous = {}

    def directory(self, role, parts):
        parent = self.paths.roots[role]
        for index, name in enumerate(parts, 1):
            try:
                current = os.stat(name, dir_fd=parent, follow_symlinks=False)
            except FileNotFoundError:
                return None
            except OSError:
                raise self.module.ForwardRefusal(DIRECTORY) from None
            self.module.require(stat.S_ISDIR(current.st_mode), DIRECTORY)
            parent = self.paths.directory(role, parts[:index])
            self.module.require(self.module.inode(os.fstat(parent)) == self.module.inode(current), DIRECTORY)
        return parent

    def observe(self, loc, *, directory=False):
        role, parts = self.paths.resolve(loc)
        if directory:
            descriptor = self.directory(role, parts)
            return None if descriptor is None else self.module.inode(os.fstat(descriptor))
        if self.directory(role, parts[:-1]) is None:
            return None
        return self.module.file_stamp(self.paths, loc, STATE)

    def initial_public(self, journal):
        fwd, run = self.module, self.transaction
        self.previous = {row["src"]["path"]: journal.intents[row["seq"]]["source"]
                         for row in run.backup_rows.values()}
        rollback = journal.rollback
        paths = {operation["dst"]["path"] for operation in run.public} | set(self.previous)
        if rollback is not None:
            fwd.require(rollback.keys() == paths, "JOURNAL-CONTENT")
        initial = {name: value for name, value in self.previous.items()
                   if name not in {operation["dst"]["path"] for operation in run.public}}
        _, archived = run.inspect_archive(journal, rollback)
        for name, previous in initial.items():
            if name in archived:
                initial[name] = archived[name]
            else:
                public = self.observe(fwd.locator("docroot", name)) if rollback is None else rollback[name]
                fwd.require(public == previous, STATE)
        for operation in run.public:
            name, seq = operation["dst"]["path"], operation["seq"]
            if rollback is None:
                state, staged, previous = run.published_state(operation, journal)
                initial[name] = previous if state == "ready" else staged
            else:
                staged, previous = run.forward_stamps(operation, journal)
                choices = (staged,) if seq in journal.completions else (
                    (previous, staged) if seq in journal.intents else (previous,))
                fwd.require(rollback[name] in choices, "JOURNAL-CONTENT")
                initial[name] = rollback[name]
        self.state.update({("docroot", name): value for name, value in initial.items()})
        return initial

    def operands(self, row, journal):
        src, dst = row["src"], row["dst"]
        if row["op"] == "mkdir":
            return None, None
        if row["op"] == "stage_copy":
            setup = self.transaction.backup_rows[src["path"]]
            return journal.completions[setup["seq"]]["destination"], None
        return self.state[key(src)], self.state[key(dst)]

    def copy_mode(self, row):
        return self.previous[row["src"]["path"]]["mode"] & 0o777

    def check_record(self, row, result):
        fwd = self.module
        if row["op"] == "mkdir":
            fwd.require(result is not None and self.observe(row["dst"], directory=True) == result,
                        DIRECTORY)
        elif row["op"] == "stage_copy":
            fwd.require(isinstance(result, dict) and result.get("dev") == self.paths.device
                        and fwd.digest_of(result) == row["after_sha256"]
                        and result.get("mode") == self.copy_mode(row), STATE)

    def is_noop(self, row, source, destination):
        if row["dst"]["root"] == "trash":
            return source is None
        # The original public inode was never replaced, so keep it in place.
        return destination is not None and destination == self.previous[row["dst"]["path"]]

    def move_form(self, row, source, destination, *, started):
        fwd = self.module
        src, dst = self.observe(row["src"]), self.observe(row["dst"])
        if self.is_noop(row, source, destination):
            fwd.require((src, dst) == (source, destination), STATE)
            return "noop"
        fwd.require(source is not None and fwd.digest_of(source) == row["after_sha256"], STATE)
        if (src, dst) == (source, destination):
            return "ready"
        if started and dst == source:
            if src is None:
                return "moved"
            if src == source and row["op"] == "link_unlink":
                return "linked"
        raise fwd.ForwardRefusal(STATE)

    def update(self, row, source, destination, result):
        if row["op"] == "mkdir":
            return
        if row["op"] == "stage_copy":
            self.state[key(row["dst"])] = result
        elif not self.is_noop(row, source, destination):
            self.state[key(row["src"])] = None
            self.state[key(row["dst"])] = result

    def preflight(self, journal):
        fwd, run = self.module, self.transaction
        journal.verify()
        run.verify_setup(journal)
        try:
            run.verify_inventory()
        except fwd.ForwardRefusal as error:
            if str(error) == "FORWARD-INVENTORY":
                raise fwd.ForwardRefusal("ROLLBACK-INVENTORY") from None
            raise
        initial = self.initial_public(journal)
        unfinished = None
        for row in self.operations:
            seq, op, dst = row["seq"], row["op"], row["dst"]
            intent, done = journal.intents.get(seq), journal.completions.get(seq)
            if intent is None:
                if op == "mkdir":
                    fwd.require(self.observe(dst, directory=True) is None, DIRECTORY)
                continue
            source, destination = self.operands(row, journal)
            fwd.require((intent["source"], intent["destination"]) == (source, destination),
                        "JOURNAL-CONTENT")
            if done is None:
                unfinished = row, source, destination
                continue
            result = done["destination"]
            if op in ("mkdir", "stage_copy"):
                self.check_record(row, result)
            else:
                expected = destination if self.is_noop(row, source, destination) else source
                fwd.require(expected == result, "JOURNAL-CONTENT")
            self.update(row, source, destination, result)

        observed = self.state.copy()
        if unfinished is not None:
            row, source, destination = unfinished
            op, dst = row["op"], row["dst"]
            if op == "mkdir":
                role, parts = self.paths.resolve(dst)
                directory = self.directory(role, parts)
                fwd.require(directory is None or not os.listdir(directory), DIRECTORY)
            elif op == "stage_copy":
                present = self.observe(dst)
                if present is not None:
                    self.check_record(row, present)
                    observed[key(dst)] = present
            else:
                form = self.move_form(row, source, destination, started=True)
                if form in ("moved", "linked"):
                    observed[key(dst)] = source
                if form == "moved":
                    observed[key(row["src"])] = None
        for (role, path), expected in observed.items():
            fwd.require(self.observe(fwd.locator(role, path)) == expected, STATE)
        return initial

    def finish_step(self, row, journal, source, destination):
        op, dst = row["op"], row["dst"]
        if op == "mkdir":
            return self.paths.make_directory(dst, existing=True)
        if op == "stage_copy":
            present = self.observe(dst)
            if present is not None:
                self.check_record(row, present)
                return present
            return self.transaction.copy_setup_file(row, source, mode=self.copy_mode(row))
        form = self.move_form(row, source, destination, started=True)
        if form == "noop":
            return destination
        if form != "moved":
            src, src_name = self.paths.parent(row["src"])
            dest, dest_name = self.paths.parent(dst)

            def after_link():
                self.transaction.interrupt("after-link", row["seq"])
                journal.verify()
                self.transaction.verify_staged_receipt(journal)
                self.module.require(self.move_form(row, source, destination, started=True) == "linked", STATE)

            self.paths.before_write()
            self.transaction.switch.bound_forward_move(src, src_name, dest, dest_name, op, form, after_link)
            self.transaction.interrupt("after-move", row["seq"])
        self.module.require(self.move_form(row, source, destination, started=True) == "moved", STATE)
        return source

    def execute(self, journal):
        initial = self.preflight(journal)
        if journal.rollback is None:
            journal.begin_rollback(initial)
        for row in self.operations:
            seq = row["seq"]
            if seq in journal.completions:
                continue
            source, destination = self.operands(row, journal)
            if seq not in journal.intents:
                journal.intent(seq, source, destination)
                self.transaction.interrupt("after-intent", seq)
            journal.verify()
            self.transaction.verify_staged_receipt(journal)
            result = self.finish_step(row, journal, source, destination)
            journal.done(seq, result)
            self.update(row, source, destination, result)
        return {"ok": True}


def execute(module, roots, package, receipt, raw, approval, switch, transport, verify_lease, interrupt,
            before_write=None):
    with ExitStack() as stack:
        paths = module.HeldPaths(roots, package, receipt, transport, stack, verify_lease, before_write)
        transaction = module.ForwardRun(paths, receipt, raw, approval, switch, {}, interrupt)
        run = RollbackRun(module, transaction)
        transaction.verify_staged_receipt()
        journal = module.Journal(paths, stack, receipt, transaction.receipt_sha,
                                 transaction.public, "rollback", len(transaction.operations) + 1)
        return run.execute(journal)
