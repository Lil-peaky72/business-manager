import { useState } from "react";
import type { ScreenProps } from "../access";
import { Empty, Loaded, PageIntro, longDate, useLoad } from "../ui";
import { salesReport } from "../operations/api";
import { PeriodPicker, periods } from "../periods";
import { listCustomers } from "./api";
import { methodName } from "./shared";
import { t } from "../i18n";

export function ReportsScreen({ access, go }: ScreenProps) {
  const today = access.me.today;
  const [dates, setDates] = useState(() => periods(today)[2]![1]);
  const report = useLoad(() => salesReport(dates.from, dates.to), [dates]);
  const owing = useLoad(async () => (access.can("customer.view") ? listCustomers({ owingOnly: true, limit: 200 }) : null), []);
  return <section className="page-stack">
    <PageIntro title={t("Sales overview")} subtitle={t("Worked out now from the sales, returns and payments on this computer.")} action={<div className="toolbar-actions">
      <PeriodPicker today={today} value={dates} onChange={setDates} /></div>} />
    <Loaded from={report}>{(data) => {
      const top = Math.max(1, ...data.days.map((day) => day.netMinor));
      const tiles: [string, string][] = [[t("Net sales"), data.net], [t("Sold"), data.sold], [t("Returned"), data.returned], [t("Discounts given"), data.discounts], [t("Payments received"), data.received], [t("Refunds paid"), data.refunded], [t("Still owed on these sales"), data.stillOwed]];
      return <>
        <div className="report-tiles">{tiles.map(([label, value]) => <div className="panel" key={label}><span>{label}</span><strong>{data.currency} {value}</strong></div>)}<div className="panel"><span>{t("Sales made")}</span><strong>{data.sales}</strong></div></div>
        <div className="panel"><div className="panel-heading"><div><h3>{t("Sales by day")}</h3><p>{t("{0} to {1} · {2}, after returns", longDate(data.dateFrom), longDate(data.dateTo), data.currency)}</p></div></div>
          {data.days.length ? <div className="table-wrap"><table><thead><tr><th>{t("Date")}</th><th className="number">{t("Sales")}</th><th className="number">{t("Sold")}</th><th className="number">{t("Returned")}</th><th className="number">{t("Net")}</th><th className="bar-cell" aria-hidden="true" /></tr></thead><tbody>{data.days.map((day) => <tr key={day.date}><td>{longDate(day.date)}</td><td className="number">{day.sales}</td><td className="number">{day.sold}</td><td className="number">{day.returned}</td><td className="number"><strong>{day.net}</strong></td><td className="bar-cell" aria-hidden="true"><span style={{ width: `${Math.max(0, (day.netMinor / top) * 100)}%` }} /></td></tr>)}</tbody></table></div> : <Empty title={t("No sales in this period")} text={t("Choose other dates.")} />}
        </div>
        {data.days.length > 0 && <div className="report-columns">
          <div className="panel"><div className="panel-heading"><div><h3>{t("Best sellers")}</h3><p>{t("By value after returns, up to 20")}</p></div></div><div className="table-wrap"><table><thead><tr><th>{t("Product")}</th><th className="number">{t("Net")}</th></tr></thead><tbody>{data.products.map((row) => <tr key={row.sku}><td><strong>{row.productName}</strong><small>{row.sku}</small></td><td className="number">{row.net}</td></tr>)}</tbody></table></div></div>
          <div className="panel"><div className="panel-heading"><div><h3>{t("How customers paid")}</h3><p>{t("Reversed payments are left out")}</p></div></div>{data.methods.length ? <div className="table-wrap"><table><thead><tr><th>{t("Method")}</th><th className="number">{t("Received")}</th><th className="number">{t("Refunded")}</th></tr></thead><tbody>{data.methods.map((row) => <tr key={row.method}><td>{methodName(row.method)}</td><td className="number">{row.received}</td><td className="number">{row.refunded}</td></tr>)}</tbody></table></div> : <Empty title={t("No payments")} text={t("No money was received or refunded in this period.")} />}</div>
        </div>}
      </>;
    }}</Loaded>
    {access.can("customer.view") && <div className="panel"><div className="panel-heading"><div><h3>{t("Who owes you now")}</h3><p>{t("Not limited to the dates above")}</p></div></div>
      <Loaded from={owing}>{(page) => page?.items.length ? <div className="table-wrap"><table><thead><tr><th>{t("Customer")}</th><th className="number">{t("Owes")}</th><th className="number">{t("Limit")}</th></tr></thead><tbody>{page.items.map((row) => <tr key={row.id}><td><button className="table-action" onClick={() => go({ page: "customers", id: row.id })}>{row.name}</button></td><td className="number"><strong>{row.owed}</strong></td><td className="number">{row.creditLimit ?? t("None")}</td></tr>)}</tbody></table></div> : <Empty title={t("Nobody owes you")} text={t("Customers with unpaid sales appear here.")} />}</Loaded></div>}
  </section>;
}
