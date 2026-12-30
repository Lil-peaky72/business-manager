import { useState } from "react";
import { Empty, Loaded, PageIntro, longDate, useLoad } from "../ui";
import { listSales } from "./api";
import { SaleState } from "./shared";

const PAGE = 50;
const NO_FILTER = { search: "", show: "", dateFrom: "", dateTo: "", offset: 0 };

export function SalesHistory({ currency, onOpen }: { currency: string; onOpen: (id: string) => void }) {
  const [filter, setFilter] = useState(NO_FILTER);
  const { show, ...rest } = filter;
  const sales = useLoad(() => listSales({ ...rest, limit: PAGE, unpaidOnly: show === "unpaid", status: show === "unpaid" ? "posted" : show }), [filter]);
  const change = (patch: Partial<typeof NO_FILTER>) => setFilter({ ...filter, offset: 0, ...patch });
  return <section className="page-stack">
    <PageIntro title="Sales history" subtitle="Completed sales never change. Returns and payments are added to them." />
    <div className="panel">
      <div className="filter-row">
        <input className="search-input" type="search" aria-label="Search sales" placeholder="Sale number or customer…" value={filter.search} onChange={(event) => change({ search: event.target.value })} />
        <select className="search-input" aria-label="Show" value={show} onChange={(event) => change({ show: event.target.value })}><option value="">All sales</option><option value="posted">Completed</option><option value="unpaid">Not fully paid</option><option value="draft">Drafts</option><option value="discarded">Discarded drafts</option></select>
        <input className="search-input" type="date" aria-label="From date" value={filter.dateFrom} onChange={(event) => change({ dateFrom: event.target.value })} />
        <input className="search-input" type="date" aria-label="To date" value={filter.dateTo} onChange={(event) => change({ dateTo: event.target.value })} />
      </div>
      <Loaded from={sales}>{(page) => page.items.length ? <><div className="table-wrap"><table><thead><tr><th>Sale</th><th>Customer</th><th>Date</th><th>Location</th><th className="number">Total ({currency})</th><th className="number">Still owed</th><th>Status</th><th /></tr></thead><tbody>{page.items.map((sale) => <tr key={sale.id}>
        <td><strong>{sale.number ?? "Draft"}</strong><small>by {sale.postedByName ?? sale.createdByName}</small></td><td>{sale.customerName ?? "Walk-in customer"}</td><td>{longDate(sale.businessDate)}</td><td>{sale.locationName}<small>{sale.branchName}</small></td>
        <td className="number"><strong>{sale.total}</strong>{sale.returned !== "0" && <small>{sale.returned} returned</small>}</td><td className="number">{sale.status === "posted" ? sale.outstanding : "—"}</td><td><SaleState sale={sale} /></td>
        <td className="row-actions"><button className="table-action" aria-label={`Open ${sale.number ?? "draft"}`} onClick={() => onOpen(sale.id)}>Open</button></td>
      </tr>)}</tbody></table></div>
        {(filter.offset > 0 || page.hasMore) && <div className="pager"><button className="button secondary" disabled={!filter.offset} onClick={() => change({ offset: Math.max(0, filter.offset - PAGE) })}>← Newer</button><span>Page {filter.offset / PAGE + 1}</span><button className="button secondary" disabled={!page.hasMore} onClick={() => change({ offset: filter.offset + PAGE })}>Older →</button></div>}</>
        : <Empty title={filter === NO_FILTER ? "No sales yet" : "No matching sales"} text={filter === NO_FILTER ? "Your first sale will appear here." : "Try another search or date."} />}</Loaded>
    </div>
  </section>;
}
