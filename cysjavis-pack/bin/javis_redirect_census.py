#!/usr/bin/env python3
"""Count literal null redirects in saved Claude Bash calls, without running them."""

import argparse
from collections import Counter
from dataclasses import dataclass
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import posixpath
import re
import sys

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.realpath(__file__)))

import javis_safe_io

MAX_COMMAND_BYTES = 64 * 1024
MAX_ROW_BYTES = 4 * 1024 * 1024
LIMITS = {
    "source_only": True,
    "runtime_provenance": "UNKNOWN",
    "exemptions_applied": False,
    "enforcement": False,
    "no_candidate_meaning": "No candidate seen in the supported subset.",
}
SEPARATORS = {"\n", ";", "&", "|", "&&", "||"}
CONTINUATIONS = {"|", "&&", "||"}
REDIRECTS = {">", ">>", "&>", "&>>", ">&"}
OPERATORS = ("&>>", "&>", ">>", ">&", "&&", "||", ">", ";", "&", "|")
UNSUPPORTED_OPERATORS = ("<<<", "<<", "<", ">|", ">>&", "|&", ";;", ";&")
COMMAND_KEYWORDS = {
    "if", "then", "else", "elif", "fi", "for", "while", "until", "do", "done",
    "case", "esac", "in", "function", "select", "coproc", "time", "!",
}
INDIRECT_COMMANDS = {
    "eval", ".", "source", "exec", "env", "builtin", "xargs", "nohup", "nice", "timeout",
    "sudo", "doas", "bash", "sh", "dash", "zsh", "ksh", "fish", "csh", "tcsh",
    "awk", "perl", "ruby", "node",
}
ASSIGNMENT = re.compile(r"[A-Za-z_][A-Za-z0-9_]*=")
DECIMAL = re.compile(r"[0-9]{1,10}")
PROBE_OPERAND = re.compile(r"[A-Za-z0-9_./][A-Za-z0-9_./+@:-]*")


class Unsupported(ValueError):
    """The selected source subset cannot assign the entire call a meaning."""


@dataclass(frozen=True)
class Token:
    kind: str
    value: str
    start: int
    end: int


def quoted_word(source, offset, parts):
    quote = source[offset]
    offset += 1
    while offset < len(source):
        char = source[offset]
        if char == quote:
            return offset + 1
        if quote == '"' and char in "$`":
            raise Unsupported("active_expansion")
        if quote == '"' and char == "\\" and offset + 1 < len(source):
            after = source[offset + 1]
            if after == "\n":
                raise Unsupported("line_continuation")
            if after in '$`"\\':
                parts.append(after)
                offset += 2
                continue
        if char == "\0":
            raise Unsupported("invalid_character")
        parts.append(char)
        offset += 1
    raise Unsupported("unclosed_quote")


def lex_word(source, offset):
    start = offset
    parts = []
    while offset < len(source):
        char = source[offset]
        if char in " \t\n;|&<>":
            break
        if char in "'\"":
            offset = quoted_word(source, offset, parts)
            continue
        if char == "\\":
            if offset + 1 >= len(source) or source[offset + 1] == "\n":
                raise Unsupported("line_continuation")
            if source[offset + 1] == "\0":
                raise Unsupported("invalid_character")
            parts.append(source[offset + 1])
            offset += 2
            continue
        if char in "$`":
            raise Unsupported("active_expansion")
        if char in "[]":
            # A lone bracket is a literal argv word, as in the test builtin.
            # Anything adjacent can take part in a glob or conditional.
            previous = source[offset - 1] if offset > start else " "
            following = source[offset + 1:offset + 2] or " "
            if previous not in " \t\n;|&<>" or following not in " \t\n;|&<>":
                raise Unsupported("unsupported_shell_syntax")
        if char in "(){}*?~!" or not char.isprintable():
            raise Unsupported("unsupported_shell_syntax")
        parts.append(char)
        offset += 1
    return Token("word", "".join(parts), start, offset)


