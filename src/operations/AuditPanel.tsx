import { Fragment, useState } from "react";
import { Empty, Field, Loaded, PageIntro, Pager, useLoad } from "../ui";
import { auditActors, searchAudit, type AuditEvent } from "./api";
import { actionText, recordText } from "./auditWords";
import { t, word } from "../i18n";

const categories: [string, string][] = [
  ["", t("All actions")], ["products", t("Products & units")], ["categories", t("Categories")], ["prices", t("Prices")], ["locations", t("Branches & locations")],
  ["stock", t("Stock entries")], ["transfers", t("Transfers")], ["customers", t("Customers")], ["sales", t("Sales")], ["payments", t("Payments & refunds")], ["returns", t("Returns")], ["suppliers", t("Suppliers")], ["purchasing", t("Purchasing")], ["cash", t("Cash & accounts")], ["expenses", t("Expenses")], ["reports", t("Report exports")], ["employees", t("Employees")], ["roles", t("Roles & permissions")], ["settings", t("Business settings")], ["backup", t("Backup & recovery")], ["sync", t("Computers & sync")], ["licence", t("Licence")], ["denied", t("Denied attempts")],
];
const PAGE = 50;
const NO_FILTER = { search: "", category: "" as string, actorUserId: "", dateFrom: "", dateTo: "", offset: 0 };

const fieldText = (key: string) => { const words = key.replaceAll("_", " ").replace(/([a-z])([A-Z])/g, "$1 $2").toLowerCase(); return word(words.charAt(0).toUpperCase() + words.slice(1)); };
function valueText(value: unknown): string {
  if (value === null || value === undefined || value === "") return "—";
  if (typeof value === "boolean") return value ? t("Yes") : t("No");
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
    <PageIntro title={t("Audit history")} subtitle={t("Who did what, and when. Events cannot be edited or deleted.")} />
    <div className="panel">
      <div className="panel-heading"><div><h3>{t("Events")}</h3><p>{t("Newest first · times on this computer's clock")}</p></div><span className="status-tag">{t("Read only")}</span></div>
      <div className="audit-filters">
        <Field label={t("Search")}><input type="search" value={filter.search} placeholder={t("Record, person, action or reason")} onChange={(event) => change({ search: event.target.value })} /></Field>
        <Field label={t("Action")}><select value={filter.category} onChange={(event) => change({ category: event.target.value })}>{categories.map(([id, label]) => <option key={id} value={id}>{label}</option>)}</select></Field>
        <Field label={t("Employee")}><select value={filter.actorUserId} onChange={(event) => change({ actorUserId: event.target.value })}><option value="">{t("Everyone")}</option>{actors.data?.map((actor) => <option key={actor.userId} value={actor.userId}>{actor.name}</option>)}</select></Field>
        <Field label={t("From")}><input type="date" value={filter.dateFrom} onChange={(event) => change({ dateFrom: event.target.value })} /></Field>
        <Field label={t("To")}><input type="date" value={filter.dateTo} onChange={(event) => change({ dateTo: event.target.value })} /></Field>
        <button className="button secondary" disabled={!filtered} onClick={() => change(NO_FILTER)}>{t("Clear")}</button>
      </div>
      <Loaded from={events}>{(page) => page.events.length ? <>
        <div className="table-wrap"><table><thead><tr><th>{t("Time")}</th><th>{t("Employee")}</th><th>{t("Action")}</th><th>{t("Record")}</th><th>{t("Reason")}</th><th /></tr></thead><tbody>{page.events.map((event) => <Fragment key={event.id}><tr>
          <td>{event.localTime}</td><td>{event.actorName}</td><td><strong>{actionText(event.action)}</strong></td><td>{recordText(event) || fieldText(event.entityType)}{event.branchName && <small>{event.branchName}</small>}</td><td className="wrap">{event.reason ? word(event.reason) : "—"}</td>
          <td className="row-actions"><button className="table-action" aria-expanded={openId === event.id} onClick={() => setOpenId(openId === event.id ? null : event.id)}>{openId === event.id ? t("Close") : t("Details")}</button></td>
        </tr>{openId === event.id && <tr className="detail-row"><td colSpan={6}><EventDetails event={event} /></td></tr>}</Fragment>)}</tbody></table></div>
        <Pager offset={filter.offset} size={PAGE} hasMore={page.hasMore} onMove={(offset) => change({ offset })} />
      </> : <Empty title={filtered ? t("No matching events") : t("No audit events yet")} text={filtered ? t("Change or clear the filters.") : t("Changes to staff, products, prices and stock will appear here.")} />}</Loaded>
    </div>
  </section>;
}

function EventDetails({ event }: { event: AuditEvent }) {
  const before = asRecord(event.before);
  const after = asRecord(event.after);
  const keys = [...new Set([...Object.keys(before), ...Object.keys(after)])];
  return <div className="record">
    <dl className="detail-list">
      <div><dt>{t("Record type")}</dt><dd>{fieldText(event.entityType)}</dd></div><div><dt>{t("Record")}</dt><dd>{recordText(event) || "—"}</dd></div><div><dt>{t("Branch")}</dt><dd>{event.branchName ?? "—"}</dd></div><div><dt>{t("Recorded (UTC)")}</dt><dd>{event.occurredAt}</dd></div>
      <div className="detail-wide"><dt>{t("Record ID")}</dt><dd className="code">{event.entityId ?? "—"}</dd></div><div className="detail-wide"><dt>{t("Integrity hash")}</dt><dd className="code">{event.hashHex}</dd></div>
    </dl>
    {keys.length > 0 && <table><thead><tr><th>{t("Detail")}</th>{event.before !== null && <th>{t("Before")}</th>}{event.after !== null && <th>{event.before !== null ? t("After") : t("Value")}</th>}</tr></thead><tbody>{keys.map((key) => {
      const [old, next] = [valueText(before[key]), valueText(after[key])];
      return <tr key={key} className={key in before && event.after !== null && old !== next ? "changed" : ""}><td>{fieldText(key)}</td>{event.before !== null && <td className="wrap multiline">{old}</td>}{event.after !== null && <td className="wrap multiline">{next}</td>}</tr>;
    })}</tbody></table>}
  </div>;
}
function asRecord(value: unknown): Record<string, unknown> {
  if (value === null || value === undefined) return {};
  return typeof value === "object" && !Array.isArray(value) ? (value as Record<string, unknown>) : { value };
}
