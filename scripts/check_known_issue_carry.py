#!/usr/bin/env python3
"""Verify a locally approved issue inventory or a staged release subject."""
import argparse
from collections import defaultdict
from contextlib import ExitStack
import ctypes
from ctypes.util import find_library
from functools import partial
from hashlib import sha256
from html import unescape
from html.parser import HTMLParser
import importlib.util
from io import BytesIO
import json
import os
from pathlib import Path, PurePosixPath
import re
import stat
import unicodedata
from zipfile import BadZipFile, ZipFile

MARKER = "known-issues-guidance-v1"
ID = re.compile(r"[a-z0-9]+(?:-[a-z0-9]+)*")
VERSION = re.compile(r"\d+\.\d+\.\d+")
GIT_ID = re.compile(r"[a-f0-9]{40}")
DIGEST = re.compile(r"[a-f0-9]{64}")
LOCALES = ("ko", "en")
CONTEXTS = {"select", "option", "optgroup", "script", "style", "template", "noscript"}
BLOCKS = {"br", "li", "ol", "p", "ul", "div"}
NOTE_BLOCKS = {"main", "hr", "h1", "h2", "h3", "li", "p", "ul"}
EVIDENCE_FLAGS = ("O_DIRECTORY", "O_NOFOLLOW", "O_NONBLOCK")
DIR_FD = os.open in os.supports_dir_fd
EVIDENCE_LIMIT = 16 * 1024 * 1024
STAGED_PAGE = "downloads/index.html"
TEXT_LIMIT = 1024 * 1024
VIEWPORTS = (1024, 400)


# MEASURED: exact saved 0.15.5 shape. Bind hrefs to the reviewed release
# to the exact expected version and paths.
MEASURED_SHAPES = {
    "page": {
        "a": {"href": None}, "body": {}, "code": {}, "em": {}, "h1": {}, "h2": {},
        "head": {}, "html": {"lang": ("ko",)}, "li": {}, "main": {},
        "meta": {"charset": ("utf-8",)}, "p": {}, "pre": {},
        "section": {"data-cys-release-marker": (
            MARKER, "macos-install-guidance-v1", "windows-defender-guidance-v2",
        )},
        "strong": {}, "title": {}, "ul": {},
    },
    "notes": {tag: {} for tag in ("body", "code", "h1", "h2", "h3", "head", "hr",
                                 "html", "li", "main", "p", "strong", "ul")},
}
# DESIGNED: Slice 1 identities, only below the known-issues section.
DESIGNED_ISSUE_SHAPES = {
    "p": {"data-cys-issue-id": ID},
    "li": {"data-cys-issue-id": ID},
    "div": {"lang": LOCALES},
}
# Generated from the frozen A3774 nesting census (SHA-256 f01400e0765401f8ef1ff8e0de0c2886e0797e143260a7ba12f0db25a20685bc).
MEASURED_NESTING = {'notes': {'body': ('main',),
           'html': ('body', 'head'),
           'li': ('code',),
           'main': ('h1', 'h2', 'h3', 'hr', 'p', 'ul'),
           'p': ('code', 'strong'),
           'ul': ('li',)},
 'page': {'body': ('main',),
          'head': ('meta', 'title'),
          'html': ('body', 'head'),
          'li': ('a', 'code'),
          'main': ('h1', 'p', 'section', 'ul'),
          'p': ('a', 'code', 'em', 'strong'),
          'pre': ('code',),
          'section': ('h2', 'p', 'pre', 'ul'),
          'strong': ('code',),
          'ul': ('li',)}}
WARNING_CLUSTER = "\u26a0\ufe0f"
VOID_SHAPE_ELEMENTS = {"hr", "meta"}
SAC_COMMENT = " cys-win-sac: unsigned "
ENTITY = re.compile(r"&(?:#[xX][0-9a-fA-F]+|#[0-9]+|[A-Za-z][A-Za-z0-9]+);?")


def release_hrefs(release):
    version = release["version"]
    if not matches(VERSION, version):
        raise ValueError("invalid shape release version")
    suffixes = ("_aarch64.dmg", "_x64.dmg", "_x64-setup.exe", "_x64-setup.zip")
    return {f"/downloads/cys_{version}{suffix}" for suffix in suffixes} | {
        "/downloads/SHA256SUMS.txt",
        f"https://github.com/idoforgod/cys-terminal/releases/tag/v{version}",
    }


def printable_shape_text(text):
    # Remove only a literal, contiguous A3757 cluster. Decoded text is checked
    # independently, and its entity spellings are refused in the raw input.
    for char in text.replace(WARNING_CLUSTER, ""):
        cp = ord(char)
        default_ignorable = (
            cp in {0x034F, 0x115F, 0x1160, 0x17B4, 0x17B5, 0x180F, 0x3164, 0xFFA0}
            or 0x180B <= cp <= 0x180D or 0xFE00 <= cp <= 0xFE0F
            or 0xE0100 <= cp <= 0xE01EF
        )
        if char != "\n" and (default_ignorable or not char.isprintable()):
            raise ValueError(f"HTML shape contains refused character U+{cp:04X}")


