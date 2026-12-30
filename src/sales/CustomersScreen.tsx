import { useState, type FormEvent } from "react";
import { PrintButton } from "../print";
import type { ScreenProps } from "../access";
import { ConfirmDialog, Empty, Field, FormError, FormPanel, Loaded, PageIntro, longDate, Status, optionalOf, textOf, useLoad, useSubmit, type Ask } from "../ui";
import { listBranches, newRequestId, type Branch } from "../operations/api";
import { ImportPanel } from "../importing/ImportPanel";
import { configureCustomerCredit, createCustomer, customerOpenings, customerStatement, listCustomers, recordCustomerOpening, recordPayment, refundCustomerCredit, removeCustomerOpening, setCustomerActive, updateCustomer, type Customer, type StatementEntry } from "./api";
import { OpeningForm, TenderFields, cashTender, isRepeated, tenderOf } from "./shared";
import { t } from "../i18n";

export function CustomersScreen({ id, ...props }: ScreenProps & { id?: string | undefined }) {
  const { access, notify } = props;
  const [openId, setOpenId] = useState<string | null>(id ?? null);
  const [filter, setFilter] = useState({ search: "", status: "active", owingOnly: false });
  const [adding, setAdding] = useState<"one" | "list" | null>(null);
  const customers = useLoad(() => listCustomers({ ...filter, limit: 200 }), [filter]);
  if (openId) return <CustomerDetails key={openId} {...props} id={openId} onBack={() => { setOpenId(null); void customers.reload(); }} />;
  return <section className="page-stack">
    <PageIntro title={t("Customers")} subtitle={t("Who buys from you, what they owe and the credit they hold.")} action={access.can("customer.create") && <div className="toolbar-actions"><button className="button secondary" onClick={() => setAdding("list")}>{t("Import from Excel")}</button><button className="button primary" onClick={() => setAdding("one")}>{t("＋ Add customer")}</button></div>} />
    {adding === "list" && <ImportPanel kind="customers" onClose={() => setAdding(null)} onDone={(text) => { setAdding(null); notify(text); void customers.reload(); }} />}
    {adding === "one" && <CustomerForm customer={null} onClose={() => setAdding(null)} onSaved={(saved) => { setAdding(null); notify(t("{0} added.", saved.name)); setOpenId(saved.id); }} />}
    <div className="panel">
      <div className="filter-row"><input className="search-input" type="search" aria-label={t("Search customers")} placeholder={t("Name or phone…")} value={filter.search} onChange={(event) => setFilter({ ...filter, search: event.target.value })} />
        <select className="search-input" aria-label={t("Status filter")} value={filter.status} onChange={(event) => setFilter({ ...filter, status: event.target.value })}><option value="active">{t("Active")}</option><option value="inactive">{t("Inactive")}</option><option value="all">{t("All")}</option></select>
        <label className="check-row"><input type="checkbox" checked={filter.owingOnly} onChange={(event) => setFilter({ ...filter, owingOnly: event.target.checked })} />{" "}{t("Only those who owe")}</label></div>
      <Loaded from={customers}>{(page) => page.items.length ? <><div className="table-wrap"><table><thead><tr><th>{t("Customer")}</th><th>{t("Buys on credit")}</th><th className="number">{t("Owes ({0})", access.me.currency)}</th><th className="number">{t("Has credit")}</th><th>{t("Status")}</th><th /></tr></thead><tbody>{page.items.map((row) => <tr key={row.id}>
        <td><strong>{row.name}</strong><small>{row.phone || t("No phone")}</small></td><td>{row.creditAllowed ? row.creditLimit ? t("Up to {0}", row.creditLimit) : t("Yes, no limit") : t("No")}</td><td className="number"><strong>{row.owed}</strong></td><td className="number">{row.credit}</td><td><Status value={row.isActive ? "active" : "inactive"} /></td>
        <td className="row-actions"><button className="table-action" aria-label={t("Open {0}", row.name)} onClick={() => setOpenId(row.id)}>{t("Open")}</button></td>
      </tr>)}</tbody></table></div>{page.hasMore && <p className="inline-note table-note">{t("Showing the first {0}. Search to narrow the list.", page.items.length)}</p>}</>
        : <Empty title={filter.search || filter.owingOnly ? t("No matching customers") : t("No customers yet")} text={filter.search || filter.owingOnly ? t("Try another search or filter.") : t("Add customers to sell on credit and see what they owe.")} />}</Loaded>
    </div>
  </section>;
}

