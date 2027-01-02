# Write a source in Python

With one small file, a Python function becomes a source of the app. You need Python 3.9 or newer and nothing else. For other languages, or to see what happens underneath, read [scripts.md](scripts.md).

> Experimental until version 1.0 of the app. It can still change.

**A script has all the rights that you have.** The app asks you before it runs, but does not keep it in a cage. Allow only what you wrote yourself or fully trust.

## Your first script in five steps

1. **Make a source from the template.** In the app: **Sources**, **New source**, **Run a program of your own**. In the tab **Request**, press **Start from a template…**, choose **Empty template** and an empty folder of your own, such as `C:\scripts\lookalikes`. The app saves these files there and fills in the fields of the source:

   | File | |
   |---|---|
   | `main.py` | Your script. This is the one you change |
   | `osint_script.py` | The helper. Leave it as it is |
   | `source.yaml` | The same source as a file, to share it with others |

   Files that are already there are never overwritten. If the app says that Python was not found, install it from python.org and start the app again. Press **Save source**.

2. **Write what it does.** Replace `main.py` with this. It lists domains that are easily taken for another one, because two letters are swapped:

   ```python
   import osint_script as osint


   @osint.lookup("domain")
   def lookalikes(query):
       name, dot, ending = query.value.partition(".")
       for i in range(len(name) - 1):
           other = name[:i] + name[i + 1] + name[i] + name[i + 2:]
           if other != name:
               yield osint.Entity("domain", other + dot + ending, relation="looks_like", confidence="possible")


   osint.run()
   ```

3. **Try it without the app,** in a terminal in that folder:

   ```sh
   python main.py --try domain example.com
   ```

   ```text
   example.com --looks_like--> xeample.com   (domain)   confidence possible
   ...
   Done. Results: 6
   ```

4. **Allow it.** Back in the app, press **Allow…** and answer the question of your system. Enter a sample value and run a test.

5. **Use it.** The source is now in the menu of every domain in your graph.

When you change any file in the folder, the app asks again. So write and try the script in the terminal first.

### Without the button

- **The command line** does the same: `osint-cli --cases ./cases --folder C:\scripts\lookalikes '{"op":"script.template","args":{"template":"empty","language":"en"}}'`. The other templates are `own_table` and `page_title`. The answer holds the source, ready for `source.add`.
- **By hand:** copy the folder [`scripts/python/template`](../scripts/python/template). Under **Sources**, choose **Import**, then **From files**, and pick `source.yaml`. Enter the complete path of your folder in the tab **Request**, and switch the source on.

## What your function gets

`query` is what is looked up:

| | |
|---|---|
| `query.type` | Its type, such as `"domain"` |
| `query.value` | Its value, such as `"example.com"` |
| `query.params` | The extra settings of the source, always texts. Use `query.params.get("depth", "2")` |
| `query.limit` | The most results that the app keeps |
| `query.key` | The key of the source, or `None` |
| `query.register`, `query.number` | For a person or company known by an official number |

One function can take several types: `@osint.lookup("domain", "ip")`. A script can have several functions for different types. `@osint.lookup()` takes all that no other function takes. The types also have to be chosen in the tab **Input** of the source.

## What your function yields

Finding nothing is no error: yield nothing.

### `osint.Entity(kind, value, …)`: something that was found

```python
yield osint.Entity(
    "ip",
    "192.0.2.1",
    relation="resolves_to",
    properties={"open_port": [22, 443], "country": "UA"},
    valid_from="2026-01-31",
)
```

| | |
|---|---|
| `kind` | `domain`, `ip`, `asn`, `netblock`, `url`, `certificate`, `email`, `username`, `account`, `person`, `company`, `address`, `location`, `phone`, `file_hash`, `malware`, `vulnerability`, or one of your own |
| `value` | One that does not fit its type, such as an address that is none, is left out by the app without an error |
| `relation` | How it is linked with what was looked up. Without it, there is no link |
| `reverse=True` | The link goes from the found one to what was looked up |
| `properties` | Facts about it. A list gives several values, and `None` is left out |
| `register`, `number` | For a person or company: who gives out the number, and the number. Without a number, the app takes the same name in two lookups for two different ones |

### `osint.Link(start, end, relation)`: a link between two results

`start` and `end` are entities, or `query` for what was looked up. An entity that only appears in a link is added by itself.

```python
company = osint.Entity("company", "Harbour Example Ltd", relation="registrant")
person = osint.Entity("person", "Ada Example")
yield osint.Link(company, person, "owned_by", share="25-50")
```

### `osint.Property(of, name, value)`: one more fact

```python
yield osint.Property(query, "title", "Example Domain")
```

### What all three can say

