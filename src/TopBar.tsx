import { useEffect, useRef, useState, type ReactNode } from "react";
import { Bell, ChevronDown, KeyRound, LockKeyhole, LogOut, Search, Settings } from "lucide-react";
import type { SessionInfo } from "./commands";
import type { Route } from "./navigation";
import { listAlerts, searchEverything, type Alert, type Hit } from "./operations/api";
import { messageOf, useLoad } from "./ui";

const alertText: Record<string, (count: number) => [string, Route]> = {
  stock_approvals: (n) => [`${n} stock ${n === 1 ? "request is" : "requests are"} waiting for approval`, { page: "inventory", tab: "entries" }],
  transfers_in_transit: (n) => [`${n} ${n === 1 ? "transfer has" : "transfers have"} not arrived yet`, { page: "inventory", tab: "transfers" }],
  sale_drafts: (n) => [`${n} sale ${n === 1 ? "draft is" : "drafts are"} not completed`, { page: "sales", tab: "history" }],
  out_of_stock: (n) => [`${n} ${n === 1 ? "product has" : "products have"} run out of stock`, { page: "inventory" }],
  over_credit_limit: (n) => [`${n} ${n === 1 ? "customer is" : "customers are"} over their credit limit`, { page: "customers" }],
  purchase_approvals: (n) => [`${n} purchase ${n === 1 ? "order is" : "orders are"} waiting for approval`, { page: "purchasing", tab: "orders" }],
  supplier_bills_overdue: (n) => [`${n} supplier ${n === 1 ? "invoice is" : "invoices are"} overdue`, { page: "purchasing", tab: "invoices", id: "overdue" }],
  expense_approvals: (n) => [`${n} ${n === 1 ? "expense is" : "expenses are"} waiting for approval`, { page: "money", tab: "expenses" }],
  cash_differences: (n) => [`${n} cash ${n === 1 ? "difference needs" : "differences need"} a decision`, { page: "money", tab: "counts" }],
  backup_due: () => ["A backup is overdue", { page: "settings", tab: "backup" }],
  no_backup: () => ["Your records are not backed up yet", { page: "settings", tab: "backup" }],
  low_stock: (n) => [`${n} ${n === 1 ? "product is" : "products are"} running low`, { page: "inventory", tab: "reorder" }],
  denied_attempts: (n) => [`${n} refused ${n === 1 ? "attempt" : "attempts"} in the last 7 days`, { page: "audit", tab: "denied" }],
};
const hitRoute = (hit: Hit): Route => ({
  product: { page: "sales", tab: "products", id: hit.id }, customer: { page: "customers", id: hit.id }, sale: { page: "sales", tab: "history", id: hit.id }, employee: { page: "employees", id: hit.title },
  supplier: { page: "purchasing", tab: "suppliers", id: hit.id },
} as const)[hit.kind];
const hitNames: Record<Hit["kind"], string> = { product: "Product", customer: "Customer", sale: "Sale", employee: "Employee", supplier: "Supplier" };

export const initials = (name: string) => name.trim().split(/\s+/).slice(0, 2).map((part) => part.charAt(0).toUpperCase()).join("") || "?";

export function TopBar({ session, isOwner, visit, go, onSignOut, onLock, onChangePassword }: { session: SessionInfo; isOwner: boolean; visit: number; go: (route: Route) => void; onSignOut: () => void; onLock: () => void; onChangePassword: () => void }) {
  const alerts = useLoad(listAlerts, [visit]);
  const waiting = (alerts.data ?? []).filter((alert) => alert.kind in alertText);
  return <header className="topbar">
    <GlobalSearch go={go} />
    <div className="topbar-right">
      <Popover label={waiting.length ? `Notifications, ${waiting.length} need attention` : "Notifications"} className="bell" onOpen={() => void alerts.reload()} button={<><Bell size={26} strokeWidth={1.8} aria-hidden="true" />{waiting.length > 0 && <span className="bell-count">{waiting.length}</span>}</>}>{(close) => <Notifications alerts={waiting} error={alerts.error} open={(route) => { close(); go(route); }} />}</Popover>
      <Popover label="Your account" className="account" button={<><span className="avatar">{initials(session.displayName)}</span><span className="account-name"><strong>{session.displayName}</strong><small>{isOwner ? "Business Owner" : "Staff"}</small></span><ChevronDown size={18} aria-hidden="true" /></>}>{(close) => <div className="menu">
        <button onClick={() => { close(); go({ page: "settings" }); }}><Settings size={17} aria-hidden="true" /> Business settings</button>
        <button onClick={() => { close(); onChangePassword(); }}><KeyRound size={17} aria-hidden="true" /> Change password</button>
        <button onClick={() => { close(); onLock(); }}><LockKeyhole size={17} aria-hidden="true" /> Lock this screen</button>
        <button onClick={onSignOut}><LogOut size={17} aria-hidden="true" /> Sign out</button>
      </div>}</Popover>
    </div>
  </header>;
}

