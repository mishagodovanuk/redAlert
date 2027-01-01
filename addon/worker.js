// Captures the current page and sends it to the app. Runs only on request of the popup, stores nothing and
// has no network access.
const HOST = "app.osintgraph.capture";
const PROTOCOL = 1;
/** Same limits as in the app, in bytes. */
const LARGEST_PICTURE = 20 * 1024 * 1024;
const LONGEST_TEXT = 2 * 1024 * 1024;

/** Sends a native message. Returns the app's answer, or that it isn't connected. */
async function tell(said) {
  let answer;
  try {
    answer = await chrome.runtime.sendNativeMessage(HOST, { protocol: PROTOCOL, said });
  } catch {
    return "not_connected";
  }
  return typeof answer?.reply === "string" ? answer.reply : "not_connected";
}

const isPage = (address) => /^https?:\/\//.test(address ?? "");

/** Injected into the page, so it can't use anything from this file. */
const read = () => ({ page: location.href, selected: String(getSelection() ?? ""), text: document.body?.innerText ?? "" });

async function look(tab) {
  const [found] = await chrome.scripting.executeScript({ target: { tabId: tab }, func: read });
  return found?.result ?? null;
}

/** Decoded size of a data URL. */
const size = (url) => (url.length - url.indexOf(",") - 1) * 0.75;

async function photograph(windowId) {
  const png = await chrome.tabs.captureVisibleTab(windowId, { format: "png" });
  const url = size(png) > LARGEST_PICTURE ? await chrome.tabs.captureVisibleTab(windowId, { format: "jpeg", quality: 90 }) : png;
  return url.slice(url.indexOf(",") + 1);
}

/** Whether the app is running and the page has a selection. */
async function start({ tab: id }) {
  await chrome.action.setBadgeText({ tabId: id, text: "" });
  const tab = await chrome.tabs.get(id);
  if (!isPage(tab.url)) return { reply: "no_page" };
  const reply = await tell({ op: "hello" });
  if (reply !== "ready") return { reply };
  // No scripts in built-in viewers such as PDF. The screenshot still works.
  const found = await look(id).catch(() => null);
  return { reply, readable: found !== null, selected: Boolean(found?.selected.trim()) };
}

async function send({ tab: id, picture, text, selection }) {
  const before = await chrome.tabs.get(id);
  if (!isPage(before.url)) return { reply: "no_page" };
  const seen = picture ? await photograph(before.windowId) : null;
  const found = text ? await look(id) : null;
  const after = await chrome.tabs.get(id);
  // `captureVisibleTab` takes the active tab. Discard the result if the user has switched tabs or navigated.
  if (!after.active || after.url !== before.url || (found && found.page !== before.url)) return { reply: "moved" };
  const words = found && (selection ? found.selected : found.text);
  const long = words !== null && new TextEncoder().encode(words).length > LONGEST_TEXT;
  if (long && !seen) return { reply: "too_large" };
  const reply = await tell({ op: "page", page: before.url, title: (before.title ?? "").slice(0, 1000), picture: seen, text: long ? null : words, selected: Boolean(words) && !long && selection });
  return { reply, left_out: long };
}

chrome.runtime.onMessage.addListener((message, sender, answer) => {
  // Accept messages from our popup only.
  if (sender.id !== chrome.runtime.id || sender.tab) return false;
  const does = { start, send }[message?.does];
  if (!does) return false;
  void does(message).catch(() => ({ reply: "failed" })).then(async (result) => {
    // The popup closes when it loses focus, so show the result as a badge.
    if (message.does === "send") {
      const good = result.reply === "waiting";
      await chrome.action.setBadgeBackgroundColor({ tabId: message.tab, color: good ? "#1f6f4a" : "#a4262c" }).catch(() => {});
      await chrome.action.setBadgeText({ tabId: message.tab, text: good ? "✓" : "!" }).catch(() => {});
    }
    answer(result);
  });
  return true;
});
