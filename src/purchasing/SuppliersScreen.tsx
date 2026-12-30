import { useState, type FormEvent } from "react";
import { BackLink, ConfirmDialog, Empty, Facts, Field, FormError, FormPanel, Loaded, PageIntro, Status, longDate, optionalOf, textOf, useLoad, useSubmit, type Ask } from "../ui";
import { PrintButton } from "../print";
import { ImportPanel } from "../importing/ImportPanel";
import { listBranches } from "../operations/api";
import { OpeningForm } from "../sales/shared";
import { createSupplier, getSupplier, listSuppliers, recordSupplierOpening, saveSupplierContact, setSupplierActive, supplierStatement, updateSupplier, type Contact, type Supplier } from "./api";
import type { PurchasingProps } from "./PurchasingModule";
import { t } from "../i18n";

type Props = Omit<PurchasingProps, "startId">;
const entryNames: Record<string, string> = { opening: t("Opening debt"), invoice: t("Invoice"), invoice_reversal: t("Invoice reversed"), payment: t("Payment"), payment_reversal: t("Payment reversed"), credit: t("Credit"), refund: t("Money back") };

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
    <PageIntro title={t("Suppliers")} subtitle={t("Who you buy from, and what you owe each one.")} action={access.can("supplier.manage") && <div className="toolbar-actions"><button className="button secondary" onClick={() => setAdding("list")}>{t("Import from Excel")}</button><button className="button primary" onClick={() => setAdding("one")}>{t("＋ Add supplier")}</button></div>} />
    {adding === "list" && <ImportPanel kind="suppliers" onClose={() => setAdding(null)} onDone={(text) => { setAdding(null); notify(text); void suppliers.reload(); }} />}
    {adding === "one" && <SupplierForm supplier={null} onClose={() => setAdding(null)} onSaved={(supplier) => { notify(t("{0} added.", supplier.name)); onOpen(supplier.id); }} />}
    <div className="panel"><div className="filter-row"><input className="search-input" type="search" aria-label={t("Search suppliers")} placeholder={t("Name or phone…")} value={filter.search} onChange={(event) => setFilter({ ...filter, search: event.target.value })} />
      <select className="search-input" aria-label={t("Supplier status")} value={filter.status} onChange={(event) => setFilter({ ...filter, status: event.target.value })}><option value="active">{t("Active")}</option><option value="inactive">{t("Inactive")}</option><option value="">{t("All")}</option></select><label className="check-row"><input type="checkbox" checked={filter.owingOnly} onChange={(event) => setFilter({ ...filter, owingOnly: event.target.checked })} />{" "}{t("Only those you owe")}</label></div>
      <Loaded from={suppliers}>{(page) => page.items.length ? <><div className="table-wrap"><table><thead><tr><th>{t("Supplier")}</th><th>{t("Contact")}</th><th className="number">{t("You owe")}</th><th className="number">{t("Unused credit")}</th><th>{t("Status")}</th><th /></tr></thead><tbody>{page.items.map((row) => <tr key={row.id}><td><strong>{row.name}</strong>{row.address && <small>{row.address}</small>}</td><td>{row.phone || "—"}<small>{row.email || t("No email")}</small></td><td className="number"><strong>{row.owed}</strong></td><td className="number">{row.credit}</td><td><Status value={row.isActive ? "active" : "inactive"} /></td><td className="row-actions"><button className="table-action" aria-label={t("Open {0}", row.name)} onClick={() => onOpen(row.id)}>{t("Open")}</button></td></tr>)}</tbody></table></div>{page.hasMore && <p className="table-note empty-inline">{t("Only the first 200 are shown. Search to find others.")}</p>}</>
        : <Empty title={filtered ? t("No matching suppliers") : t("No suppliers yet")} text={filtered ? t("Change the search or the filters.") : t("Add the first business you buy from.")} />}</Loaded></div>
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
  return <FormPanel title={supplier ? t("Edit supplier") : t("New supplier")} text={t("Only the name is required.")} onClose={onClose}><form className="employee-form" onSubmit={save}>
    <Field label={t("Name")} error={errorFor("name")}><input name="name" required maxLength={160} autoFocus defaultValue={supplier?.name} /></Field>
    <Field label={t("Phone")} error={errorFor("phone")}><input name="phone" maxLength={40} defaultValue={supplier?.phone} placeholder="+255…" /></Field>
    <Field label={t("Email")} error={errorFor("email")}><input name="email" type="email" maxLength={254} defaultValue={supplier?.email} /></Field>
    <Field label={t("Address")} error={errorFor("address")}><input name="address" maxLength={240} defaultValue={supplier?.address} /></Field>
    <Field label="TIN" error={errorFor("taxNumber")}><input name="taxNumber" maxLength={40} defaultValue={supplier?.taxNumber} /></Field>
    <Field label={t("Days to pay after an invoice")} error={errorFor("paymentTermsDays")} hint={t("Used as the due date when an invoice has none.")}><input name="paymentTermsDays" type="number" min={0} max={365} step={1} defaultValue={supplier?.paymentTermsDays ?? ""} /></Field>
    <Field label={t("How to pay them")} error={errorFor("paymentDetails")} hint={t("For example a bank account or mobile money number.")}><input name="paymentDetails" maxLength={500} defaultValue={supplier?.paymentDetails} /></Field>
    <Field label={t("Note")} error={errorFor("note")}><input name="note" maxLength={500} defaultValue={supplier?.note} /></Field>
    <FormError failure={failure} shown={["name", "phone", "email", "address", "taxNumber", "paymentTermsDays", "paymentDetails", "note"]} />
    <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>{t("Cancel")}</button><button className="button primary" disabled={busy}>{busy ? t("Saving…") : t("Save supplier")}</button></div>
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
  return <section className="page-stack"><BackLink onClick={onBack}>{t("All suppliers")}</BackLink>
    <Loaded from={supplier}>{(row) => {
      const toggle = () => setAsk({ title: `${row.isActive ? t("Deactivate") : t("Reactivate")} ${row.name}?`, text: row.isActive ? t("They can no longer be chosen. Their history is kept.") : t("They can be chosen again."), confirm: row.isActive ? t("Deactivate") : t("Reactivate"), reason: "none", run: async () => { await setSupplierActive(row.id, row.version, !row.isActive); await supplier.reload(); notify(row.isActive ? t("Supplier deactivated.") : t("Supplier reactivated.")); } });
      return <>
        <PageIntro title={row.name} subtitle={row.address || t("Supplier")} action={<div className="toolbar-actions no-print"><PrintButton title={t("Statement {0}", row.name)} />{manage && <button className="button secondary" onClick={toggle}>{row.isActive ? t("Deactivate") : t("Reactivate")}</button>}{manage && <button className="button secondary" onClick={() => setEditing(true)}>{t("Edit")}</button>}{access.can("supplier_invoice.record") && (branches.data?.length ?? 0) > 0 && <button className="button secondary" onClick={() => setOpening(true)}>{t("Add opening debt")}</button>}{access.can("supplier_payment.record") && row.owed !== "0" && <button className="button primary" onClick={() => open("payments", `supplier:${row.id}`)}>{t("Pay")}</button>}</div>} />
        {editing && <SupplierForm supplier={row} onClose={() => setEditing(false)} onSaved={async () => { setEditing(false); await supplier.reload(); notify(t("Supplier updated.")); }} />}
        {opening && <OpeningForm askDue today={access.me.today} currency={access.me.currency} branches={branches.data ?? []} text={t("What you already owed {0} before you used this program. It is not counted as bought.", row.name)} onClose={() => setOpening(false)} save={async (requestId, input, dueDate) => { const made = await recordSupplierOpening(requestId, { supplierId: row.id, ...input, dueDate }); setOpening(false); await Promise.all([supplier.reload(), statement.reload()]); notify(t("{0} recorded.", made.number)); }} />}
        <div className="report-tiles"><div className="panel"><span>{t("You owe")}</span><strong>{access.me.currency} {row.owed}</strong></div><div className="panel"><span>{t("Unused credit")}</span><strong>{access.me.currency} {row.credit}</strong></div><div className="panel"><span>{t("Days to pay")}</span><strong>{row.paymentTermsDays ?? t("Not set")}</strong></div></div>
        <div className="panel"><div className="panel-heading"><h3>{t("Details")}</h3><Status value={row.isActive ? "active" : "inactive"} /></div><Facts items={[[t("Phone"), row.phone], [t("Email"), row.email], ["TIN", row.taxNumber], [t("How to pay them"), row.paymentDetails], [t("Note"), row.note]]} />
          {(row.contacts.length > 0 || manage) && <div className="sub-section no-print"><div className="panel-heading"><h3>{t("People")}</h3>{manage && <button className="button secondary" onClick={() => setContact("new")}>{t("＋ Add person")}</button>}</div>
            {contact && <ContactForm key={contact === "new" ? "new" : contact.id} supplierId={row.id} contact={contact === "new" ? null : contact} onClose={() => setContact(null)} onSaved={async () => { setContact(null); await supplier.reload(); notify(t("Contact saved.")); }} />}
            {row.contacts.length > 0 && <div className="table-wrap"><table><thead><tr><th>{t("Name")}</th><th>{t("Phone")}</th><th>{t("Email")}</th><th>{t("Status")}</th><th /></tr></thead><tbody>{row.contacts.map((person) => <tr key={person.id}><td><strong>{person.name}</strong>{person.position && <small>{person.position}</small>}</td><td>{person.phone || "—"}</td><td>{person.email || "—"}</td><td><Status value={person.isActive ? "active" : "inactive"} /></td><td className="row-actions">{manage && <button className="table-action" onClick={() => setContact(person)}>{t("Edit")}</button>}</td></tr>)}</tbody></table></div>}</div>}</div>
        <div className="panel"><div className="panel-heading"><div><h3>{t("Statement")}</h3><p>{t("Every invoice, payment and credit, oldest first")}</p></div><div className="toolbar-actions no-print"><input className="search-input" type="date" aria-label={t("From date")} value={dates.from} onChange={(event) => setDates({ ...dates, from: event.target.value })} /><input className="search-input" type="date" aria-label={t("To date")} value={dates.to} onChange={(event) => setDates({ ...dates, to: event.target.value })} /></div></div>
          <Loaded from={statement}>{(data) => data.entries.length ? <div className="table-wrap"><table><thead><tr><th>{t("Date")}</th><th>{t("What")}</th><th>{t("Their reference")}</th><th className="number">{t("Change")}</th><th className="number">{t("You owe")}</th></tr></thead><tbody>{data.dateFrom && <tr><td>{longDate(data.dateFrom)}</td><td colSpan={3}>{t("Balance before")}</td><td className="number">{data.openingBalance}</td></tr>}{data.entries.map((entry) => <tr key={`${entry.kind}-${entry.sourceId}`}><td>{longDate(entry.businessDate)}</td><td><strong>{entryNames[entry.kind] ?? entry.kind.replaceAll("_", " ")}</strong><small>{entry.number}</small></td><td>{entry.supplierReference || "—"}</td><td className="number">{entry.change}</td><td className="number"><strong>{entry.balance}</strong></td></tr>)}</tbody></table></div> : <Empty title={t("Nothing in this period")} text={t("Invoices and payments appear here.")} />}</Loaded></div>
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
    <Field label={t("Name")} error={errorFor("name")}><input name="name" required autoFocus maxLength={160} defaultValue={contact?.name} /></Field><Field label={t("Position")} error={errorFor("position")}><input name="position" maxLength={100} defaultValue={contact?.position} /></Field>
    <Field label={t("Phone")} error={errorFor("phone")}><input name="phone" maxLength={40} defaultValue={contact?.phone} /></Field><Field label={t("Email")} error={errorFor("email")}><input name="email" type="email" maxLength={254} defaultValue={contact?.email} /></Field>
    {contact && <label className="check-row"><input type="checkbox" name="isActive" defaultChecked={contact.isActive} />{" "}{t("Still works there")}</label>}
    <FormError failure={failure} shown={["name", "position", "phone", "email"]} /><div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>{t("Cancel")}</button><button className="button primary" disabled={busy}>{busy ? t("Saving…") : t("Save person")}</button></div>
  </form>;
}
