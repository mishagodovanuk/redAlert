"""What a web page says about itself: its title, its server, where it leads, and the domains it links to.

Try it: python main.py --try url https://example.com/
"""

import ipaddress
import socket
import urllib.error
import urllib.request
from html.parser import HTMLParser
from urllib.parse import urljoin, urlsplit

import osint_script as osint

MOST = 2_000_000  # bytes. What comes after that is not read
SECONDS = 20


def check(address, local):
    """Pages can send us anywhere, also to devices at home. Only the user may want that.

    This stops accidents. A name that changes its address in between can still get past it.
    """
    parts = urlsplit(address)
    if parts.scheme not in ("http", "https") or not parts.hostname:
        raise osint.Failed("not_accepted", "only http and https")
    if local:
        return
    for answer in socket.getaddrinfo(parts.hostname, None):
        if not ipaddress.ip_address(answer[4][0].partition("%")[0]).is_global:
            raise osint.Failed("refused", "the page is in a local network. Set local to yes if you want that")


class Redirects(urllib.request.HTTPRedirectHandler):
    def __init__(self, local):
        self.local = local

    def redirect_request(self, request, reply, code, message, headers, address):
        check(address, self.local)
        return super().redirect_request(request, reply, code, message, headers, address)


class Page(HTMLParser):
    def __init__(self):
        super().__init__()
        self.title, self.links, self.in_title = "", [], False

    def handle_starttag(self, tag, attributes):
        self.in_title = tag == "title" and not self.title
        if tag == "a":
            self.links.append(dict(attributes).get("href") or "")

    def handle_endtag(self, tag):
        self.in_title = False

    def handle_data(self, text):
        if self.in_title:
            self.title += text


@osint.lookup("url")
def look_at(query):
    local = query.params.get("local") == "yes"
    check(query.value, local)
    opener = urllib.request.build_opener(Redirects(local))
    request = urllib.request.Request(query.value, headers={"User-Agent": "osint-script-example"})
    try:
        reply = opener.open(request, timeout=SECONDS)
    except urllib.error.HTTPError as error:
        if error.code not in (404, 410):
            raise  # the helper knows what the usual numbers mean
        yield osint.Property(query, "status", error.code)
        return
    with reply:
        body = reply.read(MOST)
        kind = reply.headers.get_content_type()
        letters = reply.headers.get_content_charset() or "utf-8"
        server = reply.headers.get("Server")
        address = reply.url

    page = query
    if address != query.value:
        page = osint.Entity("url", address, relation="redirects_to", confidence="confirmed")
        yield page
    yield osint.Property(page, "status", reply.status, confidence="confirmed")
    if server:
        yield osint.Property(page, "software", server)
    if kind != "text/html":
        osint.log(f"no web page but {kind}")
        return

    try:
        text = body.decode(letters, "replace")
    except LookupError:  # it names letters that do not exist
        text = body.decode("utf-8", "replace")
    parser = Page()
    parser.feed(text)
    if parser.title.strip():
        yield osint.Property(page, "title", " ".join(parser.title.split()), confidence="confirmed")

    own = urlsplit(address).hostname
    seen = set()
    for link in parser.links:
        try:
            host = urlsplit(urljoin(address, link)).hostname
        except ValueError:
            continue  # no address at all
        if host and host != own and host not in seen:
            seen.add(host)
            yield osint.Link(page, osint.Entity("domain", host), "links_to", confidence="confirmed")


osint.run()