class ShapeTokens(HTMLParser):
    """Record explicit nesting to detect HTML5 recovery, including optional ends."""
    def __init__(self):
        super().__init__(convert_charrefs=False)
        self.stack = []
        self.starts = []
        self.doctypes = 0
        self.comments = 0

    def handle_decl(self, decl):
        if self.doctypes or self.starts or decl.lower() != "doctype html":
            raise ValueError("HTML shape requires one leading HTML doctype")
        self.doctypes += 1

    def handle_comment(self, data):
        if self.comments or data != SAC_COMMENT:
            raise ValueError("HTML shape has an unapproved comment")
        self.comments += 1

    def handle_pi(self, data):
        raise ValueError("HTML shape has a processing instruction")

    def unknown_decl(self, data):
        raise ValueError("HTML shape has an unknown declaration")

    def handle_starttag(self, tag, attrs):
        self.starts.append((tag, len(self.stack), dict(attrs)))
        if tag not in VOID_SHAPE_ELEMENTS:
            self.stack.append(tag)

    def handle_startendtag(self, tag, attrs):
        if tag not in VOID_SHAPE_ELEMENTS:
            raise ValueError(f"HTML shape self-closes non-void {tag}")
        self.handle_starttag(tag, attrs)

    def handle_endtag(self, tag):
        if not self.stack or self.stack.pop() != tag:
            raise ValueError(f"HTML shape has unmatched closing tag {tag}")


def check_warning_spelling(src):
    """Check the submitted or rendered input before entity interpretation."""
    for char in src.replace(WARNING_CLUSTER, ""):
        cp = ord(char)
        if 0xFE00 <= cp <= 0xFE0F or 0xE0100 <= cp <= 0xE01EF:
            raise ValueError(f"Warning spelling contains refused selector U+{cp:04X}")
    for entity in ENTITY.finditer(src):
        decoded = unescape(entity.group())
        if any(char in decoded for char in WARNING_CLUSTER):
            raise ValueError("HTML shape requires literal warning glyph spelling")


def designed_edge(parent, child, in_issues):
    """A3757/A3774 designed containers under the known-issues section."""
    if not in_issues:
        return False
    if parent.tag == "section" and parent.get("data-cys-release-marker") == MARKER:
        return child.tag == "div" and child.get("lang") in LOCALES
    return parent.tag == "div" and parent.get("lang") in LOCALES and child.tag in ("p", "ul")


def validate_shape(raw, surface, release):
    import html5lib

    src = raw.decode("utf-8")
    check_warning_spelling(src)
    printable_shape_text(src)
    tokens = ShapeTokens()
    tokens.feed(src)
    tokens.close()
    if tokens.stack or tokens.doctypes != 1:
        raise ValueError("HTML shape has incomplete explicit markup")
    parser = html5lib.HTMLParser(namespaceHTMLElements=False)
    root = parser.parse(src, scripting=True)
    if parser.errors:
        raise ValueError(f"HTML shape needs parser recovery: {parser.errors[0][1]}")
    table = MEASURED_SHAPES[surface]
    hrefs = release_hrefs(release) if surface == "page" else ()
    starts = []

    def visit(node, depth=0, in_issues=False, parent=None):
        printable_shape_text(node.tail or "")
        if not isinstance(node.tag, str):
            return
        tag = node.tag
        designed = DESIGNED_ISSUE_SHAPES.get(tag, {}) if surface == "page" and in_issues else {}
        if tag not in table and not (tag == "div" and designed):
            raise ValueError(f"HTML shape has unapproved element {tag}")
        if parent is not None and tag not in MEASURED_NESTING[surface].get(parent.tag, ()):
            if surface != "page" or not designed_edge(parent, node, in_issues):
                raise ValueError(f"HTML shape has unapproved nesting {parent.tag} > {tag}")
        rules = table.get(tag, {})
        required = rules.keys() if tag in table else designed.keys()
        if required - node.attrib.keys():
            raise ValueError(f"HTML shape has missing attributes on {tag}")
        for name, value in node.attrib.items():
            printable_shape_text(value)
            if name == "data-cys-issue-id" and name in designed:
                allowed = bool(designed[name].fullmatch(value))
            elif name in designed:
                allowed = value in designed[name]
            elif name in rules:
                allowed = value in (hrefs if name == "href" else rules[name])
            else:
                allowed = False
            if not allowed:
                raise ValueError(f"HTML shape has unapproved {tag}.{name}")
        starts.append((tag, depth, dict(node.attrib)))
        printable_shape_text(node.text or "")
        in_section = in_issues or tag == "section" and node.get("data-cys-release-marker") == MARKER
        for child in node:
            visit(child, depth + 1, in_section, node)

    visit(root)
    if surface == "notes" and not any(tag == "head" for tag, _, _ in tokens.starts):
        # The approved CMark wrapper omits the empty head. It is the only
        # implicit element in the measured shape.
        head = root.find("head")
        if head is not None and not len(head) and not (head.text or "").strip():
            starts.remove(("head", 1, {}))
    if tokens.starts != starts:
        raise ValueError("HTML shape changes structure during HTML5 parsing")



