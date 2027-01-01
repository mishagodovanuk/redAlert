"""Helps a Python script to be a source of the OSINT graph app. Python 3.9 or newer, nothing to install.

Keep this file beside your script. A whole script:

    import osint_script as osint

    @osint.lookup("domain")
    def look_up(query):
        yield osint.Entity("ip", "192.0.2.1", relation="resolves_to")

    osint.run()

Try it without the app: python main.py --try domain example.com
The guide is docs/scripts-python.md of the project. Experimental until version 1.0 of the app.
"""

from __future__ import annotations

import _thread
import argparse
import getpass
import inspect
import json
import os
import re
import sys
import threading
import traceback
from collections.abc import Iterable
from dataclasses import dataclass, field
from datetime import date
from typing import Any, Callable, Optional, Union

__all__ = ["Entity", "Failed", "Link", "Property", "Query", "log", "lookup", "run"]

PROTOCOL = 1
CONFIDENCE = ("possible", "likely", "confirmed")
CODES = ("needs_key", "bad_key", "not_accepted", "rate_limited", "refused", "unavailable", "timed_out", "script_failed")
# The app kills scripts two seconds after `cancel`, so stop a bit earlier.
GRACE = 1.5


def _text(value: Any, what: str) -> str:
    """A text, or a number, yes or no, date or address written as one."""
    if value is None:
        raise ValueError(f"{what} is None. Leave it out if there is none")
    if isinstance(value, (bytes, bytearray, dict, list, tuple, set, frozenset, Entity, Query)):
        raise TypeError(f"{what} has to be a text or a number, not {type(value).__name__}")
    if isinstance(value, bool):
        return "true" if value else "false"
    return value.isoformat() if isinstance(value, date) else str(value)


def _name(value: Any, what: str) -> str:
    if not isinstance(value, str) or not value.strip():
        raise ValueError(f"{what} has to be a text that is not empty, not {value!r}")
    return value


def _details(it: Any) -> dict[str, Any]:
    """What an entity, a link and a property have in common."""
    if it.confidence is not None and it.confidence not in CONFIDENCE:
        raise ValueError(f"confidence is one of {', '.join(CONFIDENCE)}, not {it.confidence!r}")
    fields = {name: getattr(it, name, None) for name in ("valid_from", "valid_to", "share")}
    message = {name: _text(value, name) for name, value in fields.items() if value is not None}
    if it.confidence is not None:
        message["confidence"] = it.confidence
    return message


@dataclass(frozen=True, eq=False)
class Query:
    """What is looked up."""

    type: str
    """Its type, such as "domain"."""
    value: str
    """Its value, such as "example.com"."""
    params: dict[str, str] = field(default_factory=dict)
    """The extra settings of the source, all as text."""
    limit: int = 500
    """The most results that the app keeps."""
    key: Optional[str] = field(default=None, repr=False)
    """The key of the source, if it has one."""
    register: Optional[str] = None
    """For a person or company known by an official number: who gives out the number."""
    number: Optional[str] = None
    """That number."""


@dataclass(frozen=True, eq=False)
class Entity:
    """Something that was found."""

    kind: str
    """Its type: "ip", "domain", "person" and so on, or one of your own in small letters, digits and _."""
    value: Any
    relation: Optional[str] = None
    """How it is linked with what was looked up. Without it, it is added without a link."""
    reverse: bool = False
    """The link goes from this one to what was looked up."""
    properties: dict[str, Any] = field(default_factory=dict)
    """Facts about it. A list gives several values, None is left out."""
    register: Optional[str] = None
    """For a person or company: who gives out the number. Without a number, two of one name stay apart."""
    number: Any = None
    confidence: Optional[str] = None
    """"possible", "likely" (if left out) or "confirmed"."""
    valid_from: Any = None
    """When it began to be true: a date, or a text such as "2026-01-31"."""
    valid_to: Any = None
    share: Any = None
    """How much is owned, in percent: 75 or "25-50"."""
    message: dict[str, Any] = field(init=False, repr=False)

    def __post_init__(self) -> None:
        if not isinstance(self.kind, str) or not re.fullmatch(r"[a-z][a-z0-9_]{0,39}", self.kind):
            raise ValueError(f"the type of an entity is written in small letters, digits and _, not {self.kind!r}")
        message = {"type": "entity", "kind": self.kind, "value": _text(self.value, "the value"), **_details(self)}
        if self.relation is not None:
            message["relation"] = _name(self.relation, "relation")
        elif self.reverse or self.share is not None:
            raise ValueError("reverse and share say something about a link, so they need a relation")
        if self.reverse:
            message["reverse"] = True
        if self.register is not None:
            if self.kind not in ("person", "company"):
                raise ValueError("only a person or a company has a register and a number")
            if ":" in _name(self.register, "register") or self.register.startswith("?"):
                raise ValueError("the name of a register has no : and does not start with ?")
            if self.number is not None:
                message.update(register=self.register, number=_text(self.number, "the number"))
        elif self.number is not None:
            raise ValueError("a number needs the register that gave it out")
        facts: dict[str, Any] = {}
        for name, value in self.properties.items():
            _name(name, "the name of a property")
            if isinstance(value, (list, tuple, set, frozenset)):
                facts[name] = [_text(v, name) for v in value if v is not None]
            elif value is not None:
                facts[name] = _text(value, name)
        if facts:
            message["properties"] = facts
        object.__setattr__(self, "message", message)


