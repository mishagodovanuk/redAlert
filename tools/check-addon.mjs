// End-to-end test of the browser add-on in all installed browsers. The app itself is stubbed.
//
// Usage: node tools/check-addon.mjs [screenshot folder]
import { writeFileSync, readFileSync } from "node:fs";
import { createServer } from "node:http";
import path from "node:path";
import { installed, openBrowser } from "./addon-browser.mjs";

const shots = process.argv[2];
const root = path.join(import.meta.dirname, "..");
const ID = /ADDON: &str = "(\w+)"/.exec(readFileSync(path.join(root, "crates/browser/src/lib.rs"), "utf8"))[1];
let failed = 0;
const check = (name, ok, more = "") => {
  if (!ok) failed++;
  console.log(`${ok ? "ok  " : "FAIL"} ${name}${ok ? "" : ` ${JSON.stringify(more)?.slice(0, 500)}`}`);
};
const server = createServer((req, res) => {
  res.setHeader("content-type", "text/html; charset=utf-8");
  const long = req.url === "/long" ? `<pre>${`${"x".repeat(1000)}\n`.repeat(2200)}</pre>` : "";
  res.end(`<!doctype html><title>Harbour &lt;b&gt; report</title><body style="background:#eef3f6"><h1>Harbour report</h1><p id=o>Власник: Kept Ltd</p><input type=password value=secret-word>${long}<script>hidden = "script text"</script>`);
});
await new Promise((r) => server.listen(0, "127.0.0.1", r));
const here = `http://127.0.0.1:${server.address().port}`;

// BROWSER=edge selects a single browser
const chosen = installed().filter((b) => !process.env.BROWSER || b.name === process.env.BROWSER);
// Sequential, parallel browsers disturb each other.
for (const { name, program } of chosen) {
  for (const language of ["en", "uk"]) {
    const texts = JSON.parse(readFileSync(path.join(root, `addon/_locales/${language}/messages.json`), "utf8"));
    const heard = [];
    let reply = "closed";
    const b = await openBrowser(program, async (host, message) => {
      heard.push({ host, ...message });
      if (reply === null) throw new Error("not connected");
      return { protocol: 1, reply: message.said.op === "page" && reply === "ready" ? "waiting" : reply };
    }, language);
    const say = (what) => check(`${name}, ${language}: ${what[0]}`, what[1], what[2]);
    const state = (popup, key) => b.until(async () => (await popup.run('document.querySelector("#state").textContent')).includes(texts[key].message));
    const shot = async (popup, title) => {
      if (!shots) return;
      const { data } = await popup.send("Page.captureScreenshot");
      writeFileSync(path.join(shots, `addon-${name}-${language}-${title}.png`), Buffer.from(data, "base64"));
    };
    try {
      say(["it has the id that the app listens to", b.addon === ID, b.addon]);
      const page = await b.open(`${here}/report`);
      let popup = await b.click(page);
      say(["it says that the app is not open", await state(popup, "closed"), await popup.run("document.body.innerText")]);
      await shot(popup, "closed");
      reply = null;
      await popup.run('document.querySelector("#again").click()');
      say(["it says that the browser is not connected", await state(popup, "not_connected")]);
      say(["nothing of the page was sent before the user asked", heard.every((h) => h.said.op === "hello") && heard.length === 2, heard]);
      reply = "ready";
      await popup.run('document.querySelector("#again").click()');
      await b.until(() => popup.run('!document.querySelector("form").hidden'));
      await shot(popup, "ready");
      await popup.run('document.querySelector("form button").click()');
      say(["it says that the page arrived", await state(popup, "sent"), await popup.run("document.body.innerText")]);
      await shot(popup, "sent");
      const sent = heard.at(-1);
      const { said } = sent;
      say(["the page arrives as it is", sent.host === "app.osintgraph.capture" && sent.protocol === 1 && said.page === `${here}/report` && said.title === "Harbour <b> report" && said.selected === false, { ...said, picture: "" }]);
      say(["its text is what can be seen, without what was typed", said.text.includes("Власник: Kept Ltd") && !/secret-word|script text/.test(said.text), said.text]);
      say(["its picture is a PNG of the page", Buffer.from(said.picture, "base64").subarray(1, 4).toString() === "PNG" && said.picture.length > 2000]);
      if (shots) writeFileSync(path.join(shots, `addon-${name}-${language}-page.png`), Buffer.from(said.picture, "base64"));
      if (language !== "en") continue;
      // Selection only, no screenshot.
      const other = await b.open(`${here}/other`);
      await other.run('getSelection().selectAllChildren(document.querySelector("#o"))');
      popup = await b.click(other);
      await b.until(() => popup.run('!document.querySelector("form").hidden && !document.querySelector("#selection").hidden'));
      await popup.run('document.querySelector("[name=picture]").click(); document.querySelector("form button").click()');
      await state(popup, "sent");
      const part = heard.at(-1).said;
      say(["a selected part goes alone", part.text === "Власник: Kept Ltd" && part.selected === true && part.picture === null, { ...part, picture: part.picture?.length }]);
      const long = await b.open(`${here}/long`);
      popup = await b.click(long);
      await b.until(() => popup.run('!document.querySelector("form").hidden'));
      await popup.run('document.querySelector("form button").click()');
      say(["a text that is too long is left out, and it says so", await state(popup, "text_left_out") && heard.at(-1).said.text === null && heard.at(-1).said.picture !== null, [await popup.run("document.body.innerText"), heard.at(-1).said.op, heard.at(-1).said.text?.length]]);
      const before = heard.length;
      const own = await b.open("about:blank");
      popup = await b.click(own);
      say(["what is no web page is refused", await state(popup, "no_page") && heard.length === before, heard.length - before]);
    } catch (e) {
      say(["it can be used to the end", false, String(e)]);
    } finally {
      await b.close();
    }
  }
}
if (!chosen.length) check("a browser to try it in is installed", false);
server.close();
process.exit(failed ? 1 : 0);
