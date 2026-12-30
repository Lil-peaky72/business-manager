import { useState } from "react";
import { CircleCheck } from "lucide-react";
import { Facts, Field, FormError, PageIntro, useLoad, useSubmit } from "../../src/ui";
import { addComputer, approve, licenceText, readRequest, settings, type Contact, type Customer, type RequestView } from "./api";
import type { PageProps } from "./App";
import { ContactFields, CopyButton, TermsFields, messageFor, newTerms } from "./shared";

export function ApprovePage({ notify, open, send }: PageProps) {
  const [text, setText] = useState("");
  const [request, setRequest] = useState<RequestView | null>(null);
  const [done, setDone] = useState<{ customer: Customer; text: string } | null>(null);
  const { busy, failure, submit, errorFor } = useSubmit();
  const finish = async (customer: Customer, said: string) => { setDone({ customer, text: await licenceText(customer.id) }); await send(said); };
  if (done) return <section className="page-stack"><PageIntro title="Approved" subtitle={done.customer.businessName} />
    <div className="panel state-panel good"><CircleCheck size={38} aria-hidden="true" /><div><h3>{done.customer.businessName} has a licence</h3><p>With internet, their program finds it by itself if approvals are sent online. You can also send it by hand.</p></div><button className="button secondary" onClick={() => open("customers", done.customer.id)}>Open customer</button></div>
    <SendByHand customer={done.customer} text={done.text} notify={notify} /></section>;
  return <section className="page-stack"><PageIntro title="Approve a request" subtitle="The customer opens Business Settings, Licence, and sends you the text shown there." />
    <div className="panel"><div className="panel-heading"><div><h3>1. Paste the request</h3><p>It proves which business and computer it comes from. It holds none of their records.</p></div></div>
      <form className="form-stack" onSubmit={(event) => { event.preventDefault(); void submit(async () => setRequest(await readRequest(text))); }}><Field label="Request text" error={errorFor("request")}><textarea className="long-text" rows={5} required spellCheck={false} value={text} onChange={(event) => { setText(event.target.value); setRequest(null); }} /></Field>
        {!request && <><FormError failure={failure} shown={["request"]} /><div className="form-actions"><button className="button primary" disabled={busy || !text.trim()}>{busy ? "Reading…" : "Read request"}</button></div></>}</form></div>
    {request && <div className="panel"><div className="panel-heading"><div><h3>2. Who is asking</h3></div></div><Facts items={[["Business", <strong key="b">{request.businessName}</strong>], ["Program version", request.appVersion], ["Computer", <span key="c" className="code">{request.deviceId}</span>]]} />
      {request.customerId && <div className="form-stack table-note"><p className="inline-note">{request.knownComputer ? "This business and computer are already approved. Open the customer to renew or to send the licence again." : "This business already has a licence, and this is a computer it does not cover yet."}</p><FormError failure={failure} />
        <div className="form-actions"><button className="button secondary" onClick={() => open("customers", request.customerId!)}>Open customer</button>{!request.knownComputer && <button className="button primary" disabled={busy} onClick={() => void submit(async () => finish(await addComputer(request.customerId!, text), "Computer added."))}>{busy ? "Adding…" : "Add this computer"}</button>}</div></div>}</div>}
    {request && !request.customerId && <NewCustomer text={text} onDone={(customer) => finish(customer, `${customer.businessName} approved.`)} />}
  </section>;
}

function NewCustomer({ text, onDone }: { text: string; onDone: (customer: Customer) => Promise<void> }) {
  const [terms, setTerms] = useState(newTerms);
  const [contact, setContact] = useState<Contact>({ phone: "", email: "", note: "" });
  const place = useLoad(settings, []);
  const { busy, failure, submit, errorFor } = useSubmit();
  return <div className="panel"><div className="panel-heading"><div><h3>3. What you allow</h3><p>You can change any of this later.</p></div></div><form className="employee-form" onSubmit={(event) => { event.preventDefault(); void submit(async () => onDone(await approve(text, terms, contact))); }}>
    <TermsFields terms={terms} onChange={setTerms} start="12" online={!!place.data && place.data.place !== "nowhere"} errorFor={errorFor} /><ContactFields contact={contact} onChange={setContact} errorFor={errorFor} />
    <FormError failure={failure} shown={["startsOn", "endsOn", "graceDays", "branches", "computers", "users", "onlineEveryDays", "edition", "message", "phone", "email", "note"]} /><div className="form-actions"><button className="button primary" disabled={busy}>{busy ? "Approving…" : "Approve"}</button></div></form></div>;
}

export function SendByHand({ customer, text, notify }: { customer: Customer; text: string; notify: (text: string) => void }) {
  return <div className="panel"><div className="panel-heading"><div><h3>Send by hand</h3><p>Useful without internet. The text only works for this business, so WhatsApp or email is fine.</p></div><div className="toolbar-actions"><CopyButton text={text} label="Copy only the licence" onCopied={() => notify("Licence copied.")} /><CopyButton primary text={messageFor(customer, text)} label="Copy message for the customer" onCopied={() => notify("Message copied. Paste it into WhatsApp or an email.")} /></div></div>
    <textarea className="long-text" aria-label="Licence text" readOnly rows={5} value={text} onFocus={(event) => event.target.select()} /></div>;
}
