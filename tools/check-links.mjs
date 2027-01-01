// Checks whether the pages of all link sources still exist. Contacts about 650 sites, so run it rarely.
//
// node tools/check-links.mjs --count   only count
// node tools/check-links.mjs           check, results in target/links.json
//
// One request per page, sequential per site, no cookies, no retry after a refusal. URLs that take a value are
// checked by their front page. The sources themselves are not changed.
import { lookup } from "node:dns/promises";
import { mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { BlockList, isIPv6 } from "node:net";
import path from "node:path";

const root = path.join(import.meta.dirname, "..");
const folder = path.join(root, "sources/osint-framework");
const PAUSE = 2500; // delay between requests to one site
const WAIT = 20000;
const AT_ONCE = 16;
// Sites that have refused automated requests before.
const REFUSED_BEFORE = /(^|\.)(archive\.org|virustotal\.com|abuseipdb\.com)$/;
const AGENT = "Mozilla/5.0 (compatible; link-check/1.0)";

const inside = new BlockList();
for (const [a, n] of [["0.0.0.0", 8], ["10.0.0.0", 8], ["100.64.0.0", 10], ["127.0.0.0", 8], ["169.254.0.0", 16], ["172.16.0.0", 12], ["192.168.0.0", 16], ["224.0.0.0", 3]]) inside.addSubnet(a, n, "ipv4");
for (const [a, n] of [["::", 127], ["fc00::", 7], ["fe80::", 10]]) inside.addSubnet(a, n, "ipv6");

const field = (text, name) => { const m = new RegExp(`^${name}: (".*")$`, "m").exec(text); return m ? JSON.parse(m[1]) : null; };
const pages = readdirSync(folder).filter((f) => f.endsWith(".yaml")).map((f) => {
  const text = readFileSync(path.join(folder, f), "utf8");
  const link = field(text, "link");
  const url = link.includes("{{") ? field(text, "website") ?? new URL(link.split("{{")[0]).origin : link;
  return { id: f.slice(0, -5), name: field(text, "name"), link, url, front: link.includes("{{") };
});

const site = (host) => host.replace(/^www\./, "").split(".").slice(-2).join(".");
const SALE = /domain (name )?(is |may be )?(available )?for sale|buy this domain|this domain is parked|parked (free|domain)|hugedomains|sedoparking|dan\.com\/buy|domain has expired|account (has been )?suspended/i;

// Expired domains are often taken over by gambling sites, which only the title reveals.
const BETTING = /casino|togel|\bslots?\b|\bjudi\b|\bjoker ?\d|คาสิโน|казино|ставок/i;

async function ask(first) {
  const steps = [];
  let url = first;
  const signal = AbortSignal.timeout(WAIT);
  try {
    for (let i = 0; i < 8; i++) {
      const u = new URL(url);
      if (!/^https?:$/.test(u.protocol)) return { is: "unknown", why: `leads to ${u.protocol}`, steps };
      const { address } = await lookup(u.hostname.replace(/^\[|\]$/g, ""));
      if (inside.check(address, isIPv6(address) ? "ipv6" : "ipv4")) return { is: "unknown", why: "leads to an address inside a network", steps };
      const r = await fetch(u, { redirect: "manual", signal, headers: { "user-agent": AGENT, accept: "text/html,*/*;q=0.5" } });
      const to = r.headers.get("location");
      if (r.status >= 300 && r.status < 400 && to) {
        await r.body?.cancel();
        url = new URL(to, u).href;
        steps.push(url);
        continue;
      }
      const parts = [];
      let size = 0;
      if (r.body) for await (const part of r.body) { parts.push(part); size += part.length; if (size > 100_000) break; }
      const text = Buffer.concat(parts).toString("utf8");
      const title = /<title[^>]*>([^<]{0,160})/i.exec(text)?.[1].replace(/\s+/g, " ").trim()
        .replace(/\b\d{1,3}(\.\d{1,3}){3}\b.*/, "(address)") ?? ""; // some pages echo the user agent
      const more = { status: r.status, title, steps };
      if (/^ww\d+\./.test(new URL(url).hostname)) return { is: "for sale", ...more };
      if (BETTING.test(title)) return { is: "taken over", ...more };
      if (r.status === 404 || r.status === 410) return { is: "gone", ...more };
      if ([401, 403, 405, 406, 418, 429, 451, 999].includes(r.status) || r.headers.has("cf-mitigated")) return { is: "refuses", ...more };
      if (r.status >= 400) return { is: "unknown", ...more };
      if (SALE.test(title) || (text.length < 30_000 && SALE.test(text))) return { is: "for sale", ...more };
      const [a, b] = [new URL(first), new URL(url)];
      if (site(a.hostname) !== site(b.hostname)) return { is: "moved to another site", ...more };
      if (a.pathname.length > 1 && b.pathname === "/" && !b.search) return { is: "leads to the front page", ...more };
      return { is: "there", ...more };
    }
    return { is: "unknown", why: "goes round in circles", steps };
  } catch (e) {
    const why = e.cause?.code ?? e.code ?? e.name;
    return { is: why === "ENOTFOUND" ? "no such name" : "unknown", why, steps };
  }
}

const bySite = Map.groupBy(pages, (p) => site(new URL(p.url).hostname));
console.log(`${pages.length} pages of ${bySite.size} sites, most: ${[...bySite].toSorted((a, b) => b[1].length - a[1].length).slice(0, 4).map(([s, l]) => `${s} ${l.length}`).join(", ")}`);
if (process.argv.includes("--count")) process.exit(0);

const known = new Map(); // sources may share a front page
const queue = [...bySite].toSorted((a, b) => b[1].length - a[1].length);
let done = 0;
await Promise.all(Array.from({ length: AT_ONCE }, async () => {
  for (let next; (next = queue.shift());) {
    let asked = 0;
    let stop = false;
    for (const p of next[1]) {
      const host = new URL(p.url).hostname;
      if (REFUSED_BEFORE.test(host) || host.endsWith(".onion")) p.answer = { is: "not asked" };
      else if (known.has(p.url)) p.answer = known.get(p.url);
      else if (stop) p.answer = { is: "not asked", why: "the site said it was too much" };
      else {
        if (asked++) await new Promise((r) => setTimeout(r, PAUSE));
        p.answer = await ask(p.url);
        known.set(p.url, p.answer);
        stop = p.answer.status === 429;
      }
      if (++done % 100 === 0) console.log(`${done} done`);
    }
  }
}));
mkdirSync(path.join(root, "target"), { recursive: true });
writeFileSync(path.join(root, "target/links.json"), JSON.stringify(pages, null, 1));
for (const [is, list] of [...Map.groupBy(pages, (p) => p.answer.is)].toSorted((a, b) => b[1].length - a[1].length)) console.log(String(list.length).padStart(5), is);
