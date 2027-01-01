import { useEffect, useState, type FormEvent } from "react";
import { Banknote, Landmark, Smartphone, type LucideIcon } from "lucide-react";
import type { ScreenProps } from "../access";
import { ConfirmDialog, Empty, Field, FormError, FormPanel, Loaded, PageIntro, Pill, longDate, textOf, timeAgo, useLoad, useSubmit, type Ask } from "../ui";
import { listBranches, type Branch } from "../operations/api";
import { allBranches, overseesBranches } from "../system/api";
import { cashPosition, listAccounts, saveAccount, setAccountActive, type Account, type Kind, type RecordType } from "./api";
import { RecordForm, entryName, recordNames } from "./shared";
import { t, word } from "../i18n";

export const kindLooks: Record<Kind, [LucideIcon, string, string]> = { cash: [Banknote, "green", t("Cash")], bank: [Landmark, "blue", t("Bank")], mobile_money: [Smartphone, "violet", t("Mobile money")] };
const actions: [RecordType, string][] = [["transfer", "cash.transfer"], ["contribution", "cash.owner"], ["drawing", "cash.owner"], ["opening", "cash.opening"]];

export function AccountsScreen({ access, notify }: ScreenProps) {
  const today = access.me.today;
  const [dates, setDates] = useState({ from: today, to: today });
  const accounts = useLoad(listAccounts, []);
  const position = useLoad(async () => (access.can("cash.view") ? cashPosition(dates.from, dates.to) : null), [dates]);
  const others = useLoad(async () => (await overseesBranches(access.me.isOwner)) && (await listBranches()).length > 1, []);
  const [doing, setDoing] = useState<RecordType | null>(null);
  const [editing, setEditing] = useState<Account | "new" | null>(null);
  const [ask, setAsk] = useState<Ask | null>(null);
  const reload = async () => { await Promise.all([accounts.reload(), position.reload()]); };
  const { currency, inCharge } = access.me;
  const manage = access.can("cash.account.manage");
  return <section className="page-stack">
    <PageIntro title={t("Money accounts")} subtitle={t("They change when money is received or paid. A sale on credit changes them when the customer pays.")} action={<div className="toolbar-actions">{actions.filter(([, needs]) => access.can(needs)).map(([type]) => <button key={type} className={type === "transfer" ? "button primary" : "button secondary"} onClick={() => { setEditing(null); setDoing(type); }}>{type === "transfer" ? t("Move money") : recordNames[type]}</button>)}</div>} />
    <Loaded from={accounts}>{(rows) => <>
      {doing && <RecordForm key={doing} type={doing} accounts={rows} currency={currency} inCharge={inCharge} onClose={() => setDoing(null)} onDone={async (record) => { setDoing(null); await reload(); notify(t("{0}: {1} {2} recorded.", record.number, record.currency, record.amount)); }} />}
      {editing && <AccountForm key={editing === "new" ? "new" : editing.id} account={editing === "new" ? null : editing} onClose={() => setEditing(null)} onSaved={async (text) => { setEditing(null); await reload(); notify(text); }} />}
      {rows.length ? <div className="account-grid">{rows.map((row) => { const [Icon, tone, kind] = kindLooks[row.kind]; return <article key={row.id} className={`panel account-card ${tone}${row.isActive ? "" : " off"}`}>
        <span className="stat-icon"><Icon size={24} aria-hidden="true" /></span><div><h3>{word(row.name)}</h3><p>{kind} · {row.branchName}{row.isDefault && t(" · usual")}</p></div>
        <strong>{row.balance === null ? t("Hidden") : `${currency} ${row.balance}`}</strong>
        <div className="account-foot">{!row.isActive ? <Pill tone="bad">{t("Inactive")}</Pill> : row.countPending ? <Pill tone="wait">{t("Difference waiting")}</Pill> : row.openShift ? <Pill tone="good">{t("Shift open")}</Pill> : !row.hasOpening ? <Pill tone="plain">{t("No opening balance")}</Pill> : <span />}
          {manage && <span><button className="table-action" aria-label={t("Edit {0}", word(row.name))} onClick={() => { setDoing(null); setEditing(row); }}>{t("Edit")}</button>{(!row.isDefault || !row.isActive) && <button className="table-action" aria-label={`${row.isActive ? t("Deactivate") : t("Reactivate")} ${word(row.name)}`} onClick={() => setAsk({ title: `${row.isActive ? t("Deactivate") : t("Reactivate")} ${word(row.name)}?`, text: row.isActive ? t("It must be empty first. Its history is kept.") : t("It can be used again."), confirm: row.isActive ? t("Deactivate") : t("Reactivate"), reason: "none", run: async () => { await setAccountActive(row.id, row.version, !row.isActive); await reload(); notify(row.isActive ? t("Account deactivated.") : t("Account reactivated.")); } })}>{row.isActive ? t("Deactivate") : t("Reactivate")}</button>}</span>}</div></article>; })}
        {manage && <button className="panel account-add" onClick={() => { setDoing(null); setEditing("new"); }}>{t("＋ Add account")}</button>}</div> : <div className="panel"><Empty title={t("No accounts")} text={t("You have no money accounts in your branches.")} /></div>}
    </>}</Loaded>
    {access.can("cash.view") && <div className="panel"><div className="panel-heading"><div><h3>{t("Cash position")}</h3><p>{t("What each account held before, what moved, and what it holds after")}</p></div><div className="toolbar-actions"><input className="search-input" type="date" aria-label={t("From date")} value={dates.from} onChange={(event) => setDates({ ...dates, from: event.target.value })} /><input className="search-input" type="date" aria-label={t("To date")} value={dates.to} onChange={(event) => setDates({ ...dates, to: event.target.value })} /></div></div>
      <Loaded from={position}>{(data) => data ? <><div className="table-wrap"><table><thead><tr><th>{t("Account")}</th><th className="number">{t("Before {0}", longDate(data.dateFrom))}</th><th className="number">{t("In")}</th><th className="number">{t("Out")}</th><th className="number">{t("After {0}", longDate(data.dateTo))}</th></tr></thead><tbody>{data.accounts.map((row) => <tr key={row.accountId}><td><strong>{word(row.accountName)}</strong><small>{row.movements.length ? row.movements.map((move) => `${entryName(move.entryType)} ${move.amount}`).join(" · ") : row.branchName}</small></td><td className="number">{row.opening}</td><td className="number change-in">{row.moneyIn}</td><td className="number change-out">{row.moneyOut}</td><td className="number"><strong>{row.closing}</strong></td></tr>)}</tbody><tfoot><tr><td>{t("Total ({0})", data.currency)}</td><td className="number">{data.opening}</td><td /><td /><td className="number">{data.closing}</td></tr></tfoot></table></div>
        {data.pendingExpenses !== "0" && <p className="inline-note table-note">{t("Expenses of {0} {1} are waiting for approval and are not in these figures.", data.currency, data.pendingExpenses)}</p>}</> : null}</Loaded></div>}
    {others.data && <OtherBranches today={today} />}
    {ask && <ConfirmDialog ask={ask} onClose={() => setAsk(null)} />}
  </section>;
}