function CustomerForm({ customer, onClose, onSaved }: { customer: Customer | null; onClose: () => void; onSaved: (customer: Customer) => void }) {
  const { busy, failure, submit, errorFor } = useSubmit();
  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    const input = { name: textOf(data, "name"), phone: optionalOf(data, "phone"), note: optionalOf(data, "note") };
    void submit(async () => onSaved(customer ? await updateCustomer(customer.id, customer.version, input) : await createCustomer(input)));
  }
  return <FormPanel title={customer ? t("Edit customer") : t("New customer")} text={customer ? t("Past sales keep the name they were made under.") : t("Buying on credit is off until it is allowed.")} onClose={onClose}><form className="employee-form" onSubmit={save}>
    <Field label={t("Customer name")} error={errorFor("name")}><input name="name" required maxLength={160} defaultValue={customer?.name ?? ""} /></Field>
    <Field label={t("Phone")} error={errorFor("phone")}><input name="phone" maxLength={40} defaultValue={customer?.phone ?? ""} placeholder="+255…" /></Field>
    <Field label={t("Note")} error={errorFor("note")}><input name="note" maxLength={500} defaultValue={customer?.note ?? ""} /></Field>
    <FormError failure={failure} shown={["name", "phone", "note"]} />
    <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>{t("Cancel")}</button><button className="button primary" disabled={busy}>{busy ? t("Saving…") : t("Save customer")}</button></div>
  </form></FormPanel>;
}

const kinds: Record<StatementEntry["kind"], string> = { opening: t("Opening debt"), opening_reversal: t("Opening debt removed"), sale: t("Sale"), payment: t("Payment"), payment_reversal: t("Payment reversed"), return: t("Return"), refund: t("Refund") };

