import { useState } from "react";
import { FileDown } from "lucide-react";
import type { ScreenProps } from "../access";
import type { Route } from "../navigation";
import { listBranches } from "../operations/api";
import { PeriodPicker, periods } from "../periods";
import { PrintButton } from "../print";
import { ReportsScreen } from "../sales/ReportsScreen";
import { Empty, FormError, Loaded, ModuleTabs, PageIntro, longDate, timeAgo, useLoad, useSubmit } from "../ui";
import { availableReports, runReport, saveReport, type Report, type ReportChoice, type ReportRequest } from "./api";

type Props = ScreenProps;
export function ReportsModule({ tab, ...props }: Props & { tab?: string | undefined }) {
  const overview = props.access.can("sale.view");
  const [chosen, setChosen] = useState(overview && tab !== "detail" ? "overview" : "detail");
  return <div className="module">
    <ModuleTabs label="Reports" tabs={[...(overview ? [{ id: "overview", label: "Sales overview" }] : []), { id: "detail", label: "All reports" }]} current={chosen} onSelect={setChosen} />
    {chosen === "overview" ? <ReportsScreen {...props} /> : <DetailedReports {...props} />}
  </div>;
}

function DetailedReports(props: Props) {
  const choices = useLoad(async () => { const [reports, branches] = await Promise.all([availableReports(), listBranches()]); return { reports, branches }; }, []);
  return <Loaded from={choices}>{({ reports, branches }) => reports.length ? <ReportView {...props} reports={reports} branches={branches} /> : <div className="panel"><Empty title="No reports" text="Your role does not include the records these reports are made from." /></div>}</Loaded>;
}

const linkRoute = (link: { kind: string; id: string }): Route | null =>
  link.kind === "customer" ? { page: "customers", id: link.id }
    : link.kind === "supplier" ? { page: "purchasing", tab: "suppliers", id: link.id }
    : link.kind === "product" ? { page: "sales", tab: "products", id: link.id } : null;

function ReportView({ access, notify, go, reports, branches }: Props & { reports: ReportChoice[]; branches: { id: string; name: string }[] }) {
  const today = access.me.today;
  const [kind, setKind] = useState(reports[0]!.kind);
  const [period, setPeriod] = useState(() => periods(today)[2]![1]);
  const [branchId, setBranchId] = useState("");
  const { busy, failure, submit } = useSubmit();
  const choice = reports.find((row) => row.kind === kind)!;
  const request: ReportRequest = { kind, dateFrom: choice.asAtNow ? null : period.from, dateTo: choice.asAtNow ? null : period.to, branchId: branchId || null };
  const report = useLoad(() => runReport(request), [kind, period, branchId]);
  const save = () => submit(async () => { const path = await saveReport(request); if (path) notify(`Saved to ${path}. The file is not encrypted, so keep it safe.`); });
  return <section className="page-stack report-page">
    <PageIntro title="All reports" subtitle="Worked out now from the records on this computer. Nothing is estimated unless it says so." action={<div className="toolbar-actions no-print"><PrintButton title={choice.title} />{access.can("report.export") && <button className="button primary" disabled={busy} onClick={() => void save()}><FileDown size={16} aria-hidden="true" /> {busy ? "Saving…" : "Save for Excel"}</button>}</div>} />
    <FormError failure={failure} />
    <div className="panel"><div className="filter-row no-print">
      <select className="search-input wide" aria-label="Report" value={kind} onChange={(event) => setKind(event.target.value)}>{[...new Set(reports.map((row) => row.group))].map((group) => <optgroup key={group} label={group}>{reports.filter((row) => row.group === group).map((row) => <option key={row.kind} value={row.kind}>{row.title}</option>)}</optgroup>)}</select>
      {!choice.asAtNow && <PeriodPicker today={today} value={period} onChange={setPeriod} />}
      {branches.length > 1 && <select className="search-input" aria-label="Branch" value={branchId} onChange={(event) => setBranchId(event.target.value)}><option value="">All my branches</option>{branches.map((row) => <option key={row.id} value={row.id}>{row.name}</option>)}</select>}</div>
      <Loaded from={report}>{(data) => <ReportTable report={data} go={go} />}</Loaded></div>
  </section>;
}

function ReportTable({ report, go }: { report: Report; go: ScreenProps["go"] }) {
  const numeric = report.columns.map((column) => column.type !== "text");
  const withTotals = report.totals.some((value) => value !== null);
  return <>
    <div className="panel-heading"><div><h3>{report.title}</h3><p>{report.dateFrom && report.dateTo ? `${longDate(report.dateFrom)} to ${longDate(report.dateTo)}` : "As things stand now"} · {report.branches.join(", ")} · {report.currency} · worked out {timeAgo(report.generatedAt).toLowerCase()}</p></div></div>
    {report.rows.length ? <div className="table-wrap"><table><thead><tr>{report.columns.map((column, index) => <th key={column.key} className={numeric[index] ? "number" : ""}>{column.label}</th>)}</tr></thead>
      <tbody>{report.rows.map((row, line) => { const route = row.link && linkRoute(row.link); return <tr key={line}>{row.cells.map((cell, index) => { const text = cell ?? "Not known"; return <td key={index} className={`${numeric[index] ? "number" : ""}${cell === null ? " unknown" : ""}`}>{index === 0 && route ? <button className="table-action name" onClick={() => go(route)}>{text}</button> : index === 0 ? <strong>{text}</strong> : text || "—"}</td>; })}</tr>; })}</tbody>
      {withTotals && <tfoot><tr>{report.totals.map((value, index) => <td key={index} className={numeric[index] ? "number" : ""}>{index === 0 && value === null ? "Total" : value ?? ""}</td>)}</tr></tfoot>}</table></div>
      : <Empty title="Nothing in this period" text="Choose other dates or another branch." />}
    {report.notes.length > 0 && <ul className="report-notes">{report.notes.map((note) => <li key={note}>{note}</li>)}</ul>}
  </>;
}
