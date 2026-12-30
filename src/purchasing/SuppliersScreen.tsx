import { useState, type FormEvent } from "react";
import { BackLink, ConfirmDialog, Empty, Facts, Field, FormError, FormPanel, Loaded, PageIntro, Status, longDate, optionalOf, textOf, useLoad, useSubmit, type Ask } from "../ui";
import { PrintButton } from "../print";
import { ImportPanel } from "../importing/ImportPanel";
import { listBranches } from "../operations/api";
import { OpeningForm } from "../sales/shared";
import { createSupplier, getSupplier, listSuppliers, recordSupplierOpening, saveSupplierContact, setSupplierActive, supplierStatement, updateSupplier, type Contact, type Supplier } from "./api";
import type { PurchasingProps } from "./PurchasingModule";

type Props = Omit<PurchasingProps, "startId">;
const entryNames: Record<string, string> = { opening: "Opening debt", invoice: "Invoice", invoice_reversal: "Invoice reversed", payment: "Payment", payment_reversal: "Payment reversed", credit: "Credit", refund: "Money back" };

export function SuppliersScreen({ startId, ...props }: PurchasingProps) {
  const [id, setId] = useState(startId);
  if (id) return <SupplierDetails {...props} id={id} onBack={() => setId(null)} />;
  return <SupplierList {...props} onOpen={setId} />;
}

function SupplierList({ access, notify, onOpen }: Props & { onOpen: (id: string) => void }) {
  const [filter, setFilter] = useState({ search: "", status: "active", owingOnly: false });
  const [adding, setAdding] = useState<"one" | "list" | null>(null);
  const suppliers = useLoad(() => listSuppliers({ ...filter, limit: 200 }), [filter]);
  const filtered = filter.search !== "" || filter.status !== "active" || filter.owingOnly;
  return <section className="page-stack">
    <PageIntro title="Suppliers" subtitle="Who you buy from, and what you owe each one." action={access.can("supplier.manage") && <div className="toolbar-actions"><button className="button secondary" onClick={() => setAdding("list")}>Import from Excel</button><button className="button primary" onClick={() => setAdding("one")}>＋ Add supplier</button></div>} />
    {adding === "list" && <ImportPanel kind="suppliers" onClose={() => setAdding(null)} onDone={(text) => { setAdding(null); notify(text); void suppliers.reload(); }} />}
    {adding === "one" && <SupplierForm supplier={null} onClose={() => setAdding(null)} onSaved={(supplier) => { notify(`${supplier.name} added.`); onOpen(supplier.id); }} />}
    <div className="panel"><div className="filter-row"><input className="search-input" type="search" aria-label="Search suppliers" placeholder="Name or phone…" value={filter.search} onChange={(event) => setFilter({ ...filter, search: event.target.value })} />
      <select className="search-input" aria-label="Supplier status" value={filter.status} onChange={(event) => setFilter({ ...filter, status: event.target.value })}><option value="active">Active</option><option value="inactive">Inactive</option><option value="">All</option></select><label className="check-row"><input type="checkbox" checked={filter.owingOnly} onChange={(event) => setFilter({ ...filter, owingOnly: event.target.checked })} /> Only those you owe</label></div>
      <Loaded from={suppliers}>{(page) => page.items.length ? <><div className="table-wrap"><table><thead><tr><th>Supplier</th><th>Contact</th><th className="number">You owe</th><th className="number">Unused credit</th><th>Status</th><th /></tr></thead><tbody>{page.items.map((row) => <tr key={row.id}><td><strong>{row.name}</strong>{row.address && <small>{row.address}</small>}</td><td>{row.phone || "—"}<small>{row.email || "No email"}</small></td><td className="number"><strong>{row.owed}</strong></td><td className="number">{row.credit}</td><td><Status value={row.isActive ? "active" : "inactive"} /></td><td className="row-actions"><button className="table-action" aria-label={`Open ${row.name}`} onClick={() => onOpen(row.id)}>Open</button></td></tr>)}</tbody></table></div>{page.hasMore && <p className="table-note empty-inline">Only the first 200 are shown. Search to find others.</p>}</>
        : <Empty title={filtered ? "No matching suppliers" : "No suppliers yet"} text={filtered ? "Change the search or the filters." : "Add the first business you buy from."} />}</Loaded></div>
  </section>;
}

