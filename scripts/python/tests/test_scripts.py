"""Starts scripts as the app does. Usage: python -m unittest discover scripts/python/tests

If SCRIPT_MESSAGES names a file, every line that was said is added to it, to be checked against the schema.
"""

import http.server
import json
import os
import re
import subprocess
import sys
import tempfile
import textwrap
import threading
import time
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
HELPER = ROOT / "template" / "osint_script.py"
SETTINGS = {**os.environ, "PYTHONUTF8": "1", "PYTHONUNBUFFERED": "1", "PYTHONDONTWRITEBYTECODE": "1"}


def question(kind, value, **more):
    about = {k: more.pop(k) for k in ("register", "number") if k in more}
    return {"type": "run", "input": {"type": kind, "value": value, **about}, "params": {}, "limit": 500, **more}


def keep(said):
    if os.environ.get("SCRIPT_MESSAGES"):
        with open(os.environ["SCRIPT_MESSAGES"], "ab") as file:
            file.write(said)


def start(folder):
    return subprocess.Popen([sys.executable, "main.py"], cwd=folder, env=SETTINGS, stdin=-1, stdout=-1, stderr=-1)


def ask(folder, run):
    """Everything a script says to one question, without the first message, and its notes."""
    lines = b"".join(json.dumps(m).encode() + b"\n" for m in ({"type": "hello", "protocol": 1}, run))
    said, notes = start(folder).communicate(lines, timeout=30)
    keep(said)
    messages = [json.loads(line) for line in said.splitlines()]
    assert messages[0] == {"type": "ready", "protocol": 1}, messages
    return messages[1:], notes.decode()


