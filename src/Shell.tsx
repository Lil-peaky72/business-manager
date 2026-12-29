import { useCallback, useEffect, useState, type FormEvent, type ReactNode } from "react";
import { BarChart3, Boxes, CircleHelp, ClipboardList, House, Settings, ShieldCheck, ShoppingCart, Store, UserRound, Users, type LucideIcon } from "lucide-react";
import { accessOf, type Access, type ScreenProps } from "./access";
import { EmployeesScreen } from "./admin/EmployeesScreen";
import { RolesScreen } from "./admin/RolesScreen";
import { SettingsScreen } from "./admin/SettingsScreen";
import { businessRegistered, currentSession, login, logout, registerBusiness, type SessionInfo } from "./commands";
import { Dashboard } from "./Dashboard";
import { HelpScreen } from "./HelpScreen";
import { LogoMark } from "./Logo";
import { pages, type PageId, type Route } from "./navigation";
import { AuditPanel } from "./operations/AuditPanel";
import { businessDetails, myPermissions, type BusinessDetails } from "./operations/api";
import { InventoryModule } from "./operations/InventoryModule";
import { CustomersScreen } from "./sales/CustomersScreen";
import { ReportsScreen } from "./sales/ReportsScreen";
import { SalesModule } from "./sales/SalesModule";
import { TopBar } from "./TopBar";
import { Field, Loaded, messageOf, useLoad } from "./ui";

type Gate = "loading" | "setup" | "login" | "ready";
type Message = { kind: "success" | "error"; text: string };
const icons: Record<PageId, LucideIcon> = { dashboard: House, sales: ShoppingCart, inventory: Boxes, customers: Users, employees: UserRound, roles: ShieldCheck, audit: ClipboardList, settings: Settings, reports: BarChart3, help: CircleHelp };

export function Shell({ appVersion }: { appVersion: string }) {
  const [gate, setGate] = useState<Gate>("loading");
  const [session, setSession] = useState<SessionInfo | null>(null);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<Message | null>(null);

  useEffect(() => {
    let current = true;
    (async () => {
      try {
        if (!(await businessRegistered())) { if (current) setGate("setup"); return; }
        try {
          const found = await currentSession();
          if (current) { setSession(found); setGate("ready"); }
        } catch { if (current) setGate("login"); }
      } catch {
        if (!current) return;
        setMessage({ kind: "error", text: "Could not check local business setup. Restart the desktop app and try again." });
        setGate("login");
      }
    })();
    return () => { current = false; };
  }, []);

  function submit(event: FormEvent<HTMLFormElement>, run: (value: (name: string) => string) => Promise<void>) {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    setBusy(true);
    run((name) => String(data.get(name) ?? "")).catch((error: unknown) => setMessage({ kind: "error", text: messageOf(error) })).finally(() => setBusy(false));
  }

  if (gate === "loading") return <main className="gate"><LogoMark size={52} /><h1>Business Manager</h1><p>Preparing your local workspace…</p></main>;
  if (gate === "setup") return <AuthLayout title="Set up your business" subtitle="Create the owner account and initialise this computer's private workspace.">
    <form className="form-stack" onSubmit={(event) => submit(event, async (value) => {
      await registerBusiness({ businessName: value("businessName"), ownerName: value("ownerName"), login: value("login"), password: value("password") });
      setMessage({ kind: "success", text: "Business created on this computer. Sign in with your owner account." });
      setGate("login");
    })}>
      <Field label="Business name"><input name="businessName" required maxLength={160} placeholder="Your business name" /></Field>
      <Field label="Owner full name"><input name="ownerName" required maxLength={160} placeholder="Your full name" /></Field>
      <Field label="Owner username"><input name="login" required minLength={3} maxLength={64} autoComplete="username" placeholder="Choose a username" /></Field>
      <Field label="Password"><input name="password" type="password" required minLength={12} autoComplete="new-password" placeholder="At least 12 characters" /></Field>
      <button className="button primary" disabled={busy}>{busy ? "Creating…" : "Create business workspace"}</button>
    </form>
    <p className="fine-print">Your business data is stored locally in an encrypted database. This step does not require internet access.</p>
    <Notice message={message} />
  </AuthLayout>;
  if (gate === "login" || !session) return <AuthLayout title="Welcome back" subtitle="Sign in to continue to your business workspace.">
    <form className="form-stack" onSubmit={(event) => submit(event, async (value) => {
      setSession(await login(value("login"), value("password")));
      setMessage(null);
      setGate("ready");
    })}>
      <Field label="Username"><input name="login" required autoComplete="username" placeholder="Owner username" /></Field>
      <Field label="Password"><input name="password" type="password" required autoComplete="current-password" placeholder="Your password" /></Field>
      <button className="button primary" disabled={busy}>{busy ? "Signing in…" : "Sign in"}</button>
    </form>
    <Notice message={message} />
  </AuthLayout>;

  const signOut = async () => { await logout(); setSession(null); setMessage(null); setGate("login"); };
  return <Workspace appVersion={appVersion} session={session} onSignOut={signOut} />;
}

