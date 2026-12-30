/** The two languages of the program. English is written in the screens and is the key;
 *  `words/sw.ts` holds the Kiswahili. A text that is missing there is shown in English. */
import type { ReactNode } from "react";
import { createElement, Fragment } from "react";
import { sw } from "./words/sw";
import { swMessages } from "./words/messages";
import { onPhone } from "./phone";

export type Language = "en" | "sw";
export const languages: [Language, string][] = [["en", "English"], ["sw", "Kiswahili"]];
const HERE = "language", NEXT = "language.next", person = (userId: string) => `language.${userId}`;
function kept(key: string): Language | null {
  try { const value = localStorage.getItem(key); return value === "sw" || value === "en" ? value : null; } catch { return null; }
}

/** Read once: a change opens the window afresh, so no text is left behind in the other language. */
export const language: Language = kept(HERE) ?? "en";
const words: Record<string, string> = language === "sw" ? sw : {};
if (typeof document !== "undefined") document.documentElement.lang = language;

/** For this computer, and for one person on it. Before signing in that is whoever signs in next. */
export function chooseLanguage(next: Language, userId?: string, reopen = () => window.location.reload()) {
  try { localStorage.setItem(HERE, next); localStorage.setItem(userId ? person(userId) : NEXT, next); } catch { return; }
  if (next !== language) reopen();
}
/** Someone who chose a language gets it back on this computer, whoever used it before. */
export function languageOf(userId: string, reopen?: () => void) {
  const next = kept(NEXT);
  if (next) { try { localStorage.removeItem(NEXT); localStorage.setItem(person(userId), next); } catch { /* it stays the computer's language */ } }
  const own = kept(person(userId));
  if (own && own !== language) chooseLanguage(own, userId, reopen);
}

/** The texts speak of a computer. On a phone these few words change, in both languages. */
const onThePhone: [RegExp, string][] = [
  [/\b([Tt])his computer\b/g, "$1his phone"], [/\bthe computer off\b/g, "the phone off"], [/\blost or broken computer\b/g, "lost or broken phone"], [/\bnew or repaired computer\b/g, "new or repaired phone"], [/\bfirst computer of\b/g, "first phone or computer of"], [/\bin Windows\b/g, "in the phone's settings"],
  [/\bKompyuta hii\b/g, "Simu hii"], [/\bkompyuta hii\b/g, "simu hii"], [/\bUsizime kompyuta\b/g, "Usizime simu"], [/\bkompyuta ikipotea\b/g, "simu ikipotea"], [/\bkompyuta mpya au iliyotengenezwa\b/g, "simu mpya au iliyotengenezwa"], [/\bkompyuta ya kwanza ya\b/g, "simu au kompyuta ya kwanza ya"], [/\bkwenye Windows\b/g, "kwenye mipangilio ya simu"],
];
const here = (text: string) => onPhone ? onThePhone.reduce((now, [from, to]) => now.replace(from, to), text) : text;

type Value = string | number | null | undefined | false;
const filled = (text: string, values: Value[]) => values.length ? text.replace(/\{(\d)\}/g, (_, at: string) => { const value = values[Number(at)]; return value === null || value === undefined || value === false ? "" : String(value); }) : text;
/** One text for people. `{0}` stands for the first value. */
export function t(text: string, ...values: Value[]): string { return filled(here(words[text] ?? text), values); }
/** The same with elements inside, for example a bold name. */
export function tx(text: string, ...values: ReactNode[]): ReactNode {
  return createElement(Fragment, null, ...here(words[text] ?? text).split(/\{(\d)\}/).map((part, at) => at % 2 ? values[Number(part)] : part));
}

const escaped = (text: string) => text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
const patterns = Object.entries(language === "sw" ? swMessages : {}).filter(([text]) => /\{\d\}/.test(text))
  // The longest fixed text first, so that a general sentence does not catch a special one.
  .sort(([a], [b]) => b.replace(/\{\d\}/g, "").length - a.replace(/\{\d\}/g, "").length)
  .map(([text, other]) => { const order: number[] = []; const source = text.split(/\{(\d)\}/).map((part, at) => { if (at % 2) { order.push(Number(part)); return "([\\s\\S]*?)"; } return escaped(part); }).join(""); return { test: new RegExp(`^${source}$`), order, other }; });
/** A sentence that came from the program's own checks, which speak English. */
export function say(text: string): string {
  if (language === "en") return here(text);
  const whole = swMessages[text] ?? sw[text];
  if (whole) return here(whole);
  for (const { test, order, other } of patterns) {
    const found = test.exec(text);
    if (!found) continue;
    const values: string[] = [];
    order.forEach((at, i) => { values[at] = found[i + 1] ?? ""; });
    return here(other).replace(/\{(\d)(!?)\}/g, (_, at: string, known: string) => { const value = values[Number(at)] ?? ""; return known ? word(value) : value; });
  }
  return text;
}
/** A word that the program itself put in the records, such as the name of a built-in role.
 *  Anything the business typed is not found here and stays as it is. */
export function word(text: string): string { return language === "en" ? text : swMessages[text] ?? sw[text] ?? text; }
/** For dates written with the name of the month. */
export const dateStyle = language === "sw" ? "sw-TZ" : "en-GB";
