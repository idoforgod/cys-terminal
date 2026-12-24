"""Receipt-bound private staging and local/injected forward recovery.

The enrolled lease supplies already-fenced roots. Only homepage-switch
performs public moves. Operational callers supply an enrolled transport.
"""
from contextlib import ExitStack, contextmanager
import hashlib
import json
import os
import stat


ROOT_FLAGS = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW
READ_FLAGS = os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK
CREATE_FLAGS = os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW
BUFFER = 1024 * 1024


class ForwardRefusal(Exception):
    pass


def require(condition, code):
    if not condition:
        raise ForwardRefusal(code)


def canonical(value):
    return json.dumps(value, sort_keys=True, ensure_ascii=True, allow_nan=False,
                      separators=(", ", ": ")).encode("utf-8")


def digest(data):
    return hashlib.sha256(data).hexdigest()


def locator(root, path):
    return {"root": root, "path": path}


def build_contract(approval, receipt, switch, *, archive):
    """Derive the exact setup, publication and optional predecessor archive."""
    paths = receipt["private_paths"]
    operations = []
    public = []

    def add(phase, op, root, path, src=None, before=None, after=None):
        operations.append({"seq": len(operations) + 1, "phase": phase, "op": op,
                           "src": src, "dst": locator(root, path),
                           "before_sha256": before, "after_sha256": after})

    def setup(op, root, path, src=None, after=None):
        add("setup", op, root, path, src, after=after)

    run = paths["stage"].rsplit("/", 1)[0]
    for root, path in (
        ("workspace", "runs"), ("workspace", run), ("workspace", paths["stage"]),
        ("stage", "downloads"), ("stage", "pages"), ("workspace", paths["backup"]),
        ("backup", "downloads"),
    ):
        setup("mkdir", root, path)
    setup("journal_append", "workspace", paths["journal"])
    setup("install_receipt", "stage", "run-receipt.json")
    for name, wanted in sorted(receipt["assets"].items()):
        path = "downloads/" + name
        setup("receive", "stage", path, locator("package", path), wanted)
    for rel, flat in switch.PAGES_ORDER:
        skeleton = flat[:-5] + ".skeleton"
        for name, wanted in ((flat, receipt["pages"][rel]["want"]), (skeleton, approval["skeletons"][skeleton])):
            path = "pages/" + name
            setup("receive", "stage", path, locator("package", path), wanted)
    for name, wanted in sorted(receipt["inputs"].items()):
        setup("receive", "stage", name, locator("package", name), wanted)
    for name, wanted in sorted(receipt["tools"].items()):
        setup("receive", "stage", name, locator("package", "tools/" + name), wanted)
    for name, wanted in sorted(receipt["before_assets"].items()):
        path = "downloads/" + name
        setup("backup_copy", "backup", path, locator("docroot", path), wanted)
    for path in sorted(receipt["pages"]):
        setup("backup_copy", "backup", path, locator("docroot", path), receipt["pages"][path]["pre"])
    setup("write_plan", "stage", "plan.json")
    plan_row = operations[-1]
    setup_count = len(operations)
    for item in switch.forward_items("", {"new_ver": receipt["version"]}):
        path = item["dst"]
        if path in receipt["pages"]:
            before, after = (receipt["pages"][path][key] for key in ("pre", "want"))
        else:
            name = path.rsplit("/", 1)[-1]
            before, after = receipt["before_assets"].get(name), receipt["assets"][name]
        op = "link_unlink" if item["kind"] == "create" else "replace"
        add("forward", op, "docroot", path, locator("stage", item["src"]), before, after)
        public.append(operations[-1])
    if archive:
        add("move_old", "mkdir", "workspace", paths["old_assets"])
        public.append(operations[-1])
        for name in switch.versioned_names(receipt["previous"]):
            add("move_old", "link_unlink", "old_assets", name,
                locator("docroot", "downloads/" + name), after=receipt["before_assets"][name])
            public.append(operations[-1])
    plan = canonical({"ts": receipt["ts"], "operations": public})
    plan_row["after_sha256"] = digest(plan)
    return operations, setup_count, plan