@dataclass(frozen=True, eq=False)
class Link:
    """A link between two things: entities, or the query itself for what was looked up."""

    start: Union[Entity, Query]
    end: Union[Entity, Query]
    relation: str
    confidence: Optional[str] = None
    valid_from: Any = None
    valid_to: Any = None
    share: Any = None

    def __post_init__(self) -> None:
        _name(self.relation, "relation")
        for end in (self.start, self.end):
            if not isinstance(end, (Entity, Query)):
                raise TypeError(f"a link joins entities or the query, not {type(end).__name__}")
        _details(self)


@dataclass(frozen=True, eq=False)
class Property:
    """One fact about an entity, or about the query itself."""

    of: Union[Entity, Query]
    name: str
    value: Any
    confidence: Optional[str] = None
    valid_from: Any = None
    valid_to: Any = None

    def __post_init__(self) -> None:
        if not isinstance(self.of, (Entity, Query)):
            raise TypeError(f"a property belongs to an entity or the query, not {type(self.of).__name__}")
        _name(self.name, "the name of a property")
        _text(self.value, self.name)
        _details(self)


class Failed(Exception):
    """Raise it to end the lookup and say why. What was found before is kept."""

    def __init__(self, code: str = "script_failed", text: str = "", retry_after: Optional[float] = None) -> None:
        if code not in CODES:
            raise ValueError(f"{code!r} is not one of {', '.join(CODES)}")
        super().__init__(text or code)
        self.code, self.text, self.retry_after = code, str(text), retry_after


Finding = Union[Entity, Link, Property]
Look = Callable[[Query], Optional[Iterable[Finding]]]
_lookups: dict[str, Look] = {}


def lookup(*types: str) -> Callable[[Look], Look]:
    """Marks the function that looks up values of these types. Without a type it gets all that no other one takes."""
    if any(not isinstance(t, str) for t in types):
        raise TypeError('write @lookup("domain"), with brackets')

    def mark(look: Look) -> Look:
        if inspect.iscoroutinefunction(look) or inspect.isasyncgenfunction(look):
            raise TypeError("a lookup cannot be async. Use asyncio.run inside it")
        for t in types or ("",):
            if t in _lookups:
                raise ValueError(f"there are two lookups for {t or 'everything else'}")
            _lookups[t] = look
        return look

    return mark


class _Out:
    """Sends messages. Every entity gets a name of its own, so that links can use it."""

    def __init__(self, write: Callable[[dict[str, Any]], None]) -> None:
        self.write = write
        self.names: dict[int, tuple[Entity, str]] = {}  # holding the entity keeps its id from being used again
        self.different: set[Any] = set()

    def name(self, it: Union[Entity, Query]) -> str:
        if isinstance(it, Query):
            return "input"
        if id(it) not in self.names:
            self.names[id(it)] = (it, str(len(self.names) + 1))
            m = it.message
            nameless = it.kind in ("person", "company") and "number" not in m
            who = id(it) if nameless else (m.get("number") or m["value"]).strip().casefold()
            self.different.add((it.kind, who))
            self.write({**m, "id": self.names[id(it)][1]})
        return self.names[id(it)][1]

    def send(self, found: Any) -> None:
        if isinstance(found, Entity):
            self.name(found)
        elif isinstance(found, Link):
            ends = {"from": self.name(found.start), "to": self.name(found.end)}
            self.write({"type": "link", **ends, "relation": found.relation, **_details(found)})
        elif isinstance(found, Property):
            value = _text(found.value, found.name)
            self.write({"type": "property", "of": self.name(found.of), "name": found.name, "value": value, **_details(found)})
        else:
            raise TypeError(f"a lookup yields Entity, Link or Property, not {type(found).__name__}")


