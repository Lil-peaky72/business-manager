import { useEffect, useRef, useState, type ReactNode } from "react";
import { Bell, ChevronDown, KeyRound, Languages, LockKeyhole, LogOut, Search, Settings } from "lucide-react";
import type { SessionInfo } from "./commands";
import type { Route } from "./navigation";
import { listAlerts, searchEverything, type Alert, type Hit } from "./operations/api";
import { messageOf, useLoad } from "./ui";
import { chooseLanguage, language, languages, t } from "./i18n";

const alertText: Record<string, (count: number) => [string, Route]> = {
  stock_approvals: (n) => [(n === 1 ? t("{0} stock request is waiting for approval", n) : t("{0} stock requests are waiting for approval", n)), { page: "inventory", tab: "entries" }],
  transfers_in_transit: (n) => [(n === 1 ? t("{0} transfer has not arrived yet", n) : t("{0} transfers have not arrived yet", n)), { page: "inventory", tab: "transfers" }],
  sale_drafts: (n) => [(n === 1 ? t("{0} sale draft is not completed", n) : t("{0} sale drafts are not completed", n)), { page: "sales", tab: "history" }],
  out_of_stock: (n) => [(n === 1 ? t("{0} product has run out of stock", n) : t("{0} products have run out of stock", n)), { page: "inventory" }],
  over_credit_limit: (n) => [(n === 1 ? t("{0} customer is over their credit limit", n) : t("{0} customers are over their credit limit", n)), { page: "customers" }],
  purchase_approvals: (n) => [(n === 1 ? t("{0} purchase order is waiting for approval", n) : t("{0} purchase orders are waiting for approval", n)), { page: "purchasing", tab: "orders" }],
  supplier_bills_overdue: (n) => [(n === 1 ? t("{0} supplier invoice is overdue", n) : t("{0} supplier invoices are overdue", n)), { page: "purchasing", tab: "invoices", id: "overdue" }],
  expense_approvals: (n) => [(n === 1 ? t("{0} expense is waiting for approval", n) : t("{0} expenses are waiting for approval", n)), { page: "money", tab: "expenses" }],
  cash_differences: (n) => [(n === 1 ? t("{0} cash difference needs a decision", n) : t("{0} cash differences need a decision", n)), { page: "money", tab: "counts" }],
  backup_due: () => [t("A backup is overdue"), { page: "settings", tab: "backup" }],
  no_backup: () => [t("Your records are not backed up yet"), { page: "settings", tab: "backup" }],
  low_stock: (n) => [(n === 1 ? t("{0} product is running low", n) : t("{0} products are running low", n)), { page: "inventory", tab: "reorder" }],
  denied_attempts: (n) => [(n === 1 ? t("{0} refused attempt in the last 7 days", n) : t("{0} refused attempts in the last 7 days", n)), { page: "audit", tab: "denied" }],
};
const hitRoute = (hit: Hit): Route => ({
  product: { page: "sales", tab: "products", id: hit.id }, customer: { page: "customers", id: hit.id }, sale: { page: "sales", tab: "history", id: hit.id }, employee: { page: "employees", id: hit.title },
  supplier: { page: "purchasing", tab: "suppliers", id: hit.id },
} as const)[hit.kind];
const hitNames: Record<Hit["kind"], string> = { product: t("Product"), customer: t("Customer"), sale: t("Sale"), employee: t("Employee"), supplier: t("Supplier") };

export const initials = (name: string) => name.trim().split(/\s+/).slice(0, 2).map((part) => part.charAt(0).toUpperCase()).join("") || "?";

export function TopBar({ session, role, visit, go, onSignOut, onLock, onChangePassword }: { session: SessionInfo; role: string; visit: number; go: (route: Route) => void; onSignOut: () => void; onLock: () => void; onChangePassword: () => void }) {
  const alerts = useLoad(listAlerts, [visit]);
  const waiting = (alerts.data ?? []).filter((alert) => alert.kind in alertText);
  return <header className="topbar">
    <GlobalSearch go={go} />
    <div className="topbar-right">
      <Popover label={waiting.length ? t("Notifications, {0} need attention", waiting.length) : t("Notifications")} className="bell" onOpen={() => void alerts.reload()} button={<><Bell size={26} strokeWidth={1.8} aria-hidden="true" />{waiting.length > 0 && <span className="bell-count">{waiting.length}</span>}</>}>{(close) => <Notifications alerts={waiting} error={alerts.error} open={(route) => { close(); go(route); }} />}</Popover>
      <Popover label={t("Your account")} className="account" button={<><span className="avatar">{initials(session.displayName)}</span><span className="account-name"><strong>{session.displayName}</strong><small>{role}</small></span><ChevronDown size={18} aria-hidden="true" /></>}>{(close) => <div className="menu">
        <button onClick={() => { close(); go({ page: "settings" }); }}><Settings size={17} aria-hidden="true" />{" "}{t("Business settings")}</button>
        <button onClick={() => { close(); onChangePassword(); }}><KeyRound size={17} aria-hidden="true" />{" "}{t("Change password")}</button>
        {languages.filter(([id]) => id !== language).map(([id, name]) => <button key={id} lang={id} onClick={() => chooseLanguage(id, session.userId)}><Languages size={17} aria-hidden="true" /> {name}</button>)}
        <button onClick={() => { close(); onLock(); }}><LockKeyhole size={17} aria-hidden="true" />{" "}{t("Lock this screen")}</button>
        <button onClick={onSignOut}><LogOut size={17} aria-hidden="true" />{" "}{t("Sign out")}</button>
      </div>}</Popover>
    </div>
  </header>;
}

function Notifications({ alerts, error, open }: { alerts: Alert[]; error: string | null; open: (route: Route) => void }) {
  if (error) return <p className="menu-empty" role="alert">{error}</p>;
  if (!alerts.length) return <p className="menu-empty">{t("Nothing needs your attention.")}</p>;
  return <div className="menu"><h2>{t("Needs attention")}</h2>{alerts.map((alert) => { const [text, route] = alertText[alert.kind]!(alert.count); return <button key={alert.kind} onClick={() => open(route)}>{text}</button>; })}</div>;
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
    <input type="search" aria-label={t("Search anything")} placeholder={t("Search anything... (e.g. products, employees)")} value={text} maxLength={80} onFocus={() => setOpen(true)} onChange={(event) => { setText(event.target.value); setOpen(true); }} onKeyDown={(event) => { const first = state.hits?.[0]; if (event.key === "Enter" && first) choose(first); }} />
    {open && query.length > 0 && <div className="popover-panel search-panel">{query.length < 2 ? <p className="menu-empty">{t("Type at least two letters.")}</p>
      : state.error ? <p className="menu-empty" role="alert">{state.error}</p> : !state.hits ? <p className="menu-empty" role="status">{t("Searching…")}</p>
      : state.hits.length ? <div className="menu">{state.hits.map((hit) => <button key={`${hit.kind}-${hit.id}`} onClick={() => choose(hit)}><span><strong>{hit.title}</strong>{hit.detail && <small>{hit.detail}</small>}</span><em>{hitNames[hit.kind]}</em></button>)}</div>
      : <p className="menu-empty">{t("Nothing found for “{0}”.", query)}</p>}</div>}
  </div>;
}