/** What the other branches hold. Each keeps its money on its own computer, and sends it. */
function OtherBranches({ today }: { today: string }) {
  const branches = useLoad(async () => { const { currency, branches } = await allBranches(today, today); return { currency, rows: branches.filter((row) => !row.isHere) }; }, [today]);
  const { reload } = branches;
  useEffect(() => { const timer = setInterval(() => void reload(), 60_000); return () => clearInterval(timer); }, [reload]);
  return <div className="panel"><div className="panel-heading"><div><h3>{t("Money in your other branches")}</h3><p>{t("Each branch keeps its money on its own phone or computer. This is what they last sent.")}</p></div></div>
    <Loaded from={branches}>{({ currency, rows }) => <div className="table-wrap"><table><thead><tr><th>{t("Branch")}</th><th className="number">{t("Cash")}</th><th className="number">{t("Bank")}</th><th className="number">{t("Mobile money")}</th><th>{t("Last heard from")}</th></tr></thead>
      <tbody>{rows.map((row) => <tr key={row.branchId}><td><strong>{row.name}</strong><small>{currency}</small></td><td className="number">{row.cash}</td><td className="number">{row.bank}</td><td className="number">{row.mobileMoney}</td><td>{row.lastSeenAt ? timeAgo(row.lastSeenAt) : t("Never")}</td></tr>)}</tbody></table></div>}</Loaded></div>;
}

function AccountForm({ account, onClose, onSaved }: { account: Account | null; onClose: () => void; onSaved: (text: string) => Promise<void> }) {
  const branches = useLoad(async (): Promise<Branch[]> => (account ? [] : (await listBranches()).filter((row) => row.isActive)), [account?.id]);
  const { busy, failure, submit, errorFor } = useSubmit();
  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    const input = { name: textOf(data, "name"), branchId: account?.branchId ?? textOf(data, "branchId"), kind: account?.kind ?? (textOf(data, "kind") as Kind), isDefault: data.get("isDefault") === "on" };
    void submit(async () => { await saveAccount(account && { id: account.id, version: account.version }, input); await onSaved(account ? t("Account updated.") : t("Account added.")); });
  }
  return <FormPanel title={account ? t("Edit {0}", word(account.name)) : t("New account")} text={t("For example a second till, another bank account or a mobile money number.")} onClose={onClose}><Loaded from={branches}>{(rows) => <form className="employee-form" onSubmit={save}>
    <Field label={t("Name")} error={errorFor("name")}><input name="name" required autoFocus maxLength={80} defaultValue={account?.name} /></Field>
    {!account && <Field label={t("Kind")} error={errorFor("kind")}><select name="kind" defaultValue="cash">{Object.entries(kindLooks).map(([id, [, , label]]) => <option key={id} value={id}>{label}</option>)}</select></Field>}
    {!account && <Field label={t("Branch")} error={errorFor("branchId")}><select name="branchId">{rows.map((row) => <option key={row.id} value={row.id}>{row.name}</option>)}</select></Field>}
    <label className="check-row"><input type="checkbox" name="isDefault" defaultChecked={account?.isDefault} disabled={account?.isDefault} />{" "}{t("Use it when a payment names no account")}{account?.isDefault && <input type="hidden" name="isDefault" value="on" />}</label>
    <FormError failure={failure} shown={["name", "kind", "branchId"]} /><div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>{t("Cancel")}</button><button className="button primary" disabled={busy}>{busy ? t("Saving…") : t("Save account")}</button></div>
  </form>}</Loaded></FormPanel>;
}
