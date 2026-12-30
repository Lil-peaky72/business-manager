import { useState } from "react";
import { BackLink, ConfirmDialog, Dialog, Empty, Facts, Field, FormError, FormPanel, Loaded, PageIntro, Pill, longDate, useLoad, useSubmit, type Ask } from "../../src/ui";
import { addComputer, customer, customers, decide, licenceText, removeComputer, renew, setContact, settings, type Customer, type Decision } from "./api";
import type { PageProps } from "./App";
import { SendByHand } from "./Approve";
import { ContactFields, StatePill, TermsFields, today } from "./shared";

const left = (row: Customer) => (row.state === "paused" || row.state === "withdrawn" ? "—" : row.daysLeft === null ? "No end" : row.daysLeft < 0 ? `${-row.daysLeft} days ago` : row.daysLeft === 0 ? "Closes today" : `${row.daysLeft} days`);

export function CustomersPage({ open }: PageProps) {
  const loaded = useLoad(async () => { const [rows, place] = await Promise.all([customers(), settings()]); return { rows, online: place.place !== "nowhere" }; }, []);
  const [search, setSearch] = useState("");
  const [state, setState] = useState("");
  return <Loaded from={loaded}>{({ rows, online }) => {
    const count = (...states: string[]) => rows.filter((row) => states.includes(row.state)).length;
    const tiles: [string, number, string][] = [["Working", count("active", "ending", "grace"), "green"], ["Ending in 30 days", count("ending", "grace"), "gold"], ["Ended", count("ended"), "violet"], ["Paused or withdrawn", count("paused", "withdrawn"), "blue"]];
    const query = search.trim().toLowerCase();
    const shown = rows.filter((row) => (!state || row.state === state) && (!query || [row.businessName, row.id, row.contact.phone, row.contact.email].some((value) => value.toLowerCase().includes(query))));
    return <section className="page-stack"><PageIntro title="Customers" subtitle="Everyone you approved. Those who need you come first." action={<button className="button primary" onClick={() => open("approve")}>＋ Approve a request</button>} />
      <div className="report-tiles">{tiles.map(([label, value, tone]) => <div key={label} className={`panel tile ${tone}`}><span>{label}</span><strong>{value}</strong></div>)}</div>
      <div className="panel"><div className="filter-row"><input className="search-input" type="search" aria-label="Search customers" placeholder="Business, phone or licence…" value={search} onChange={(event) => setSearch(event.target.value)} /><select className="search-input" aria-label="Licence state" value={state} onChange={(event) => setState(event.target.value)}><option value="">All</option><option value="active">Active</option><option value="ending">Ending soon</option><option value="grace">Ended, still open</option><option value="ended">Ended</option><option value="paused">Paused</option><option value="withdrawn">Withdrawn</option></select></div>
        {shown.length ? <div className="table-wrap"><table><thead><tr><th>Business</th><th>Contact</th><th>State</th><th>Closes</th><th>Time left</th><th className="number">Computers</th>{online && <th>Online</th>}<th /></tr></thead><tbody>{shown.map((row) => <tr key={row.id}><td><strong>{row.businessName}</strong><small>{row.id} · {row.terms.edition}</small></td><td>{row.contact.phone || "—"}{row.contact.email && <small>{row.contact.email}</small>}</td><td><StatePill state={row.state} /></td><td>{row.closesOn ? longDate(row.closesOn) : "Never"}</td><td>{left(row)}</td><td className="number">{row.computers.length}{row.terms.computers !== null && ` of ${row.terms.computers}`}</td>{online && <td><Pill tone={row.published ? "good" : "wait"}>{row.published ? "Sent" : "Waiting"}</Pill></td>}<td className="row-actions"><button className="table-action" aria-label={`Open ${row.businessName}`} onClick={() => open("customers", row.id)}>Open</button></td></tr>)}</tbody></table></div>
          : <Empty title={rows.length ? "No matching customers" : "No customers yet"} text={rows.length ? "Change the search or the state." : "Paste a customer's request to approve the first one."} />}</div></section>;
  }}</Loaded>;
}