class Written(unittest.TestCase):
    """Small scripts that are written for one test."""

    def script(self, body, first=""):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        Path(folder.name, "osint_script.py").write_bytes(HELPER.read_bytes())
        whole = "import osint_script as osint\n" + textwrap.dedent(first)
        whole += '@osint.lookup("domain")\ndef look_up(query):\n' + textwrap.indent(textwrap.dedent(body), "    ")
        Path(folder.name, "main.py").write_text(whole + "\nosint.run()\n", encoding="utf-8")
        return folder.name

    def says(self, body, first="", **more):
        return ask(self.script(body, first), question("domain", "example.com", **more))

    def fails(self, body, **more):
        messages, notes = self.says(body, **more)
        self.assertEqual(messages[-1]["type"], "error", messages)
        return messages[-1], notes

    def test_everything_that_can_be_said(self):
        said, notes = self.says("""
            import datetime
            ip = osint.Entity("ip", "192.0.2.1", relation="resolves_to", valid_from=datetime.date(2026, 1, 2),
                              properties={"port": [22, None, 443], "open": True, "city": None})
            firm = osint.Entity("company", "Приклад 🌍", register="gb", number=123, confidence="possible")
            yield ip
            yield osint.Link(firm, ip, "uses", share="25-50")
            yield osint.Link(query, firm, "registrant")
            yield osint.Property(query, "note", 5, confidence="confirmed")
            yield ip
            osint.log(query.params["depth"])
        """, params={"depth": "2"})
        self.assertEqual(said, [
            {"type": "entity", "id": "1", "kind": "ip", "value": "192.0.2.1", "relation": "resolves_to",
             "valid_from": "2026-01-02", "properties": {"port": ["22", "443"], "open": "true"}},
            {"type": "entity", "id": "2", "kind": "company", "value": "Приклад 🌍", "register": "gb", "number": "123",
             "confidence": "possible"},
            {"type": "link", "from": "2", "to": "1", "relation": "uses", "share": "25-50"},
            {"type": "link", "from": "input", "to": "2", "relation": "registrant"},
            {"type": "property", "of": "input", "name": "note", "value": "5", "confidence": "confirmed"},
            {"type": "log", "text": "2"},
            {"type": "done"},
        ])
        self.assertEqual(notes, "")

    def test_what_is_printed_never_reaches_the_app(self):
        said, notes = self.says("""
            import os, subprocess, sys
            print("printed")
            os.write(1, b"written\\n")
            subprocess.run([sys.executable, "-c", "import sys; print('child', repr(sys.stdin.read()))"], check=True)
            yield osint.Entity("ip", "192.0.2.1")
        """)
        self.assertEqual([m["type"] for m in said], ["entity", "done"])
        for text in ("printed", "written", "child ''"):
            self.assertIn(text, notes)

    def test_nothing_found_is_no_error(self):
        for body in ("return None", "return []", "return\nyield", "yield from ()"):
            self.assertEqual(self.says(body)[0], [{"type": "done"}], body)
        self.assertEqual(len(self.says('return osint.Entity("ip", "192.0.2.1")')[0]), 2)

    def test_broken_text_becomes_whole(self):
        said, _ = self.says(r'yield osint.Entity("username", "a\ud800b\ud83c\udf0d" + chr(0x2028) + "\n")')
        self.assertEqual(said[0]["value"], "a\ufffdb🌍\u2028\n")

    def test_mistakes_name_the_line_and_keep_what_was_found(self):
        for mistake, text in [
            ('osint.Entity("ip", None)', "the value is None"),
            ('osint.Entity("IP", "x")', "small letters"),
            ('osint.Entity("ip", ["x"])', "not list"),
            ('osint.Entity("ip", "x", confidence="sure")', "possible, likely, confirmed"),
            ('osint.Entity("ip", "x", reverse=True)', "need a relation"),
            ('osint.Entity("ip", "x", register="gb", number=1)', "only a person"),
            ('osint.Entity("company", "x", number=1)', "needs the register"),
            ('osint.Entity("company", "x", register="a:b", number=1)', "no :"),
            ('osint.Link("a", query, "x")', "not str"),
            ('osint.Link(query, query, "")', "not empty"),
            ('osint.Property(query, "x", None)', "x is None"),
            ('{"kind": "ip"}', "not dict"),
            ("[][1]", "IndexError"),
        ]:
            with self.subTest(mistake):
                said, notes = self.says(f'yield osint.Entity("ip", "192.0.2.1")\nyield {mistake}')
                self.assertEqual([m["type"] for m in said], ["entity", "error"])
                self.assertEqual(said[1]["code"], "script_failed")
                self.assertIn(text, said[1]["text"])
                if "dict" not in text:
                    self.assertTrue(said[1]["text"].startswith("main.py:5: "), said[1])
                self.assertIn("Traceback", notes)

    def test_failures_are_explained_without_the_address(self):
        http_error = 'import urllib.error\nraise urllib.error.HTTPError("https://x.example/?key=S3cret", {}, "", {}, None)'
        requests_like = """
            class HTTPError(OSError):
                pass
            error = HTTPError("429 for url https://x.example/?key=S3cret")
            error.response = type("Reply", (), {"status_code": 429, "headers": {"Retry-After": "7"}})()
            raise error
        """
        for body, more, code in [
            (http_error.format(401, "{}"), {"key": "k"}, "bad_key"),
            (http_error.format(401, "{}"), {}, "needs_key"),
            (http_error.format(403, "{}"), {}, "refused"),
            (http_error.format(404, "{}"), {}, "script_failed"),
            (http_error.format(503, "{'Retry-After': 'Wed, 21 Oct 2026 07:28:00 GMT'}"), {}, "unavailable"),
            (requests_like, {}, "rate_limited"),
            ("raise TimeoutError", {}, "timed_out"),
            ("import urllib.error\nraise urllib.error.URLError(TimeoutError())", {}, "timed_out"),
            ("raise ConnectionResetError", {}, "unavailable"),
            ("class ConnectTimeout(type('Timeout', (OSError,), {})): pass\nraise ConnectTimeout", {}, "timed_out"),
            ('raise osint.Failed("not_accepted", "x" * 999)', {}, "not_accepted"),
            ('raise osint.Failed("rate_limited", retry_after=1.5)', {}, "rate_limited"),
            ('raise osint.Failed("rate_limit")', {}, "script_failed"),
            ("raise SystemExit(3)", {}, "script_failed"),
        ]:
            with self.subTest(body):
                error, _ = self.fails(body, **more)
                self.assertEqual(error["code"], code)
                self.assertLessEqual(len(error["text"]), 300)
                self.assertNotIn("S3cret", error["text"])
        self.assertEqual(self.fails(requests_like)[0]["retry_after"], 7)

    def test_it_ends_when_there_is_far_more_than_is_of_use(self):
        body = """
            import itertools
            for n in itertools.count():
                yield osint.Entity("username", "same")
                yield osint.Entity("username", f"user{n}")
        """
        said, _ = self.says(body, limit=5)
        different = {m["value"] for m in said if m["type"] == "entity"}
        self.assertEqual((len(different), said[-1]["type"]), (11, "done"))
        self.assertIn("the app keeps 5", said[-2]["text"])

    def test_it_can_always_tidy_up(self):
        for rest, limit in [("while True: yield osint.Entity('ip', f'192.0.2.{n}'); n += 1", 2), ("yield 5", 500)]:
            _, notes = self.says(f"n = 0\ntry:\n    {rest}\nfinally:\n    print('tidy')", limit=limit)
            self.assertIn("tidy", notes)

    def test_only_types_it_takes(self):
        folder = self.script("yield from ()")
        said, _ = ask(folder, question("ip", "192.0.2.1"))
        self.assertEqual((said[0]["code"], said[0]["text"]), ("not_accepted", "this script takes domain"))

    def test_lookups_that_cannot_work_are_refused_at_once(self):
        for first in ("@osint.lookup\ndef a(q): pass\n", '@osint.lookup("ip")\nasync def a(q): pass\n',
                      '@osint.lookup("domain")\ndef a(q): pass\n'):
            process = start(self.script("pass", first))
            said, notes = process.communicate(b"", timeout=30)
            self.assertEqual(said, b"")
            self.assertRegex(notes.decode(), "with brackets|cannot be async|two lookups for domain")
            self.assertEqual(process.returncode, 1)

    def test_it_stops_when_it_is_told_to(self):
        for wait, most in [("while True: time.sleep(0.01)", 1.4), ("time.sleep(20)", 1.95),
                           ("try:\n    for n in range(9999): yield osint.Property(query, 'n', n); time.sleep(0.01)\nfinally: print('tidy')", 1.4),
                           ("while True:\n    try: time.sleep(20)\n    except BaseException: pass", 1.95)]:
            with self.subTest(wait):
                process = start(self.script(f'import time\nyield osint.Entity("ip", "192.0.2.1")\n{wait}'))
                for m in ({"type": "hello", "protocol": 1}, question("domain", "example.com")):
                    process.stdin.write(json.dumps(m).encode() + b"\n")
                process.stdin.flush()
                said = [process.stdout.readline() for _ in range(2)]
                self.assertIn(b"192.0.2.1", said[1])
                began = time.monotonic()
                process.stdin.write(b'{"type":"cancel"}\n')
                process.stdin.flush()
                process.wait(timeout=10)
                self.assertLess(time.monotonic() - began, most)
                self.assertEqual(b"tidy" in process.stderr.read(), "tidy" in wait)
                rest = process.stdout.read()
                self.assertFalse(b'"done"' in rest or b'"error"' in rest, rest)
                for pipe in (process.stdin, process.stdout, process.stderr):
                    pipe.close()

    def test_the_key_is_shown_nowhere_by_accident(self):
        said, notes = self.says("print(query)\nosint.log(query)", key="S3cret")
        self.assertNotIn("S3cret", json.dumps(said) + notes)