function CustomerDetails({ id, access, notify, go, onBack }: ScreenProps & { id: string; onBack: () => void }) {
  const [dates, setDates] = useState({ from: "", to: "" });
  const statement = useLoad(() => customerStatement(id, dates.from || null, dates.to || null), [id, dates]);
  const branches = useLoad(async () => (access.can("payment.receive") || access.can("refund.issue") || access.canEverywhere("customer.credit.configure") ? listBranches().catch(() => []) : []), []);
  const openings = useLoad(() => customerOpenings(id), [id]);
  const [form, setForm] = useState<"edit" | "credit" | "pay" | "refund" | "opening" | null>(null);
  const [ask, setAsk] = useState<Ask | null>(null);
  const done = async (text: string) => { setForm(null); await Promise.all([statement.reload(), openings.reload()]); notify(text); };
  const close = () => setForm(null);

  return <section className="page-stack">
    <button className="text-button back-link" onClick={onBack}>{t("← All customers")}</button>
    <Loaded from={statement}>{(page) => {
      const customer = page.customer;
      const places = branches.data ?? [];
      return <>
        <PageIntro title={customer.name} subtitle={customer.phone || t("No phone recorded")} action={<div className="toolbar-actions">
          {access.can("payment.receive") && customer.owed !== "0" && places.length > 0 && <button className="button primary" onClick={() => setForm("pay")}>{t("Receive payment")}</button>}
          {access.can("refund.issue") && customer.credit !== "0" && places.length > 0 && <button className="button secondary" onClick={() => setForm("refund")}>{t("Refund credit")}</button>}
          {access.canEverywhere("customer.credit.configure") && <button className="button secondary" onClick={() => setForm("credit")}>{t("Credit terms")}</button>}
          {access.canEverywhere("customer.credit.configure") && places.length > 0 && <button className="button secondary" onClick={() => setForm("opening")}>{t("Add opening debt")}</button>}
          {access.canEverywhere("customer.update") && <><button className="button secondary" onClick={() => setForm("edit")}>{t("Edit")}</button><button className="button secondary" onClick={() => setAsk({
            title: `${customer.isActive ? t("Deactivate") : t("Activate")} ${customer.name}?`, text: customer.isActive ? t("They can no longer buy, but can still pay what they owe.") : t("They can buy again."), confirm: customer.isActive ? t("Deactivate") : t("Activate"), reason: "none",
            run: async () => { await setCustomerActive(customer.id, customer.version, !customer.isActive); await done(customer.isActive ? t("Customer deactivated.") : t("Customer activated.")); },
          })}>{customer.isActive ? t("Deactivate") : t("Activate")}</button></>}
        </div>} />
        {form === "edit" && <CustomerForm customer={customer} onClose={close} onSaved={() => void done(t("Customer updated."))} />}
        {form === "credit" && <CreditForm customer={customer} currency={page.currency} onClose={close} onDone={done} />}
        {form === "opening" && <OpeningForm today={access.me.today} currency={page.currency} branches={places} text={t("What {0} already owed before you used this program. It is not counted as a sale.", customer.name)} onClose={close} save={async (requestId, input) => { const made = await recordCustomerOpening(requestId, { customerId: customer.id, ...input }); await done(t("{0} recorded.", made.number)); }} />}
        {(form === "pay" || form === "refund") && <MoneyForm key={form} kind={form} customer={customer} currency={page.currency} branches={places} onClose={close} onDone={done} />}
        <div className="panel"><dl className="detail-list money-list">
          <div><dt>{t("Owes")}</dt><dd>{page.currency} {customer.owed}</dd></div><div><dt>{t("Has credit")}</dt><dd>{page.currency} {customer.credit}</dd></div><div><dt>{t("Balance")}</dt><dd>{page.currency} {customer.balance}</dd></div>
          <div><dt>{t("Buys on credit")}</dt><dd>{customer.creditAllowed ? customer.creditLimit ? t("Up to {0}", customer.creditLimit) : t("Yes, no limit") : t("No")}</dd></div><div><dt>{t("Status")}</dt><dd><Status value={customer.isActive ? "active" : "inactive"} /></dd></div>
          {customer.note && <div className="detail-wide"><dt>{t("Note")}</dt><dd>{customer.note}</dd></div>}
        </dl></div>
        {(openings.data?.length ?? 0) > 0 && <div className="panel"><div className="panel-heading"><div><h3>{t("Opening debts")}</h3><p>{t("Owed from before you used this program")}</p></div></div><div className="table-wrap"><table><thead><tr><th>{t("Number")}</th><th>{t("Owed since")}</th><th>{t("Branch")}</th><th className="number">{t("Amount")}</th><th className="number">{t("Still owed")}</th><th /></tr></thead><tbody>{openings.data?.map((row) => <tr key={row.id}><td><strong>{row.number}</strong><small>{row.removedReason ? t("Removed: {0}", row.removedReason) : row.note}</small></td><td>{longDate(row.owedSince)}</td><td>{row.branchName}</td><td className="number">{row.amount}</td><td className="number"><strong>{row.outstanding}</strong></td><td className="row-actions">{row.canRemove && <button className="table-action" onClick={() => setAsk({ title: t("Remove {0}?", row.number), text: t("Only for a debt entered by mistake. They no longer owe it, and both entries stay in the statement."), confirm: t("Remove debt"), reason: "required", run: async (reason) => { await removeCustomerOpening(row.id, reason); await done(t("{0} removed.", row.number)); } })}>{t("Remove")}</button>}</td></tr>)}</tbody></table></div></div>}
        <div className="panel"><div className="table-toolbar"><div><h3>{t("Statement")}</h3><p>{t("A plus raises what they owe; a minus lowers it")}</p></div><div className="toolbar-actions"><PrintButton title={t("Statement {0}", customer.name)} /><input className="search-input" type="date" aria-label={t("From date")} value={dates.from} onChange={(event) => setDates({ ...dates, from: event.target.value })} /><input className="search-input" type="date" aria-label={t("To date")} value={dates.to} onChange={(event) => setDates({ ...dates, to: event.target.value })} /></div></div>
          {page.entries.length ? <div className="table-wrap"><table><thead><tr><th>{t("Date")}</th><th>{t("Entry")}</th><th>{t("Number")}</th><th>{t("Branch")}</th><th className="number">{t("Change")}</th><th className="number">{t("Balance")}</th></tr></thead><tbody>
            {dates.from && <tr><td colSpan={5}>{t("Balance before {0}", longDate(dates.from))}</td><td className="number">{page.openingBalance}</td></tr>}
            {page.entries.map((entry, index) => <tr key={index}><td>{longDate(entry.businessDate)}</td><td>{kinds[entry.kind]}</td><td>{entry.kind === "sale" ? <button className="table-action" onClick={() => go({ page: "sales", tab: "history", id: entry.sourceId })}>{entry.number}</button> : entry.number}</td><td>{entry.branchName}</td><td className="number">{entry.change.startsWith("-") ? entry.change.replace("-", "−") : `+${entry.change}`}</td><td className="number"><strong>{entry.balance}</strong></td></tr>)}
          </tbody></table></div> : <Empty title={t("Nothing here")} text={t("Sales, payments and returns for this customer appear here.")} />}
        </div>
      </>;
    }}</Loaded>
    {ask && <ConfirmDialog ask={ask} onClose={() => setAsk(null)} />}
  </section>;
}

