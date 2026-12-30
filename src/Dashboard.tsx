import type { ReactNode } from "react";
import {
  Activity, ArrowDown, ArrowRight, ArrowUp, BadgeCheck, Banknote, Box, Building2, CircleAlert, CircleCheck, CircleHelp, Clock3, FileText, IdCard, LockKeyhole, Mail, MapPin,
  Package, PackagePlus, Phone, Receipt, Settings, ShieldCheck, ShoppingCart, SlidersHorizontal, Tag, Truck, Undo2, UserPlus, Users, Wallet, Zap, type LucideIcon,
} from "lucide-react";
import type { ScreenProps } from "./access";
import businessCity from "./assets/business-city.jpg";
import heroCity from "./assets/hero-city.jpg";
import { Donut, RoleBars, Sparkline, roleColour } from "./Charts";
import type { SessionInfo } from "./commands";
import type { Route } from "./navigation";
import { actionText } from "./operations/auditWords";
import { loadDashboard, searchAudit, systemHealth, type AuditEvent, type BusinessDetails, type DashboardData, type Figure, type Health } from "./operations/api";
import { Loaded, longDate, timeAgo, useLoad } from "./ui";

export function Dashboard({ access, go, session, business }: ScreenProps & { session: SessionInfo; business: BusinessDetails }) {
  const data = useLoad(loadDashboard, []);
  const health = useLoad(() => systemHealth(), []);
  const activity = useLoad(async () => (access.can("audit.view") ? (await searchAudit({ limit: 4 })).events : []), []);
  const failing = health.data?.checks.filter((check) => !check.ok) ?? [];
  const firstName = session.displayName.trim().split(/\s+/)[0];

  return <div className="dashboard">
    <section className="hero">
      <img src={heroCity} alt="" />
      <svg className="hero-lines" viewBox="0 0 700 152" preserveAspectRatio="none" aria-hidden="true"><path d="M0 160C190 60 420 20 700-6" /><path d="M60 170C250 88 460 50 700 30" /><path className="gold" d="M610 152 700 74v78z" /></svg>
      <div className="hero-copy"><h2>Welcome back, {firstName}!</h2><p>{health.error || failing.length ? "Some system checks need your attention." : health.data ? "Your business is running smoothly." : "Checking your workspace…"}</p>
        <span className="hero-status"><BadgeCheck size={17} aria-hidden="true" /> {business.isActive ? "Business Active" : "Business Inactive"} • {longDate(access.me.today)}</span></div>
      <p className="hero-quote">“Build a stronger business,<br />one smart decision at a time.”</p>
    </section>

    <Loaded from={data}>{(raw) => { const figures = { ...raw, roles: inOrder(raw.roles) }; return <>
      <section className="stat-row" aria-label="Key figures">
        {figures.salesThisMonth && <Stat tone="green" icon={ShoppingCart} label="Total Sales (This Month)" value={`${figures.currency} ${figures.salesThisMonth.value}`} figure={figures.salesThisMonth} compared="the same days last month" explain="Completed sales less returns, this month to today" onOpen={() => go({ page: "reports" })} />}
        {figures.productsInStock && <Stat tone="blue" icon={Box} label="Products in Stock" value={figures.productsInStock.value} figure={figures.productsInStock} compared="30 days ago" explain="Different products with stock at any location" onOpen={() => go({ page: "inventory" })} />}
        {figures.team && <Stat tone="violet" icon={Users} label="Total Employees" value={figures.team.value} figure={figures.team} compared="30 days ago" explain="Active employees, and the owner" onOpen={() => go({ page: "employees" })} />}
        <HealthStat health={health.data} error={health.error} onOpen={() => go({ page: "settings", tab: "health" })} />
      </section>

      <div className={`dash-row ${access.can("audit.view") ? "row-two" : "row-short"}`}>
        <Card title="Quick Actions" icon={<Zap size={22} className="gold-icon" aria-hidden="true" />}><QuickActions can={access.can} isOwner={access.me.isOwner} go={go} /></Card>
        {access.can("audit.view") && <Card title="Recent Activity" icon={<Clock3 size={22} aria-hidden="true" />} link={{ label: "View All", open: () => go({ page: "audit" }) }}>
          <Loaded from={activity}>{(events) => events?.length ? <ul className="activity-list">{events.map((event) => <ActivityRow key={event.id} event={event} />)}</ul> : <p className="dash-empty">Nothing has been recorded yet. Changes to staff, products, sales and stock appear here.</p>}</Loaded>
        </Card>}
        <BusinessCard business={business} canEdit={access.me.isOwner} onEdit={() => go({ page: "settings" })} />
      </div>

      <div className={`dash-row ${figures.team ? "row-three" : "row-short"}`}>
        {figures.team && <Card title="Employee Overview" icon={<Users size={22} aria-hidden="true" />} link={{ label: "View All", open: () => go({ page: "employees" }) }}>
          <div className="overview"><Donut parts={figures.roles} total={Number(figures.team.value)} /><ul>{figures.roles.map((row) => <li key={row.role}><i style={{ background: roleColour(row.role) }} />{row.role}<b>{row.count}</b></li>)}</ul></div>
        </Card>}
        {figures.team && <Card title="Role Distribution" icon={<ShieldCheck size={22} className="green-icon" aria-hidden="true" />}><RoleBars parts={figures.roles} /></Card>}
        <SecurityCard figures={figures} health={health.data} canAudit={access.can("audit.view")} go={go} />
      </div>
    </>; }}</Loaded>
  </div>;
}

