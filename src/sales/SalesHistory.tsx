import { useState } from "react";
import { Empty, Loaded, PageIntro, longDate, useLoad } from "../ui";
import { listSales } from "./api";
import { SaleState } from "./shared";
import { t } from "../i18n";

const PAGE = 50;
const NO_FILTER = { search: "", show: "", dateFrom: "", dateTo: "", offset: 0 };

export function SalesHistory({ currency, onOpen }: { currency: string; onOpen: (id: string) => void }) {
  const [filter, setFilter] = useState(NO_FILTER);
  const { show, ...rest } = filter;
  const sales = useLoad(() => listSales({ ...rest, limit: PAGE, unpaidOnly: show === "unpaid", status: show === "unpaid" ? "posted" : show }), [filter]);
  const change = (patch: Partial<typeof NO_FILTER>) => setFilter({ ...filter, offset: 0, ...patch });
  return <section className="page-stack">
    <PageIntro title={t("Sales history")} subtitle={t("Completed sales never change. Returns and payments are added to them.")} />
    <div className="panel">
      <div className="filter-row">
        <input className="search-input" type="search" aria-label={t("Search sales")} placeholder={t("Sale number or customer…")} value={filter.search} onChange={(event) => change({ search: event.target.value })} />
        <select className="search-input" aria-label={t("Show")} value={show} onChange={(event) => change({ show: event.target.value })}><option value="">{t("All sales")}</option><option value="posted">{t("Completed")}</option><option value="unpaid">{t("Not fully paid")}</option><option value="draft">{t("Drafts")}</option><option value="discarded">{t("Discarded drafts")}</option></select>
        <input className="search-input" type="date" aria-label={t("From date")} value={filter.dateFrom} onChange={(event) => change({ dateFrom: event.target.value })} />
        <input className="search-input" type="date" aria-label={t("To date")} value={filter.dateTo} onChange={(event) => change({ dateTo: event.target.value })} />
      </div>
      <Loaded from={sales}>{(page) => page.items.length ? <><div className="table-wrap"><table><thead><tr><th>{t("Sale")}</th><th>{t("Customer")}</th><th>{t("Date")}</th><th>{t("Location")}</th><th className="number">{t("Total ({0})", currency)}</th><th className="number">{t("Still owed")}</th><th>{t("Status")}</th><th /></tr></thead><tbody>{page.items.map((sale) => <tr key={sale.id}>
        <td><strong>{sale.number ?? t("Draft")}</strong><small>{t("by {0}", sale.postedByName ?? sale.createdByName)}</small></td><td>{sale.customerName ?? t("Walk-in customer")}</td><td>{longDate(sale.businessDate)}</td><td>{sale.locationName}<small>{sale.branchName}</small></td>
        <td className="number"><strong>{sale.total}</strong>{sale.returned !== "0" && <small>{t("{0} returned", sale.returned)}</small>}</td><td className="number">{sale.status === "posted" ? sale.outstanding : "—"}</td><td><SaleState sale={sale} /></td>
        <td className="row-actions"><button className="table-action" aria-label={t("Open {0}", sale.number ?? t("draft"))} onClick={() => onOpen(sale.id)}>{t("Open")}</button></td>
      </tr>)}</tbody></table></div>
        {(filter.offset > 0 || page.hasMore) && <div className="pager"><button className="button secondary" disabled={!filter.offset} onClick={() => change({ offset: Math.max(0, filter.offset - PAGE) })}>{t("← Newer")}</button><span>{t("Page {0}", filter.offset / PAGE + 1)}</span><button className="button secondary" disabled={!page.hasMore} onClick={() => change({ offset: filter.offset + PAGE })}>{t("Older →")}</button></div>}</>
        : <Empty title={filter === NO_FILTER ? t("No sales yet") : t("No matching sales")} text={filter === NO_FILTER ? t("Your first sale will appear here.") : t("Try another search or date.")} />}</Loaded>
    </div>
  </section>;
}
