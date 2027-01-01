import { useState } from "react";
import { useT } from "../app/text";
import { Field } from "./parts";

/** Same minimum as in the engine. */
const SHORTEST = 10;
export const isLong = (password: string) => [...password].length >= SHORTEST && password.trim() !== "";

/** Can be revealed, as typos and wrong keyboard layouts are otherwise invisible. */
export function PasswordField({ label, name, value, onChange, error, focus, isNew }: {
  label: string; name: string; value: string; onChange: (v: string) => void; error?: string | undefined; focus?: boolean; isNew?: boolean;
}) {
  const t = useT();
  const [shown, setShown] = useState(false);
  return (
    <div className="password">
      <Field label={label} error={error}>
        <input type={shown ? "text" : "password"} name={name} autoFocus={focus} autoComplete={isNew ? "new-password" : "off"} spellCheck={false} aria-invalid={error ? true : undefined} value={value} onChange={(e) => onChange(e.target.value)} />
      </Field>
      <label className="check"><input type="checkbox" checked={shown} onChange={(e) => setShown(e.target.checked)} /> {t("password.show")}</label>
    </div>
  );
}

/** New password with confirmation. `onChange` gets an empty string while it is invalid. */
export function NewPassword({ onChange, focus }: { onChange: (password: string) => void; focus?: boolean }) {
  const t = useT();
  const [one, setOne] = useState("");
  const [two, setTwo] = useState("");
  const tell = (a: string, b: string) => onChange(a === b && isLong(a) ? a : "");
  return (
    <>
      <p className="note warn">{t("password.no_way_back")}</p>
      <PasswordField label={t("password.new")} name="new-password" isNew {...(focus && { focus })} value={one} error={one && !isLong(one) ? t("password.short") : undefined} onChange={(v) => { setOne(v); tell(v, two); }} />
      <PasswordField label={t("password.again")} name="new-password-again" isNew value={two} error={two && !one.startsWith(two) ? t("password.differs") : undefined} onChange={(v) => { setTwo(v); tell(one, v); }} />
      <p className="muted">{t("password.advice")}</p>
    </>
  );
}
