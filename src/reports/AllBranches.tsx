import { useState } from "react";
import { Search } from "lucide-react";
import type { ScreenProps } from "../access";
import { t } from "../i18n";
import { PeriodPicker, periods } from "../periods";
import { PrintButton } from "../print";
import { allBranches, stockEverywhere, type BranchRow } from "../system/api";
import { Empty, Loaded, PageIntro, longDate, timeAgo, useLoad } from "../ui";

/** Nothing heard from a branch for this long is worth a word. */
const QUIET_HOURS = 24;
const isQuiet = (row: BranchRow) => !row.lastSeenAt || Date.now() - Date.parse(row.lastSeenAt) > QUIET_HOURS * 3_600_000;

/** For the owner, on the first computer of the business. */
export function AllBranches({ access }: ScreenProps) {
  const today = access.me.today;
  const [dates, setDates] = useState(() => periods(today)[0]![1]);
  const loaded = useLoad(() => allBranches(dates.from, dates.to), [dates]);
  return <section className="page-stack">
    <PageIntro title={t("All branches")} subtitle={t("What every branch sold, and the money it has now. Added up by your central service.")} action={<div className="toolbar-actions no-print"><PeriodPicker today={today} value={dates} onChange={setDates} /><PrintButton title={t("All branches")} /></div>} />
    <Loaded from={loaded}>{({ branches, total, currency }) => {
      const quiet = branches.filter((row) => !row.isHere && isQuiet(row));
      const tiles: [string, string][] = [[t("Net sales"), total.net], [t("Cash in the tills"), total.cash], [t("Bank"), total.bank], [t("Mobile money"), total.mobileMoney]];
      return <>
        <div className="report-tiles">{tiles.map(([label, value]) => <div className="panel" key={label}><span>{label}</span><strong>{currency} {value}</strong></div>)}</div>
        <div className="panel"><div className="panel-heading"><div><h3>{t("Branch by branch")}</h3><p>{t("{0} to {1} · {2}. Money is what is there now, not only from these days.", longDate(dates.from), longDate(dates.to), currency)}</p></div></div>
          <div className="table-wrap"><table><thead><tr><th>{t("Branch")}</th><th className="number">{t("Sales made")}</th><th className="number">{t("Sold")}</th><th className="number">{t("Returned")}</th><th className="number">{t("Net")}</th><th className="number">{t("Cash")}</th><th className="number">{t("Bank")}</th><th className="number">{t("Mobile money")}</th><th>{t("Last heard from")}</th></tr></thead>
            <tbody>{branches.map((row) => <tr key={row.branchId}><td><strong>{row.name}</strong>{row.isHere && <small>{t("This branch")}</small>}</td><td className="number">{row.sales}</td><td className="number">{row.sold}</td><td className="number">{row.returned}</td><td className="number"><strong>{row.net}</strong></td><td className="number">{row.cash}</td><td className="number">{row.bank}</td><td className="number">{row.mobileMoney}</td><td className={!row.isHere && isQuiet(row) ? "unknown" : ""}>{row.lastSeenAt ? timeAgo(row.lastSeenAt) : t("Never")}</td></tr>)}</tbody>
            <tfoot><tr><td>{t("Total")}</td><td className="number">{total.sales}</td><td className="number">{total.sold}</td><td className="number">{total.returned}</td><td className="number">{total.net}</td><td className="number">{total.cash}</td><td className="number">{total.bank}</td><td className="number">{total.mobileMoney}</td><td /></tr></tfoot></table></div>
          <ul className="report-notes"><li>{t("A branch without internet sends its sales later, so its figures may still grow.")}</li>{quiet.length > 0 && <li>{t("Not heard from for more than a day: {0}.", quiet.map((row) => row.name).join(", "))}</li>}</ul></div>
      </>;
    }}</Loaded>
    <Stock />
  </section>;
}

function Stock() {
  const [text, setText] = useState("");
  const [search, setSearch] = useState<string | null>(null);
  const found = useLoad(async () => (search === null ? null : stockEverywhere(search)), [search]);
  return <div className="panel no-print"><div className="panel-heading"><div><h3>{t("Stock in every branch")}</h3><p>{t("Find a product to see where it is.")}</p></div></div>
    <form className="filter-row" onSubmit={(event) => { event.preventDefault(); setSearch(text.trim()); }}><input className="search-input" type="search" aria-label={t("Product name or SKU")} placeholder={t("Product name or SKU")} value={text} onChange={(event) => setText(event.target.value)} /><button className="button secondary"><Search size={16} aria-hidden="true" /> {t("Find")}</button></form>
    {search !== null && <Loaded from={found}>{(data) => !data ? null : data.products.length === 0 ? <Empty title={t("No product like that")} text={t("Check the name or the SKU.")} /> : <>
      <div className="table-wrap"><table><thead><tr><th>{t("Product")}</th>{data.branches.map((row) => <th key={row.id} className="number">{row.name}</th>)}<th className="number">{t("Total")}</th></tr></thead>
        <tbody>{data.products.map((row) => <tr key={row.productId}><td><strong>{row.name}</strong><small>{row.sku} · {row.unit}</small></td>{row.quantities.map((quantity, index) => <td key={data.branches[index]!.id} className="number">{quantity}</td>)}<td className="number"><strong>{row.total}</strong></td></tr>)}</tbody></table></div>
      {data.more && <ul className="report-notes"><li>{t("Only the first 50 are shown. Type more of the name.")}</li></ul>}</>}</Loaded>}</div>;
}