function Notifications({ alerts, error, open }: { alerts: Alert[]; error: string | null; open: (route: Route) => void }) {
  if (error) return <p className="menu-empty" role="alert">{error}</p>;
  if (!alerts.length) return <p className="menu-empty">Nothing needs your attention.</p>;
  return <div className="menu"><h2>Needs attention</h2>{alerts.map((alert) => { const [text, route] = alertText[alert.kind]!(alert.count); return <button key={alert.kind} onClick={() => open(route)}>{text}</button>; })}</div>;
}

function Popover({ label, className, button, onOpen, children }: { label: string; className: string; button: ReactNode; onOpen?: () => void; children: (close: () => void) => ReactNode }) {
  const [open, setOpen] = useState(false);
  const box = useDismiss(open, () => setOpen(false));
  return <div className="popover" ref={box}><button type="button" className={className} aria-label={label} aria-expanded={open} onClick={() => { if (!open) onOpen?.(); setOpen(!open); }}>{button}</button>{open && <div className="popover-panel">{children(() => setOpen(false))}</div>}</div>;
}
/** Closes on Escape or a click elsewhere. */
function useDismiss(open: boolean, close: () => void) {
  const box = useRef<HTMLDivElement>(null);
  const latest = useRef(close);
  latest.current = close;
  useEffect(() => {
    if (!open) return;
    const click = (event: MouseEvent) => { if (!box.current?.contains(event.target as Node)) latest.current(); };
    const key = (event: KeyboardEvent) => { if (event.key === "Escape") latest.current(); };
    document.addEventListener("mousedown", click);
    document.addEventListener("keydown", key);
    return () => { document.removeEventListener("mousedown", click); document.removeEventListener("keydown", key); };
  }, [open]);
  return box;
}

function GlobalSearch({ go }: { go: (route: Route) => void }) {
  const [text, setText] = useState("");
  const [open, setOpen] = useState(false);
  const [state, setState] = useState<{ hits: Hit[] | null; error: string | null }>({ hits: null, error: null });
  const box = useDismiss(open, () => setOpen(false));
  const query = text.trim();
  useEffect(() => {
    setState({ hits: null, error: null });
    if (query.length < 2) return;
    let current = true;
    const timer = setTimeout(() => {
      searchEverything(query).then((hits) => { if (current) setState({ hits, error: null }); }, (error: unknown) => { if (current) setState({ hits: null, error: messageOf(error) }); });
    }, 180);
    return () => { current = false; clearTimeout(timer); };
  }, [query]);
  const choose = (hit: Hit) => { setOpen(false); setText(""); go(hitRoute(hit)); };
  return <div className="global-search" ref={box} role="search">
    <Search size={21} aria-hidden="true" />
    <input type="search" aria-label="Search anything" placeholder="Search anything... (e.g. products, employees)" value={text} maxLength={80} onFocus={() => setOpen(true)} onChange={(event) => { setText(event.target.value); setOpen(true); }} onKeyDown={(event) => { const first = state.hits?.[0]; if (event.key === "Enter" && first) choose(first); }} />
    {open && query.length > 0 && <div className="popover-panel search-panel">{query.length < 2 ? <p className="menu-empty">Type at least two letters.</p>
      : state.error ? <p className="menu-empty" role="alert">{state.error}</p> : !state.hits ? <p className="menu-empty" role="status">Searching…</p>
      : state.hits.length ? <div className="menu">{state.hits.map((hit) => <button key={`${hit.kind}-${hit.id}`} onClick={() => choose(hit)}><span><strong>{hit.title}</strong>{hit.detail && <small>{hit.detail}</small>}</span><em>{hitNames[hit.kind]}</em></button>)}</div>
      : <p className="menu-empty">Nothing found for “{query}”.</p>}</div>}
  </div>;
}
