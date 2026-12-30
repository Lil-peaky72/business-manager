import { useState, type FormEvent } from "react";
import { Banknote, Landmark, Smartphone, type LucideIcon } from "lucide-react";
import type { ScreenProps } from "../access";
import { ConfirmDialog, Empty, Field, FormError, FormPanel, Loaded, PageIntro, Pill, longDate, textOf, useLoad, useSubmit, type Ask } from "../ui";
import { listBranches, type Branch } from "../operations/api";
import { cashPosition, listAccounts, saveAccount, setAccountActive, type Account, type Kind, type RecordType } from "./api";
import { RecordForm, entryName, recordNames } from "./shared";

export const kindLooks: Record<Kind, [LucideIcon, string, string]> = { cash: [Banknote, "green", "Cash"], bank: [Landmark, "blue", "Bank"], mobile_money: [Smartphone, "violet", "Mobile money"] };
const actions: [RecordType, string][] = [["transfer", "cash.transfer"], ["contribution", "cash.owner"], ["drawing", "cash.owner"], ["opening", "cash.opening"]];

export function AccountsScreen({ access, notify }: ScreenProps) {
  const today = access.me.today;
  const [dates, setDates] = useState({ from: today, to: today });
  const accounts = useLoad(listAccounts, []);
  const position = useLoad(async () => (access.can("cash.view") ? cashPosition(dates.from, dates.to) : null), [dates]);
  const [doing, setDoing] = useState<RecordType | null>(null);
  const [editing, setEditing] = useState<Account | "new" | null>(null);
  const [ask, setAsk] = useState<Ask | null>(null);
  const reload = async () => { await Promise.all([accounts.reload(), position.reload()]); };
  const { currency, isOwner } = access.me;
  const manage = access.can("cash.account.manage");
  return <section className="page-stack">
    <PageIntro title="Money accounts" subtitle="Every sale, refund, supplier payment and expense moves one of these balances." action={<div className="toolbar-actions">{actions.filter(([, needs]) => access.can(needs)).map(([type]) => <button key={type} className={type === "transfer" ? "button primary" : "button secondary"} onClick={() => { setEditing(null); setDoing(type); }}>{type === "transfer" ? "Move money" : recordNames[type]}</button>)}</div>} />
    <Loaded from={accounts}>{(rows) => <>
      {doing && <RecordForm key={doing} type={doing} accounts={rows} currency={currency} isOwner={isOwner} onClose={() => setDoing(null)} onDone={async (record) => { setDoing(null); await reload(); notify(`${record.number}: ${record.currency} ${record.amount} recorded.`); }} />}
      {editing && <AccountForm key={editing === "new" ? "new" : editing.id} account={editing === "new" ? null : editing} onClose={() => setEditing(null)} onSaved={async (text) => { setEditing(null); await reload(); notify(text); }} />}
      {rows.length ? <div className="account-grid">{rows.map((row) => { const [Icon, tone, kind] = kindLooks[row.kind]; return <article key={row.id} className={`panel account-card ${tone}${row.isActive ? "" : " off"}`}>
        <span className="stat-icon"><Icon size={24} aria-hidden="true" /></span><div><h3>{row.name}</h3><p>{kind} · {row.branchName}{row.isDefault && " · usual"}</p></div>
        <strong>{row.balance === null ? "Hidden" : `${currency} ${row.balance}`}</strong>
        <div className="account-foot">{!row.isActive ? <Pill tone="bad">Inactive</Pill> : row.countPending ? <Pill tone="wait">Difference waiting</Pill> : row.openShift ? <Pill tone="good">Shift open</Pill> : !row.hasOpening ? <Pill tone="plain">No opening balance</Pill> : <span />}
          {manage && <span><button className="table-action" aria-label={`Edit ${row.name}`} onClick={() => { setDoing(null); setEditing(row); }}>Edit</button>{(!row.isDefault || !row.isActive) && <button className="table-action" aria-label={`${row.isActive ? "Deactivate" : "Reactivate"} ${row.name}`} onClick={() => setAsk({ title: `${row.isActive ? "Deactivate" : "Reactivate"} ${row.name}?`, text: row.isActive ? "It must be empty first. Its history is kept." : "It can be used again.", confirm: row.isActive ? "Deactivate" : "Reactivate", reason: "none", run: async () => { await setAccountActive(row.id, row.version, !row.isActive); await reload(); notify(row.isActive ? "Account deactivated." : "Account reactivated."); } })}>{row.isActive ? "Deactivate" : "Reactivate"}</button>}</span>}</div></article>; })}
        {manage && <button className="panel account-add" onClick={() => { setDoing(null); setEditing("new"); }}>＋ Add account</button>}</div> : <div className="panel"><Empty title="No accounts" text="You have no money accounts in your branches." /></div>}
    </>}</Loaded>
    {access.can("cash.view") && <div className="panel"><div className="panel-heading"><div><h3>Cash position</h3><p>What each account held before, what moved, and what it holds after</p></div><div className="toolbar-actions"><input className="search-input" type="date" aria-label="From date" value={dates.from} onChange={(event) => setDates({ ...dates, from: event.target.value })} /><input className="search-input" type="date" aria-label="To date" value={dates.to} onChange={(event) => setDates({ ...dates, to: event.target.value })} /></div></div>
      <Loaded from={position}>{(data) => data ? <><div className="table-wrap"><table><thead><tr><th>Account</th><th className="number">Before {longDate(data.dateFrom)}</th><th className="number">In</th><th className="number">Out</th><th className="number">After {longDate(data.dateTo)}</th></tr></thead><tbody>{data.accounts.map((row) => <tr key={row.accountId}><td><strong>{row.accountName}</strong><small>{row.movements.length ? row.movements.map((move) => `${entryName(move.entryType)} ${move.amount}`).join(" · ") : row.branchName}</small></td><td className="number">{row.opening}</td><td className="number change-in">{row.moneyIn}</td><td className="number change-out">{row.moneyOut}</td><td className="number"><strong>{row.closing}</strong></td></tr>)}</tbody><tfoot><tr><td>Total ({data.currency})</td><td className="number">{data.opening}</td><td /><td /><td className="number">{data.closing}</td></tr></tfoot></table></div>
        {data.pendingExpenses !== "0" && <p className="inline-note table-note">Expenses of {data.currency} {data.pendingExpenses} are waiting for approval and are not in these figures.</p>}</> : null}</Loaded></div>}
    {ask && <ConfirmDialog ask={ask} onClose={() => setAsk(null)} />}
  </section>;
}

