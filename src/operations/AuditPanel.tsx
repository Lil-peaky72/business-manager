import { Fragment, useState } from "react";
import { Empty, Field, Loaded, PageIntro, useLoad } from "../ui";
import { auditActors, searchAudit, type AuditEvent } from "./api";

const categories: [string, string][] = [
  ["", "All actions"], ["products", "Products & units"], ["categories", "Categories"], ["prices", "Prices"], ["locations", "Branches & locations"],
  ["stock", "Stock entries"], ["transfers", "Transfers"], ["customers", "Customers"], ["sales", "Sales"], ["payments", "Payments & refunds"], ["returns", "Returns"], ["suppliers", "Suppliers"], ["purchasing", "Purchasing"], ["cash", "Cash & accounts"], ["expenses", "Expenses"], ["reports", "Report exports"], ["employees", "Employees"], ["roles", "Roles & permissions"], ["settings", "Business settings"], ["backup", "Backup & recovery"], ["sync", "Computers & sync"], ["licence", "Licence"], ["denied", "Denied attempts"],
];
const PAGE = 50;
const NO_FILTER = { search: "", category: "" as string, actorUserId: "", dateFrom: "", dateTo: "", offset: 0 };

/** "stock.receipt_posted" reads as "Stock: receipt posted". */
export function actionText(action: string): string {
  if (action === "access.denied") return "Access denied";
  const [subject = action, verb = ""] = action.split(".");
  const words = `${subject}: ${verb}`.replaceAll("_", " ");
  return words.charAt(0).toUpperCase() + words.slice(1);
}
const fieldText = (key: string) => { const words = key.replaceAll("_", " ").replace(/([a-z])([A-Z])/g, "$1 $2").toLowerCase(); return words.charAt(0).toUpperCase() + words.slice(1); };
function valueText(value: unknown): string {
  if (value === null || value === undefined || value === "") return "—";
  if (typeof value === "boolean") return value ? "Yes" : "No";
  if (Array.isArray(value)) return value.length ? value.map(valueText).join("\n") : "—";
  if (typeof value === "object") return Object.entries(value).filter(([, inner]) => inner !== null && inner !== "").map(([key, inner]) => `${fieldText(key)}: ${valueText(inner)}`).join(", ");
  return String(value);
}

/** The one audit history. */
export function AuditPanel({ category = "" }: { category?: string | undefined }) {
  const [filter, setFilter] = useState({ ...NO_FILTER, category });
  const [openId, setOpenId] = useState<string | null>(null);
  const actors = useLoad(auditActors, []);
  const events = useLoad(() => searchAudit({ ...filter, limit: PAGE }), [filter]);
  const change = (patch: Partial<typeof NO_FILTER>) => { setOpenId(null); setFilter({ ...filter, offset: 0, ...patch }); };
  const filtered = Object.entries(filter).some(([key, value]) => key !== "offset" && value !== "");

  return <section className="page-stack">
    <PageIntro title="Audit history" subtitle="Who did what, and when. Events cannot be edited or deleted." />
    <div className="panel">
      <div className="panel-heading"><div><h3>Events</h3><p>Newest first · times on this computer's clock</p></div><span className="status-tag">Read only</span></div>
      <div className="audit-filters">
        <Field label="Search"><input type="search" value={filter.search} placeholder="Record, person, action or reason" onChange={(event) => change({ search: event.target.value })} /></Field>
        <Field label="Action"><select value={filter.category} onChange={(event) => change({ category: event.target.value })}>{categories.map(([id, label]) => <option key={id} value={id}>{label}</option>)}</select></Field>
        <Field label="Employee"><select value={filter.actorUserId} onChange={(event) => change({ actorUserId: event.target.value })}><option value="">Everyone</option>{actors.data?.map((actor) => <option key={actor.userId} value={actor.userId}>{actor.name}</option>)}</select></Field>
        <Field label="From"><input type="date" value={filter.dateFrom} onChange={(event) => change({ dateFrom: event.target.value })} /></Field>
        <Field label="To"><input type="date" value={filter.dateTo} onChange={(event) => change({ dateTo: event.target.value })} /></Field>
        <button className="button secondary" disabled={!filtered} onClick={() => change(NO_FILTER)}>Clear</button>
      </div>
      <Loaded from={events}>{(page) => page.events.length ? <>
        <div className="table-wrap"><table><thead><tr><th>Time</th><th>Employee</th><th>Action</th><th>Record</th><th>Reason</th><th /></tr></thead><tbody>{page.events.map((event) => <Fragment key={event.id}><tr>
          <td>{event.localTime}</td><td>{event.actorName}</td><td><strong>{actionText(event.action)}</strong></td><td>{event.entityLabel || fieldText(event.entityType)}{event.branchName && <small>{event.branchName}</small>}</td><td className="wrap">{event.reason || "—"}</td>
          <td className="row-actions"><button className="table-action" aria-expanded={openId === event.id} onClick={() => setOpenId(openId === event.id ? null : event.id)}>{openId === event.id ? "Close" : "Details"}</button></td>
        </tr>{openId === event.id && <tr className="detail-row"><td colSpan={6}><EventDetails event={event} /></td></tr>}</Fragment>)}</tbody></table></div>
        {(filter.offset > 0 || page.hasMore) && <div className="pager"><button className="button secondary" disabled={!filter.offset} onClick={() => change({ offset: Math.max(0, filter.offset - PAGE) })}>← Newer</button><span>Page {filter.offset / PAGE + 1}</span><button className="button secondary" disabled={!page.hasMore} onClick={() => change({ offset: filter.offset + PAGE })}>Older →</button></div>}
      </> : <Empty title={filtered ? "No matching events" : "No audit events yet"} text={filtered ? "Change or clear the filters." : "Changes to staff, products, prices and stock will appear here."} />}</Loaded>
    </div>
  </section>;
}

function EventDetails({ event }: { event: AuditEvent }) {
  const before = asRecord(event.before);
  const after = asRecord(event.after);
  const keys = [...new Set([...Object.keys(before), ...Object.keys(after)])];
  return <div className="record">
    <dl className="detail-list">
      <div><dt>Record type</dt><dd>{fieldText(event.entityType)}</dd></div><div><dt>Record</dt><dd>{event.entityLabel || "—"}</dd></div><div><dt>Branch</dt><dd>{event.branchName ?? "—"}</dd></div><div><dt>Recorded (UTC)</dt><dd>{event.occurredAt}</dd></div>
      <div className="detail-wide"><dt>Record ID</dt><dd className="code">{event.entityId ?? "—"}</dd></div><div className="detail-wide"><dt>Integrity hash</dt><dd className="code">{event.hashHex}</dd></div>
    </dl>
    {keys.length > 0 && <table><thead><tr><th>Detail</th>{event.before !== null && <th>Before</th>}{event.after !== null && <th>{event.before !== null ? "After" : "Value"}</th>}</tr></thead><tbody>{keys.map((key) => {
      const [old, next] = [valueText(before[key]), valueText(after[key])];
      return <tr key={key} className={key in before && event.after !== null && old !== next ? "changed" : ""}><td>{fieldText(key)}</td>{event.before !== null && <td className="wrap multiline">{old}</td>}{event.after !== null && <td className="wrap multiline">{next}</td>}</tr>;
    })}</tbody></table>}
  </div>;
}
function asRecord(value: unknown): Record<string, unknown> {
  if (value === null || value === undefined) return {};
  return typeof value === "object" && !Array.isArray(value) ? (value as Record<string, unknown>) : { value };
}
