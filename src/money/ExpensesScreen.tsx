import { useState, type FormEvent } from "react";
import type { ScreenProps } from "../access";
import { ConfirmDialog, Empty, Field, FormError, FormPanel, Loaded, PageIntro, Pager, Status, longDate, textOf, useLoad, useSubmit, type Ask } from "../ui";
import { decideExpense, listAccounts, listExpenseCategories, listMoneyRecords, reverseMoneyRecord, saveExpenseCategory, type MoneyRecord } from "./api";
import { RecordForm, RecordState } from "./shared";
import { t, word } from "../i18n";

const SIZE = 50;

export function ExpensesScreen({ access, notify, adding = false }: ScreenProps & { adding?: boolean }) {
  const [filter, setFilter] = useState({ search: "", status: "", dateFrom: "", dateTo: "", offset: 0 });
  const [doing, setDoing] = useState<"add" | "kinds" | null>(adding ? "add" : null);
  const [ask, setAsk] = useState<Ask | null>(null);
  const accounts = useLoad(listAccounts, []);
  const records = useLoad(() => listMoneyRecords({ ...filter, kind: "expense", limit: SIZE }), [filter]);
  const filtered = Object.entries(filter).some(([key, value]) => key !== "offset" && value !== "");
  const change = (patch: Partial<typeof filter>) => setFilter({ ...filter, offset: 0, ...patch });
  // The kinds are the same in every branch, so they belong to the owner.
  const addsKinds = access.canEverywhere("expense.approve");
  const after = async (text: string) => { await records.reload(); notify(text); };
  const say = (row: MoneyRecord) => t("{0} {1} for {2}{3}.", row.currency, row.amount, row.categoryName ? word(row.categoryName) : t("an expense"), row.payee ? `, ${row.payee}` : "");
  const decide = (row: MoneyRecord, approve: boolean) => setAsk({ title: `${approve ? t("Approve") : t("Reject")} ${row.number}?`, text: `${say(row)} ${approve ? t("The money leaves the account now.") : t("No money moves.")}`, confirm: approve ? t("Approve") : t("Reject"), reason: approve ? "optional" : "required", run: async (note) => { await decideExpense(row.id, approve, note || null); await after(approve ? t("{0} approved.", row.number) : t("{0} rejected.", row.number)); } });
  const reverse = (row: MoneyRecord) => setAsk({ title: t("Reverse {0}?", row.number), text: t("{0} The money returns to the account.", say(row)), confirm: t("Reverse expense"), reason: "required", run: async (reason) => { await reverseMoneyRecord(row.id, reason); await after(t("{0} reversed.", row.number)); } });
  return <section className="page-stack">
    <PageIntro title={t("Expenses")} subtitle={t("What running the business costs, apart from the goods you sell.")} action={<div className="toolbar-actions">{addsKinds && <button className="button secondary" onClick={() => setDoing("kinds")}>{t("Kinds of expense")}</button>}{access.can("expense.create") && <button className="button primary" onClick={() => setDoing("add")}>{t("＋ Record expense")}</button>}</div>} />
    {doing === "add" && <Loaded from={accounts}>{(rows) => <RecordForm type="expense" accounts={rows} currency={access.me.currency} inCharge={access.me.inCharge} addsKinds={addsKinds} onClose={() => setDoing(null)} onDone={async (record) => { setDoing(null); await after(record.status === "pending" ? t("{0} is waiting for approval.", record.number) : t("{0} recorded.", record.number)); }} />}</Loaded>}
    {doing === "kinds" && <Kinds onClose={() => setDoing(null)} notify={notify} />}
    <div className="panel"><div className="filter-row"><input className="search-input" type="search" aria-label={t("Search expenses")} placeholder={t("Number, payee or reference…")} value={filter.search} onChange={(event) => change({ search: event.target.value })} />
      <select className="search-input" aria-label={t("Expense status")} value={filter.status} onChange={(event) => change({ status: event.target.value })}><option value="">{t("All")}</option><option value="pending">{t("Awaiting approval")}</option><option value="posted">{t("Paid")}</option><option value="rejected">{t("Rejected")}</option><option value="reversed">{t("Reversed")}</option></select>
      <input className="search-input" type="date" aria-label={t("From date")} value={filter.dateFrom} onChange={(event) => change({ dateFrom: event.target.value })} /><input className="search-input" type="date" aria-label={t("To date")} value={filter.dateTo} onChange={(event) => change({ dateTo: event.target.value })} /></div>
      <Loaded from={records}>{(page) => page.items.length ? <><div className="table-wrap"><table><thead><tr><th>{t("Expense")}</th><th>{t("For")}</th><th>{t("From account")}</th><th className="number">{t("Amount")}</th><th>{t("Status")}</th><th /></tr></thead><tbody>{page.items.map((row) => <tr key={row.id}>
        <td><strong>{row.number}</strong><small>{longDate(row.businessDate)} · {row.createdByName}</small></td><td><strong>{row.categoryName && word(row.categoryName)}</strong><small>{[row.payee, row.reference, row.note].filter(Boolean).join(" · ") || "—"}</small></td><td>{word(row.accountName)}<small>{row.branchName}</small></td><td className="number"><strong>{row.amount}</strong></td><td><RecordState record={row} />{(row.decisionNote || row.reversalReason) && <small>{row.reversalReason ?? row.decisionNote}</small>}</td>
        <td className="row-actions">{row.canApprove && <button className="table-action" onClick={() => decide(row, true)}>{t("Approve")}</button>}{row.canReject && <button className="table-action" onClick={() => decide(row, false)}>{t("Reject")}</button>}{row.canReverse && <button className="table-action" onClick={() => reverse(row)}>{t("Reverse")}</button>}</td></tr>)}</tbody></table></div><Pager offset={filter.offset} size={SIZE} hasMore={page.hasMore} onMove={(offset) => setFilter({ ...filter, offset })} /></>
        : <Empty title={filtered ? t("No matching expenses") : t("No expenses yet")} text={filtered ? t("Change the search or the filters.") : t("Record rent, transport, wages and similar costs here.")} />}</Loaded></div>
    {ask && <ConfirmDialog ask={ask} onClose={() => setAsk(null)} />}
  </section>;
}