def closed_contract(approval, receipt, switch):
    approved = receipt["operations"]
    archive = any(row["phase"] == "move_old" for row in approved)
    operations, setup_count, plan = build_contract(approval, receipt, switch, archive=archive)
    require(approved[:len(operations)] == operations
            and all(row["phase"] == "rollback" for row in approved[len(operations):]),
            "WRITE-CONTRACT")
    return operations, setup_count, plan


def inode(meta):
    return {"dev": meta.st_dev, "ino": meta.st_ino}


def private_directory(fd):
    meta = os.fstat(fd)
    require(stat.S_ISDIR(meta.st_mode) and meta.st_uid == os.geteuid()
            and meta.st_mode & 0o777 == 0o700, "PRIVATE-DIRECTORY")


def public_directory(fd):
    meta = os.fstat(fd)
    require(stat.S_ISDIR(meta.st_mode) and meta.st_uid == os.geteuid()
            and meta.st_mode & 0o022 == 0, "BOUND-PARENT")


def child_directory(parent, name):
    try:
        return os.open(name, ROOT_FLAGS, dir_fd=parent)
    except OSError:
        raise ForwardRefusal("BOUND-PARENT") from None


class HeldPaths:
    def __init__(self, roots, package, receipt, transport, stack, verify_lease, before_write=None):
        self.roots = {"docroot": roots.docroot, "workspace": roots.workspace,
                      "package": stack.enter_context(transport.open_directory(package, "PACKAGE-ROOT"))}
        self.package = package
        self.paths = receipt["private_paths"]
        self.transport = transport
        self.stack = stack
        self.verify_lease = verify_lease
        self.before_write = before_write if before_write is not None else lambda: None
        self.directories = dict(((role, ()), descriptor) for role, descriptor in self.roots.items())
        self.device = os.fstat(roots.docroot).st_dev
        require(os.fstat(roots.workspace).st_dev == self.device, "BOUND-DEVICE")

    def resolve(self, loc):
        role, path = loc["root"], loc["path"]
        if role not in self.roots:
            path = self.paths[role] + "/" + path
            role = "workspace"
        parts = tuple(path.split("/"))
        require(all(part and part not in (".", "..") and "\0" not in part for part in parts),
                "WRITE-CONTRACT")
        return role, parts

    def directory(self, role, parts):
        parent = self.roots[role]
        for i, part in enumerate(parts):
            key = (role, parts[:i + 1])
            if key not in self.directories:
                child = child_directory(parent, part)
                self.stack.callback(os.close, child)
                if role == "workspace":
                    private_directory(child)
                elif role == "docroot":
                    public_directory(child)
                if role != "package":
                    require(os.fstat(child).st_dev == self.device, "BOUND-DEVICE")
                self.directories[key] = child
            parent = self.directories[key]
        return parent

    def parent(self, loc):
        role, parts = self.resolve(loc)
        return self.directory(role, parts[:-1]), parts[-1]

    def verify(self):
        self.verify_lease()
        with self.transport.open_directory(self.package, "PACKAGE-ROOT") as named:
            require(inode(os.fstat(named)) == inode(os.fstat(self.roots["package"])), "PACKAGE-ROOT")
        for (role, parts), held in self.directories.items():
            if not parts:
                continue
            parent = self.directories[(role, parts[:-1])]
            named = child_directory(parent, parts[-1])
            try:
                require(inode(os.fstat(named)) == inode(os.fstat(held)), "BOUND-PARENT")
                if role == "workspace":
                    private_directory(named)
                elif role == "docroot":
                    public_directory(named)
            finally:
                os.close(named)

    def make_directory(self, loc, *, existing=False):
        role, parts = self.resolve(loc)
        require(role == "workspace", "WRITE-CONTRACT")
        parent = self.directory(role, parts[:-1])
        self.before_write()
        try:
            os.mkdir(parts[-1], 0o700, dir_fd=parent)
        except FileExistsError:
            require(existing, "PRIVATE-SETUP")
        directory = self.directory(role, parts)
        os.fsync(parent)
        return inode(os.fstat(directory))


