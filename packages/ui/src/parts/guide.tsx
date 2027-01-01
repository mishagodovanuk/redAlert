// Renders the guide, which uses a small subset of Markdown.
import type { ReactNode } from "react";

export type Block = { is: "title" | "text"; text: string } | { is: "steps" | "points"; items: string[] };

/** Blocks. Lists end at an empty line. */
export const blocksOf = (text: string): Block[] =>
  text.replaceAll("\r", "").split(/\n{2,}/).map((b) => b.trim()).filter(Boolean).map((b) => {
    if (b.startsWith("## ")) return { is: "title", text: b.slice(3) };
    const items = b.split("\n");
    if (items.every((i) => i.startsWith("- "))) return { is: "points", items: items.map((i) => i.slice(2)) };
    if (items.every((i) => /^\d+\. /.test(i))) return { is: "steps", items: items.map((i) => i.replace(/^\d+\. /, "")) };
    return { is: "text", text: items.join(" ") };
  });

const inline = (text: string): ReactNode[] =>
  text.split(/(\*\*[^*]+\*\*|`[^`]+`)/).map((p, i) => p.startsWith("**") ? <b key={i}>{p.slice(2, -2)}</b> : p.startsWith("`") ? <code key={i}>{p.slice(1, -1)}</code> : p);

export function Guide({ text }: { text: string }) {
  return (
    <div className="guide">
      {blocksOf(text).map((b, i) => {
        if ("text" in b) return b.is === "title" ? <h2 key={i}>{b.text}</h2> : <p key={i}>{inline(b.text)}</p>;
        const items = b.items.map((x) => <li key={x}>{inline(x)}</li>);
        return b.is === "steps" ? <ol key={i}>{items}</ol> : <ul key={i}>{items}</ul>;
      })}
    </div>
  );
}