function Kinds({ onClose, notify }: { onClose: () => void; notify: (text: string) => void }) {
  const kinds = useLoad(listExpenseCategories, []);
  const { busy, failure, submit } = useSubmit();
  function add(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const name = textOf(new FormData(form), "name");
    void submit(async () => { await saveExpenseCategory(null, name, true); form.reset(); await kinds.reload(); notify(t("{0} added.", name)); });
  }
  return <FormPanel title={t("Kinds of expense")} text={t("They group expenses in your reports.")} onClose={onClose}><form className="inline-create" onSubmit={add}><Field label={t("Add a kind")}><input name="name" required maxLength={80} placeholder={t("e.g. Rent")} /></Field><button className="button primary" disabled={busy}>{t("Add")}</button></form><FormError failure={failure} />
    <Loaded from={kinds}>{(rows) => rows.length ? <div className="table-wrap table-note"><table><thead><tr><th>{t("Name")}</th><th>{t("Status")}</th><th /></tr></thead><tbody>{rows.map((row) => <tr key={row.id}><td><strong>{word(row.name)}</strong></td><td><Status value={row.isActive ? "active" : "inactive"} /></td><td className="row-actions"><button className="table-action" disabled={busy} onClick={() => void submit(async () => { await saveExpenseCategory({ id: row.id, version: row.version }, row.name, !row.isActive); await kinds.reload(); })}>{row.isActive ? t("Stop using") : t("Use again")}</button></td></tr>)}</tbody></table></div> : <Empty title={t("No kinds yet")} text={t("Add the costs you pay often.")} />}</Loaded></FormPanel>;
}
