import { useEffect, useState } from "react";
import { Copy } from "lucide-react";
import { Field, Pill, longDate, type Tone } from "../../src/ui";
import { endDate, type Contact, type Customer, type State, type Terms } from "./api";

const states: Record<State, [Tone, string]> = { active: ["good", "Active"], ending: ["wait", "Ending soon"], grace: ["wait", "Ended, still open"], ended: ["bad", "Ended"], notStarted: ["plain", "Not started"], paused: ["bad", "Paused"], withdrawn: ["plain", "Withdrawn"] };
export function StatePill({ state }: { state: State }) { const [tone, label] = states[state]; return <Pill tone={tone}>{label}</Pill>; }
export const today = () => { const now = new Date(); return new Date(now.getTime() - now.getTimezoneOffset() * 60_000).toISOString().slice(0, 10); };
export const newTerms = (): Terms => ({ edition: "Standard", startsOn: today(), endsOn: null, graceDays: 7, branches: 1, computers: 1, users: null, onlineEveryDays: null, message: "" });

const lengths: [string, string][] = [["1", "1 month"], ["3", "3 months"], ["6", "6 months"], ["12", "1 year"], ["24", "2 years"], ["date", "Until a date I choose"], ["never", "No end"]];
/** What the customer may use, and for how long. `start` is the length first offered. */
export function TermsFields({ terms, onChange, start, online, errorFor }: { /** Approvals are sent online. */ online: boolean; terms: Terms; onChange: (terms: Terms) => void; start: string; errorFor: (field: string) => string | undefined }) {
  const [length, setLength] = useState(start);
  const months = Number(length);
  useEffect(() => {
    if (!months || !terms.startsOn) return;
    let current = true;
    endDate(terms.startsOn, months).then((endsOn) => { if (current) onChange({ ...terms, endsOn }); }, () => {});
    return () => { current = false; };
  }, [months, terms.startsOn]);
  const limit = (key: "branches" | "computers" | "users", label: string) => <Field label={label} error={errorFor(key)}><input type="number" min={1} max={100000} step={1} placeholder="No limit" value={terms[key] ?? ""} onChange={(event) => onChange({ ...terms, [key]: event.target.value ? Number(event.target.value) : null })} /></Field>;
  return <>
    <Field label="First day" error={errorFor("startsOn")}><input type="date" required value={terms.startsOn} onChange={(event) => onChange({ ...terms, startsOn: event.target.value })} /></Field>
    <Field label="For how long" hint={terms.endsOn && months ? `The last paid day is ${longDate(terms.endsOn)}.` : undefined}><select value={length} onChange={(event) => { setLength(event.target.value); if (event.target.value === "never") onChange({ ...terms, endsOn: null }); }}>{lengths.map(([id, label]) => <option key={id} value={id}>{label}</option>)}</select></Field>
    {length === "date" && <Field label="Last paid day" error={errorFor("endsOn")}><input type="date" required value={terms.endsOn ?? ""} onChange={(event) => onChange({ ...terms, endsOn: event.target.value || null })} /></Field>}
    {terms.endsOn && <Field label="Days it stays open after that" error={errorFor("graceDays")} hint="Time to pay without losing work. The daily notice counts to the closing day."><input type="number" min={0} max={366} required value={terms.graceDays} onChange={(event) => onChange({ ...terms, graceDays: Number(event.target.value) })} /></Field>}
    {limit("branches", "Branches")}{limit("computers", "Computers")}{limit("users", "People who sign in")}
    <Field label="Must go online" error={errorFor("onlineEveryDays")} hint={!online ? "Set up online approvals under Settings first." : terms.onlineEveryDays ? "It warns them in the last days, then closes until it connects. A pause then reaches them too." : "It may stay offline until the licence ends. A pause arrives only when it goes online."}><select disabled={!online && terms.onlineEveryDays === null} value={terms.onlineEveryDays ?? ""} onChange={(event) => onChange({ ...terms, onlineEveryDays: event.target.value ? Number(event.target.value) : null })}><option value="">Never needed</option>{[7, 14, 30, 60, 90].map((days) => <option key={days} value={days} disabled={!online}>At least every {days} days</option>)}</select></Field>
    <Field label="Edition" error={errorFor("edition")} hint="A name the customer sees."><input required maxLength={40} value={terms.edition} onChange={(event) => onChange({ ...terms, edition: event.target.value })} /></Field>
    <div className="detail-wide"><Field label="Message to the customer (optional)" error={errorFor("message")}><input maxLength={300} value={terms.message} placeholder="Shown in their program" onChange={(event) => onChange({ ...terms, message: event.target.value })} /></Field></div>
  </>;
}
export function ContactFields({ contact, onChange, errorFor }: { contact: Contact; onChange: (contact: Contact) => void; errorFor: (field: string) => string | undefined }) {
  return <>
    <Field label="Customer's phone (optional)" error={errorFor("phone")}><input maxLength={40} value={contact.phone} placeholder="+255…" onChange={(event) => onChange({ ...contact, phone: event.target.value })} /></Field>
    <Field label="Customer's email (optional)" error={errorFor("email")}><input type="email" maxLength={254} value={contact.email} onChange={(event) => onChange({ ...contact, email: event.target.value })} /></Field>
    <div className="detail-wide"><Field label="Your own note (optional)" error={errorFor("note")} hint="Only you see this, for example what was paid."><input maxLength={500} value={contact.note} onChange={(event) => onChange({ ...contact, note: event.target.value })} /></Field></div>
  </>;
}
export function CopyButton({ text, label, onCopied, primary = false }: { text: string; label: string; onCopied: () => void; primary?: boolean }) {
  return <button type="button" className={primary ? "button primary" : "button secondary"} onClick={() => void navigator.clipboard.writeText(text).then(onCopied)}><Copy size={16} aria-hidden="true" /> {label}</button>;
}
/** Ready to paste into WhatsApp or an email. */
export function messageFor(row: Customer, text: string): string {
  const until = row.closesOn ? ` It works until ${longDate(row.closesOn)}.` : "";
  const news = row.state === "paused" ? "Your Business Manager licence is paused." : row.state === "withdrawn" ? "Your Business Manager licence was withdrawn." : `Your Business Manager licence for ${row.businessName} is approved.${until}`;
  const online = row.terms.onlineEveryDays && row.state !== "paused" && row.state !== "withdrawn" ? ` Connect the computer to the internet at least every ${row.terms.onlineEveryDays} days.` : "";
  return `${news}${online}\n\nOpen Business Settings, Licence, and press "Check for my licence". Without internet, paste this whole text under "Enter a licence by hand":\n\n${text}`;
}