def lex(source):
    tokens = []
    offset = 0
    while offset < len(source):
        char = source[offset]
        if char in " \t":
            offset += 1
        elif char == "#":
            newline = source.find("\n", offset)
            offset = len(source) if newline < 0 else newline
        elif char == "\n":
            tokens.append(Token("operator", char, offset, offset + 1))
            offset += 1
        elif char in "<>;|&":
            if source.startswith(UNSUPPORTED_OPERATORS, offset):
                raise Unsupported("unsupported_operator")
            op = next((candidate for candidate in OPERATORS if source.startswith(candidate, offset)), None)
            if op is None:
                raise Unsupported("unsupported_operator")
            tokens.append(Token("operator", op, offset, offset + len(op)))
            offset += len(op)
        else:
            token = lex_word(source, offset)
            tokens.append(token)
            offset = token.end
    return tokens


def descriptor_number(value):
    if not DECIMAL.fullmatch(value) or int(value) > 2**31 - 1:
        raise Unsupported("unsupported_descriptor")
    return int(value)


def redirect_token(token, following, source):
    return (token.kind == "word" and following.kind == "operator"
            and following.value in (">", ">>", ">&")
            and token.end == following.start and token.value.isascii()
            and token.value.isdecimal() and token.value == source[token.start:token.end])


def literal_null(path):
    if path.rsplit("/", 1)[-1] in ("", "."):
        raise Unsupported("directory_required_target")
    if ".." in path.split("/") or (path.startswith("//") and not path.startswith("///")):
        raise Unsupported("ambiguous_target_path")
    return path.startswith("/") and posixpath.normpath(path) == "/dev/null"


def safe_probe_operand(token):
    return PROBE_OPERAND.fullmatch(token) is not None and not token.startswith("-")


def is_probe_shape(argv, assignments):
    if assignments:
        return False
    if len(argv) == 3 and argv[:2] == ["command", "-v"]:
        return safe_probe_operand(argv[2])
    if len(argv) == 2 and argv[0] == "which":
        return safe_probe_operand(argv[1])
    if len(argv) == 5 and argv[:4] == ["git", "rev-parse", "--verify", "-q"]:
        return safe_probe_operand(argv[4])
    operands = argv[1:-1] if argv[0] == "[" and argv[-1] == "]" else argv[1:] if argv[0] == "test" else []
    return len(operands) == 2 and operands[0] in ("-f", "-d", "-e", "-r", "-n", "-z") and safe_probe_operand(operands[1])


def simple_command(source, tokens, index):
    argv, redirects = [], []
    assignments = False
    redirect_count = 0
    while index < len(tokens):
        token = tokens[index]
        if token.kind == "operator" and token.value in SEPARATORS:
            break
        fd = None
        if index + 1 < len(tokens) and redirect_token(token, tokens[index + 1], source):
            fd = descriptor_number(token.value)
            index += 1
            token = tokens[index]
        if token.kind == "word":
            if not argv and ASSIGNMENT.match(source[token.start:token.end]):
                assignments = True
            else:
                argv.append(token.value)
            index += 1
            continue
        if token.value not in REDIRECTS or index + 1 >= len(tokens):
            raise Unsupported("incomplete_redirection")
        operand = tokens[index + 1]
        if operand.kind != "word" or not operand.value:
            raise Unsupported("incomplete_redirection")
        if index + 2 < len(tokens) and redirect_token(operand, tokens[index + 2], source):
            raise Unsupported("ambiguous_redirection")
        redirect_count += 1
        if token.value == ">&":
            descriptor_number(operand.value)
        elif literal_null(operand.value):
            redirects.append({
                "operator": token.value, "descriptor": "both" if token.value.startswith("&") else fd if fd is not None else 1,
                "target": "/dev/null",
            })
        index += 2
    if not argv or not argv[0]:
        raise Unsupported("ambiguous_command_owner")
    name = posixpath.basename(argv[0])
    probe = is_probe_shape(argv, assignments)
    if (name in COMMAND_KEYWORDS or name in INDIRECT_COMMANDS or name.startswith("python")
            or (name == "command" and argv[1:2] != ["-v"])):
        raise Unsupported("indirect_or_reserved_command")
    for redirect in redirects:
        candidate = (probe and redirect_count == 1 and redirect["operator"] == ">"
                     and redirect["descriptor"] in (1, 2))
        redirect.update(argv=argv, allow_entry_candidate=candidate, runtime_provenance="UNKNOWN")
    return index, redirects


