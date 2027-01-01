import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { BarChart3, Boxes, CircleHelp, ClipboardList, House, Menu, Settings, ShieldCheck, ShoppingCart, Store, Truck, UserRound, Users, Wallet, type LucideIcon } from "lucide-react";
import { accessOf, type Access, type ScreenProps } from "./access";
import { EmployeesScreen } from "./admin/EmployeesScreen";
import { RolesScreen } from "./admin/RolesScreen";
import { SettingsScreen } from "./admin/SettingsScreen";
import { ChangePasswordDialog, FirstPasswordScreen, LoginScreen, SetupScreen } from "./auth/AuthScreens";
import { businessRegistered, currentSession, logout, type SessionInfo } from "./commands";
import { Dashboard } from "./Dashboard";
import { HelpScreen } from "./HelpScreen";
import { LogoMark } from "./Logo";
import { MoneyModule } from "./money/MoneyModule";
import { pages, type PageId, type Route } from "./navigation";
import { AuditPanel } from "./operations/AuditPanel";
import { businessDetails, myPermissions, type BusinessDetails } from "./operations/api";
import { InventoryModule } from "./operations/InventoryModule";
import { Letterhead, PrintHeader } from "./print";
import { narrow, onPhone } from "./phone";
import { PurchasingModule } from "./purchasing/PurchasingModule";
import { ReportsModule } from "./reports/ReportsModule";
import { CustomersScreen } from "./sales/CustomersScreen";
import { SalesModule } from "./sales/SalesModule";
import { licenceNotice, licenceNoticeSeen, type LicenceNotice } from "./system/api";
import { ClosedScreen, LicenceNoticeDialog } from "./system/LicenceEnding";
import { UpdateBar } from "./system/updates";
import { TopBar } from "./TopBar";
import { Covered, Loaded, messageOf, useLoad } from "./ui";
import { languageOf, t, word } from "./i18n";

type Gate = "loading" | "setup" | "login" | "open";
type Message = { kind: "success" | "error"; text: string };
const icons: Record<PageId, LucideIcon> = { dashboard: House, sales: ShoppingCart, inventory: Boxes, purchasing: Truck, customers: Users, money: Wallet, employees: UserRound, roles: ShieldCheck, audit: ClipboardList, settings: Settings, reports: BarChart3, help: CircleHelp };
/** The same as the limit Rust keeps, so the screen never looks open after the session ended. */
const IDLE_MS = 15 * 60 * 1000;
const KEEP_ALIVE_MS = 4 * 60 * 1000;
const HOUR_MS = 60 * 60 * 1000;

export function Shell({ appVersion }: { appVersion: string }) {
  const [gate, setGate] = useState<Gate>("loading");
  const [session, setSession] = useState<SessionInfo | null>(null);
  // Signed out behind an open screen, which stays as it was for the same person.
  const [locked, setLocked] = useState(false);
  const [message, setMessage] = useState<string | null>(null);

  useEffect(() => {
    let current = true;
    (async () => {
      try {
        if (!(await businessRegistered())) { if (current) setGate("setup"); return; }
        try {
          const found = await currentSession();
          if (current) { setSession(found); setGate("open"); }
        } catch { if (current) setGate("login"); }
      } catch {
        if (!current) return;
        setMessage(t("Could not check the business on this computer. Close the app and open it again."));
        setGate("login");
      }
    })();
    return () => { current = false; };
  }, []);

  const lock = useCallback(() => { void logout().catch(() => {}); setLocked(true); }, []);
  const active = gate === "open" && !locked;
  useEffect(() => {
    if (!active) return;
    window.addEventListener("signed-out", lock);
    return () => window.removeEventListener("signed-out", lock);
  }, [active, lock]);
  useIdle(active, lock);

  const toLogin = useCallback((text: string | null) => { setSession(null); setLocked(false); setMessage(text); setGate("login"); }, []);
  const signOut = async () => { await logout(); toLogin(null); };
  const signedIn = (found: SessionInfo) => { languageOf(found.userId); setSession(found); setLocked(false); setMessage(null); setGate("open"); };

  if (gate === "loading") return <main className="gate"><LogoMark size={52} /><h1>{t("Business Manager")}</h1><p>{t("Preparing your local workspace…")}</p></main>;
  if (gate === "setup") return <SetupScreen onReady={toLogin} onLogin={signedIn} />;
  if (gate === "login" || !session) return <LoginScreen message={message} onLogin={signedIn} />;
  return <>
    {locked && <LoginScreen message={null} locked={session} onLogin={signedIn} />}
    <Covered.Provider value={locked}><div className="session" hidden={locked} key={session.userId}>
      {session.mustChangePassword ? <FirstPasswordScreen session={session} onDone={signedIn} onSignOut={() => void signOut()} />
        : <OpenSession appVersion={appVersion} session={session} onSignOut={signOut} onSignedOut={toLogin} onLock={lock} />}
    </div></Covered.Provider>
  </>;
}

