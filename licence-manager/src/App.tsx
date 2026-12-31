import { useCallback, useEffect, useState } from "react";
import { FileCheck2, LogOut, Settings as SettingsIcon, UserRoundCog, Users, type LucideIcon } from "lucide-react";
import { AuthLayout, NewPassword } from "../../src/auth/AuthLayout";
import { LogoMark } from "../../src/Logo";
import trust from "../../src-tauri/resources/trust/licence-keys.json";
import { Field, FormError, Loaded, messageOf, rawOf, textOf, useLoad, useSubmit } from "../../src/ui";
import { bringIn, chooseCopy, customers, deliver, owner, recover, settings, setUp, signIn, signOut, type Settings } from "./api";
import { ApprovePage } from "./Approve";
import { CustomerPage, CustomersPage } from "./Customers";
import { SettingsPage } from "./Settings";

const brand = { name: "Licence Manager", line: "For the developer of Business Manager", foot: "Your signing key never leaves this file" };
/** The developer of this program. It is only a suggestion: any address can be used. */
const DEVELOPER = "derickmwesiga44@gmail.com";

export function App() {
  const found = useLoad(owner, []);
  const [open, setOpen] = useState<Settings | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  useEffect(() => {
    const ended = () => { setOpen(null); setMessage("Signed out after a while without use."); void found.reload(); };
    window.addEventListener("signed-out", ended);
    return () => window.removeEventListener("signed-out", ended);
  }, [found.reload]);
  const leave = async () => { await signOut(); setMessage(null); await found.reload(); setOpen(null); };
  if (open) return <Workspace username={open.username} onSignOut={() => void leave()} />;
  return <Loaded from={{ ...found, data: found.data === null && found.loading ? null : { owner: found.data } }}>{(data) => data.owner === null ? <SetUp onDone={setOpen} /> : <SignIn username={data.owner} message={message} onDone={setOpen} />}</Loaded>;
}

function SetUp({ onDone }: { onDone: (settings: Settings) => void }) {
  const [made, setMade] = useState<{ settings: Settings; recoveryCode: string } | null>(null);
  const [copy, setCopy] = useState<string | null>(null);
  const { busy, failure, submit, errorFor } = useSubmit();
  if (made) return <AuthLayout brand={brand} title="Write this code down" subtitle="It is shown once. With it you can set a new password if you forget yours. Keep the paper away from this computer.">
    <div className="form-stack"><p className="recovery-code" aria-label="Recovery code">{made.recoveryCode.split("-").map((group, index) => <span key={index}>{group}</span>)}</p>
      <p className="inline-note warn">If you lose both your password and this code, you can never renew a customer again. Nobody can recover them for you.</p><button className="button primary" onClick={() => onDone(made.settings)}>I have written it down</button></div></AuthLayout>;
  if (copy) return <AuthLayout brand={brand} title="Open your copy" subtitle={copy}><form className="form-stack" onSubmit={(event) => { event.preventDefault(); const [name, password] = [rawOf(event, "username"), rawOf(event, "password")]; void submit(async () => onDone(await bringIn(copy, name, password))); }}>
    <Field label="Username"><input name="username" type="email" required defaultValue={DEVELOPER} autoComplete="username" /></Field><Field label="Password"><input name="password" type="password" required autoFocus autoComplete="current-password" /></Field><FormError failure={failure} /><button className="button primary" disabled={busy}>{busy ? "Opening…" : "Use this copy here"}</button></form>
    <button type="button" className="text-button" onClick={() => setCopy(null)}>← Back</button></AuthLayout>;
  return <AuthLayout brand={brand} title="Set up your licence manager" subtitle="Do this once, on your own computer. It makes the key that signs every licence.">
    <form className="form-stack" onSubmit={(event) => { event.preventDefault(); const [name, password] = [rawOf(event, "username"), rawOf(event, "password")]; void submit(async () => setMade(await setUp(name, password))); }}>
      <Field label="Username" error={errorFor("username")}><input name="username" type="email" required defaultValue={DEVELOPER} autoComplete="username" /></Field><NewPassword label="Password" /><FormError failure={failure} shown={["username"]} /><button className="button primary" disabled={busy}>{busy ? "Making your key…" : "Create"}</button></form>
    <button type="button" className="text-button" onClick={() => void submit(async () => setCopy(await chooseCopy()))}>I have a copy from another computer</button></AuthLayout>;
}