def classify(source):
    tokens = lex(source)
    index = 0
    observations = []
    command_index = 0
    while index < len(tokens) and tokens[index].kind == "operator" and tokens[index].value == "\n":
        index += 1
    while index < len(tokens):
        index, redirects = simple_command(source, tokens, index)
        observations.extend(dict(row, command_index=command_index) for row in redirects)
        command_index += 1
        if index == len(tokens):
            break
        separator = tokens[index].value
        index += 1
        while index < len(tokens) and tokens[index].kind == "operator" and tokens[index].value == "\n":
            index += 1
        if index == len(tokens) and separator in CONTINUATIONS:
            raise Unsupported("incomplete_list")
    return observations


def utc_stamp(value):
    if not isinstance(value, str):
        raise ValueError("expected a timestamp with a timezone")
    when = datetime.fromisoformat(value.replace("Z", "+00:00"))
    if when.tzinfo is None:
        raise ValueError("expected a timestamp with a timezone")
    return when.astimezone(timezone.utc)


def unique_object(pairs):
    fields = {}
    for name, value in pairs:
        if name in fields:
            raise ValueError("duplicate field")
        fields[name] = value
    return fields


def complete_rows(stream, exclusions):
    lineno = 0
    while True:
        raw = stream.readline(MAX_ROW_BYTES + 1)
        if not raw:
            return
        lineno += 1
        if len(raw) > MAX_ROW_BYTES:
            exclusions["oversized_row"] += 1
            while raw and not raw.endswith(b"\n"):
                raw = stream.readline(MAX_ROW_BYTES + 1)
            continue
        if not raw.endswith(b"\n"):
            exclusions["partial_row"] += 1
            return
        try:
            row = json.loads(raw, object_pairs_hook=unique_object)
        except (ValueError, RecursionError):
            exclusions["malformed_json"] += 1
            continue
        yield lineno, row


def calls(row, start, end, exclusions):
    if not isinstance(row, dict) or row.get("type") != "assistant":
        exclusions["other_record"] += 1
        return
    message = row.get("message")
    content = message.get("content") if isinstance(message, dict) and message.get("role") == "assistant" else None
    if not isinstance(content, list):
        exclusions["unsupported_record"] += 1
        return
    for part in content:
        if not isinstance(part, dict) or part.get("type") != "tool_use":
            continue
        if part.get("name") != "Bash":
            exclusions["other_tool"] += 1
            continue
        session, tool_id = row.get("sessionId"), part.get("id")
        if not all(isinstance(key, str) and key.strip() for key in (session, tool_id)):
            exclusions["missing_identity"] += 1
            continue
        try:
            when = utc_stamp(row.get("timestamp"))
        except (ValueError, OverflowError):
            exclusions["missing_time"] += 1
            continue
        if not start <= when < end:
            exclusions["outside_window"] += 1
            continue
        inputs = part.get("input")
        command = inputs.get("command") if isinstance(inputs, dict) else None
        if not isinstance(command, str):
            exclusions["missing_command"] += 1
            continue
        try:
            raw = command.encode("utf-8")
        except UnicodeEncodeError:
            exclusions["malformed_command"] += 1
            continue
        yield (session, tool_id), when, command, raw


@dataclass
class CallState:
    fingerprints: set
    state: str
    findings: list
    source: dict
    redirect_count: int