| | |
|---|---|
| `confidence` | `"possible"`, `"likely"` or `"confirmed"`. Without it, the app takes `likely`. Use `confirmed` only if the source itself is the authority |
| `valid_from`, `valid_to` | When it was true: a `date`, a `datetime`, or a text such as `"2026-01-31"`. If only the month or year is known, say just that: `"2026-01"` or `"2026"`. One that cannot be read, such as `"03/04/2026"`, is left out by the app |
| `share` | For entities with a relation, and for links: how much is owned, in percent, such as `75` or `"25-50"` |

Relations and properties that the app knows are shown in the language of the user, such as `resolves_to`, `owned_by`, `registrant`, `redirects_to`, `title`, `country` and `status`. All others are shown as you write them, with a space for every `_`.

## When something goes wrong

Say so with `osint.Failed`. What was found before is kept.

```python
raise osint.Failed("not_accepted", "only domains that end in .example")
```

| Code | |
|---|---|
| `needs_key`, `bad_key` | The key is missing or wrong |
| `not_accepted` | It cannot do anything with this value |
| `rate_limited` | Too many requests. `retry_after=60` says for how many seconds |
| `refused`, `unavailable`, `timed_out` | The other side does not want to, is down, or is too slow |
| `script_failed` | Anything else |

**Never let a failure look like nothing found.** Somebody could conclude that a person or company is not on a list. So do not hide errors with `except: pass`. If you do not catch an error, the helper reports it for you:

- Errors of `urllib`, `requests` and `httpx` become the right code: 401 is `bad_key`, 429 is `rate_limited`, 500 and above is `unavailable`, and no answer in time is `timed_out`. With `requests` and `httpx`, call `reply.raise_for_status()`.
- Everything else is `script_failed`, with the file and line of your script. The whole error is shown in the test of the source.

## Asking a service with a key

```python
import json
import urllib.parse
import urllib.request

import osint_script as osint


@osint.lookup("ip")
def reputation(query):
    if not query.key:
        raise osint.Failed("needs_key")
    address = "https://api.example.com/v1/ip/" + urllib.parse.quote(query.value, safe="")
    request = urllib.request.Request(address, headers={"Authorization": f"Bearer {query.key}"})
    with urllib.request.urlopen(request, timeout=20) as reply:
        answer = json.load(reply)
    for name in answer.get("names", []):
        yield osint.Entity("domain", name, relation="host_name")


osint.run()
```

Choose the key in the tab **Auth** of the source. The app gives it to the script only after you allowed that. To try it in the terminal, add `--key`, and you are asked for it.

- **Never write a key into the script,** and do not take it as an argument: other programs can see arguments.
- **Always set a time limit** for requests.
- **`quote` every value** that becomes a part of an address.
- The proxy set in the app does not cover scripts.

Many services need no script: the kind **HTTP API** does the same without code, and is safer.

## Good to know

- **`print` is safe.** What your script or a program it starts prints goes to the notes of the test, never into the results. `osint.log("…")` is also kept with the evidence. Do not print before `osint.run()` is called.
- **`input()` gets nothing.** Nobody could answer.
- **Do not write into your own folder.** That counts as a change, and the app asks again. Keep data that changes elsewhere, and enter its path as an extra setting.
- **Packages** such as `requests` have to be installed in the Python that you entered as the program. For a virtual environment, keep it outside the folder and enter the path of its `python`.
- **It stops by itself** when the user cancels. If you have to tidy up, use `try` and `finally`, and be quick: there are about two seconds.
- **Far too many results** end your function: after twice as many as `query.limit`.
- **Other limits,** such as 5 minutes and 10 MB, are in [scripts.md](scripts.md#limits).

## Try it in the terminal

| | |
|---|---|
| `python main.py --try domain example.com` | Looks up one value |
| `--param depth=3` | One of the extra settings, as often as needed. Those of `source.yaml` are not read here |
| `--number gb:01234567` | The official number of a person or company |
| `--limit 20` | The most results that are of use |
| `--key` | Asks for a key |
| `--messages` | Shows what the app would get, line by line |

## Examples

| Folder | What it shows |
|---|---|
| [`template`](../scripts/python/template) | The smallest useful script: the addresses of a domain |
| [`page-title`](../scripts/python/page-title) | Opening a web page with care: limits for time and size, no way into the local network, and a setting to allow it |
| [`own-table`](../scripts/python/own-table) | Your own CSV file as a source: two types, links between results, shares, dates and official numbers. The data is made up |

Each folder is complete. Copy it, import its `source.yaml` and enter the folder.

## Pass it on

Share the whole folder. The YAML never says that a script is allowed, so whoever gets it is asked like you were. **Read a script of somebody else before you allow it.**
