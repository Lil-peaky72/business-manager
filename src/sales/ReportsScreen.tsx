import { useState } from "react";
import type { ScreenProps } from "../access";
import { Empty, Loaded, PageIntro, longDate, useLoad } from "../ui";
import { salesReport } from "../operations/api";
import { listCustomers } from "./api";
import { methodName } from "./shared";

export function ReportsScreen({ access, go }: ScreenProps) {
  const today = access.me.today;
  const [dates, setDates] = useState({ from: `${today.slice(0, 8)}01`, to: today });
  const report = useLoad(() => salesReport(dates.from, dates.to), [dates]);
  const owing = useLoad(async () => (access.can("customer.view") ? listCustomers({ owingOnly: true, limit: 200 }) : null), []);
  return <section className="page-stack">
    <PageIntro title="Reports" subtitle="Worked out now from the sales, returns and payments on this computer." action={<div className="toolbar-actions">
      <input className="search-input" type="date" aria-label="From date" value={dates.from} onChange={(event) => setDates({ ...dates, from: event.target.value })} /><input className="search-input" type="date" aria-label="To date" value={dates.to} onChange={(event) => setDates({ ...dates, to: event.target.value })} /></div>} />
    <Loaded from={report}>{(data) => {
      const top = Math.max(1, ...data.days.map((day) => day.netMinor));
      const tiles: [string, string][] = [["Net sales", data.net], ["Sold", data.sold], ["Returned", data.returned], ["Discounts given", data.discounts], ["Payments received", data.received], ["Refunds paid", data.refunded], ["Still owed on these sales", data.stillOwed]];
      return <>
        <div className="report-tiles">{tiles.map(([label, value]) => <div className="panel" key={label}><span>{label}</span><strong>{data.currency} {value}</strong></div>)}<div className="panel"><span>Sales made</span><strong>{data.sales}</strong></div></div>
        <div className="panel"><div className="panel-heading"><div><h3>Sales by day</h3><p>{longDate(data.dateFrom)} to {longDate(data.dateTo)} · {data.currency}, after returns</p></div></div>
          {data.days.length ? <div className="table-wrap"><table><thead><tr><th>Date</th><th className="number">Sales</th><th className="number">Sold</th><th className="number">Returned</th><th className="number">Net</th><th className="bar-cell" aria-hidden="true" /></tr></thead><tbody>{data.days.map((day) => <tr key={day.date}><td>{longDate(day.date)}</td><td className="number">{day.sales}</td><td className="number">{day.sold}</td><td className="number">{day.returned}</td><td className="number"><strong>{day.net}</strong></td><td className="bar-cell" aria-hidden="true"><span style={{ width: `${Math.max(0, (day.netMinor / top) * 100)}%` }} /></td></tr>)}</tbody></table></div> : <Empty title="No sales in this period" text="Choose other dates." />}
        </div>
        {data.days.length > 0 && <div className="report-columns">
          <div className="panel"><div className="panel-heading"><div><h3>Best sellers</h3><p>By value after returns, up to 20</p></div></div><div className="table-wrap"><table><thead><tr><th>Product</th><th className="number">Net</th></tr></thead><tbody>{data.products.map((row) => <tr key={row.sku}><td><strong>{row.productName}</strong><small>{row.sku}</small></td><td className="number">{row.net}</td></tr>)}</tbody></table></div></div>
          <div className="panel"><div className="panel-heading"><div><h3>How customers paid</h3><p>Reversed payments are left out</p></div></div>{data.methods.length ? <div className="table-wrap"><table><thead><tr><th>Method</th><th className="number">Received</th><th className="number">Refunded</th></tr></thead><tbody>{data.methods.map((row) => <tr key={row.method}><td>{methodName(row.method)}</td><td className="number">{row.received}</td><td className="number">{row.refunded}</td></tr>)}</tbody></table></div> : <Empty title="No payments" text="No money was received or refunded in this period." />}</div>
        </div>}
      </>;
    }}</Loaded>
    {access.can("customer.view") && <div className="panel"><div className="panel-heading"><div><h3>Who owes you now</h3><p>Not limited to the dates above</p></div></div>
      <Loaded from={owing}>{(page) => page?.items.length ? <div className="table-wrap"><table><thead><tr><th>Customer</th><th className="number">Owes</th><th className="number">Limit</th></tr></thead><tbody>{page.items.map((row) => <tr key={row.id}><td><button className="table-action" onClick={() => go({ page: "customers", id: row.id })}>{row.name}</button></td><td className="number"><strong>{row.owed}</strong></td><td className="number">{row.creditLimit ?? "None"}</td></tr>)}</tbody></table></div> : <Empty title="Nobody owes you" text="Customers with unpaid sales appear here." />}</Loaded></div>}
  </section>;
}