export function CustomerPage({ id, ...props }: PageProps & { id: string }) {
  const { open, notify, send } = props;
  const loaded = useLoad(async () => { const [row, text, place] = await Promise.all([customer(id), licenceText(id), settings()]); return { row, text, online: place.place !== "nowhere" }; }, [id]);
  const [form, setForm] = useState<"renew" | "computer" | "contact" | null>(null);
  const [deciding, setDeciding] = useState<Decision | null>(null);
  const [ask, setAsk] = useState<Ask | null>(null);
  const done = async (text: string) => { setForm(null); setDeciding(null); await send(text); await loaded.reload(); };
  return <section className="page-stack"><BackLink onClick={() => open("customers")}>All customers</BackLink><Loaded from={loaded}>{({ row, text, online }) => {
    const ended = row.state === "withdrawn";
    const cut = (deviceId: string) => setAsk({ title: "Remove this computer?", text: "Use this when the customer replaced it. The program there keeps its records.", confirm: "Remove computer", reason: "optional", run: async (reason) => { await removeComputer(row.id, deviceId, reason); await done("Computer removed."); } });
    return <><PageIntro title={row.businessName} subtitle={`${row.id} · ${row.terms.edition}`} action={!ended && <div className="toolbar-actions"><button className="button secondary" onClick={() => setDeciding("withdraw")}>Withdraw</button><button className="button secondary" onClick={() => setDeciding(row.state === "paused" ? "resume" : "pause")}>{row.state === "paused" ? "Resume" : "Pause"}</button><button className="button primary" onClick={() => setForm("renew")}>Renew or change</button></div>} />
      {form === "renew" && <Renew row={row} online={online} onClose={() => setForm(null)} onDone={done} />}
      {form === "computer" && <AddComputer id={row.id} onClose={() => setForm(null)} onDone={done} />}
      {form === "contact" && <EditContact row={row} onClose={() => setForm(null)} onDone={async () => { setForm(null); await loaded.reload(); notify("Contact saved."); }} />}
      <div className="panel"><div className="panel-heading"><h3>Licence <StatePill state={row.state} /></h3>{online && (row.published ? <Pill tone="good">Online for the customer</Pill> : <button className="button secondary" onClick={() => void done("Checked.")}>Send online again</button>)}</div>
        <Facts items={[["First day", longDate(row.terms.startsOn)], ["Last paid day", row.terms.endsOn ? longDate(row.terms.endsOn) : "No end"], ["Program closes after", row.closesOn && longDate(row.closesOn)], ["Time left", left(row)], ["Branches", row.terms.branches ?? "No limit"], ["Computers", row.terms.computers ?? "No limit"], ["People who sign in", row.terms.users ?? "No limit"], ["Must go online", row.terms.onlineEveryDays ? `At least every ${row.terms.onlineEveryDays} days` : "Never needed"]]} />
        {row.terms.message && <p className="vendor-message table-note"><strong>The customer sees</strong>{row.terms.message}</p>}</div>
      <div className="panel"><div className="panel-heading"><h3>Contact</h3><button className="button secondary" onClick={() => setForm("contact")}>Edit</button></div><Facts items={[["Phone", row.contact.phone || "—"], ["Email", row.contact.email || "—"], ["Your note", row.contact.note || "—"]]} /></div>
      <div className="panel"><div className="panel-heading"><h3>Computers <span className="count">{row.computers.length}</span></h3>{!ended && <button className="button secondary" onClick={() => setForm("computer")}>＋ Add computer</button>}</div><div className="table-wrap"><table><thead><tr><th>Computer</th><th>Program version</th><th>Added</th><th /></tr></thead><tbody>{row.computers.map((item) => <tr key={item.deviceId}><td className="code">{item.deviceId}</td><td>{item.appVersion}</td><td>{longDate(item.addedOn)}</td><td className="row-actions">{!ended && row.computers.length > 1 && <button className="table-action" onClick={() => cut(item.deviceId)}>Remove</button>}</td></tr>)}</tbody></table></div></div>
      <SendByHand customer={row} text={text} notify={notify} />
      <div className="panel"><div className="panel-heading"><div><h3>History</h3><p>Every approval and change, newest first</p></div></div><div className="table-wrap"><table><thead><tr><th>Date</th><th>What you did</th><th>Why</th><th>Last paid day</th></tr></thead><tbody>{row.history.map((item, index) => <tr key={index}><td>{longDate(item.on)}</td><td><strong>{item.action}</strong></td><td className="wrap">{item.reason || "—"}</td><td>{item.endsOn ? longDate(item.endsOn) : "No end"}</td></tr>)}</tbody></table></div></div>
      {deciding && <Decide row={row} decision={deciding} onClose={() => setDeciding(null)} onDone={done} />}</>;
  }}</Loaded>{ask && <ConfirmDialog ask={ask} onClose={() => setAsk(null)} />}</section>;
}