function SignIn({ username, message, onDone }: { username: string; message: string | null; onDone: (settings: Settings) => void }) {
  const [forgot, setForgot] = useState(false);
  const { busy, failure, submit, errorFor } = useSubmit();
  if (forgot) return <AuthLayout key="forgot" brand={brand} title="Forgot your password?" subtitle="Use the recovery code you wrote on paper."><form className="form-stack" onSubmit={(event) => { event.preventDefault(); const code = textOf(new FormData(event.currentTarget), "code"); const password = rawOf(event, "password"); void submit(async () => onDone(await recover(code, password))); }}>
    <Field label="Recovery code" error={errorFor("code")}><input name="code" required autoFocus autoComplete="off" spellCheck={false} /></Field><NewPassword label="New password" /><FormError failure={failure} shown={["code"]} /><button className="button primary" disabled={busy}>{busy ? "Checking…" : "Set new password"}</button></form>
    <button type="button" className="text-button" onClick={() => setForgot(false)}>← Back to sign in</button></AuthLayout>;
  return <AuthLayout key="in" brand={brand} title="Welcome back" subtitle="Sign in to approve and control licences.">
    {message && <div className="auth-notice success" role="status">{message}</div>}
    <form className="form-stack" onSubmit={(event) => { event.preventDefault(); const [name, password] = [rawOf(event, "username"), rawOf(event, "password")]; void submit(async () => onDone(await signIn(name, password))); }}>
      <Field label="Username"><input name="username" type="email" required defaultValue={username} autoComplete="username" /></Field><Field label="Password"><input name="password" type="password" required autoFocus autoComplete="current-password" /></Field><FormError failure={failure} /><button className="button primary" disabled={busy}>{busy ? "Signing in…" : "Sign in"}</button></form>
    <button type="button" className="text-button" onClick={() => setForgot(true)}>Forgot your password?</button></AuthLayout>;
}

type Page = "customers" | "approve" | "settings";
export type PageProps = { notify: (text: string) => void; warn: (text: string) => void; open: (page: Page, id?: string) => void; /** Puts what changed online, and says how it went. */ send: (done: string) => Promise<void> };
const pages: [Page, string, LucideIcon][] = [["customers", "Customers", Users], ["approve", "Approve a request", FileCheck2], ["settings", "Settings", SettingsIcon]];

/** Whether the Business Manager of this version trusts the key in `text`, the text to build in. */
function isBuiltIn(text: string) {
  const mine = (JSON.parse(text) as Partial<typeof trust>).keys ?? [];
  return mine.every((key) => trust.keys.some((known) => known.publicKey === key.publicKey));
}

function Workspace({ username, onSignOut }: { username: string; onSignOut: () => void }) {
  const [place, setPlace] = useState<{ page: Page; id: string | null; visit: number }>({ page: "customers", id: null, visit: 0 });
  const [message, setMessage] = useState<{ kind: "success" | "error"; text: string } | null>(null);
  const count = useLoad(async () => (await customers()).filter((row) => ["ending", "grace", "ended"].includes(row.state)).length, [place.visit]);
  const unknownKey = useLoad(async () => !isBuiltIn((await settings()).buildText), []);
  const open = useCallback((page: Page, id: string | null = null) => { setMessage(null); setPlace((old) => ({ page, id, visit: old.visit + 1 })); }, []);
  const notify = useCallback((text: string) => setMessage({ kind: "success", text }), []);
  const warn = useCallback((text: string) => setMessage({ kind: "error", text }), []);
  const send = useCallback(async (done: string) => {
    try {
      const { sent, problem } = await deliver();
      if (problem) warn(`${done} It is not online yet: ${problem}`); else notify(sent ? `${done} The customer's program will pick it up by itself.` : done);
    } catch (error) { warn(`${done} ${messageOf(error)}`); }
  }, [notify, warn]);
  const props: PageProps = { notify, warn, open, send };
  return <div className="app-shell">
    <aside className="sidebar"><div className="brand"><LogoMark size={46} /><div><strong>Licence Manager</strong><small>For Business Manager</small></div></div>
      <nav className="side-nav" aria-label="Main navigation">{pages.map(([id, name, Icon]) => <button key={id} className={id === place.page ? "active" : ""} aria-current={id === place.page ? "page" : undefined} onClick={() => open(id)}><Icon size={24} strokeWidth={1.9} aria-hidden="true" /><span>{name}</span>{id === "customers" && Boolean(count.data) && <b className="nav-count" title="Ending soon or ended">{count.data}</b>}</button>)}</nav>
      <div className="sidebar-business"><span className="shop-tile"><UserRoundCog size={30} strokeWidth={1.8} aria-hidden="true" /></span><div><strong>Developer</strong><small>{username}</small><button className="side-out" onClick={onSignOut}><LogOut size={14} aria-hidden="true" /> Sign out</button></div></div>
      <div className="sidebar-foot"><span className="online-dot" /> Your key stays here</div></aside>
    <section className="workspace">
      {unknownKey.data && <div className="notice-bar top error" role="alert"><span>Business Manager does not know the key of this Licence Manager, so it refuses what you approve here. Copy the “Text to build into Business Manager” in Settings, and give it to whoever builds the program.</span></div>}
      {message && <div className={`notice-bar top ${message.kind}`} role="status"><span>{message.text}</span><button onClick={() => setMessage(null)} aria-label="Dismiss">×</button></div>}
      <main className="page-content"><div key={place.visit} className="module">
        {place.page === "customers" && (place.id ? <CustomerPage {...props} id={place.id} /> : <CustomersPage {...props} />)}
        {place.page === "approve" && <ApprovePage {...props} />}
        {place.page === "settings" && <SettingsPage {...props} />}
      </div></main></section>
  </div>;
}
