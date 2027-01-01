"""Looks a domain or a company up in a table of your own. Nothing leaves your computer.

Try it: python main.py --try domain harbour.example
"""

import csv
import os

import osint_script as osint

COLUMNS = {"domain", "company", "register", "number", "country", "owner", "share", "since"}


def rows(query):
    """The table of the setting "table", or the made-up one beside this file."""
    path = query.params.get("table") or os.path.join(os.path.dirname(os.path.abspath(__file__)), "table.csv")
    try:
        with open(path, encoding="utf-8-sig", newline="") as file:
            table = csv.DictReader(file)
            missing = COLUMNS - set(table.fieldnames or ())
            if missing:
                raise osint.Failed(text=f"the table has no column {', '.join(sorted(missing))}")
            yield from table
    except OSError as error:
        raise osint.Failed("unavailable", f"cannot read the table: {error.strerror}")


def company(row, relation=None):
    return osint.Entity(
        "company",
        row["company"],
        relation=relation,
        register=row["register"] or None,
        number=(row["number"] or None) if row["register"] else None,
        properties={"country": row["country"] or None},
    )


def owner(row, of):
    """Who owns it. People have no number here, so the app never takes two of one name for the same."""
    if row["owner"]:
        person = osint.Entity("person", row["owner"])
        yield osint.Link(of, person, "owned_by", share=row["share"] or None, valid_from=row["since"] or None)


@osint.lookup("domain")
def by_domain(query):
    for row in rows(query):
        if row["domain"].casefold() == query.value.casefold():
            found = company(row, relation="registrant")
            yield found
            yield from owner(row, found)


@osint.lookup("company")
def by_company(query):
    if not query.number:
        raise osint.Failed("not_accepted", "only a company with an official number, a name can belong to many")
    for row in rows(query):
        if (row["register"], row["number"]) == (query.register, query.number):
            if row["domain"]:
                yield osint.Entity("domain", row["domain"], relation="registrant", reverse=True)
            yield from owner(row, query)


osint.run()