/** The usual positions in a fixed order, then any the business added, largest first. */
const rolesFirst = ["Owner", "Store Manager", "Manager", "Seller", "Cashier", "Inventory Clerk"];
function inOrder(roles: DashboardData["roles"]): DashboardData["roles"] {
  const place = (role: string) => { const index = rolesFirst.indexOf(role); return index < 0 ? rolesFirst.length : index; };
  return [...roles].sort((a, b) => place(a.role) - place(b.role) || b.count - a.count);
}

function Stat({ tone, icon: Icon, label, value, figure, compared, explain, onOpen }: { tone: string; icon: LucideIcon; label: string; value: string; figure: Figure; compared: string; explain: string; onOpen: () => void }) {
  const change = figure.changePercent;
  const down = change?.startsWith("-") ?? false;
  return <button className={`stat ${tone}`} title={explain} onClick={onOpen}>
    <span className="stat-icon"><Icon size={27} strokeWidth={2} aria-hidden="true" /></span>
    <span className="stat-text"><strong>{value}</strong><span>{label}</span></span>
    <span className={`stat-change ${change === null || change === "0" ? "flat" : down ? "down" : "up"}`} title={change === null ? `No figure from ${compared} to compare with` : `Compared with ${compared}`}>
      {change === null ? "No earlier figure" : <>{down ? <ArrowDown size={16} aria-hidden="true" /> : <ArrowUp size={16} aria-hidden="true" />}{change.replace("-", "")}%<span className="visually-hidden">{down ? " lower" : " higher"} than {compared}</span></>}</span>
    <Sparkline values={figure.trend} tone={tone} />
  </button>;
}

function HealthStat({ health, error, onOpen }: { health: Health | null; error: string | null; onOpen: () => void }) {
  const good = health?.checks.every((check) => check.ok) ?? false;
  return <button className="stat gold" title="Share of the system checks that passed just now" onClick={onOpen}>
    <span className="stat-icon"><Activity size={27} strokeWidth={2} aria-hidden="true" /></span>
    <span className="stat-text"><strong>{health ? `${health.percent}%` : "—"}</strong><span>System Health</span></span>
    <span className={`stat-change ${good ? "up" : health || error ? "down" : "flat"}`}>{good ? <><CircleCheck size={16} aria-hidden="true" /> Excellent</> : health ? <><CircleAlert size={16} aria-hidden="true" /> Needs attention</> : error ? "Could not check" : "Checking…"}</span>
    {health && <span className="check-strip" aria-label={`${health.checks.filter((check) => check.ok).length} of ${health.checks.length} checks passed`} role="img">{health.checks.map((check, index) => <i key={check.code} className={check.ok ? "" : "bad"} style={{ height: `${22 + index * 7}px` }} />)}</span>}
  </button>;
}