@contextmanager
def open_regular(parent, name, code, *, missing=False):
    try:
        descriptor = os.open(name, READ_FLAGS, dir_fd=parent)
    except FileNotFoundError:
        if missing:
            yield None
            return
        raise ForwardRefusal(code) from None
    except OSError:
        raise ForwardRefusal(code) from None
    with os.fdopen(descriptor, "rb") as stream:
        meta = os.fstat(stream.fileno())
        require(stat.S_ISREG(meta.st_mode), code)
        yield stream


def content_stamp(stream, parent, name, code, *, copy=None):
    descriptor = stream.fileno()
    before = os.fstat(descriptor)
    identity = inode(before)
    checksum = hashlib.sha256()
    for block in iter(lambda: stream.read(BUFFER), b""):
        checksum.update(block)
        if copy is not None:
            copy.write(block)
    try:
        named = os.stat(name, dir_fd=parent, follow_symlinks=False)
    except OSError:
        raise ForwardRefusal(code) from None
    after = os.fstat(descriptor)
    require(inode(named) == identity and inode(after) == identity and stat.S_ISREG(named.st_mode)
            and (before.st_size, before.st_mtime_ns, before.st_ctime_ns)
            == (after.st_size, after.st_mtime_ns, after.st_ctime_ns), code)
    return {**identity, "sha256": checksum.hexdigest(), "mode": stat.S_IMODE(before.st_mode)}


def file_stamp(paths, loc, code):
    parent, name = paths.parent(loc)
    with open_regular(parent, name, code, missing=True) as stream:
        return None if stream is None else content_stamp(stream, parent, name, code)


def digest_of(stamp):
    return stamp["sha256"] if stamp is not None else None


def read_checked(paths, loc, expected, code):
    parent, name = paths.parent(loc)
    with open_regular(parent, name, code) as stream:
        before = os.fstat(stream.fileno())
        payload = stream.read()
        try:
            after = os.stat(name, dir_fd=parent, follow_symlinks=False)
        except OSError:
            raise ForwardRefusal(code) from None
        require(stat.S_ISREG(after.st_mode) and inode(before) == inode(after)
                and digest(payload) == expected, code)
        return payload


def read_private(paths, loc, code):
    parent, name = paths.parent(loc)
    with open_regular(parent, name, code) as stream:
        meta = os.fstat(stream.fileno())
        require(meta.st_uid == os.geteuid() and meta.st_mode & 0o077 == 0 and meta.st_nlink == 1, code)
        payload = stream.read()
        try:
            named = os.stat(name, dir_fd=parent, follow_symlinks=False)
        except OSError:
            raise ForwardRefusal(code) from None
        require(stat.S_ISREG(named.st_mode) and inode(meta) == inode(named)
                and named.st_nlink == 1 and named.st_mode & 0o077 == 0, code)
        return payload


def unique_object(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, "JOURNAL-CONTENT")
        result[key] = value
    return result