def census(lane, paths, start, end, counts_only):
    seen = {}
    exclusions = Counter()
    duplicate_rows = 0
    files = 0
    for file_number, path in enumerate(paths, 1):
        try:
            absolute = Path(os.path.abspath(path))
            # Walk from the filesystem anchor, not an unchecked transcript parent.
            fd = javis_safe_io.open_regular(absolute, owned_dir=absolute.anchor)
        except OSError:
            exclusions["unreadable_file"] += 1
            continue
        with os.fdopen(fd, "rb") as stream:
            files += 1
            try:
                for lineno, record in complete_rows(stream, exclusions):
                    for key, when, command, raw in calls(record, start, end, exclusions):
                        signature = when, hashlib.sha256(raw).digest()
                        previous = seen.get(key)
                        if previous is not None:
                            if signature in previous.fingerprints:
                                duplicate_rows += 1
                            else:
                                previous.fingerprints.add(signature)
                            continue
                        source = {"file_number": file_number, "line": lineno, "timestamp": when.isoformat()}
                        redirect_count = 0
                        if len(raw) > MAX_COMMAND_BYTES:
                            state, findings = "oversized_command", []
                        else:
                            try:
                                observations = classify(command)
                                state = "observed" if observations else "no_candidate"
                                redirect_count = len(observations)
                                findings = [] if counts_only else observations
                            except Unsupported as exc:
                                state, findings = "unknown", [{"reason_code": str(exc)}]
                        seen[key] = CallState({signature}, state, findings, source, redirect_count)
            except OSError:
                exclusions["read_error"] += 1
    result = {"lane": lane, "window": {"from": start.isoformat(), "until": end.isoformat()}, "files": files,
              "limits": LIMITS.copy(), "counts": {"candidate_redirects": 0, "no_candidate_calls": 0,
                                                   "observed_calls": 0,
                                                   "unknown_calls": 0, "duplicate_rows": duplicate_rows,
                                                   "conflicting_identities": 0}, "exclusions": {}}
    unknown_reasons = Counter()
    if not counts_only:
        result.update(observations=[], unknown=[], conflicts=[])
    counts = result["counts"]
    for (session, tool), call in seen.items():
        key = {"lane": lane, "session_id": session, "tool_use_id": tool}
        if len(call.fingerprints) != 1:
            counts["conflicting_identities"] += 1
            if not counts_only:
                result["conflicts"].append(key)
        elif call.state == "observed":
            counts["observed_calls"] += 1
            counts["candidate_redirects"] += call.redirect_count
            if not counts_only:
                result["observations"].extend(
                    dict(key, source=call.source, **entry) for entry in call.findings
                )
        elif call.state == "unknown":
            counts["unknown_calls"] += 1
            unknown_reasons[call.findings[0]["reason_code"]] += 1
            if not counts_only:
                result["unknown"].append(dict(key, source=call.source, **call.findings[0]))
        elif call.state == "no_candidate":
            counts["no_candidate_calls"] += 1
        else:
            exclusions[call.state] += 1
    result["exclusions"] = dict(exclusions)
    result["unknown_reasons"] = dict(unknown_reasons)
    unknown = counts["unknown_calls"]
    eligible = counts["observed_calls"] + counts["no_candidate_calls"] + unknown
    result["coverage"] = {"eligible_calls": eligible, "unknown_calls": unknown,
                          "unknown_share": unknown / eligible if eligible else None}
    return result


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--lane", required=True)
    parser.add_argument("--from", dest="start", required=True)
    parser.add_argument("--until", dest="end", required=True)
    parser.add_argument("--transcript", action="append", required=True)
    parser.add_argument("--counts-only", action="store_true", help="omit source IDs and argv from both outputs")
    parser.add_argument("--export", help="write JSON to a new file")
    args = parser.parse_args(argv)
    try:
        start, end = utc_stamp(args.start), utc_stamp(args.end)
        if start >= end:
            raise ValueError("the window must have a strictly later end")
    except (ValueError, OverflowError) as exc:
        parser.error(str(exc))
    result = census(args.lane, args.transcript, start, end, args.counts_only)
    if args.export:
        try:
            fd = os.open(args.export, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
            with os.fdopen(fd, "w", encoding="utf-8") as stream:
                json.dump(result, stream, ensure_ascii=True, sort_keys=True)
                stream.write("\n")
        except OSError:
            result["export_error"] = "could not create the requested export"
            print(json.dumps(result, ensure_ascii=True, sort_keys=True))
            return 1
    print(json.dumps(result, ensure_ascii=True, sort_keys=True))
    return 0


if __name__ == "__main__":
    sys.exit(main())
