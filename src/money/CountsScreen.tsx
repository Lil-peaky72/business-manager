import { useState } from "react";
import type { ScreenProps } from "../access";
import { ConfirmDialog, Empty, Loaded, PageIntro, Pill, longDate, useLoad, type Ask, type Tone } from "../ui";
import { decideCount, listAccounts, listCounts, type Account, type Count } from "./api";
import { CountForm } from "./shared";
import { t, word } from "../i18n";

const states: Record<Count["status"], [Tone, string]> = { pending: ["wait", t("Awaiting decision")], posted: ["good", t("Accepted")], rejected: ["bad", t("Not accepted")] };

export function CountsScreen({ access, notify }: ScreenProps) {
  const accounts = useLoad(listAccounts, []);
  const counts = useLoad(() => listCounts({ limit: 100 }), []);
  const [doing, setDoing] = useState<{ mode: "open" | "close" | "check"; account: Account } | null>(null);
  const [ask, setAsk] = useState<Ask | null>(null);
  const { can, me } = access;
  const after = async (text: string) => { setDoing(null); await Promise.all([accounts.reload(), counts.reload()]); notify(text); };
  const decide = (row: Count, accept: boolean) => setAsk({ title: (accept ? t("Accept the difference on {0}?", word(row.accountName)) : t("Do not accept the difference on {0}?", word(row.accountName))), text: (accept ? t("{0} {1}. {2} says: {3}. The records will match the count.", me.currency, row.difference, row.createdByName, row.reason) : t("{0} {1}. {2} says: {3}. The records stay as they are. Count again.", me.currency, row.difference, row.createdByName, row.reason)), confirm: accept ? t("Accept") : t("Do not accept"), reason: accept ? "optional" : "required", run: async (note) => { await decideCount(row.id, accept, note || null); await after(accept ? t("Difference accepted.") : t("Difference not accepted.")); } });
  return <section className="page-stack">
    <PageIntro title={t("Shifts & counts")} subtitle={t("Open a shift with the cash in the drawer, and count again when it ends. Differences are seen at once.")} />
    {doing && <CountForm key={`${doing.mode}-${doing.account.id}`} {...doing} currency={me.currency} inCharge={me.inCharge} onClose={() => setDoing(null)} onDone={(text) => void after(text)} />}
    <div className="panel"><div className="panel-heading"><div><h3>{t("Accounts")}</h3><p>{t("Cash is counted. Bank and mobile money are compared with a statement.")}</p></div></div>
      <Loaded from={accounts}>{(rows) => rows.some((row) => row.isActive) ? <div className="table-wrap"><table><thead><tr><th>{t("Account")}</th><th>{t("Shift")}</th><th /></tr></thead><tbody>{rows.filter((row) => row.isActive).map((row) => <tr key={row.id}><td><strong>{word(row.name)}</strong><small>{row.branchName}</small></td>
        <td>{row.openShift ? <><Pill tone="good">{word("Open")}</Pill><small>{row.openShift.openedByName}, {row.openShift.openedAt}</small></> : row.kind === "cash" ? <Pill tone="plain">{t("No shift")}</Pill> : "—"}{row.countPending && <Pill tone="wait">{t("Difference waiting")}</Pill>}</td>
        <td className="row-actions">{row.kind === "cash" && !row.openShift && can("cash.open") && <button className="table-action" onClick={() => setDoing({ mode: "open", account: row })}>{t("Open shift")}</button>}{row.openShift && can("cash.close") && <button className="table-action" onClick={() => setDoing({ mode: "close", account: row })}>{t("Close shift")}</button>}{can("cash.reconcile") && !row.openShift && <button className="table-action" onClick={() => setDoing({ mode: "check", account: row })}>{row.kind === "cash" ? t("Count now") : t("Check statement")}</button>}</td></tr>)}</tbody></table></div> : <Empty title={t("No accounts")} text={t("You have no money accounts in your branches.")} />}</Loaded></div>
    <div className="panel"><div className="panel-heading"><div><h3>{t("Counts")}</h3><p>{t("Newest first, up to 100")}</p></div></div>
      <Loaded from={counts}>{(rows) => rows.length ? <div className="table-wrap"><table><thead><tr><th>{t("Count")}</th><th>{t("Account")}</th><th className="number">{t("Records said")}</th><th className="number">{t("Counted")}</th><th className="number">{t("Difference")}</th><th>{t("Status")}</th><th /></tr></thead><tbody>{rows.map((row) => <tr key={row.id}><td><strong>{row.number}</strong><small>{longDate(row.businessDate)} · {row.createdByName}</small></td><td>{word(row.accountName)}{row.reason && <small>{row.reason}</small>}</td><td className="number">{row.expected}</td><td className="number">{row.counted}</td><td className={`number ${row.difference.startsWith("-") ? "change-out" : ""}`}><strong>{row.difference}</strong></td><td><Pill tone={states[row.status][0]}>{row.difference === "0" ? t("Matches") : states[row.status][1]}</Pill>{row.decidedByName && row.difference !== "0" && <small>{row.decidedByName}</small>}</td>
        <td className="row-actions">{row.canDecide && <><button className="table-action" onClick={() => decide(row, true)}>{t("Accept")}</button><button className="table-action" onClick={() => decide(row, false)}>{t("Do not accept")}</button></>}</td></tr>)}</tbody></table></div> : <Empty title={t("No counts yet")} text={t("Counts appear here when a shift closes or an account is checked.")} />}</Loaded></div>
    {ask && <ConfirmDialog ask={ask} onClose={() => setAsk(null)} />}
  </section>;
}