type FormProps = { customer: Customer; currency: string; onClose: () => void; onDone: (text: string) => Promise<void> };

function CreditForm({ customer, currency, onClose, onDone }: FormProps) {
  const { busy, failure, submit, errorFor } = useSubmit();
  const [allowed, setAllowed] = useState(customer.creditAllowed);
  const [limit, setLimit] = useState(customer.creditLimit ?? "");
  function save(event: FormEvent) {
    event.preventDefault();
    void submit(async () => { await configureCustomerCredit(customer.id, customer.version, allowed, limit.trim() || null); await onDone(t("Credit terms saved.")); });
  }
  return <FormPanel title={t("Credit terms")} text={t("Decide whether this customer may take goods before paying.")} onClose={onClose}><form className="employee-form" onSubmit={save}>
    <label className="check-row"><input type="checkbox" checked={allowed} onChange={(event) => setAllowed(event.target.checked)} />{" "}{t("May buy on credit")}</label>
    <Field label={t("Most they may owe ({0})", currency)} hint={t("Leave empty for no limit.")} error={errorFor("creditLimit")}><input inputMode="decimal" value={limit} disabled={!allowed} onChange={(event) => setLimit(event.target.value)} /></Field>
    <FormError failure={failure} shown={["creditLimit"]} />
    <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>{t("Cancel")}</button><button className="button primary" disabled={busy}>{busy ? t("Saving…") : t("Save terms")}</button></div>
  </form></FormPanel>;
}

/** Money in against the oldest unpaid sales, or customer credit paid out. */
function MoneyForm({ kind, customer, currency, branches, onClose, onDone }: FormProps & { kind: "pay" | "refund"; branches: Branch[] }) {
  const { busy, failure, submit, errorFor } = useSubmit();
  const [requestId] = useState(newRequestId);
  const [branchId, setBranchId] = useState(branches[0]?.id ?? "");
  const [amount, setAmount] = useState("");
  const [reason, setReason] = useState("");
  const [tender, setTender] = useState(cashTender);
  const paying = kind === "pay";
  function save(event: FormEvent) {
    event.preventDefault();
    void submit(async () => {
      const base = { customerId: customer.id, branchId, amount, tender: tenderOf(tender) };
      const payment = paying ? await recordPayment(requestId, { ...base, note: null, allocations: null }) : await refundCustomerCredit(requestId, { ...base, reason });
      await onDone(t("{0} recorded.", payment.number));
    });
  }
  return <FormPanel title={paying ? t("Receive payment") : t("Refund credit")} text={paying ? t("{0} owes {1} {2}. The oldest debts are settled first.", customer.name, currency, customer.owed) : t("{0} holds {1} {2} of credit.", customer.name, currency, customer.credit)} onClose={onClose}><form className="employee-form" onSubmit={save}>
    {branches.length > 1 && <Field label={t("Branch")}><select value={branchId} onChange={(event) => setBranchId(event.target.value)}>{branches.map((row) => <option key={row.id} value={row.id}>{row.name}</option>)}</select></Field>}
    <Field label={t("Amount ({0})", currency)} error={errorFor("amount")}><input inputMode="decimal" required value={amount} onChange={(event) => setAmount(event.target.value)} /></Field>
    <TenderFields value={tender} onChange={setTender} askRepeated={isRepeated(failure)} error={errorFor("reference")} />
    {!paying && <Field label={t("Reason")} error={errorFor("reason")}><input required maxLength={240} value={reason} onChange={(event) => setReason(event.target.value)} /></Field>}
    <FormError failure={failure} shown={["amount", "reference", "reason"]} />
    <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>{t("Cancel")}</button><button className="button primary" disabled={busy}>{busy ? t("Saving…") : paying ? t("Record payment") : t("Pay refund")}</button></div>
  </form></FormPanel>;
}