function SupplierForm({ supplier, onClose, onSaved }: { supplier: Supplier | null; onClose: () => void; onSaved: (supplier: Supplier) => void }) {
  const { busy, failure, submit, errorFor } = useSubmit();
  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    const terms = textOf(data, "paymentTermsDays");
    const input = { name: textOf(data, "name"), phone: optionalOf(data, "phone"), email: optionalOf(data, "email"), address: optionalOf(data, "address"), taxNumber: optionalOf(data, "taxNumber"), paymentDetails: optionalOf(data, "paymentDetails"), paymentTermsDays: terms ? Number(terms) : null, note: optionalOf(data, "note") };
    void submit(async () => onSaved(supplier ? await updateSupplier(supplier.id, supplier.version, input) : await createSupplier(input)));
  }
  return <FormPanel title={supplier ? "Edit supplier" : "New supplier"} text="Only the name is required." onClose={onClose}><form className="employee-form" onSubmit={save}>
    <Field label="Name" error={errorFor("name")}><input name="name" required maxLength={160} autoFocus defaultValue={supplier?.name} /></Field>
    <Field label="Phone" error={errorFor("phone")}><input name="phone" maxLength={40} defaultValue={supplier?.phone} placeholder="+255…" /></Field>
    <Field label="Email" error={errorFor("email")}><input name="email" type="email" maxLength={254} defaultValue={supplier?.email} /></Field>
    <Field label="Address" error={errorFor("address")}><input name="address" maxLength={240} defaultValue={supplier?.address} /></Field>
    <Field label="TIN" error={errorFor("taxNumber")}><input name="taxNumber" maxLength={40} defaultValue={supplier?.taxNumber} /></Field>
    <Field label="Days to pay after an invoice" error={errorFor("paymentTermsDays")} hint="Used as the due date when an invoice has none."><input name="paymentTermsDays" type="number" min={0} max={365} step={1} defaultValue={supplier?.paymentTermsDays ?? ""} /></Field>
    <Field label="How to pay them" error={errorFor("paymentDetails")} hint="For example a bank account or mobile money number."><input name="paymentDetails" maxLength={500} defaultValue={supplier?.paymentDetails} /></Field>
    <Field label="Note" error={errorFor("note")}><input name="note" maxLength={500} defaultValue={supplier?.note} /></Field>
    <FormError failure={failure} shown={["name", "phone", "email", "address", "taxNumber", "paymentTermsDays", "paymentDetails", "note"]} />
    <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>Cancel</button><button className="button primary" disabled={busy}>{busy ? "Saving…" : "Save supplier"}</button></div>
  </form></FormPanel>;
}

