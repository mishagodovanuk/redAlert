# Scripts of your own

A source of the kind **Script** starts a program on your computer and adds what it finds to the graph. It can be written in any language. The app and the script talk by text: **one JSON message in a line**, in UTF-8.

> The protocol is experimental until version 1.0 of the app. It can still change.

**For Python there is a helper** that does all of this for you: see [Write a source in Python](scripts-python.md). The app can save a template for it: **Start from a template…** in the editor. This page describes what happens underneath, for other languages. The messages are also described for programs, as a JSON Schema: [scripts.schema.json](scripts.schema.json).

## Before you start: what a script may do

A script is **not** kept in a cage. It has all the rights that you have: it can read, change and delete your files, and use the internet. The proxy set in the app does not cover it. Allow only what you wrote yourself or fully trust.

## Set it up

1. Make a folder that holds only the script and what it needs.
2. In the app: **Sources**, **New source**, **Run a program of your own**.
3. In the tab **Input**, choose what it accepts, such as Domain.
4. In the tab **Request**, enter:

| Field | Example | |
|---|---|---|
| Folder | `C:\scripts\subdomains` | The complete path. The script runs in it |
| Program | `python` | A name that is found in `PATH`, or a path. One that is not complete starts at the folder. Batch files (`.bat`, `.cmd`) are refused |
| Arguments | `main.py` | One in a line, always the same. The value and the key are never put here |

5. Save, and press **Allow…** under **Permission**. Your system asks you, not the page of the app.
6. Enter a sample value and press **Run test**.

**If any file in the folder, the command or the name of the key changes, the script may not run until you allow it again.** So a script must not write into its own folder. Programs outside the folder, such as Python itself and its installed packages, are not watched.

The folder may hold up to 5,000 files and 200 MB, and no links to other places. A Python virtual environment usually has such links, so keep it elsewhere and enter the path of its `python` as the program.

## A complete example

`main.py`, which looks up the addresses of a domain. It is written in Python without the helper, so that every message can be seen:

```python
import json
import socket
import sys


def say(**message):
    print(json.dumps(message), flush=True)


for line in sys.stdin:
    message = json.loads(line)
    if message["type"] == "hello":
        say(type="ready", protocol=1)
    elif message["type"] == "run":
        name = message["input"]["value"]
        try:
            found = {a[4][0] for a in socket.getaddrinfo(name, None)}
        except socket.gaierror:
            found = set()
        for address in sorted(found)[: message["limit"]]:
            say(type="entity", kind="ip", value=address, relation="resolves_to")
        say(type="done")
        break
    elif message["type"] == "cancel":
        break
```

## How a lookup goes

| | From the app | From the script |
|---|---|---|
| 1 | `{"type":"hello","protocol":1}` | |
| 2 | | `{"type":"ready","protocol":1}` |
| 3 | `{"type":"run","input":{…},"params":{…},"limit":500,"key":"…"}` | |
| 4 | | what it finds, line by line |
| 5 | | `{"type":"done"}` |

The script is started anew for every value and ends after `done`. Finding nothing is no error: only say `done`.

**Everything on the standard output must be a message.** Write notes for yourself to the standard error output. The end of it is shown in the test.

### What the app sends

**`hello`** has the version of the protocol. **`run`** has:

| Field | |
|---|---|
| `input.type` | The type of what is looked up, such as `domain` |
| `input.value` | Its value. The steps under "Input" have been applied |
| `input.register`, `input.number` | Only for a person or company known by an official number |
| `params` | The extra settings of the source, all as text |
| `limit` | The most results that are of use |
| `key` | Only if the source has a key, and one is saved |

**`cancel`** means: stop. The script has two seconds to end by itself.

### What the script sends

**`ready`** has to come first. The key is sent only after it.

**`entity`** is something that was found:

| Field | | |
|---|---|---|
| `kind` | needed | `domain`, `ip`, `asn`, `netblock`, `url`, `certificate`, `email`, `username`, `account`, `person`, `company`, `address`, `location`, `phone`, `file_hash`, `malware`, `vulnerability`, or a type of your own |
| `value` | needed | One that does not fit its type, such as an address that is none, is left out without an error |
| `relation` | | How it is linked with what was looked up. Without it, it is added without a link |
| `reverse` | | `true` if the link goes from the found one to what was looked up |
| `id` | | Any name, to use it in later messages. Not `input`, and each only once |
| `properties` | | Facts about it: `{"port": [22, 443], "open": true}` |
| `register`, `number` | | For a person or company: who gives out the number, and the number. Without them, the same name in another lookup is somebody else |

**`link`** joins two things: `from` and `to` are the `id` of an earlier entity, or `input`. `relation` is needed.

**`property`** adds one fact: `of` is an `id` or `input`, with `name` and `value`.

These three can also have:

| Field | |
|---|---|
| `confidence` | `possible`, `likely` (if it is left out) or `confirmed` |
| `valid_from`, `valid_to` | When it was true, such as `2026-01-31` |
| `share` | Not for `property`. How much is owned, in percent: `"25-50"` or `75` |

**`error`** ends the lookup. What was found before is kept.

| `code` | |
|---|---|
| `needs_key`, `bad_key` | The key is missing or wrong |
| `not_accepted` | It cannot do anything with this value |
| `rate_limited` | Too many requests. `retry_after` can say for how many seconds |
| `refused`, `unavailable`, `timed_out` | The other side does not want to, is down, or is too slow |
| anything else | Shown as a failure of the script |

`text` can say more, in up to 300 characters.

**`log`** has a `text` that is shown only in the test and in the evidence.

**`done`** ends the lookup well. Without it, the lookup counts as failed.

Messages and fields that are not known are ignored. A line that is no message, or that lacks something needed, ends the lookup with the number of that line.

## Limits

- **Time:** 5 minutes at most, set in the tab **Limits**. A few seconds of it are kept for ending the script.
- **Output:** as large as the source allows, 10 MB if nothing else is set.
- **Everything it started ends with it.** Nothing can go on running after the lookup.
- **Results appear at the end,** not one by one.
- **Few settings of your system are passed on,** such as `PATH`, `HOME` and `TEMP`. Keys that other programs keep in such settings are not.
- **For Python** the app sets UTF-8, sends every line at once, and keeps it from writing `__pycache__` into the folder.

## Sharing a script

"Export" gives a source as YAML, without the folder and without permission. Whoever imports it enters their own folder and is asked like you were. The updates of the project never contain a script.