/** Locks after a time without touching the mouse or keyboard, and keeps the session alive while someone types. */
function useIdle(active: boolean, lock: () => void) {
  useEffect(() => {
    if (!active) return;
    let [used, told] = [Date.now(), Date.now()];
    const touch = () => { used = Date.now(); };
    const events = ["pointerdown", "pointermove", "keydown", "wheel"] as const;
    events.forEach((name) => window.addEventListener(name, touch, { passive: true }));
    const timer = setInterval(() => {
      const now = Date.now();
      if (now - used >= IDLE_MS) lock();
      else if (now - told >= KEEP_ALIVE_MS && used > told) { told = now; currentSession().catch(() => lock()); }
    }, 20_000);
    return () => { clearInterval(timer); events.forEach((name) => window.removeEventListener(name, touch)); };
  }, [active, lock]);
}

type OpenProps = { appVersion: string; session: SessionInfo; onSignOut: () => Promise<void>; onSignedOut: (text: string) => void; onLock: () => void };
/** Asks about the licence before anything else, then every hour, for a program that is never closed. */
function OpenSession(props: OpenProps) {
  const licence = useLoad(licenceNotice, []);
  const reload = licence.reload;
  const closed = licence.data?.closed ?? false;
  useEffect(() => {
    const look = () => void reload();
    // While it is closed, someone is waiting in front of it.
    const timer = setInterval(look, closed ? 60_000 : HOUR_MS);
    window.addEventListener("licence-changed", look);
    return () => { clearInterval(timer); window.removeEventListener("licence-changed", look); };
  }, [reload, closed]);
  // A check that fails, for example while the screen is locked, must not throw away open work.
  const last = useRef<LicenceNotice | null>(null);
  if (licence.data) last.current = licence.data;
  return <Loaded from={last.current ? { ...licence, data: last.current, error: null } : licence}>{(notice) => notice.closed
    ? <ClosedScreen session={props.session} needsInternet={notice.needsInternet} trial={notice.trial} onSignedOut={props.onSignedOut} onSignOut={() => void props.onSignOut()} />
    : <Workspace {...props} notice={notice} onNoticeSeen={async () => { await licenceNoticeSeen(); await reload(); }} />}</Loaded>;
}