function Workspace({ appVersion, session, onSignOut }: { appVersion: string; session: SessionInfo; onSignOut: () => Promise<void> }) {
  const start = useLoad(async () => { const [me, business] = await Promise.all([myPermissions(), businessDetails()]); return { access: accessOf(me), business }; }, []);
  // `visit` changes on every navigation, so asking for the page you are on starts it afresh.
  const [place, setPlace] = useState<{ route: Route; visit: number }>({ route: { page: "dashboard" }, visit: 0 });
  const [message, setMessage] = useState<Message | null>(null);
  const go = useCallback((route: Route) => { setMessage(null); setPlace((old) => ({ route, visit: old.visit + 1 })); window.scrollTo?.(0, 0); }, []);
  const notify = useCallback((text: string) => setMessage({ kind: "success", text }), []);
  const signOut = () => { onSignOut().catch((error: unknown) => setMessage({ kind: "error", text: messageOf(error) })); };

  return <Loaded from={start}>{({ access, business }) => {
    const { route, visit } = place;
    const visible = pages.filter((page) => !page.needs.length || page.needs.some(access.can));
    const page = visible.find((item) => item.id === route.page) ?? visible[0] ?? pages[0];
    return <div className="app-shell">
      <aside className="sidebar">
        <div className="brand"><LogoMark size={46} /><div><strong>Business Manager</strong><small>Smarter Business. Greater Control.</small></div></div>
        <nav className="side-nav" aria-label="Main navigation">{visible.map((item) => {
          const Icon = icons[item.id];
          return <button key={item.id} title={item.name} className={item === page ? "active" : ""} aria-current={item === page ? "page" : undefined} onClick={() => go({ page: item.id })}><Icon size={24} strokeWidth={1.9} aria-hidden="true" /><span>{item.name}</span></button>;
        })}</nav>
        <div className="sidebar-business"><span className="shop-tile"><Store size={30} strokeWidth={1.8} aria-hidden="true" /></span><div><strong>{business.name}</strong>{business.address && <small>{business.address}</small>}<em>{access.me.isOwner ? "Owner" : "Staff"}</em></div></div>
        <div className="sidebar-foot"><span className="online-dot" /> v{appVersion} • Offline Ready</div>
      </aside>
      <section className="workspace">
        <TopBar session={session} isOwner={access.me.isOwner} visit={visit} go={go} onSignOut={signOut} />
        {message && <div className={`notice-bar ${message.kind}`} role="status"><span>{message.text}</span><button onClick={() => setMessage(null)} aria-label="Dismiss">×</button></div>}
        <main className="page-content"><h1 className="visually-hidden">{page.name}</h1>
          <Page key={visit} page={page.id} route={route} session={session} business={business} appVersion={appVersion} access={access} notify={notify} go={go} onBusinessChanged={start.reload} />
        </main>
      </section>
    </div>;
  }}</Loaded>;
}

type PageProps = ScreenProps & { page: PageId; route: Route; session: SessionInfo; business: BusinessDetails; appVersion: string; access: Access; onBusinessChanged: () => Promise<void> };
function Page({ page, route, session, business, appVersion, onBusinessChanged, ...props }: PageProps): ReactNode {
  switch (page) {
    case "dashboard": return <Dashboard {...props} session={session} business={business} />;
    case "sales": return <SalesModule {...props} tab={route.tab} id={route.id} />;
    case "inventory": return <InventoryModule {...props} tab={route.tab} />;
    case "customers": return <CustomersScreen {...props} id={route.id} />;
    case "employees": return <EmployeesScreen {...props} adding={route.tab === "add"} search={route.id} />;
    case "roles": return <RolesScreen {...props} creating={route.tab === "create"} />;
    case "audit": return <AuditPanel category={route.tab} />;
    case "settings": return <SettingsScreen {...props} business={business} onSaved={onBusinessChanged} />;
    case "reports": return <ReportsScreen {...props} />;
    case "help": return <HelpScreen {...props} appVersion={appVersion} />;
  }
}

function AuthLayout({ title, subtitle, children }: { title: string; subtitle: string; children: ReactNode }) {
  return <main className="auth-screen"><div className="auth-card"><div className="auth-brand"><LogoMark size={40} /><span>Business Manager<small>Smarter Business. Greater Control.</small></span></div><h1>{title}</h1><p className="auth-subtitle">{subtitle}</p>{children}<div className="auth-foot"><span className="online-dot" /> Private local workspace · Offline-first</div></div></main>;
}
function Notice({ message }: { message: Message | null }) { return message ? <div className={`auth-notice ${message.kind}`} role={message.kind === "error" ? "alert" : "status"}>{message.text}</div> : null; }
