// Generates the sample case in both languages. All data is fictional and uses reserved names and addresses.
//
// Usage: node tools/sample-case.mjs
import { createHash } from "node:crypto";
import { mkdirSync, writeFileSync } from "node:fs";
import path from "node:path";

const out = path.join(import.meta.dirname, "../packages/ui/src/sample");
const day = (d, h = 9, m = 0) => Date.UTC(2026, 10, d, h, m);

function build(lang) {
  const say = (en, uk) => (lang === "uk" ? uk : en);
  const entities = [];
  const links = [];
  const runs = [];
  const replies = [];
  const places = [];
  const entity = (type, value, x, y, more = {}) => {
    const { display = value, tags = [], notes = [] } = more;
    entities.push({ id: entities.length + 1, type, value, display, claims: [], tags, notes: notes.map(([text, at]) => ({ text, at })) });
    places.push({ entity: entities.length, x, y, pinned: false });
    return entities.length;
  };
  const named = (type, name, x, y, more) => entity(type, `?sample:${name.toLowerCase()}`, x, y, { display: name, ...more });
  const claim = (id, c) => entities[id - 1].claims.push(c);
  /** A lookup with the reply its claims were read from. */
  const run = (source, input, at, outcome, { reply, page, problem, sure = "likely" } = {}) => {
    const id = runs.length + 1;
    runs.push({ id, ...source, revision: 1, input, ...(page && { page }), started: at, finished: at + 1800, outcome, ...(problem && { problem }) });
    if (reply) replies.push({ id: replies.length + 1, text: typeof reply === "string" ? reply : JSON.stringify(reply, null, 1) });
    const base = { maker: "source", run: id, confidence: sure, fetched_at: at + 1800, ...(reply && { reply: replies.length }) };
    return {
      fact: (about, property, value, more = {}) => claim(about, { property, value, ...base, ...more }),
      link: (from, relation, to, more = {}) => {
        const known = links.find((l) => l.from === from && l.to === to && l.relation === relation);
        const link = known ?? { id: links.length + 1, from, to, relation, claims: [] };
        if (!known) links.push(link);
        link.claims.push({ ...base, ...more });
        for (const e of [from, to]) if (e !== input && !entities[e - 1].claims.some((c) => c.run === id && !c.property)) claim(e, { ...base });
      }
    };
  };
  const source = (id, en, uk, origin) => ({ source: `sample-${id}`, source_name: say(en, uk), ...(origin && { origin: say(...origin) }) });
  const byHand = (id, at) => claim(id, { maker: "user", confidence: "confirmed", fetched_at: at });

  const REGISTRY = source("registry", "Sample registry", "Реєстр (приклад)");
  const NAMES = source("dns", "Sample name server", "Сервер імен (приклад)");
  const LOGS = source("logs", "Sample certificate log", "Журнал сертифікатів (приклад)", ["Certificate logs", "Журнали сертифікатів"]);
  const LOGS2 = source("logs-2", "Second certificate log", "Другий журнал сертифікатів (приклад)", ["Certificate logs", "Журнали сертифікатів"]);
  const THREATS = source("threats", "Sample threat list", "Список загроз (приклад)");
  const SCANS = source("scans", "Sample scanner", "Сканер (приклад)");
  const PLACES = source("places", "Sample location service", "Розташування IP-адрес (приклад)");
  const FORUM = source("forum", "Sample forum", "Форум (приклад)");

  const login = entity("domain", "harbour-login.example", 0, 0, {
    tags: [say("important", "важливе")],
    notes: [[say("Reported by a customer: the page asked for the password of the shop.", "Повідомив клієнт: сторінка просила пароль від крамниці."), day(16, 9, 5)]]
  });
  byHand(login, day(16));
  const shop = entity("domain", "harbour-goods.example", -520, -40);
  byHand(shop, day(16, 9, 2));
  const company = named("company", say("Harbour Goods Ltd", "ТОВ «Гавань Товари»"), -760, 130);
  const ip = entity("ip", "203.0.113.24", 260, 210);
  const cdn = entity("ip", "198.51.100.80", -250, -270);
  const asn = entity("asn", "AS64500", 500, 330);
  const ns = entity("domain", "ns1.names.example", 60, -290);
  const mail = entity("email", "desk@parcel-desk.example", 330, -170);
  const parcel = entity("domain", "parcel-desk.example", 560, -20, { tags: [say("follow up", "перевірити")] });
  const bank = entity("domain", "bank-help.example", 480, 130);
  const sha = createHash("sha256").update("OSINT Graph sample").digest("hex");
  const file = entity("file_hash", sha, 20, 400);
  const malware = entity("malware", "SampleStealer", 210, 520);
  const user = entity("username", "parcel_desk", 740, -190);
  const person = named("person", say("Max Sample", "Максим Приклад"), 940, -80, {
    notes: [[say("Only a name in a forum profile. That does not prove who is behind the pages.", "Лише ім’я у профілі на форумі. Це не доводить, хто стоїть за сторінками."), day(17, 11)]]
  });
  const phone = entity("phone", "+12025550143", 930, -300, { display: "+1 202-555-0143" });

  const rotterdam = entity("location", "51.9225, 4.47917", 380, 440);
  const address = entity("address", say("1 Sample Quay, Odesa", "Прикладна набережна, 1, Одеса"), -900, 280);
  const odesa = entity("location", "46.4775, 30.7326", -820, 430);

  let r = run(REGISTRY, login, day(16, 9, 10), "found", { sure: "confirmed", reply: { domain: "harbour-login.example", registered: "2026-11-12", registrar: "Example Names", contact: "desk@parcel-desk.example", name_server: "ns1.names.example" } });
  r.fact(login, "registered", "2026-11-12", { from: day(12, 0) });
  r.fact(login, "registrar", "Example Names");
  r.link(login, "registrant", mail);
  r.link(login, "name_server", ns);
  r = run(REGISTRY, shop, day(16, 9, 11), "found", { sure: "confirmed", reply: { domain: "harbour-goods.example", registered: "2015-03-02", registrar: "Example Registrar", owner: say("Harbour Goods Ltd", "ТОВ «Гавань Товари»") } });
  r.fact(shop, "registered", "2015-03-02", { from: Date.UTC(2015, 2, 2) });
  r.fact(shop, "registrar", "Example Registrar");
  r.link(shop, "registrant", company);
  r.link(company, "located_in", address, { from: Date.UTC(2015, 2, 2) });

  r = run(NAMES, login, day(16, 9, 12), "found", { sure: "confirmed", reply: "harbour-login.example. 300 IN A 203.0.113.24" });
  r.link(login, "resolves_to", ip);
  r = run(NAMES, shop, day(16, 9, 13), "found", { sure: "confirmed", reply: "harbour-goods.example. 300 IN A 198.51.100.80" });
  r.link(shop, "resolves_to", cdn);
  r.fact(cdn, "used_by_many", "CDN");

  const hosts = ["www", "mail", "account", "pay", "secure", "verify", "support", "app", "help", "id", "my", "sso"].map((n, i) => entity("domain", `${n}.harbour-login.example`, -330 + (i % 4) * 60, 170 + Math.floor(i / 4) * 60));
  for (const [log, at] of [[LOGS, day(16, 9, 14)], [LOGS2, day(16, 9, 15)]]) {
    r = run(log, login, at, "found", { reply: hosts.map((h) => ({ name: entities[h - 1].value, logged: "2026-11-13" })) });
    for (const h of hosts) r.link(login, "covers", h, { from: day(13, 0) });
  }

  r = run(SCANS, ip, day(16, 10), "found", { reply: { address: "203.0.113.24", network: 64500, names: { "harbour-login.example": "2026-11-13", "parcel-desk.example": "2026-10-31", "bank-help.example": "2026-11-14" }, ports: [80, 443] } });
  r.link(ip, "announced_by", asn);
  // First seen dates from the scanner.
  r.link(login, "resolves_to", ip, { from: day(13, 0) });
  r.link(parcel, "resolves_to", ip, { from: Date.UTC(2026, 9, 31) });
  r.link(bank, "resolves_to", ip, { from: day(14, 0) });
  for (const p of ["80", "443"]) r.fact(ip, "open_port", p);
  r = run(REGISTRY, parcel, day(16, 10, 5), "found", { sure: "confirmed", reply: { domain: "parcel-desk.example", registered: "2026-10-30", contact: "desk@parcel-desk.example" } });
  r.fact(parcel, "registered", "2026-10-30", { from: Date.UTC(2026, 9, 30) });
  r.link(parcel, "registrant", mail);
  run(REGISTRY, bank, day(16, 10, 6), "could_not_check", { problem: "unavailable" });

  r = run(PLACES, ip, day(16, 10, 10), "found", { sure: "possible", reply: { address: "203.0.113.24", country: "NL", city: "Rotterdam", latitude: 51.9225, longitude: 4.47917 } });
  r.fact(ip, "country", "NL", { confidence: "likely" });
  r.link(ip, "located_in", rotterdam);
  for (const [property, value] of [["name", say("Rotterdam", "Роттердам")], ["precision", "city"], ["used_by_many", "yes"]]) r.fact(rotterdam, property, value, { confidence: "likely" });
  r = run(PLACES, cdn, day(16, 10, 11), "found", { reply: { address: "198.51.100.80", country: "US", city: "" } });
  r.fact(cdn, "country", "US");
  byHand(odesa, day(16, 10, 15));
  for (const [property, value] of [["name", say("Odesa", "Одеса")], ["precision", "city"]]) claim(odesa, { property, value, maker: "user", confidence: "confirmed", fetched_at: day(16, 10, 15) });
  links.push({ id: links.length + 1, from: address, to: odesa, relation: "located_in", claims: [{ maker: "user", confidence: "confirmed", fetched_at: day(16, 10, 15) }] });

  r = run(THREATS, login, day(16, 10, 20), "found", { reply: { name: "harbour-login.example", verdict: "phishing", file: sha, family: "SampleStealer" } });
  r.fact(login, "threat_label", say("phishing", "фішинг"), { verdict: true });
  r.link(login, "serves", file);
  r.link(file, "identified_as", malware);
  r = run(SCANS, login, day(16, 10, 22), "found", { reply: { name: "harbour-login.example", registrar: "Sample Names Inc", marked: "suspicious" } });
  r.fact(login, "registrar", "Sample Names Inc", { confidence: "possible" });
  r.fact(login, "marked_as", say("suspicious", "підозріле"), { verdict: true });
  run(THREATS, parcel, day(16, 10, 25), "nothing_found", { reply: { name: "parcel-desk.example", results: [] } });

  r = run(FORUM, mail, day(17, 10, 40), "found", { sure: "possible", page: "https://forum.example/members/parcel_desk", reply: say("parcel_desk. Contact: desk@parcel-desk.example, +1 202-555-0143. Name: Max Sample", "parcel_desk. Контакт: desk@parcel-desk.example, +1 202-555-0143. Ім’я: Максим Приклад") });
  r.link(mail, "related_to", user);
  r.link(mail, "related_to", phone);
  r.link(mail, "related_to", person);

  // Entities need a claim of their own.
  for (const e of entities) if (!e.claims.length) throw new Error(`nobody says that ${e.display} exists`);
  const core = [login, ip, parcel, bank, mail, user, person, phone];
  const text = {
    format: "osint-graph-case", version: 1,
    case: {
      details: {
        purpose: say("A made-up case to try the app. A customer of a shop reported a false login page. Who else is affected, and what belongs together?", "Вигадана справа, щоб спробувати програму. Клієнт крамниці повідомив про підроблену сторінку входу. Кого ще це стосується і що пов’язано між собою?"),
        out_of_scope: say("Private accounts of people named on the way.", "Приватні акаунти людей, чиї імена трапляться."),
        review: Date.UTC(2027, 5, 1)
      },
      entities, links, runs, merges: [],
      graphs: [{ name: "", positions: places }, { name: say("Same operator?", "Один власник?"), positions: places.filter((p) => core.includes(p.entity)) }],
      replies
    }
  };
  return `${JSON.stringify(text, null, 1)}\n`;
}

mkdirSync(out, { recursive: true });
for (const lang of ["en", "uk"]) writeFileSync(path.join(out, `${lang}.json`), build(lang));