function SupplierDetails({ access, notify, open, id, onBack }: Props & { id: string; onBack: () => void }) {
  const [dates, setDates] = useState({ from: "", to: "" });
  const supplier = useLoad(() => getSupplier(id), [id]);
  const statement = useLoad(() => supplierStatement(id, dates.from || null, dates.to || null), [id, dates]);
  const branches = useLoad(async () => (access.can("supplier_invoice.record") ? (await listBranches().catch(() => [])).filter((row) => row.isActive) : []), []);
  const [editing, setEditing] = useState(false);
  const [opening, setOpening] = useState(false);
  const [contact, setContact] = useState<Contact | "new" | null>(null);
  const [ask, setAsk] = useState<Ask | null>(null);
  const manage = access.can("supplier.manage");
  return <section className="page-stack"><BackLink onClick={onBack}>All suppliers</BackLink>
    <Loaded from={supplier}>{(row) => {
      const toggle = () => setAsk({ title: `${row.isActive ? "Deactivate" : "Reactivate"} ${row.name}?`, text: row.isActive ? "They can no longer be chosen. Their history is kept." : "They can be chosen again.", confirm: row.isActive ? "Deactivate" : "Reactivate", reason: "none", run: async () => { await setSupplierActive(row.id, row.version, !row.isActive); await supplier.reload(); notify(row.isActive ? "Supplier deactivated." : "Supplier reactivated."); } });
      return <>
        <PageIntro title={row.name} subtitle={row.address || "Supplier"} action={<div className="toolbar-actions no-print"><PrintButton title={`Statement ${row.name}`} />{manage && <button className="button secondary" onClick={toggle}>{row.isActive ? "Deactivate" : "Reactivate"}</button>}{manage && <button className="button secondary" onClick={() => setEditing(true)}>Edit</button>}{access.can("supplier_invoice.record") && (branches.data?.length ?? 0) > 0 && <button className="button secondary" onClick={() => setOpening(true)}>Add opening debt</button>}{access.can("supplier_payment.record") && row.owed !== "0" && <button className="button primary" onClick={() => open("payments", `supplier:${row.id}`)}>Pay</button>}</div>} />
        {editing && <SupplierForm supplier={row} onClose={() => setEditing(false)} onSaved={async () => { setEditing(false); await supplier.reload(); notify("Supplier updated."); }} />}
        {opening && <OpeningForm askDue today={access.me.today} currency={access.me.currency} branches={branches.data ?? []} text={`What you already owed ${row.name} before you used this program. It is not counted as bought.`} onClose={() => setOpening(false)} save={async (requestId, input, dueDate) => { const made = await recordSupplierOpening(requestId, { supplierId: row.id, ...input, dueDate }); setOpening(false); await Promise.all([supplier.reload(), statement.reload()]); notify(`${made.number} recorded.`); }} />}
        <div className="report-tiles"><div className="panel"><span>You owe</span><strong>{access.me.currency} {row.owed}</strong></div><div className="panel"><span>Unused credit</span><strong>{access.me.currency} {row.credit}</strong></div><div className="panel"><span>Days to pay</span><strong>{row.paymentTermsDays ?? "Not set"}</strong></div></div>
        <div className="panel"><div className="panel-heading"><h3>Details</h3><Status value={row.isActive ? "active" : "inactive"} /></div><Facts items={[["Phone", row.phone], ["Email", row.email], ["TIN", row.taxNumber], ["How to pay them", row.paymentDetails], ["Note", row.note]]} />
          {(row.contacts.length > 0 || manage) && <div className="sub-section no-print"><div className="panel-heading"><h3>People</h3>{manage && <button className="button secondary" onClick={() => setContact("new")}>＋ Add person</button>}</div>
            {contact && <ContactForm key={contact === "new" ? "new" : contact.id} supplierId={row.id} contact={contact === "new" ? null : contact} onClose={() => setContact(null)} onSaved={async () => { setContact(null); await supplier.reload(); notify("Contact saved."); }} />}
            {row.contacts.length > 0 && <div className="table-wrap"><table><thead><tr><th>Name</th><th>Phone</th><th>Email</th><th>Status</th><th /></tr></thead><tbody>{row.contacts.map((person) => <tr key={person.id}><td><strong>{person.name}</strong>{person.position && <small>{person.position}</small>}</td><td>{person.phone || "—"}</td><td>{person.email || "—"}</td><td><Status value={person.isActive ? "active" : "inactive"} /></td><td className="row-actions">{manage && <button className="table-action" onClick={() => setContact(person)}>Edit</button>}</td></tr>)}</tbody></table></div>}</div>}</div>
        <div className="panel"><div className="panel-heading"><div><h3>Statement</h3><p>Every invoice, payment and credit, oldest first</p></div><div className="toolbar-actions no-print"><input className="search-input" type="date" aria-label="From date" value={dates.from} onChange={(event) => setDates({ ...dates, from: event.target.value })} /><input className="search-input" type="date" aria-label="To date" value={dates.to} onChange={(event) => setDates({ ...dates, to: event.target.value })} /></div></div>
          <Loaded from={statement}>{(data) => data.entries.length ? <div className="table-wrap"><table><thead><tr><th>Date</th><th>What</th><th>Their reference</th><th className="number">Change</th><th className="number">You owe</th></tr></thead><tbody>{data.dateFrom && <tr><td>{longDate(data.dateFrom)}</td><td colSpan={3}>Balance before</td><td className="number">{data.openingBalance}</td></tr>}{data.entries.map((entry) => <tr key={`${entry.kind}-${entry.sourceId}`}><td>{longDate(entry.businessDate)}</td><td><strong>{entryNames[entry.kind] ?? entry.kind.replaceAll("_", " ")}</strong><small>{entry.number}</small></td><td>{entry.supplierReference || "—"}</td><td className="number">{entry.change}</td><td className="number"><strong>{entry.balance}</strong></td></tr>)}</tbody></table></div> : <Empty title="Nothing in this period" text="Invoices and payments appear here." />}</Loaded></div>
      </>;
    }}</Loaded>{ask && <ConfirmDialog ask={ask} onClose={() => setAsk(null)} />}</section>;
}

function ContactForm({ supplierId, contact, onClose, onSaved }: { supplierId: string; contact: Contact | null; onClose: () => void; onSaved: () => Promise<void> }) {
  const { busy, failure, submit, errorFor } = useSubmit();
  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    void submit(async () => { await saveSupplierContact(supplierId, contact && { id: contact.id, version: contact.version }, { name: textOf(data, "name"), position: optionalOf(data, "position"), phone: optionalOf(data, "phone"), email: optionalOf(data, "email"), isActive: contact ? data.get("isActive") === "on" : null }); await onSaved(); });
  }
  return <form className="employee-form boxed" onSubmit={save}>
    <Field label="Name" error={errorFor("name")}><input name="name" required autoFocus maxLength={160} defaultValue={contact?.name} /></Field><Field label="Position" error={errorFor("position")}><input name="position" maxLength={100} defaultValue={contact?.position} /></Field>
    <Field label="Phone" error={errorFor("phone")}><input name="phone" maxLength={40} defaultValue={contact?.phone} /></Field><Field label="Email" error={errorFor("email")}><input name="email" type="email" maxLength={254} defaultValue={contact?.email} /></Field>
    {contact && <label className="check-row"><input type="checkbox" name="isActive" defaultChecked={contact.isActive} /> Still works there</label>}
    <FormError failure={failure} shown={["name", "position", "phone", "email"]} /><div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>Cancel</button><button className="button primary" disabled={busy}>{busy ? "Saving…" : "Save person"}</button></div>
  </form>;
}