def digest(raw):
    return sha256(raw).hexdigest()


def matches(pattern, value):
    return isinstance(value, str) and pattern.fullmatch(value) is not None


def normalize(text):
    return " ".join(unicodedata.normalize("NFC", text).split())


def browser_words(text):
    """Trim and collapse runs of Python Unicode whitespace, including newlines."""
    if not isinstance(text, str):
        raise ValueError("browser wording is not text")
    return " ".join(text.split())


def unique_object(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate approval key: {key}")
        result[key] = value
    return result


def hidden(node):
    return (node.tag in CONTEXTS or "hidden" in node.attrib or "popover" in node.attrib
            or node.get("aria-hidden", "").strip().lower() == "true"
            or node.tag in ("details", "dialog") and "open" not in node.attrib)


def text_parts(node, *, outer=True, include_nested=False):
    if not isinstance(node.tag, str) or hidden(node):
        return
    if not outer and not include_nested and (node.tag in ("ol", "ul") or node.get("data-cys-issue-id") is not None):
        return
    if not outer and node.tag in BLOCKS:
        yield " "
    yield node.text or ""
    for child in node:
        yield from text_parts(child, outer=False, include_nested=include_nested)
        yield child.tail or ""
    if not outer and node.tag in BLOCKS:
        yield " "


def ancestry_of(node, parents):
    while node is not None:
        yield node
        node = parents.get(node)


def anchor_for(node, parents, issue, locale, *, identity_only=False, prefix=""):
    text = None if identity_only else browser_words("".join(node.itertext()))
    path = []
    while node in parents:
        parent = parents[node]
        path.append([child for child in parent if isinstance(child.tag, str)].index(node))
        node = parent
    anchor = {"key": f"{issue}:{locale or 'ko+en'}", "path": list(reversed(path))}
    if identity_only:
        anchor.update(issue=issue, locale=locale, prefix=prefix)
    else:
        anchor["text"] = text
    return anchor


def parse_page(parser, raw, mapping, side, archive, anchors=None, *, identity_only=False):
    root = parser.parse(raw.decode("utf-8"))
    if any(code == "duplicate-attribute" for _, code, _ in parser.errors):
        return {}, [("ISSUE-MARKUP", side)]
    parents = {child: node for node in root.iter() for child in node}
    marked = [n for n in root.iter() if n.get("data-cys-release-marker") == MARKER]
    if len(marked) != 1:
        return {}, [("ISSUE-SECTION", side)]
    section = marked[0]
    if (section.tag != "section" or not any(n.tag == "main" for n in ancestry_of(section, parents))
            or any(hidden(n) for n in ancestry_of(section, parents))):
        return {}, [("ISSUE-SECTION", side)]
    section_nodes = set(section.iter())
    issues = defaultdict(dict)
    numbered = {}
    number_nodes = {}
    number_prefixes = {}
    errors = []
    for node in root.iter():
        key = node.get("data-cys-issue-id")
        if key is not None and node not in section_nodes:
            errors.append(("ISSUE-CONTEXT", key))
            continue
        if node not in section_nodes:
            continue
        ancestry = list(ancestry_of(node, parents))
        if key is not None and (node.tag not in ("p", "li") or any(hidden(n) for n in ancestry)):
            errors.append(("ISSUE-HIDDEN" if any(hidden(n) for n in ancestry) else "ISSUE-MARKUP", key))
            continue
        if key is not None:
            locale = next((n.get("lang") for n in ancestry[:ancestry.index(section)] if n.get("lang")), "")
            text = "" if identity_only else normalize("".join(text_parts(node)))
            if not matches(ID, key) or locale not in ("", *LOCALES) or (not identity_only and not text):
                errors.append(("ISSUE-MARKUP", key))
            elif locale in issues[key]:
                errors.append(("ISSUE-DUPLICATE", key))
            else:
                issues[key][locale] = text
                if anchors is not None:
                    anchors.append(anchor_for(node, parents, key, locale, identity_only=identity_only))
        elif mapping is not None and node.tag in ("p", "li"):
            text = (browser_words("".join(node.itertext())) if identity_only
                    else normalize("".join(text_parts(node))))
            m = re.match(r"^(([1-9][0-9]{0,4})[.)] )(.+)$", text)
            if m:
                ordinal = int(m[2])
                if ordinal in numbered:
                    errors.append(("ISSUE-DUPLICATE", str(ordinal)))
                elif any(hidden(n) for n in ancestry):
                    errors.append(("ISSUE-HIDDEN", str(ordinal)))
                else:
                    numbered[ordinal] = m[3]
                    number_nodes[ordinal] = node
                    number_prefixes[ordinal] = m[1]
    if mapping is not None:
        ordinals = list(mapping.values())
        if (len(set(ordinals)) != len(ordinals) or set(ordinals) - numbered.keys()
                or (side == "previous" or not archive) and numbered.keys() - set(ordinals)):
            errors.append(("BASELINE-COVERAGE" if side == "previous" else "ISSUE-MARKUP", side))
        else:
            for key, ordinal in mapping.items():
                if key in issues:
                    errors.append(("ISSUE-DUPLICATE", key))
                issues[key][""] = numbered[ordinal]
                if anchors is not None:
                    anchors.append(anchor_for(number_nodes[ordinal], parents, key, "",
                                              identity_only=identity_only, prefix=number_prefixes[ordinal]))
    return issues, errors


def read_proof(root, name):
    with ExitStack() as held:
        flags = os.O_RDONLY | os.O_NOFOLLOW
        parts = name.split("/")
        if any(part in ("", ".", "..") or "\\" in part for part in parts):
            raise ValueError("invalid relative evidence path")
        parent = root
        for part in parts[:-1]:
            parent = os.open(part, flags | os.O_DIRECTORY, dir_fd=parent)
            held.callback(os.close, parent)
        fd = os.open(parts[-1], flags | os.O_NONBLOCK, dir_fd=parent)
        held.callback(os.close, fd)
        if not stat.S_ISREG(os.fstat(fd).st_mode):
            raise ValueError("expected a regular evidence file")
        with os.fdopen(fd, "rb", closefd=False) as stream:
            raw = stream.read(EVIDENCE_LIMIT + 1)
        if len(raw) > EVIDENCE_LIMIT or not raw.strip():
            raise ValueError("unusable evidence file")
        return digest(raw)


def check_proofs(records, required, missing, present, release, evidence_dir):
    errors = []
    proofs = {}
    for proof in records:
        key = proof.get("issue_id") if isinstance(proof, dict) else None
        if not matches(ID, key):
            errors.append(("FIXED-IDENTITY", "invalid issue ID"))
        elif key in proofs:
            errors.append(("FIXED-DUPLICATE", key))
        else:
            proofs[key] = proof
    for key in sorted(proofs.keys() - missing):
        errors.append(("FIXED-STILL-OPEN" if key in present else "FIXED-UNEXPECTED", key))
    for key in sorted(missing - proofs.keys()):
        errors.append(("ISSUE-MISSING", key))
    eligible = sorted(proofs.keys() & missing)
    if not eligible:
        return errors
    if not DIR_FD or not all(hasattr(os, flag) for flag in EVIDENCE_FLAGS):
        return errors + [("FIXED-EVIDENCE-UNMEASURED", key) for key in eligible]
    with ExitStack() as held:
        try:
            fd = os.open(evidence_dir, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
        except (OSError, TypeError, ValueError):
            return errors + [("FIXED-EVIDENCE", key) for key in eligible]
        held.callback(os.close, fd)
        for key in eligible:
            proof = proofs[key]
            if any(proof.get(field) != value for field, value in release.items()):
                errors.append(("FIXED-IDENTITY", key))
            elif not required.get(key) or proof.get("platforms") != required[key]:
                errors.append(("FIXED-PLATFORM", key))
            elif proof.get("status") != "FIXED":
                errors.append(("FIXED-STATUS", key))
            else:
                try:
                    before, after = (normalize(proof[field]) for field in ("before", "after"))
                    if not before or not after or before == after or read_proof(fd, proof["evidence"]) != proof["evidence_sha256"]:
                        raise ValueError("invalid proof payload")
                except (OSError, KeyError, TypeError, AttributeError, ValueError):
                    errors.append(("FIXED-EVIDENCE", key))
    return errors


def check_carry(previous, candidate, *, release, approval_bytes, approval_sha256, evidence_dir=None,
                candidate_anchors=None, browser_wording=False):
    if not matches(DIGEST, approval_sha256) or digest(approval_bytes) != approval_sha256:
        return [("APPROVAL-DIGEST", "approval")]
    release_fields = {"previous": VERSION, "version": VERSION, "commit": GIT_ID, "tree": GIT_ID}
    if not isinstance(release, dict) or set(release) != set(release_fields) or any(
            not matches(pattern, release[key]) for key, pattern in release_fields.items()):
        return [("RELEASE-IDENTITY", "release")]
    try:
        record = json.loads(approval_bytes, object_pairs_hook=unique_object)
        if record["release"] != release:
            return [("RELEASE-IDENTITY", "release")]
        baseline, wording, fixed = (record[key] for key in ("baseline_ids", "wording", "fixed"))
        legacy, required = record.get("legacy", {}), record.get("required_platforms", {})
        archive = record.get("archive_replay", False)
        if (not isinstance(baseline, list) or not baseline or not all(matches(ID, key) for key in baseline)
                or len(set(baseline)) != len(baseline) or not isinstance(wording, dict) or not isinstance(fixed, list)
                or not isinstance(legacy, dict) or set(legacy) - {"previous", "candidate"}
                or not isinstance(required, dict) or type(archive) is not bool):
            raise ValueError("invalid approval fields")
        for mapping in legacy.values():
            if not isinstance(mapping, dict) or any(not matches(ID, key) or type(n) is not int
                                                    or n < 1 for key, n in mapping.items()):
                raise ValueError("invalid legacy map")
        for key, clauses in wording.items():
            if (not matches(ID, key) or not isinstance(clauses, dict) or set(clauses) != set(LOCALES)
                    or any(not isinstance(text, str) or not normalize(text) for text in clauses.values())):
                raise ValueError("invalid approved wording")
        for key, platforms in required.items():
            if (key not in baseline or not isinstance(platforms, list) or not platforms
                    or not all(matches(ID, name) for name in platforms) or len(set(platforms)) != len(platforms)):
                raise ValueError("invalid required platforms")
    except (TypeError, ValueError, KeyError):
        return [("APPROVAL-RECORD", "approval")]
    for side, content in (("previous", previous), ("candidate", candidate)):
        if record.get(side + "_page_sha256") != digest(content):
            return [("PAGE-DIGEST", side)]
    try:
        import html5lib
        if html5lib.__version__ != "1.1":
            return [("PARSER-UNMEASURED", "html5lib==1.1")]
    except (ImportError, AttributeError):
        return [("PARSER-UNMEASURED", "html5lib==1.1")]
    observed = {}
    errors = []
    for side, content in (("previous", previous), ("candidate", candidate)):
        try:
            parser = html5lib.HTMLParser(namespaceHTMLElements=False)
            observed[side], issues = parse_page(
                parser, content, legacy.get(side), side, archive, candidate_anchors if side == "candidate" else None,
                identity_only=browser_wording and side == "candidate",
            )
            errors.extend(issues)
        except (ValueError, RecursionError):
            return [("PARSER-UNMEASURED", side)]
    if errors:
        return errors
    previous_ids, present = set(observed["previous"]), set(observed["candidate"])
    if set(baseline) != previous_ids:
        return [("BASELINE-COVERAGE", "previous")]
    if not archive:
        errors.extend(("ISSUE-MISSING", key) for key in sorted(wording.keys() - previous_ids - present))
        for key, views in sorted(observed["candidate"].items()):
            if key not in wording:
                errors.append(("ISSUE-UNAPPROVED", key))
                continue
            if browser_wording:
                if set(views) not in ({""}, set(LOCALES)):
                    errors.append(("ISSUE-WORDING", key))
                continue
            clauses = {locale: normalize(text) for locale, text in wording[key].items()}
            combined = (" ".join(clauses.values()), " ".join(reversed(tuple(clauses.values()))))
            if views != clauses and (set(views) != {""} or views[""] not in combined):
                errors.append(("ISSUE-WORDING", key))
    return errors + check_proofs(fixed, required, previous_ids - present, present, release, evidence_dir)


def notes_delegated(body, full_notes, proof, release):
    import html5lib

    path = f"docs/RELEASE_NOTES_{release['version']}.md"
    if (not isinstance(proof, dict) or proof.get("ref") != release["commit"] or proof.get("path") != path
            or proof.get("sha256") != digest(full_notes)):
        return False
    # Preserve source HTML for structural inspection only. The short body never executes.
    parser = html5lib.HTMLParser(namespaceHTMLElements=False)
    tree = parser.parse(markdown_html(body, preserve_html=True).decode("utf-8"), scripting=True)
    # Do not credit text moved out of an excluded container by HTML error recovery.
    if parser.errors or any(node.tag == "base" for node in tree.iter()):
        return False
    main = tree.find("./body/main")
    if main is None or any(hidden(node) for node in (tree, tree.find("./body"), main)):
        return False
    path_token = re.compile(r"""[^\s()<>"'\x60]*docs/RELEASE_NOTES_[^\s()<>"'\x60]+?\.md[^\s()<>"'\x60]*""")
    plain = []

    def visible_text(node):
        if node.tag not in MEASURED_SHAPES["notes"] or hidden(node):
            plain.append(" ")
            return
        if node.tag in NOTE_BLOCKS:
            plain.append(" ")
        plain.append(node.text or "")
        for child in node:
            visible_text(child)
            plain.append(child.tail or "")
        if node.tag in NOTE_BLOCKS:
            plain.append(" ")

    visible_text(main)
    refs = [item.rstrip(".,;:") for item in path_token.findall("".join(plain))]
    return bool(refs) and all(ref == path for ref in refs)


def markdown_html(raw, *, preserve_html=False):
    library = find_library("cmark-gfm")
    if not library:
        raise ValueError("the installed offline Markdown renderer is unavailable")
    renderer = ctypes.CDLL(library).cmark_markdown_to_html
    renderer.argtypes = (ctypes.c_char_p, ctypes.c_size_t, ctypes.c_int)
    renderer.restype = ctypes.c_void_p
    free = ctypes.CDLL(None).free
    free.argtypes = (ctypes.c_void_p,)
    free.restype = None
    cmark_opt_unsafe = 1 << 17
    result = renderer(raw, len(raw), cmark_opt_unsafe if preserve_html else 0)
    if not result:
        raise ValueError("Markdown could not be rendered")
    try:
        return b"<!doctype html><html><body><main>" + ctypes.string_at(result) + b"</main></body></html>"
    finally:
        free(result)


def note_anchors(rendered, headings=None):
    """Locate candidate paragraphs and list items by structure and heading only."""
    import html5lib

    tree = html5lib.parse(rendered.decode("utf-8"), namespaceHTMLElements=False)
    parents = {child: parent for parent in tree.iter() for child in parent}
    fields = list(tree.find(".//main"))
    header_tags = ("h1", "h2", "h3")
    sections = {}
    errors = []
    if headings is None:
        sections["draft"] = fields
    else:
        for lang, heading in headings.items():
            matches_heading = [i for i, node in enumerate(fields) if node.tag in header_tags
                               and browser_words("".join(node.itertext())) == browser_words(heading)]
            if len(matches_heading) != 1:
                errors.append(("NOTES-ISSUE-SECTION", lang))
                continue
            start = matches_heading[0]
            level = fields[start].tag
            stop = next((i for i in range(start+1, len(fields))
                         if fields[i].tag in header_tags and fields[i].tag <= level), len(fields))
            sections[lang] = fields[start+1:stop]
    anchors = []
    for lang, blocks in sections.items():
        for block in blocks:
            for node in block.iter():
                if node.tag in ("p", "li"):
                    anchors.append(anchor_for(node, parents, str(len(anchors)), lang, identity_only=True))
    return anchors, errors


def checked_browser_texts(anchors, texts):
    if not isinstance(texts, dict) or texts.keys() != {a["key"] for a in anchors}:
        raise ValueError("incomplete browser wording observations")
    return {key: browser_words(text) for key, text in texts.items()}


def select_page(anchors, wording, width, texts):
    actual = checked_browser_texts(anchors, texts)
    selected, errors = [], []
    for anchor in anchors:
        key, lang, prefix = anchor["issue"], anchor["locale"], anchor["prefix"]
        clauses = {code: browser_words(text) for code, text in wording[key].items()}
        if lang:
            expected = {clauses[lang]}
        else:
            # The approved bilingual values may occupy a shared carrier in
            # either order, as in the existing parsed issue inventory.
            expected = {" ".join(clauses[locale] for locale in order)
                        for order in (LOCALES, LOCALES[::-1])}
        actual_text = actual[anchor["key"]]
        if actual_text not in {prefix + text for text in expected}:
            errors.append(("ISSUE-WORDING", f"{anchor['key']}:{width} browser innerText differs"))
        else:
            selected.append(dict(anchor, text=actual_text))
    return selected, errors


def select_notes(anchors, wording, fixed, width, texts, *, draft=False):
    actual = checked_browser_texts(anchors, texts)
    sections = defaultdict(lambda: defaultdict(list))
    for anchor in anchors:
        sections[anchor["locale"]][actual[anchor["key"]]].append(anchor)
    selected = {}
    errors = []
    for lang in ("draft",) if draft else LOCALES:
        items = sections[lang]
        for issue, clauses in sorted(wording.items()):
            if issue in fixed:
                if any(browser_words(text) in items for text in clauses.values()):
                    errors.append(("NOTES-FIXED-STILL-OPEN", f"{issue}:{lang}"))
                continue
            if draft:
                continue
            expected = browser_words(clauses[lang])
            carriers = items[expected]
            if len(carriers) != 1:
                errors.append(("NOTES-ISSUE-MISSING" if not carriers else "NOTES-ISSUE-DUPLICATE",
                               f"{issue}:{lang}"))
            else:
                anchor = carriers[0]
                selected[anchor["key"]] = dict(anchor, text=expected)
    return list(selected.values()), errors


def staged_styles(bundle, candidate):
    if len(bundle) > EVIDENCE_LIMIT:
        raise ValueError("staged artifact exceeds the evidence limit")
    with ZipFile(BytesIO(bundle)) as staged:
        files = {}
        logical_names = set()
        for entry in staged.infolist():
            name = entry.filename
            path = PurePosixPath(name)
            canonical = path.as_posix() + ("/" if entry.is_dir() else "")
            folded = path.as_posix().casefold()
            if (name != entry.orig_filename or name != canonical or not path.parts
                    or path.is_absolute() or ".." in path.parts or "\\" in name or ":" in name
                    or any(unicodedata.category(char) == "Cc" for char in name)
                    or unicodedata.normalize("NFC", name) != name or folded in logical_names
                    or stat.S_ISLNK(entry.external_attr >> 16)):
                raise ValueError("invalid staged artifact member")
            logical_names.add(folded)
            files[name] = entry
        page = files.get(STAGED_PAGE)
        if page is None or page.file_size != len(candidate) or staged.read(page) != candidate:
            raise ValueError("staged artifact does not contain the approved downloads page")
        css = [entry for name, entry in files.items() if name.endswith(".css")]
        if sum(entry.file_size for entry in css) > TEXT_LIMIT:
            raise ValueError("staged stylesheets exceed the render limit")
        return {entry.filename: staged.read(entry) for entry in css}


def run_observer(documents):
    path = Path(__file__).with_name("render_known_issue_evidence.py")
    spec = importlib.util.spec_from_file_location("cys_local_issue_observer", path)
    renderer = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(renderer)
    return renderer.observe(documents)


def verified_observations(receipt, documents):
    resources = {d["surface"]: {path: digest(raw) for path, raw in d["styles"].items()} for d in documents}
    if (not isinstance(receipt, dict) or receipt.get("mode") != "offline-headless"
            or not isinstance(receipt.get("engine"), str) or not receipt["engine"].startswith("Google Chrome ")
            or receipt.get("subjects") != {d["surface"]: d["sha256"] for d in documents}
            or receipt.get("resources") != resources):
        raise ValueError("observation is not bound to the staged subjects")
    expected = {(d["surface"], width): d for d in documents for width in VIEWPORTS}
    errors = []
    frames = receipt["viewports"]
    if not isinstance(frames, list) or len(frames) != len(expected):
        raise ValueError("incomplete viewport observations")
    for frame in frames:
        surface, width = frame["surface"], frame["width"]
        rows = frame["observations"]
        document = expected.pop((surface, width))
        if "select" in document:
            selected, wording_errors = document["select"](width, frame["texts"])
            errors.extend(wording_errors)
        else:
            selected = document["anchors"]
        anchors = {anchor["key"]: anchor["text"] for anchor in selected}
        if (not isinstance(rows, list) or len(rows) != len(anchors)
                or {r["anchor"] for r in rows} != anchors.keys()):
            raise ValueError("incomplete render anchors")
        for row in rows:
            if type(row["visible"]) is not bool or not isinstance(row["reason"], str):
                raise ValueError("invalid render observation")
            if not isinstance(row.get("text"), str) or browser_words(row["text"]) != anchors[row["anchor"]]:
                raise ValueError(f"rendered wording differs at {surface}:{row['anchor']}")
            if not row["visible"]:
                errors.append(("ISSUE-NOT-VISIBLE", f"{surface}:{row['anchor']}:{width}: {row['reason']}"))
    return errors


def verdict(errors, success="PARSED-ONLY-PASS", **extra):
    unknown = any("UNMEASURED" in code for code, _ in errors)
    state = "UNMEASURED" if unknown else "REFUSE" if errors else success
    return {"verdict": state, "errors": errors, "promotion_ready": False, **extra}


def check_staged(previous, candidate, *, bundle, body, full_notes, release, approval_bytes,
                 approval_sha256, evidence_dir=None, observer=run_observer):
    if any(len(raw) > TEXT_LIMIT for raw in (previous, candidate, body, full_notes, approval_bytes)):
        return verdict([("INPUT-UNMEASURED", "staged text exceeds limit")])
    anchors = []
    errors = check_carry(previous, candidate, release=release, approval_bytes=approval_bytes,
                         approval_sha256=approval_sha256, evidence_dir=evidence_dir,
                         candidate_anchors=anchors, browser_wording=True)
    if any(code in {"APPROVAL-DIGEST", "RELEASE-IDENTITY", "APPROVAL-RECORD", "PAGE-DIGEST"}
           for code, _ in errors):
        return verdict(errors)
    carry_errors = errors
    record = json.loads(approval_bytes, object_pairs_hook=unique_object)
    if record.get("archive_replay"):
        return verdict([("STAGE-UNMEASURED", "archive replay cannot establish staged evidence")])
    try:
        staged = record["stage"]
        checked = {"release": release, "kit_sha256": digest(bundle), "draft_body_sha256": digest(body),
                   "candidate_page_sha256": digest(candidate), "full_notes_sha256": digest(full_notes)}
        proof = staged["notes"]
        if (staged["kit_sha256"] != checked["kit_sha256"] or staged["draft_body_sha256"] != checked["draft_body_sha256"]
                or proof["sha256"] != checked["full_notes_sha256"]):
            return verdict([("STAGE-DIGEST", "kit or draft notes")])
        headings = proof["headings"]
        if (not isinstance(headings, dict) or set(headings) != set(LOCALES)
                or any(not isinstance(text, str) or not normalize(text) for text in headings.values())
                or normalize(headings["ko"]) == normalize(headings["en"])):
            return verdict([("NOTES-DELEGATION", "draft body")])
        styles = staged_styles(bundle, candidate)
    except (BadZipFile, TypeError, KeyError, ValueError):
        return verdict([("STAGE-DIGEST", "invalid approved stage")])
    try:
        if styles:
            raise ValueError("author stylesheets are outside the measured HTML shape")
        validate_shape(candidate, "page", release)
        check_warning_spelling(body.decode("utf-8"))
        check_warning_spelling(full_notes.decode("utf-8"))
        rendered_draft = markdown_html(body, preserve_html=True)
        validate_shape(rendered_draft, "notes", release)
        rendered_notes = markdown_html(full_notes, preserve_html=True)
        validate_shape(rendered_notes, "notes", release)
    except (OSError, ImportError, ValueError, RecursionError) as exc:
        return verdict([("RENDER-UNMEASURED", str(exc))])
    if carry_errors:
        return verdict(carry_errors)
    try:
        if not notes_delegated(body, full_notes, proof, release):
            return verdict([("NOTES-DELEGATION", "draft body")])
        fixed = {proof["issue_id"] for proof in record["fixed"]}
        if fixed - record["wording"].keys():
            return verdict([("NOTES-UNMEASURED", "missing approved wording of a fixed issue")])
        notes, errors = note_anchors(rendered_notes, headings)
        if errors:
            return verdict(errors)
    except (OSError, ImportError, ValueError, RecursionError) as exc:
        return verdict([("NOTES-UNMEASURED", str(exc))])
    documents = [
        {"surface": "page", "sha256": checked["candidate_page_sha256"], "raw": candidate,
         "anchors": anchors, "styles": styles, "select": partial(select_page, anchors, record["wording"])},
        {"surface": "notes", "sha256": checked["full_notes_sha256"], "raw": rendered_notes,
         "anchors": notes, "styles": {}, "select": partial(select_notes, notes, record["wording"], fixed)},
    ]
    if fixed:
        draft, _ = note_anchors(rendered_draft)
        documents.append({
            "surface": "draft", "sha256": checked["draft_body_sha256"], "raw": rendered_draft,
            "anchors": draft, "styles": {}, "select": partial(select_notes, draft, record["wording"], fixed, draft=True),
        })
    try:
        receipt = observer(documents)
        errors = verified_observations(receipt, documents)
    except (OSError, ImportError, TypeError, KeyError, AttributeError, ValueError, RecursionError) as exc:
        return verdict([("RENDER-UNMEASURED", str(exc))])
    return verdict(errors, "STAGED-EVIDENCE-PASS", checked=checked, render=receipt)


def bounded_input(path, limit):
    with path.open("rb") as handle:
        content = handle.read(limit + 1)
    if len(content) > limit:
        raise ValueError("input exceeds the evidence limit")
    return content


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("previous-page", "candidate-page", "approval", "evidence-dir"):
        parser.add_argument("--" + name, type=Path, required=name != "evidence-dir")
    for name in ("kit", "draft-body", "full-notes"):
        parser.add_argument("--" + name, type=Path)
    for name in ("previous", "version", "commit", "tree", "approval-sha256"):
        parser.add_argument("--" + name, required=True)
    args = parser.parse_args(argv)
    release = {key: getattr(args, key) for key in ("previous", "version", "commit", "tree")}
    try:
        inputs = dict(previous=bounded_input(args.previous_page, TEXT_LIMIT),
                      candidate=bounded_input(args.candidate_page, TEXT_LIMIT),
                      release=release, approval_bytes=bounded_input(args.approval, TEXT_LIMIT),
                      approval_sha256=args.approval_sha256, evidence_dir=args.evidence_dir)
        stage = (args.kit, args.draft_body, args.full_notes)
        if all(stage):
            result = check_staged(**inputs, bundle=bounded_input(args.kit, EVIDENCE_LIMIT),
                                  body=bounded_input(args.draft_body, TEXT_LIMIT),
                                  full_notes=bounded_input(args.full_notes, TEXT_LIMIT))
        elif any(stage):
            result = verdict([("INPUT-UNMEASURED", "kit, draft body and full notes are required together")])
        else:
            result = verdict(check_carry(**inputs))
    except (OSError, ValueError):
        result = verdict([("INPUT-UNMEASURED", "local files")])
    print(json.dumps(result))
    return 2 if result["verdict"] == "UNMEASURED" else int(bool(result["errors"]))


if __name__ == "__main__":
    raise SystemExit(main())