function Card({ title, icon, link, className = "", children }: { title: string; icon: ReactNode; link?: { label: string; open: () => void } | undefined; className?: string; children: ReactNode }) {
  return <section className={`dash-card ${className}`} aria-label={title}><header>{icon}<h2>{title}</h2>{link && <button onClick={link.open}>{link.label} <ArrowRight size={16} aria-hidden="true" /></button>}</header>{children}</section>;
}

function QuickActions({ can, isOwner, go }: { can: (code: string) => boolean; isOwner: boolean; go: (route: Route) => void }) {
  const actions: [string, LucideIcon, string, Route, boolean][] = [
    ["Add Employee", UserPlus, "green", { page: "employees", tab: "add" }, can("employee.create")],
    ["Manage Roles", ShieldCheck, "blue", { page: "roles", tab: "create" }, can("role.view")],
    ["Set Permissions", LockKeyhole, "violet", { page: "roles" }, can("role.manage")],
    ["Add Product", Package, "green", { page: "sales", tab: "add-product" }, can("product.create")],
    ["View Reports", FileText, "blue", { page: "reports" }, can("sale.view") || can("stock.view")],
    ["Business Settings", Settings, "gold", { page: "settings" }, isOwner],
    // For staff, whose roles leave some of those out.
    ["New Sale", ShoppingCart, "green", { page: "sales", tab: "new" }, can("sale.create") && can("product.view")],
    ["Customers", Users, "blue", { page: "customers" }, can("customer.view")],
    ["Record Expense", Wallet, "gold", { page: "money", tab: "add-expense" }, can("expense.create")],
    ["Cash Shift", Banknote, "green", { page: "money", tab: "counts" }, can("cash.open")],
    ["Receive Goods", Truck, "violet", { page: "purchasing", tab: "deliveries", id: "new" }, can("goods_receipt.post") && can("supplier.view")],
    ["Stock", Box, "blue", { page: "inventory" }, can("stock.view")],
    ["Help", CircleHelp, "gold", { page: "help" }, true],
  ];
  return <div className="quick-grid">{actions.filter(([, , , , allowed]) => allowed).slice(0, 6).map(([label, Icon, tone, route]) => <button key={label} className={tone} onClick={() => go(route)}><Icon size={30} strokeWidth={2} aria-hidden="true" /><span>{label}</span></button>)}</div>;
}

const activityLooks: [string, LucideIcon, string][] = [
  ["employee.", UserPlus, "green"], ["role.", ShieldCheck, "blue"], ["business.", Settings, "gold"], ["access.", CircleAlert, "red"], ["sale.", ShoppingCart, "green"], ["customer.", Users, "blue"],
  ["supplier_payment.", Wallet, "gold"], ["supplier_return.", Undo2, "gold"], ["supplier", Truck, "blue"], ["purchase", Truck, "blue"], ["goods_receipt.", PackagePlus, "violet"], ["cash", Wallet, "gold"], ["expense", Wallet, "gold"], ["report.", FileText, "blue"], ["licence.", BadgeCheck, "green"], ["backup.", ShieldCheck, "green"], ["recovery.", ShieldCheck, "green"],
  ["payment.", Wallet, "green"], ["return.", Undo2, "gold"], ["price.", Tag, "gold"], ["stock.receipt", PackagePlus, "violet"], ["stock.", SlidersHorizontal, "violet"], ["transfer.", ArrowRight, "violet"], ["", Box, "violet"],
];
/** The most useful second line an event carries; otherwise who did it. */
function detailOf(event: AuditEvent): string {
  const after = typeof event.after === "object" && event.after !== null ? event.after as Record<string, unknown> : {};
  const say = (label: string, key: string) => (typeof after[key] === "string" && after[key] ? `${label}: ${String(after[key])}` : "");
  if (event.action === "licence.received") return "From: your vendor";
  return say("Role", "job_title") || say("Total", "total") || say("Amount", "amount") || say("Location", "location") || say("Price", "unitPrice") || `${event.action === "access.denied" ? "Tried by" : "By"}: ${event.actorName}`;
}
function ActivityRow({ event }: { event: AuditEvent }) {
  const [, Icon, tone] = activityLooks.find(([prefix]) => event.action.startsWith(prefix)) ?? ["", Receipt, "violet"];
  const title = actionText(event.action);
  return <li><span className={`activity-icon ${tone}`}><Icon size={18} aria-hidden="true" /></span><span className="activity-copy"><strong>{event.entityLabel && event.action !== "business.updated" ? `${title}: ${event.entityLabel}` : title}</strong><small>{event.action === "business.updated" ? `Updated by: ${event.actorName}` : detailOf(event)}</small></span><time dateTime={event.occurredAt} title={event.localTime}>{timeAgo(event.occurredAt)}</time></li>;
}

