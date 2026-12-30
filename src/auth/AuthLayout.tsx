import { useEffect, useRef, useState, type ReactNode } from "react";
import { LogoMark } from "../Logo";
import { UpdateBar } from "../system/updates";
import { Field } from "../ui";
import { chooseLanguage, language, languages, t } from "../i18n";

export type Brand = { name: string; line: string; foot: string };
const ours: Brand = { name: "Business Manager", line: t("Smarter Business. Greater Control."), foot: t("Private local workspace · Offline-first") };

export function AuthLayout({ title, subtitle, brand = ours, children }: { title: string; subtitle: string; brand?: Brand; children: ReactNode }) {
  return <main className="auth-screen"><div className="auth-card"><div className="auth-brand"><LogoMark size={40} /><span>{brand.name}<small>{brand.line}</small></span></div><h1>{title}</h1><p className="auth-subtitle">{subtitle}</p>{children}{brand === ours && <><UpdateBar /><LanguageChoice /></>}<div className="auth-foot"><span className="online-dot" /> {brand.foot}</div></div></main>;
}
/** On every page before the program opens, in the language's own name. */
function LanguageChoice() {
  return <div className="language-choice" role="group" aria-label="Lugha / Language">{languages.map(([id, name]) => <button key={id} type="button" lang={id} aria-pressed={id === language} onClick={() => chooseLanguage(id)}>{name}</button>)}</div>;
}
/** Typed twice, because a hidden mistake would lock the person out. */
export function NewPassword({ label, hint }: { label: string; hint?: string }) {
  const [first, setFirst] = useState("");
  const [second, setSecond] = useState("");
  const again = useRef<HTMLInputElement>(null);
  useEffect(() => again.current?.setCustomValidity(first === second ? "" : t("The two passwords are not the same.")), [first, second]);
  return <><Field label={label} hint={hint}><input name="password" type="password" required minLength={12} autoComplete="new-password" placeholder={t("At least 12 characters")} onChange={(event) => setFirst(event.target.value)} /></Field>
    <Field label={t("Type it again")}><input ref={again} type="password" required autoComplete="new-password" onChange={(event) => setSecond(event.target.value)} /></Field></>;
}
