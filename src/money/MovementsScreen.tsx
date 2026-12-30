import { useState } from "react";
import type { ScreenProps } from "../access";
import { ConfirmDialog, Empty, Loaded, PageIntro, Pager, useLoad, type Ask } from "../ui";
import { PrintButton } from "../print";
import { listAccounts, listEntries, listMoneyRecords, reverseMoneyRecord } from "./api";
import { entryName, entryNames } from "./shared";
import { t, word } from "../i18n";

const SIZE = 50;

export function MovementsScreen({ access, notify }: ScreenProps) {
  const [filter, setFilter] = useState({ search: "", accountId: "", kind: "", dateFrom: "", dateTo: "", offset: 0 });
  const accounts = useLoad(listAccounts, []);
  const entries = useLoad(() => listEntries({ ...filter, limit: SIZE }), [filter]);
  const [ask, setAsk] = useState<Ask | null>(null);
  const change = (patch: Partial<typeof filter>) => setFilter({ ...filter, offset: 0, ...patch });
  // Transfers and owner money have no list of their own, so they are reversed from here.
  const reversible = ["transfer_in", "transfer_out", "contribution", "drawing", "opening"];
  const reverse = (number: string) => setAsk({ title: t("Reverse {0}?", number), text: t("Only for a record made by mistake. The money moves back."), confirm: t("Reverse"), reason: "required", run: async (reason) => {
    const found = (await listMoneyRecords({ search: number, limit: 5 })).items.find((row) => row.number === number);
    if (!found?.canReverse) throw new Error(t("This record can no longer be reversed."));
    await reverseMoneyRecord(found.id, reason); await entries.reload(); notify(t("{0} reversed.", number));
  } });
  return <section className="page-stack">
    <PageIntro title={t("All movements")} subtitle={t("Every shilling in and out, newest first. Nothing here can be edited.")} action={<div className="no-print"><PrintButton title={t("Money movements")} /></div>} />
    <div className="panel"><div className="filter-row no-print"><input className="search-input" type="search" aria-label={t("Search movements")} placeholder={t("Number, name or reference…")} value={filter.search} onChange={(event) => change({ search: event.target.value })} />
      <select className="search-input" aria-label={t("Account")} value={filter.accountId} onChange={(event) => change({ accountId: event.target.value })}><option value="">{t("All accounts")}</option>{accounts.data?.map((row) => <option key={row.id} value={row.id}>{word(row.name)} · {row.branchName}</option>)}</select>
      <select className="search-input" aria-label={t("Kind of movement")} value={filter.kind} onChange={(event) => change({ kind: event.target.value })}><option value="">{t("All kinds")}</option>{Object.entries(entryNames).map(([id, label]) => <option key={id} value={id}>{label}</option>)}</select>
      <input className="search-input" type="date" aria-label={t("From date")} value={filter.dateFrom} onChange={(event) => change({ dateFrom: event.target.value })} /><input className="search-input" type="date" aria-label={t("To date")} value={filter.dateTo} onChange={(event) => change({ dateTo: event.target.value })} /></div>
      <Loaded from={entries}>{(page) => page.items.length ? <><div className="table-wrap"><table><thead><tr><th>{t("Time")}</th><th>{t("What")}</th><th>{t("Who or why")}</th><th>{t("Account")}</th><th className="number">{t("Amount")}</th><th className="no-print" /></tr></thead><tbody>{page.items.map((row) => <tr key={row.id}><td>{row.localTime}<small>{row.actorName}</small></td><td><strong>{entryName(row.entryType)}</strong><small>{row.sourceNumber}{row.isReversed && t(" · reversed")}</small></td><td className="wrap">{row.detail ? word(row.detail) : "—"}{row.reference && <small>{row.reference}</small>}</td><td>{word(row.accountName)}<small>{row.branchName}</small></td><td className={row.amount.startsWith("-") ? "number change-out" : "number change-in"}><strong>{row.amount}</strong></td>
        <td className="row-actions no-print">{access.can("cash.reverse") && !row.isReversed && reversible.includes(row.entryType) && <button className="table-action" onClick={() => reverse(row.sourceNumber)}>{t("Reverse")}</button>}</td></tr>)}</tbody></table></div><Pager offset={filter.offset} size={SIZE} hasMore={page.hasMore} onMove={(offset) => setFilter({ ...filter, offset })} /></>
        : <Empty title={t("No movements found")} text={t("Sales payments, supplier payments, expenses and transfers appear here.")} />}</Loaded></div>
    {ask && <ConfirmDialog ask={ask} onClose={() => setAsk(null)} />}
  </section>;
}
