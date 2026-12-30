import { useEffect, useRef, useState, type FormEvent, type ReactNode } from "react";
import { currentSession, login, registerBusiness, type SessionInfo } from "../commands";
import { LogoMark } from "../Logo";
import { changePassword, joinService, resetOwnerPassword } from "../system/api";
import { RestoreForm } from "../system/RestoreForm";
import { Dialog, Field, FormError, textOf, useSubmit } from "../ui";

export function AuthLayout({ title, subtitle, children }: { title: string; subtitle: string; children: ReactNode }) {
  return <main className="auth-screen"><div className="auth-card"><div className="auth-brand"><LogoMark size={40} /><span>Business Manager<small>Smarter Business. Greater Control.</small></span></div><h1>{title}</h1><p className="auth-subtitle">{subtitle}</p>{children}<div className="auth-foot"><span className="online-dot" /> Private local workspace · Offline-first</div></div></main>;
}
const raw = (event: FormEvent<HTMLFormElement>, name: string) => String(new FormData(event.currentTarget).get(name) ?? "");
/** Typed twice, because a hidden mistake would lock the person out. */
function NewPassword({ label, hint }: { label: string; hint?: string }) {
  const [first, setFirst] = useState("");
  const [second, setSecond] = useState("");
  const again = useRef<HTMLInputElement>(null);
  useEffect(() => again.current?.setCustomValidity(first === second ? "" : "The two passwords are not the same."), [first, second]);
  return <><Field label={label} hint={hint}><input name="password" type="password" required minLength={12} autoComplete="new-password" placeholder="At least 12 characters" onChange={(event) => setFirst(event.target.value)} /></Field>
    <Field label="Type it again"><input ref={again} type="password" required autoComplete="new-password" onChange={(event) => setSecond(event.target.value)} /></Field></>;
}

type Way = "choose" | "create" | "join" | "restore";
/** A computer with no business yet. */
export function SetupScreen({ onReady }: { onReady: (text: string) => void }) {
  const [way, setWay] = useState<Way>("choose");
  const { busy, failure, submit } = useSubmit();
  const back = <button type="button" className="text-button" onClick={() => setWay("choose")}>← Other choices</button>;
  if (way === "create") return <AuthLayout title="Set up your business" subtitle="Create the owner account and this computer's private workspace.">
    <form className="form-stack" onSubmit={(event) => { event.preventDefault(); const input = { businessName: raw(event, "businessName"), ownerName: raw(event, "ownerName"), login: raw(event, "login"), password: raw(event, "password") }; void submit(async () => { await registerBusiness(input); onReady("Business created on this computer. Sign in with your owner account."); }); }}>
      <Field label="Business name"><input name="businessName" required maxLength={160} autoFocus placeholder="Your business name" /></Field>
      <Field label="Owner full name"><input name="ownerName" required maxLength={160} placeholder="Your full name" /></Field>
      <Field label="Owner username"><input name="login" required minLength={3} maxLength={64} autoComplete="username" placeholder="Choose a username" /></Field>
      <NewPassword label="Password" />
      <FormError failure={failure} /><button className="button primary" disabled={busy}>{busy ? "Creating…" : "Create business workspace"}</button></form>
    <p className="fine-print">Your business data is stored on this computer in an encrypted database. No internet is needed.</p>{back}</AuthLayout>;
  if (way === "join") return <AuthLayout title="Join your business" subtitle="For another branch of a business that already uses Business Manager.">
    <form className="form-stack" onSubmit={(event) => { event.preventDefault(); const data = new FormData(event.currentTarget); const password = raw(event, "password"); void submit(async () => { await joinService(textOf(data, "serverUrl"), textOf(data, "code"), password); onReady("This computer has joined. Sign in with the owner's username and the password you just chose."); }); }}>
      <Field label="Address of your central service"><input name="serverUrl" required autoFocus placeholder="https://" /></Field><Field label="Invitation code" hint="Made on the first computer, under Business Settings, Computers."><input name="code" required autoComplete="off" spellCheck={false} /></Field>
      <NewPassword label="Owner's password on this computer" hint="Passwords are never sent between computers, so choose one here." />
      <FormError failure={failure} /><button className="button primary" disabled={busy}>{busy ? "Joining, please wait…" : "Join"}</button></form>{back}</AuthLayout>;
  if (way === "restore") return <AuthLayout title="Restore a backup" subtitle="Brings your business back from a backup file, with your recovery code."><RestoreForm onDone={onReady} />{back}</AuthLayout>;
  return <AuthLayout title="Welcome" subtitle="How do you want to start on this computer?"><div className="choice-list">
    <button onClick={() => setWay("create")}><strong>Set up a new business</strong><small>For the first computer of your business</small></button>
    <button onClick={() => setWay("join")}><strong>Join my business</strong><small>For another branch, with an invitation code</small></button>
    <button onClick={() => setWay("restore")}><strong>Restore a backup</strong><small>For a new or repaired computer</small></button></div></AuthLayout>;
}