type FormProps = { onClose: () => void; onDone: (text: string) => Promise<void> };
function Renew({ row, online, onClose, onDone }: FormProps & { row: Customer; online: boolean }) {
  // A renewal goes on from the day after the last paid one, so no days are lost or paid twice.
  const next = row.terms.endsOn && row.terms.endsOn >= today() ? new Date(Date.parse(`${row.terms.endsOn}T00:00:00Z`) + 86_400_000).toISOString().slice(0, 10) : today();
  const [change, setChange] = useState(false);
  const [terms, setTerms] = useState({ ...row.terms, startsOn: next, message: "" });
  const [reason, setReason] = useState("");
  const { busy, failure, submit, errorFor } = useSubmit();
  const save = () => submit(async () => { await renew(row.id, change ? terms : { ...terms, startsOn: row.terms.startsOn }, reason); await onDone(change ? "Licence changed." : `Renewed until ${terms.endsOn ? longDate(terms.endsOn) : "further notice"}.`); });
  return <FormPanel title="Renew or change" text="The customer's program is updated as soon as it receives this." onClose={onClose}>
    <div className="segmented" role="radiogroup" aria-label="What to do">{([[false, "Renew"], [true, "Change what is allowed"]] as const).map(([id, label]) => <button key={label} type="button" role="radio" aria-checked={change === id} className={change === id ? "selected" : ""} onClick={() => { setChange(id); setTerms({ ...row.terms, startsOn: id ? row.terms.startsOn : next, message: id ? row.terms.message : "" }); }}>{label}</button>)}</div>
    <form key={String(change)} className="employee-form" onSubmit={(event) => { event.preventDefault(); void save(); }}><TermsFields terms={terms} onChange={setTerms} start={change ? (row.terms.endsOn ? "date" : "never") : "12"} online={online} errorFor={errorFor} />
      <div className="detail-wide"><Field label="Why (optional)" error={errorFor("reason")} hint="Only you see this, for example “Paid by M-Pesa, ref 7XK2”."><input maxLength={240} value={reason} onChange={(event) => setReason(event.target.value)} /></Field></div>
      <FormError failure={failure} shown={["startsOn", "endsOn", "graceDays", "branches", "computers", "users", "onlineEveryDays", "edition", "message", "reason"]} /><div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>Cancel</button><button className="button primary" disabled={busy}>{busy ? "Saving…" : change ? "Save change" : "Renew"}</button></div></form></FormPanel>;
}
function AddComputer({ id, onClose, onDone }: FormProps & { id: string }) {
  const [text, setText] = useState("");
  const { busy, failure, submit, errorFor } = useSubmit();
  return <FormPanel title="Add a computer" text="Paste the request made on that computer, under Business Settings, Licence." onClose={onClose}><form className="form-stack" onSubmit={(event) => { event.preventDefault(); void submit(async () => { await addComputer(id, text); await onDone("Computer added."); }); }}><Field label="Request text" error={errorFor("request") ?? errorFor("computers")}><textarea className="long-text" rows={4} required spellCheck={false} value={text} onChange={(event) => setText(event.target.value)} /></Field><FormError failure={failure} shown={["request", "computers"]} /><div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>Cancel</button><button className="button primary" disabled={busy || !text.trim()}>{busy ? "Adding…" : "Add computer"}</button></div></form></FormPanel>;
}
function EditContact({ row, onClose, onDone }: { row: Customer; onClose: () => void; onDone: () => Promise<void> }) {
  const [contact, setValue] = useState(row.contact);
  const { busy, failure, submit, errorFor } = useSubmit();
  return <FormPanel title="Contact" text="Kept only on your computer." onClose={onClose}><form className="employee-form" onSubmit={(event) => { event.preventDefault(); void submit(async () => { await setContact(row.id, contact); await onDone(); }); }}><ContactFields contact={contact} onChange={setValue} errorFor={errorFor} /><FormError failure={failure} shown={["phone", "email", "note"]} /><div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>Cancel</button><button className="button primary" disabled={busy}>{busy ? "Saving…" : "Save contact"}</button></div></form></FormPanel>;
}
const decisions: Record<Decision, [string, string, string, string]> = {
  pause: ["Pause", "Their program closes for daily work when it receives this. They can still download their records, and you can resume it any time.", "Pause licence", "Licence paused."],
  resume: ["Resume", "Their program opens again when it receives this.", "Resume licence", "Licence resumed."],
  withdraw: ["Withdraw", "This cannot be undone. Their program closes for daily work, and they can still download their records. To let them back later, approve a new request.", "Withdraw licence", "Licence withdrawn."],
};
function Decide({ row, decision, onClose, onDone }: FormProps & { row: Customer; decision: Decision }) {
  const [title, text, button, said] = decisions[decision];
  const [reason, setReason] = useState("");
  const [message, setMessage] = useState("");
  const { busy, failure, submit, errorFor } = useSubmit();
  return <Dialog label={`${title} ${row.businessName}`} onClose={busy ? undefined : onClose}><form className="form-stack" onSubmit={(event) => { event.preventDefault(); void submit(async () => { await decide(row.id, decision, reason, message); await onDone(said); }); }}>
    <div><h3>{title} {row.businessName}?</h3><p>{text}</p></div>
    {decision !== "resume" && <Field label="Why (only you see this)" error={errorFor("reason")}><input autoFocus required maxLength={240} value={reason} onChange={(event) => setReason(event.target.value)} /></Field>}
    <Field label="Message to the customer (optional)" error={errorFor("message")}><input maxLength={300} value={message} placeholder={decision === "pause" ? "e.g. Please call me about the payment." : ""} onChange={(event) => setMessage(event.target.value)} /></Field>
    <FormError failure={failure} shown={["reason", "message"]} /><div className="form-actions"><button type="button" className="button secondary" disabled={busy} onClick={onClose}>Go back</button><button className="button primary" disabled={busy}>{busy ? "Working…" : button}</button></div></form></Dialog>;
}
