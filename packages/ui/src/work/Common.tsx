import * as act from "../app/actions";
import { useT } from "../app/text";
import { useAnswer } from "./answer";

/** Only count beyond this. */
const NAMED = 3;

/** Warns about common usernames. */
export function CommonNames({ names }: { names: string[] }) {
  return names.length ? <Warning names={names} /> : null;
}

function Warning({ names }: { names: string[] }) {
  const t = useT();
  const answer = useAnswer(() => act.call({ op: "username.common", args: { usernames: names } }), names.join("\n"));
  if (!answer || answer === "failed" || !answer.length) return null;
  const [first] = answer;
  return (
    <div className="note warn" id="common-name">
      <p className="wrap">{answer.length === 1 && first ? t(`common.${first.why}`, { name: first.username }) : t("common.several", { count: answer.length, names: answer.slice(0, NAMED).map((c) => c.username).join(", ") })}</p>
      <p>{t("common.so")}</p>
    </div>
  );
}
