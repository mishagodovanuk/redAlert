import { useT } from "../app/text";
import { MOST } from "./content";

export function TooMany({ more }: { more: number }) {
  const t = useT();
  return more ? <p className="note warn">{t("files.more", { count: more, most: MOST })}</p> : null;
}