function Workspace({ appVersion, session, onSignOut, onSignedOut, onLock, notice, onNoticeSeen }: OpenProps & { notice: LicenceNotice; onNoticeSeen: () => Promise<void> }) {
  const start = useLoad(async () => { const [me, business] = await Promise.all([myPermissions(), businessDetails()]); return { access: accessOf(me), business }; }, []);
  // `visit` changes on every navigation, so asking for the page you are on starts it afresh.
  const [place, setPlace] = useState<{ route: Route; visit: number }>({ route: { page: "dashboard" }, visit: 0 });
  const [message, setMessage] = useState<Message | null>(null);
  const [changing, setChanging] = useState(false);
  const [menu, setMenu] = useState(false);
  const scroller = useRef<HTMLElement>(null);
  const show = useCallback((route: Route) => { setMessage(null); setMenu(false); setPlace((old) => ({ route, visit: old.visit + 1 })); scroller.current?.scrollTo?.(0, 0); }, []);
  // A phone has a button to go back; without a history it would close the program.
  const go = useCallback((route: Route) => { if (onPhone) window.history.pushState(route, ""); show(route); }, [show]);
  useEffect(() => {
    if (!onPhone) return;
    const back = (event: PopStateEvent) => show((event.state as Route | null) ?? { page: "dashboard" });
    window.addEventListener("popstate", back);
    return () => window.removeEventListener("popstate", back);
  }, [show]);
  const notify = useCallback((text: string) => { setMessage({ kind: "success", text }); scroller.current?.scrollTo?.({ top: 0, behavior: "smooth" }); }, []);
  // A success message has done its job after a while; a problem stays until it is closed.
  useEffect(() => { if (message?.kind !== "success") return; const timer = setTimeout(() => setMessage(null), 12_000); return () => clearTimeout(timer); }, [message]);
  const fail = (error: unknown) => setMessage({ kind: "error", text: messageOf(error) });
  const closeNotice = () => { onNoticeSeen().catch(fail); };

  return <Loaded from={start}>{({ access, business }) => {
    const { route, visit } = place;
    const visible = pages.filter((page) => !page.needs.length || page.needs.some(access.can));
    const page = visible.find((item) => item.id === route.page) ?? visible[0] ?? pages[0];
    const roleText = access.me.roles.map(word).join(", ") || t("Staff");
    return <Letterhead.Provider value={{ business, today: access.me.today }}><div className="app-shell">
      {menu && <button type="button" className="menu-shade" aria-label={t("Close the menu")} onClick={() => setMenu(false)} />}
      <aside className={menu ? "sidebar open" : "sidebar"}>
        <div className="brand"><LogoMark size={46} /><div><strong>{t("Business Manager")}</strong><small>{t("Smarter Business. Greater Control.")}</small></div></div>
        <nav className="side-nav" aria-label={t("Main navigation")}>{visible.map((item) => {
          const Icon = icons[item.id];
          return <button key={item.id} title={item.name} className={item === page ? "active" : ""} aria-current={item === page ? "page" : undefined} onClick={() => go({ page: item.id })}><Icon size={24} strokeWidth={1.9} aria-hidden="true" /><span>{item.name}</span></button>;
        })}</nav>
        <div className="sidebar-business"><span className="shop-tile"><Store size={30} strokeWidth={1.8} aria-hidden="true" /></span><div><strong>{business.name}</strong>{business.address && <small>{business.address}</small>}<em>{access.me.isOwner ? word("Owner") : roleText}</em></div></div>
        <div className="sidebar-foot"><span className="online-dot" />{" "}{t("v{0} • Offline Ready", appVersion)}</div>
      </aside>
      <section className="workspace" ref={scroller}>
        <TopBar session={session} role={access.me.isOwner ? word("Business Owner") : roleText} visit={visit} go={go} onSignOut={() => { onSignOut().catch(fail); }} onLock={onLock} onChangePassword={() => setChanging(true)} />
        <UpdateBar />
        {message && <div className={`notice-bar ${message.kind}`} role="status"><span>{message.text}</span><button onClick={() => setMessage(null)} aria-label={t("Dismiss")}>×</button></div>}
        <main className="page-content"><PrintHeader /><h1 className="visually-hidden">{page.name}</h1>
          <Page key={visit} page={page.id} route={route} session={session} business={business} appVersion={appVersion} access={access} notify={notify} go={go} onBusinessChanged={start.reload} onSignedOut={onSignedOut} />
        </main>
      </section>
      {narrow() && <nav className="phone-tabs" aria-label={t("Main pages")}>{visible.slice(0, 5).filter((item) => item.id !== "purchasing").slice(0, 4).map((item) => { const Icon = icons[item.id]; return <button key={item.id} type="button" className={item === page ? "active" : ""} aria-current={item === page ? "page" : undefined} onClick={() => go({ page: item.id })}><Icon size={22} aria-hidden="true" /><span>{item.id === "sales" ? t("Sales") : item.name}</span></button>; })}
        <button type="button" aria-expanded={menu} onClick={() => setMenu(true)}><Menu size={22} aria-hidden="true" /><span>{t("More")}</span></button></nav>}
      {notice.show && <LicenceNoticeDialog notice={notice} isOwner={access.me.inCharge} onClose={closeNotice} onRenew={() => { closeNotice(); go({ page: "settings", tab: "licence" }); }} />}
      {changing && <ChangePasswordDialog onClose={() => setChanging(false)} onDone={() => { setChanging(false); notify(t("Your password was changed.")); }} />}
    </div></Letterhead.Provider>;
  }}</Loaded>;
}

type PageProps = ScreenProps & { page: PageId; route: Route; session: SessionInfo; business: BusinessDetails; appVersion: string; access: Access; onBusinessChanged: () => Promise<void>; onSignedOut: (text: string) => void };
function Page({ page, route, session, business, appVersion, onBusinessChanged, onSignedOut, ...props }: PageProps): ReactNode {
  switch (page) {
    case "dashboard": return <Dashboard {...props} session={session} business={business} />;
    case "sales": return <SalesModule {...props} tab={route.tab} id={route.id} />;
    case "inventory": return <InventoryModule {...props} tab={route.tab} />;
    case "purchasing": return <PurchasingModule {...props} tab={route.tab} id={route.id} />;
    case "customers": return <CustomersScreen {...props} id={route.id} />;
    case "money": return <MoneyModule {...props} tab={route.tab} />;
    case "employees": return <EmployeesScreen {...props} adding={route.tab === "add"} search={route.id} />;
    case "roles": return <RolesScreen {...props} creating={route.tab === "create"} />;
    case "audit": return <AuditPanel category={route.tab} />;
    case "settings": return <SettingsScreen {...props} business={business} tab={route.tab} onSaved={onBusinessChanged} onSignedOut={onSignedOut} />;
    case "reports": return <ReportsModule {...props} tab={route.tab} />;
    case "help": return <HelpScreen {...props} appVersion={appVersion} />;
  }
}