def _run(query: Query, out: _Out) -> None:
    look = _lookups.get(query.type) or _lookups.get("")
    if look is None:
        raise Failed("not_accepted", f"this script takes {', '.join(sorted(_lookups)) or 'nothing yet'}")
    found = look(query)
    if isinstance(found, (Entity, Link, Property)):
        found = [found]
    try:
        for one in found or ():
            out.send(one)
            # Some may be duplicates or invalid for the app. Rather send a few more than miss any.
            if len(out.different) > 2 * query.limit:
                log(f"stopped after {len(out.different)} results, the app keeps {query.limit}")
                break
    finally:
        if inspect.isgenerator(found):
            found.close()  # so that its own "finally" runs, whatever the reason to stop


def _where(error: BaseException) -> str:
    """The last line of the author's own files that led to an error."""
    here = os.path.dirname(os.path.abspath(__file__))
    for frame in reversed(traceback.extract_tb(error.__traceback__)):
        path = os.path.abspath(frame.filename)
        if path.startswith(here + os.sep) and path != os.path.abspath(__file__) and os.path.isfile(path):
            return f"{os.path.relpath(path, here)}:{frame.lineno}: "
    return ""


def _explain(error: BaseException, has_key: bool) -> Failed:
    """What an error means. Knows urllib and the usual shape of requests and httpx, without needing them."""
    if isinstance(error, Failed):
        return error
    # Never include the URL in an error, it may contain a key.
    reply = getattr(error, "response", None)
    status = getattr(reply, "status_code", None) or getattr(error, "code", None)
    if isinstance(status, int) and 400 <= status < 600:
        headers = getattr(reply, "headers", None) or getattr(error, "headers", None) or {}
        wait = str(headers.get("Retry-After") or "").strip()
        code = {401: "bad_key" if has_key else "needs_key", 403: "refused", 408: "timed_out", 429: "rate_limited"}
        kind = "unavailable" if status >= 500 else code.get(status, "script_failed")
        return Failed(kind, f"HTTP {status}", int(wait) if wait.isdecimal() else None)
    names = {c.__name__ for c in type(error).__mro__}
    reason = getattr(error, "reason", None)
    if names & {"TimeoutError", "timeout", "Timeout", "TimeoutException"} or isinstance(reason, TimeoutError):
        return Failed("timed_out")
    if names & {"URLError", "ConnectionError", "TransportError", "gaierror"}:
        return Failed("unavailable", type(reason or error).__name__)
    return Failed("script_failed", f"{_where(error)}{type(error).__name__}: {error}")


def _attempt(query: Query, out: _Out) -> bool:
    """Runs a lookup and says how it ended."""
    try:
        _run(query, out)
    except KeyboardInterrupt:
        raise
    except BaseException as error:  # also sys.exit, which would end the script without a word
        failed = _explain(error, query.key is not None)
        if failed is not error:
            traceback.print_exc()
        message: dict[str, Any] = {"type": "error", "code": failed.code, "text": failed.text[:300]}
        if failed.retry_after is not None:
            message["retry_after"] = min(max(int(failed.retry_after), 0), 2**32 - 1)
        out.write(message)
        return False
    out.write({"type": "done"})
    return True


def _line(message: dict[str, Any]) -> bytes:
    # Lone surrogates from broken replies can't be encoded as UTF-8.
    whole = json.dumps(message, ensure_ascii=False, allow_nan=False)
    return whole.encode("utf-16-le", "surrogatepass").decode("utf-16-le", "replace").encode() + b"\n"


class _Input:
    """Reads lines without the locks of Python's own files, which a waiting thread would hold at the end."""

    def __init__(self, file: int) -> None:
        self.file, self.rest = file, b""

    def message(self) -> Optional[dict[str, Any]]:
        """The next message, or nothing if there will be no more."""
        while b"\n" not in self.rest:
            more = os.read(self.file, 65536)
            if not more:
                break
            self.rest += more
        line, _, self.rest = self.rest.partition(b"\n")
        return json.loads(line) if line.strip() else None


_note: Optional[Callable[[str], None]] = None


def log(text: Any) -> None:
    """Says something that is shown in the test and in the evidence, but is no result."""
    if _note is None:
        print(text, file=sys.stderr, flush=True)
    else:
        _note(str(text))