function AccountForm({ account, onClose, onSaved }: { account: Account | null; onClose: () => void; onSaved: (text: string) => Promise<void> }) {
  const branches = useLoad(async (): Promise<Branch[]> => (account ? [] : (await listBranches()).filter((row) => row.isActive)), [account?.id]);
  const { busy, failure, submit, errorFor } = useSubmit();
  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    const input = { name: textOf(data, "name"), branchId: account?.branchId ?? textOf(data, "branchId"), kind: account?.kind ?? (textOf(data, "kind") as Kind), isDefault: data.get("isDefault") === "on" };
    void submit(async () => { await saveAccount(account && { id: account.id, version: account.version }, input); await onSaved(account ? "Account updated." : "Account added."); });
  }
  return <FormPanel title={account ? `Edit ${account.name}` : "New account"} text="For example a second till, another bank account or a mobile money number." onClose={onClose}><Loaded from={branches}>{(rows) => <form className="employee-form" onSubmit={save}>
    <Field label="Name" error={errorFor("name")}><input name="name" required autoFocus maxLength={80} defaultValue={account?.name} /></Field>
    {!account && <Field label="Kind" error={errorFor("kind")}><select name="kind" defaultValue="cash">{Object.entries(kindLooks).map(([id, [, , label]]) => <option key={id} value={id}>{label}</option>)}</select></Field>}
    {!account && <Field label="Branch" error={errorFor("branchId")}><select name="branchId">{rows.map((row) => <option key={row.id} value={row.id}>{row.name}</option>)}</select></Field>}
    <label className="check-row"><input type="checkbox" name="isDefault" defaultChecked={account?.isDefault} disabled={account?.isDefault} /> Use it when a payment names no account{account?.isDefault && <input type="hidden" name="isDefault" value="on" />}</label>
    <FormError failure={failure} shown={["name", "kind", "branchId"]} /><div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>Cancel</button><button className="button primary" disabled={busy}>{busy ? "Saving…" : "Save account"}</button></div>
  </form>}</Loaded></FormPanel>;
}