class Page(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path == "/old":
            self.send_response(302)
            self.send_header("Location", "/new")
            self.end_headers()
        elif self.path == "/new":
            self.send_response(200)
            self.send_header("Content-Type", "text/html; charset=windows-1251")
            self.end_headers()
            self.wfile.write("""<title> Моя
                сторінка </title><a href="https://one.example/x">1</a><a href="//two.example">2</a><a href="/here">3</a>
                <a href="https://ONE.example/y">4</a><a href="mailto:a@b.example">5</a><a href="http://[">6</a>""".encode("cp1251"))
        else:
            self.send_error({"/away": 404}.get(self.path, 429))

    def log_message(self, *_):
        pass


class Shipped(unittest.TestCase):
    """The template and the examples."""

    def test_every_folder_has_the_same_helper(self):
        copies = list(ROOT.glob("*/osint_script.py"))
        self.assertGreater(len(copies), 2)
        for copy in copies:
            self.assertEqual(copy.read_bytes(), HELPER.read_bytes(), f"copy {HELPER} to {copy.parent}")

    def test_the_template(self):
        said, _ = ask(ROOT / "template", question("domain", "localhost"))
        self.assertIn("127.0.0.1", [m.get("value") for m in said])
        self.assertEqual(said[-1], {"type": "done"})

    def test_the_guide(self):
        guide = (ROOT.parent.parent / "docs" / "scripts-python.md").read_text(encoding="utf-8")
        blocks = [textwrap.dedent(b) for b in re.findall(r"^ *```python\n(.*?)^ *```", guide, re.M | re.S)]
        whole = [b for b in blocks if "osint.run()" in b]
        self.assertEqual((len(whole), len(blocks)), (2, 6))
        with tempfile.TemporaryDirectory() as folder:
            Path(folder, "osint_script.py").write_bytes(HELPER.read_bytes())
            main = Path(folder, "main.py")
            main.write_text(whole[0], encoding="utf-8")
            said, _ = ask(folder, question("domain", "example.com"))
            self.assertEqual((said[0]["value"], len(said)), ("xeample.com", 7))
            main.write_text(whole[1], encoding="utf-8")
            self.assertEqual(ask(folder, question("ip", "192.0.2.1"))[0][0]["code"], "needs_key")
            # Code blocks of the guide, wrapped in functions.
            for block in (b for b in blocks if b not in whole):
                body = "import osint_script as osint\n@osint.lookup()\ndef f(query):\n" + textwrap.indent(block, "    ")
                main.write_text(body + "    yield from ()\nosint.run()\n", encoding="utf-8")
                last = ask(folder, question("domain", "example.com"))[0][-1]
                self.assertNotEqual(last.get("code"), "script_failed", block)

    def test_page_title(self):
        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Page)
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        base = f"http://127.0.0.1:{server.server_port}"

        def look(path, **params):
            return ask(ROOT / "page-title", question("url", base + path, params=params))[0]

        said = look("/old", local="yes")
        self.assertEqual((said[0]["value"], said[0]["relation"]), (base + "/new", "redirects_to"))
        facts = {m["name"]: m["value"] for m in said if m["type"] == "property"}
        self.assertEqual((facts["title"], facts["status"]), ("Моя сторінка", "200"))
        self.assertEqual([m["value"] for m in said if m.get("kind") == "domain"], ["one.example", "two.example"])
        self.assertEqual({m["from"] for m in said if m["type"] == "link"}, {said[0]["id"]})
        self.assertEqual(look("/away", local="yes")[0]["value"], "404")
        self.assertEqual(look("/busy", local="yes")[0]["code"], "rate_limited")
        self.assertEqual(look("/new", local="no")[0]["code"], "refused")

    def test_own_table(self):
        folder = ROOT / "own-table"
        said, _ = ask(folder, question("domain", "harbour.example"))
        self.assertEqual([m["share"] for m in said if m["type"] == "link"], ["25-50", "50-75"])
        said, _ = ask(folder, question("company", "Harbour Example Ltd", register="example", number="00012345"))
        self.assertEqual({m["from"] for m in said if m["type"] == "link"}, {"input"})
        said, _ = ask(folder, question("company", "Harbour Example Ltd"))
        self.assertEqual(said[0]["code"], "not_accepted")
        with tempfile.TemporaryDirectory() as other:
            table = Path(other, "table.csv")
            table.write_text("domain\nx.example\n", encoding="utf-8")
            said, _ = ask(folder, question("domain", "x.example", params={"table": str(table)}))
            self.assertIn("no column company, country", said[0]["text"])

    def test_trying_without_the_app(self):
        def attempt(*arguments):
            command = [sys.executable, "main.py", "--try", *arguments]
            done = subprocess.run(command, cwd=ROOT / "own-table", env=SETTINGS, capture_output=True, stdin=subprocess.DEVNULL, timeout=30)
            return done.returncode, done.stdout.decode().replace("\r\n", "\n")

        code, text = attempt("company", "Harbour Example Ltd", "--number", "example:00012345")
        self.assertEqual(code, 0)
        self.assertIn("harbour.example --registrant--> Harbour Example Ltd", text)
        self.assertIn("Results: 3", text)
        code, text = attempt("domain", "harbour.example", "--messages")
        self.assertEqual(json.loads(text.splitlines()[-1]), {"type": "done"})
        self.assertEqual(attempt("ip", "192.0.2.1"), (1, "Failed: not_accepted: this script takes company, domain\n"))


if __name__ == "__main__":
    unittest.main()