def _serve() -> None:
    """Talks to the app."""
    global _note
    sys.stdout.flush()
    # Reserve stdout for messages: redirect prints, including those of child processes, to stderr. Child
    # processes must not read our stdin either.
    output, source = os.fdopen(os.dup(1), "wb"), _Input(os.dup(0))
    os.dup2(2, 1)
    empty = os.open(os.devnull, os.O_RDONLY)
    os.dup2(empty, 0)
    os.close(empty)
    lock = threading.Lock()

    def write(message: dict[str, Any]) -> None:
        line = _line(message)
        try:
            with lock:
                output.write(line)
                output.flush()
        except OSError:
            os._exit(1)  # nobody listens any more

    _note = lambda text: write({"type": "log", "text": text})
    question: Optional[dict[str, Any]] = None
    while question is None:
        message = source.message()
        if message is None or message.get("type") == "cancel":
            return
        if message.get("type") == "hello":
            write({"type": "ready", "protocol": PROTOCOL})
        elif message.get("type") == "run":
            question = message

    def listen() -> None:
        while (message := source.message()) is not None:
            if message.get("type") == "cancel":
                threading.Timer(GRACE, os._exit, [1]).start()  # if it waits for something and does not notice
                _thread.interrupt_main()
                return

    threading.Thread(target=listen, daemon=True).start()
    about = question["input"]
    query = Query(
        type=about["type"],
        value=about["value"],
        params=question.get("params") or {},
        limit=question.get("limit") or 500,
        key=question.get("key"),
        register=about.get("register"),
        number=about.get("number"),
    )
    try:
        ended_well = _attempt(query, _Out(write))
    except KeyboardInterrupt:
        os._exit(1)  # the app asked for it, and knows what was said so far
    sys.stdout.flush()
    sys.stderr.flush()
    if not ended_well:
        sys.exit(1)


def _try(arguments: argparse.Namespace) -> bool:
    """Looks something up without the app, and shows what it would get."""
    params = {}
    for given in arguments.param:
        name, equals, value = given.partition("=")
        if not equals:
            sys.exit(f"write --param name=value, not {given}")
        params[name] = value
    register, colon, number = (arguments.number or "").partition(":")
    if arguments.number and not (register and colon and number):
        sys.exit("write --number register:number, such as gb:01234567")
    kind, value = arguments.attempt
    key = getpass.getpass("Key: ") if arguments.key else None
    query = Query(kind, value, params, arguments.limit, key, register or None, number or None)
    names = {"input": value}

    def show(m: dict[str, Any]) -> None:
        if arguments.messages:
            print(_line(m).decode(), end="")
            return
        more = {k: v for k, v in m.items() if k in ("confidence", "valid_from", "valid_to", "share", "register", "number")}
        tail = f"   {', '.join(f'{k} {v}' for k, v in more.items())}" if more else ""
        if m["type"] == "entity":
            names[m["id"]] = m["value"]
            ends = (m["value"], value) if m.get("reverse") else (value, m["value"])
            arrow = f"{ends[0]} --{m['relation']}--> {ends[1]}" if "relation" in m else m["value"]
            print(f"{arrow}   ({m['kind']}){tail}")
            for name, facts in m.get("properties", {}).items():
                print(f"    {name}: {', '.join(facts) if isinstance(facts, list) else facts}")
        elif m["type"] == "link":
            print(f"{names[m['from']]} --{m['relation']}--> {names[m['to']]}{tail}")
        elif m["type"] == "property":
            print(f"{names[m['of']]}: {m['name']} = {m['value']}{tail}")
        elif m["type"] == "error":
            print(f"Failed: {m['code']}{': ' if m['text'] else ''}{m['text']}")

    out = _Out(show)
    ended_well = _attempt(query, out)
    if ended_well and not arguments.messages:
        print(f"Done. Results: {len(out.different)}")
    return ended_well


def run() -> None:
    """Starts the script. Call it at the end."""
    if len(sys.argv) == 1 and not (sys.stdin and sys.stdin.isatty()):
        _serve()
        return
    parser = argparse.ArgumentParser(description="A script for the OSINT graph app, which starts it by itself. To try it here:")
    parser.add_argument("--try", dest="attempt", nargs=2, metavar=("TYPE", "VALUE"), required=True, help="look up a value, such as: --try domain example.com")
    parser.add_argument("--param", action="append", default=[], metavar="NAME=VALUE", help="a setting of the source, as often as needed")
    parser.add_argument("--number", metavar="REGISTER:NUMBER", help="the official number of a person or company")
    parser.add_argument("--limit", type=int, default=500, help="the most results that are of use")
    parser.add_argument("--key", action="store_true", help="ask for a key")
    parser.add_argument("--messages", action="store_true", help="show the messages as the app gets them")
    arguments = parser.parse_args()
    for stream in (sys.stdout, sys.stderr):
        stream.reconfigure(encoding="utf-8", errors="replace")  # type: ignore[union-attr]
    try:
        sys.exit(0 if _try(arguments) else 1)
    except KeyboardInterrupt:
        sys.exit(1)
