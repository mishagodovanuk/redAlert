const say = (key) => chrome.i18n.getMessage(key);
const one = (what) => document.querySelector(what);
const form = one("form");
const button = one("form button");
const state = one("#state");
const again = one("#again");
/** Known answers. Anything else is shown as a failure. */
const BAD = ["closed", "not_connected", "other_version", "no_page", "moved", "refused", "too_large", "full"];

document.documentElement.lang = chrome.i18n.getUILanguage();
for (const e of document.querySelectorAll("[data-text]")) e.textContent = say(e.dataset.text);

function show(text, look = "") {
  state.textContent = text;
  state.className = look;
}
const trouble = (reply) => show(say(BAD.includes(reply) ? reply : "failed"), "bad");
const ask = (message) => chrome.runtime.sendMessage(message).then((a) => a ?? { reply: "failed" }, () => ({ reply: "failed" }));

function ready() {
  const { picture, text, selection } = form.elements;
  selection.disabled = !text.checked;
  button.disabled = !picture.checked && !text.checked;
}

const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
one("#page").textContent = tab?.title || tab?.url || "";

async function start() {
  again.hidden = true;
  show("");
  const { reply, readable, selected } = await ask({ does: "start", tab: tab.id });
  form.hidden = reply !== "ready";
  if (reply !== "ready") {
    trouble(reply);
    again.hidden = reply === "no_page";
    return;
  }
  const { text } = form.elements;
  text.checked = readable;
  text.disabled = !readable;
  one("#selection").hidden = !selected;
  form.elements.selection.checked = selected;
  ready();
  button.focus();
}

form.addEventListener("change", ready);
form.addEventListener("submit", async (e) => {
  e.preventDefault();
  button.disabled = true;
  show(say("sending"));
  const { picture, text, selection } = form.elements;
  const { reply, left_out } = await ask({ does: "send", tab: tab.id, picture: picture.checked, text: text.checked, selection: text.checked && selection.checked });
  if (reply === "waiting") {
    form.hidden = true;
    return show([say("sent"), left_out ? say("text_left_out") : ""].join(" ").trim(), "good");
  }
  button.disabled = false;
  trouble(reply);
});
again.addEventListener("click", start);
await start();