class Journal:
    def __init__(self, paths, stack, receipt, receipt_sha, public, mode, rollback_seq):
        self.paths = paths
        public_parents = {}
        for operation in public:
            role, parts = paths.resolve(operation["dst"])
            parent = parts[:-1]
            key = "/".join((role,) + parent)
            if key not in public_parents:
                public_parents[key] = inode(os.fstat(paths.directory(role, parent)))
        self.parent, self.name = paths.parent(locator("workspace", receipt["private_paths"]["journal"]))
        flags = os.O_RDWR | os.O_APPEND | os.O_NOFOLLOW | os.O_NONBLOCK
        if mode == "apply":
            flags |= os.O_CREAT | os.O_EXCL
            paths.before_write()
        try:
            fd = os.open(self.name, flags, 0o600, dir_fd=self.parent)
        except OSError:
            raise ForwardRefusal("JOURNAL-IDENTITY") from None
        self.stream = stack.enter_context(os.fdopen(fd, "a+b", buffering=0))
        self.identity = inode(os.fstat(self.stream.fileno()))
        self.header = {"kind": "header", "version": 1, "ts": receipt["ts"], "receipt_sha256": receipt_sha,
                       "journal": self.identity, "workspace": inode(os.fstat(paths.roots["workspace"])),
                       "docroot": inode(os.fstat(paths.roots["docroot"])),
                       "public_parents": public_parents}
        self.intents = {}
        self.completions = {}
        self.next_seq = 1
        self.rollback_seq = rollback_seq
        self.last_seq = len(receipt["operations"])
        self.rollback = None
        self.verify()
        if mode == "apply":
            self.append(self.header)
            os.fsync(self.parent)
        else:
            self.read()

    def verify(self):
        self.paths.verify()
        try:
            named = os.stat(self.name, dir_fd=self.parent, follow_symlinks=False)
            actual = os.fstat(self.stream.fileno())
        except OSError:
            raise ForwardRefusal("JOURNAL-IDENTITY") from None
        require(stat.S_ISREG(named.st_mode) and stat.S_ISREG(actual.st_mode)
                and inode(named) == inode(actual) == self.identity
                and actual.st_dev == self.paths.device and actual.st_uid == os.geteuid()
                and actual.st_nlink == 1 and actual.st_mode & 0o777 == 0o600, "JOURNAL-IDENTITY")

    def append(self, record):
        self.verify()
        line = canonical(record) + b"\n"
        self.paths.before_write()
        require(self.stream.write(line) == len(line), "JOURNAL-WRITE")
        os.fsync(self.stream.fileno())

    def read(self):
        self.stream.seek(0)
        first = self.read_line(self.stream.readline())
        require(first == self.header, "JOURNAL-IDENTITY")
        for line in self.stream:
            entry = self.read_line(line)
            require(isinstance(entry, dict) and type(entry.get("seq")) is int, "JOURNAL-CONTENT")
            seq = entry["seq"]
            require(seq <= self.last_seq, "JOURNAL-CONTENT")
            if entry.get("kind") == "rollback":
                require(self.rollback is None and seq == self.rollback_seq and self.next_seq <= seq
                        and entry.keys() == {"kind", "seq", "public"}
                        and isinstance(entry["public"], dict), "JOURNAL-CONTENT")
                self.rollback = entry["public"]
                self.next_seq = seq + 1
                continue
            require(seq == self.next_seq and (seq < self.rollback_seq or self.rollback is not None),
                    "JOURNAL-CONTENT")
            if entry.get("kind") == "intent":
                require(entry.keys() == {"kind", "seq", "source", "destination"}
                        and seq not in self.intents, "JOURNAL-CONTENT")
                self.intents[seq] = entry
            else:
                require(entry.get("kind") == "done" and entry.keys() == {"kind", "seq", "destination"}
                        and seq in self.intents, "JOURNAL-CONTENT")
                self.completions[seq] = entry
                self.next_seq += 1

    @staticmethod
    def read_line(line):
        try:
            entry = json.loads(line.decode("utf-8"), object_pairs_hook=unique_object)
            require(line == canonical(entry) + b"\n", "JOURNAL-CONTENT")
            return entry
        except (UnicodeError, ValueError, RecursionError):
            raise ForwardRefusal("JOURNAL-CONTENT") from None

    def intent(self, seq, source, destination):
        require(seq == self.next_seq and seq <= self.last_seq and seq not in self.intents,
                "JOURNAL-CONTENT")
        record = {"kind": "intent", "seq": seq, "source": source, "destination": destination}
        self.append(record)
        self.intents[seq] = record

    def done(self, seq, destination):
        require(seq == self.next_seq and seq in self.intents, "JOURNAL-CONTENT")
        record = {"kind": "done", "seq": seq, "destination": destination}
        self.append(record)
        self.completions[seq] = record
        self.next_seq += 1

    def begin_rollback(self, public):
        seq = self.rollback_seq
        require(self.rollback is None and self.next_seq <= seq <= self.last_seq, "JOURNAL-CONTENT")
        self.append({"kind": "rollback", "seq": seq, "public": public})
        self.rollback = public
        self.next_seq = seq + 1