/** `locked` keeps the open screen behind it for the person who was signed in. */
export function LoginScreen({ message, locked, onLogin }: { message: string | null; locked?: SessionInfo | null; onLogin: (session: SessionInfo) => void }) {
  const [forgot, setForgot] = useState(false);
  const [done, setDone] = useState<string | null>(null);
  const { busy, failure, submit } = useSubmit();
  if (forgot) return <ForgotPassword onBack={() => setForgot(false)} onDone={() => { setForgot(false); setDone("Password changed. Sign in with the new one."); }} />;
  const notice = done ?? message;
  return <AuthLayout title={locked ? "Signed out for safety" : "Welcome back"} subtitle={locked ? `${locked.displayName}, enter your password to go on where you stopped.` : "Sign in to continue to your business workspace."}>
    {notice && <div className="auth-notice success" role="status">{notice}</div>}
    <form className="form-stack" onSubmit={(event) => { event.preventDefault(); const [name, password] = [raw(event, "login"), raw(event, "password")]; void submit(async () => onLogin(await login(name, password))); }}>
      <Field label="Username"><input name="login" required autoComplete="username" autoFocus placeholder="Your username" /></Field>
      <Field label="Password"><input name="password" type="password" required autoComplete="current-password" placeholder="Your password" /></Field>
      <FormError failure={failure} /><button className="button primary" disabled={busy}>{busy ? "Signing in…" : "Sign in"}</button></form>
    <button type="button" className="text-button" onClick={() => { setDone(null); setForgot(true); }}>Forgot your password?</button></AuthLayout>;
}

function ForgotPassword({ onBack, onDone }: { onBack: () => void; onDone: () => void }) {
  const { busy, failure, submit, errorFor } = useSubmit();
  return <AuthLayout title="Forgot your password?" subtitle="Staff: ask the owner to give you a new temporary password. Owner: use your recovery code.">
    <form className="form-stack" onSubmit={(event) => { event.preventDefault(); const [code, password] = [raw(event, "code"), raw(event, "password")]; void submit(async () => { await resetOwnerPassword(code, password); onDone(); }); }}>
      <Field label="Recovery code" error={errorFor("code")} hint="From the paper you wrote when you set up backups."><input name="code" required autoFocus autoComplete="off" spellCheck={false} /></Field>
      <NewPassword label="New owner password" /><FormError failure={failure} shown={["code"]} /><button className="button primary" disabled={busy}>{busy ? "Checking…" : "Change the owner's password"}</button></form>
    <button type="button" className="text-button" onClick={onBack}>← Back to sign in</button></AuthLayout>;
}

function PasswordForm({ currentLabel, button, onDone, children }: { currentLabel: string; button: string; onDone: (session: SessionInfo) => void; children?: ReactNode }) {
  const { busy, failure, submit } = useSubmit();
  // Here a wrong current password is not about the username.
  const shown = failure && failure.message.startsWith("Username") ? { ...failure, message: "The current password is not right." } : failure;
  return <form className="form-stack" onSubmit={(event) => { event.preventDefault(); const [current, next] = [raw(event, "current"), raw(event, "password")]; void submit(async () => { await changePassword(current, next); onDone(await currentSession()); }); }}>
    <Field label={currentLabel}><input name="current" type="password" required autoFocus autoComplete="current-password" /></Field><NewPassword label="New password" />
    <FormError failure={shown} /><div className="form-actions">{children}<button className="button primary" disabled={busy}>{busy ? "Changing…" : button}</button></div></form>;
}
/** The first sign-in with a password that someone else chose. */
export function FirstPasswordScreen({ session, onDone, onSignOut }: { session: SessionInfo; onDone: (session: SessionInfo) => void; onSignOut: () => void }) {
  return <AuthLayout title={`Welcome, ${session.displayName.split(/\s+/)[0]}`} subtitle="Choose your own password now, so that only you know it."><PasswordForm currentLabel="Temporary password" button="Save and continue" onDone={onDone} /><button type="button" className="text-button" onClick={onSignOut}>Sign out</button></AuthLayout>;
}
export function ChangePasswordDialog({ onClose, onDone }: { onClose: () => void; onDone: () => void }) {
  return <Dialog label="Change your password" onClose={onClose}><div className="form-stack"><div><h3>Change your password</h3><p>Use at least 12 characters. A few words together are easy to remember.</p></div><PasswordForm currentLabel="Current password" button="Change password" onDone={onDone}><button type="button" className="button secondary" onClick={onClose}>Go back</button></PasswordForm></div></Dialog>;
}