function BusinessCard({ business, canEdit, onEdit }: { business: BusinessDetails; canEdit: boolean; onEdit: () => void }) {
  const rows: [string, LucideIcon, string][] = [["TIN", IdCard, business.taxNumber], ["Location", MapPin, business.address], ["Phone", Phone, business.phone], ["Email", Mail, business.email]];
  return <section className="dash-card business-card" aria-label="Business Profile"><header><h2>Business Profile</h2>{canEdit && <button className="button primary" onClick={onEdit}>Edit Profile</button>}</header>
    <img src={businessCity} alt="" /><h3><Building2 size={20} aria-hidden="true" /> {business.name}</h3>
    <ul>{rows.map(([label, Icon, value]) => <li key={label}><Icon size={16} aria-hidden="true" /> {label}: {value || <em>Not added</em>}</li>)}</ul>
    <span className={business.isActive ? "live-pill" : "live-pill off"}>{business.isActive ? "Active" : "Inactive"}</span></section>;
}

function SecurityCard({ figures, health, canAudit, go }: { figures: DashboardData; health: Health | null; canAudit: boolean; go: (route: Route) => void }) {
  const audit = health?.checks.find((check) => check.code === "audit_history")?.ok ?? null;
  // Reaching this screen at all means Rust checked the session and its permissions.
  const points: [string, string, boolean | null][] = [
    ["Access Control Active", "Access control is off", true],
    ["Roles Configured", "No staff roles yet", figures.staffRoles > 0],
    ["Permissions Assigned", "A role has no permissions", figures.staffRoles > 0 && figures.staffRolesWithPermissions === figures.staffRoles],
    ["Audit Logging Enabled", "Audit history was altered", audit],
  ];
  const checking = health === null;
  const good = points.every(([, , ok]) => ok) && (health?.checks.every((check) => check.ok) ?? false);
  return <Card title="Security & Access" icon={<LockKeyhole size={22} className="green-icon" aria-hidden="true" />} className="security-card"><div className="security-body">
    <div className="security-main"><ShieldCheck size={50} className={good || checking ? "shield" : "shield warn"} aria-hidden="true" /><div><strong>{checking ? "Checking…" : good ? "All systems secure" : "Needs your attention"}</strong><p>{good || checking ? "Your data is protected and access is properly managed." : "Review the items marked here."}</p></div>
      <button className="button secondary" onClick={() => go(good || checking || !canAudit ? (canAudit ? { page: "audit" } : { page: "settings", tab: "health" }) : { page: "settings", tab: "health" })}>{good || checking ? (canAudit ? "View Audit Logs" : "View checks") : "View checks"} <ArrowRight size={16} aria-hidden="true" /></button></div>
    <ul>{points.map(([yes, no, ok]) => <li key={yes} className={ok === false ? "bad" : ""}>{ok === false ? <CircleAlert size={20} aria-hidden="true" /> : ok === null ? <Clock3 size={20} aria-hidden="true" /> : <CircleCheck size={20} aria-hidden="true" />}{ok === false ? no : yes}</li>)}</ul>
  </div></Card>;
}