class ForwardRun:
    def __init__(self, paths, receipt, raw, approval, switch, tool_payloads, interrupt):
        self.paths = paths
        self.receipt = receipt
        self.raw = raw
        self.receipt_sha = digest(raw)
        self.switch = switch
        self.operations, self.setup_count, plan = closed_contract(approval, receipt, switch)
        self.setup = self.operations[:self.setup_count]
        self.public = [row for row in self.operations if row["phase"] == "forward"]
        self.archive = [row for row in self.operations if row["phase"] == "move_old"]
        self.staged_receipt = locator("stage", "run-receipt.json")
        self.generated = {
            ("stage", "run-receipt.json"): raw, ("stage", "plan.json"): plan,
        }
        self.tool_payloads = {"tools/" + name: data for name, data in tool_payloads.items()}
        self.interrupt = interrupt if interrupt is not None else lambda event, seq: None
        self.staged_rows = {row["dst"]["path"]: row for row in self.setup if row["dst"]["root"] == "stage"}
        self.backup_rows = {row["src"]["path"]: row for row in self.setup if row["op"] == "backup_copy"}
        self.forward_sources = {row["src"]["path"] for row in self.public}

    def source_bytes(self, operation):
        destination = operation["dst"]
        key = (destination["root"], destination["path"])
        if key in self.generated:
            return self.generated[key]
        source = operation["src"]
        if source is not None and source["root"] == "package":
            return self.tool_payloads.get(source["path"])
        return None

    def source_stamp(self, operation, code):
        payload = self.source_bytes(operation)
        expected = self.receipt_sha if operation["op"] == "install_receipt" else operation["after_sha256"]
        if payload is not None:
            require(digest(payload) == expected, code)
            return None
        source = operation["src"]
        require(source is not None, "WRITE-CONTRACT")
        observed = file_stamp(self.paths, source, code)
        require(digest_of(observed) == expected, code)
        return observed

    def verify_inventory(self):
        downloads = self.paths.directory("docroot", ("downloads",))
        names = os.listdir(downloads)
        versions = (self.receipt["version"], self.receipt["previous"])
        known = set(self.receipt["assets"]) | set(self.receipt["before_assets"])
        require(not any(name not in known and any(name.startswith("cys_" + version + "_")
                                                 for version in versions) for name in names),
                "FORWARD-INVENTORY")

    def verify_manifest(self, role, table):
        name = self.switch.SUMS_NAME
        file = "downloads/" + name
        expected = table[name]
        blob = read_checked(self.paths, locator(role(file), file), expected, "SUMS-BINDING")
        try:
            text = blob.decode("utf-8")
        except UnicodeError:
            raise ForwardRefusal("SUMS-BINDING") from None
        require(not self.switch.sums_verdict(text, list(table), digest(blob), expected)
                and self.switch.sums_table(text) == {key: value for key, value in table.items() if key != name},
                "SUMS-BINDING")

    def verify_candidate(self, role):
        table = self.receipt["assets"]
        self.verify_manifest(role, table)

        def content(name):
            file = "downloads/" + name
            try:
                return read_checked(self.paths, locator(role(file), file), table[name], "RELEASE-BINDING").decode("utf-8")
            except UnicodeError:
                raise ForwardRefusal("RELEASE-BINDING") from None

        require(not self.switch.binding_read(content, self.receipt["version"], table["pack.tar.gz"]),
                "RELEASE-BINDING")

    def apply_preflight(self):
        self.paths.verify()
        self.verify_inventory()
        self.verify_candidate(lambda _file: "package")
        self.verify_manifest(lambda _file: "docroot", self.receipt["before_assets"])
        for operation in self.setup:
            if operation["op"] not in ("mkdir", "journal_append"):
                self.source_stamp(operation, "SETUP-INPUT")
        for operation in self.public:
            actual = file_stamp(self.paths, operation["dst"], "FORWARD-STATE")
            require(digest_of(actual) == operation["before_sha256"], "FORWARD-STATE")

    def bootstrap(self):
        # These two explicitly approved directories need to exist before the
        # journal can be opened inside the run. Both identities are recorded
        # as setup rows after the journal header is durable.
        self.paths.make_directory(self.setup[0]["dst"], existing=True)
        self.paths.make_directory(self.setup[1]["dst"])

    def copy_setup_file(self, operation, expected_source, *, mode=None):
        code = "PRIVATE-SETUP"
        dst = operation["dst"]
        destination, name = self.paths.parent(dst)
        payload = self.source_bytes(operation)
        if mode is None:
            public_stage = dst["root"] == "stage" and dst["path"] in self.forward_sources
            mode = 0o644 if public_stage else 0o600
        self.paths.before_write()
        try:
            descriptor = os.open(name, CREATE_FLAGS, mode, dir_fd=destination)
        except OSError:
            raise ForwardRefusal(code) from None
        with os.fdopen(descriptor, "wb") as output:
            os.fchmod(output.fileno(), mode)
            if payload is not None:
                output.write(payload)
            else:
                src, src_name = self.paths.parent(operation["src"])
                with open_regular(src, src_name, code) as stream:
                    copied = content_stamp(stream, src, src_name, code, copy=output)
                require(copied == expected_source, code)
            output.flush()
            os.fsync(output.fileno())
        os.fsync(destination)
        expected = self.receipt_sha if operation["op"] == "install_receipt" else operation["after_sha256"]
        stamp = file_stamp(self.paths, dst, code)
        require(digest_of(stamp) == expected, code)
        return stamp

    def private_setup(self, journal):
        for index, operation in enumerate(self.setup):
            op, seq, dst = (operation[key] for key in ("op", "seq", "dst"))
            if op == "mkdir":
                journal.intent(seq, None, None)
                if index < 2:
                    role, parts = self.paths.resolve(dst)
                    result = inode(os.fstat(self.paths.directory(role, parts)))
                else:
                    result = self.paths.make_directory(dst)
            elif op == "journal_append":
                journal.intent(seq, None, None)
                result = journal.identity
            else:
                wanted = self.source_stamp(operation, "SETUP-INPUT")
                journal.intent(seq, wanted, None)
                result = self.copy_setup_file(operation, wanted)
            journal.done(seq, result)
        self.verify_staged_receipt(journal)

    def verify_staged_receipt(self, journal=None):
        require(read_private(self.paths, self.staged_receipt, "STAGED-RECEIPT") == self.raw,
                "STAGED-RECEIPT")
        if journal is not None:
            row = self.staged_rows["run-receipt.json"]
            stamp = file_stamp(self.paths, self.staged_receipt, "STAGED-RECEIPT")
            require(stamp == journal.completions[row["seq"]]["destination"], "STAGED-RECEIPT")

    def verify_setup(self, journal):
        require(all(seq in journal.completions for seq in range(1, self.setup_count + 1)),
                "SETUP-INCOMPLETE")
        self.verify_staged_receipt(journal)
        for operation in self.setup:
            kind, seq, dst = (operation[key] for key in ("op", "seq", "dst"))
            recorded = journal.completions[seq]["destination"]
            if kind == "mkdir":
                role, parts = self.paths.resolve(dst)
                require(inode(os.fstat(self.paths.directory(role, parts))) == recorded, "PRIVATE-SETUP")
            elif kind == "journal_append":
                require(recorded == journal.identity, "JOURNAL-IDENTITY")
            elif dst["root"] != "stage" or dst["path"] not in self.forward_sources:
                require(file_stamp(self.paths, dst, "PRIVATE-SETUP") == recorded, "PRIVATE-SETUP")

    def forward_stamps(self, operation, journal):
        source, destination = operation["src"], operation["dst"]
        stage_row = self.staged_rows[source["path"]]
        staged = journal.completions[stage_row["seq"]]["destination"]
        require(digest_of(staged) == operation["after_sha256"] and staged["dev"] == self.paths.device,
                "FORWARD-STATE")
        before = None
        if operation["before_sha256"] is not None:
            backup_row = self.backup_rows[destination["path"]]
            before = journal.intents[backup_row["seq"]]["source"]
            require(digest_of(before) == operation["before_sha256"], "FORWARD-STATE")
        return staged, before

    def published_state(self, operation, journal):
        source, destination, seq = (operation[key] for key in ("src", "dst", "seq"))
        staged, before = self.forward_stamps(operation, journal)
        src = file_stamp(self.paths, source, "FORWARD-STATE")
        dst = file_stamp(self.paths, destination, "FORWARD-STATE")
        if seq in journal.completions:
            require(src is None and dst == staged == journal.completions[seq]["destination"], "FORWARD-STATE")
            return "done", staged, before
        if seq in journal.intents:
            intent = journal.intents[seq]
            require(intent["source"] == staged and intent["destination"] == before, "FORWARD-STATE")
            if dst == staged:
                if src is None:
                    return "moved", staged, before
                if src == staged and operation["op"] == "link_unlink":
                    return "linked", staged, before
        require(src == staged and dst == before, "FORWARD-STATE")
        return "ready", staged, before

    def archive_parent(self, journal):
        row = self.archive[0]
        loc, seq = row["dst"], row["seq"]
        intent = journal.intents.get(seq)
        if intent is not None:
            require(intent["source"] is None and intent["destination"] is None, "ARCHIVE-DIRECTORY")
        parent, name = self.paths.parent(loc)
        try:
            os.stat(name, dir_fd=parent, follow_symlinks=False)
        except FileNotFoundError:
            require(seq not in journal.completions, "ARCHIVE-DIRECTORY")
            return None
        require(intent is not None, "ARCHIVE-DIRECTORY")
        role, parts = self.paths.resolve(loc)
        descriptor = self.paths.directory(role, parts)
        done = journal.completions.get(seq)
        if done is None:
            require(not os.listdir(descriptor), "ARCHIVE-DIRECTORY")
        else:
            require(inode(os.fstat(descriptor)) == done["destination"], "ARCHIVE-DIRECTORY")
            require(set(os.listdir(descriptor)) <= {move["dst"]["path"] for move in self.archive[1:]},
                    "ARCHIVE-INVENTORY")
        return descriptor

    def archive_state(self, operation, journal, directory, snapshot=None):
        source, destination, seq = (operation[key] for key in ("src", "dst", "seq"))
        backup = self.backup_rows[source["path"]]
        original = journal.intents[backup["seq"]]["source"]
        require(digest_of(original) == operation["after_sha256"], "ARCHIVE-STATE")
        src = (file_stamp(self.paths, source, "ARCHIVE-STATE")
               if snapshot is None else snapshot[source["path"]])
        dst = None if directory is None else file_stamp(self.paths, destination, "ARCHIVE-STATE")
        intent = journal.intents.get(seq)
        if intent is not None:
            require(intent["source"] == original and intent["destination"] is None, "ARCHIVE-STATE")
            if seq in journal.completions:
                require(src is None and dst == original == journal.completions[seq]["destination"],
                        "ARCHIVE-STATE")
                return "done", original, None
            if dst == original:
                require(src is None or src == original, "ARCHIVE-STATE")
                return ("moved" if src is None else "linked"), original, None
        require(src == original and dst is None, "ARCHIVE-STATE")
        return "ready", original, None

    def inspect_archive(self, journal, snapshot=None):
        if not self.archive:
            return None, {}
        directory = self.archive_parent(journal)
        states = {}
        for row in self.archive[1:]:
            form, original, _ = self.archive_state(row, journal, directory, snapshot)
            states[row["src"]["path"]] = original if form in ("ready", "linked") else None
        return directory, states

    def execute_archive(self, journal):
        if not self.archive:
            return 0
        directory, _ = self.inspect_archive(journal)
        mkdir = self.archive[0]
        seq = mkdir["seq"]
        if seq not in journal.completions:
            if seq not in journal.intents:
                journal.intent(seq, None, None)
                self.interrupt("after-intent", seq)
            journal.verify()
            self.verify_staged_receipt(journal)
            observed = self.paths.make_directory(mkdir["dst"], existing=directory is not None)
            journal.done(seq, observed)
            directory = self.archive_parent(journal)

        return self.execute_moves(
            self.archive[1:], journal, lambda row, current: self.archive_state(row, current, directory)
        )

    def execute_forward(self, journal):
        require(journal.rollback is None, "FORWARD-CLOSED")
        self.paths.verify()
        self.verify_inventory()
        self.verify_setup(journal)
        # The forward prefix may already have moved these JSON/SUMS files.
        # Read only from the staged or public name attested by that prefix.
        def candidate_location(file):
            stamp = file_stamp(self.paths, locator("stage", file), "FORWARD-STATE")
            return "stage" if stamp is not None else "docroot"

        self.verify_candidate(candidate_location)
        self.verify_manifest(lambda _file: "backup", self.receipt["before_assets"])
        # Check all remaining members before a single additional public move.
        for operation in self.public:
            self.published_state(operation, journal)

        self.inspect_archive(journal)
        moved = self.execute_moves(self.public, journal, self.published_state)
        moved += self.execute_archive(journal)
        return {"ok": True, "moved": moved, "items": len(self.public) + max(0, len(self.archive) - 1)}

    def execute_moves(self, operations, journal, inspect_move):
        moved = 0
        for operation in operations:
            seq = operation["seq"]
            state, staged, before = inspect_move(operation, journal)
            if state == "done":
                continue
            if seq not in journal.intents:
                journal.intent(seq, staged, before)
                self.interrupt("after-intent", seq)
            journal.verify()
            self.verify_staged_receipt(journal)
            state, staged, _ = inspect_move(operation, journal)
            if state != "moved":
                src, src_name = self.paths.parent(operation["src"])
                dst, dst_name = self.paths.parent(operation["dst"])

                def after_link():
                    self.interrupt("after-link", seq)
                    journal.verify()
                    self.verify_staged_receipt(journal)
                    require(inspect_move(operation, journal)[0] == "linked", "FORWARD-STATE")

                self.paths.before_write()
                self.switch.bound_forward_move(src, src_name, dst, dst_name,
                                               operation["op"], state, after_link)
                self.interrupt("after-move", seq)
            require(inspect_move(operation, journal)[0] == "moved", "FORWARD-STATE")
            journal.done(seq, staged)
            moved += 1
        return moved


def execute(mode, roots, package, receipt, raw, approval, switch, transport,
            tool_payloads, verify_lease, interrupt=None, before_write=None):
    require(mode in ("apply", "resume"), "FORWARD-VERB")
    with ExitStack() as stack:
        paths = HeldPaths(roots, package, receipt, transport, stack, verify_lease, before_write)
        transaction = ForwardRun(paths, receipt, raw, approval, switch, tool_payloads, interrupt)
        if mode == "apply":
            transaction.apply_preflight()
            transaction.bootstrap()
        else:
            # A resume never installs or replaces its source of authority.
            transaction.verify_staged_receipt()
        journal = Journal(paths, stack, receipt, transaction.receipt_sha, transaction.public, mode,
                          len(transaction.operations) + 1)
        if mode == "apply":
            transaction.private_setup(journal)
        return transaction.execute_forward(journal)
