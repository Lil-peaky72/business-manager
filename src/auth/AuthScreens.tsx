import { useState, type ReactNode } from "react";
import { currentSession, login, registerBusiness, type SessionInfo } from "../commands";
import { changePassword, joinService, resetOwnerPassword, supportContact } from "../system/api";
import { readInvitation } from "../system/invitation";
import { RestoreForm } from "../system/RestoreForm";
import { Dialog, Field, FormError, rawOf as raw, textOf, useLoad, useSubmit } from "../ui";
import { AuthLayout, NewPassword } from "./AuthLayout";
import { t } from "../i18n";

type Way = "choose" | "create" | "join" | "restore";
/** A computer with no business yet. */
export function SetupScreen({ onReady }: { onReady: (text: string) => void }) {
  const [way, setWay] = useState<Way>("choose");
  const [incomplete, setIncomplete] = useState(false);
  const told = useLoad(supportContact, []);
  const { busy, failure, submit } = useSubmit();
  const back = <button type="button" className="text-button" onClick={() => setWay("choose")}>{t("← Other choices")}</button>;
  if (way === "create") return <AuthLayout title={t("Set up your business")} subtitle={t("Create the owner account and this computer's private workspace.")}>
    <form className="form-stack" onSubmit={(event) => { event.preventDefault(); const input = { businessName: raw(event, "businessName"), ownerName: raw(event, "ownerName"), login: raw(event, "login"), password: raw(event, "password") }; void submit(async () => { await registerBusiness(input); onReady(t("Business created on this computer. Sign in with your owner account.")); }); }}>
      <Field label={t("Business name")}><input name="businessName" required maxLength={160} autoFocus placeholder={t("Your business name")} /></Field>
      <Field label={t("Owner full name")}><input name="ownerName" required maxLength={160} placeholder={t("Your full name")} /></Field>
      <Field label={t("Owner username")}><input name="login" required minLength={3} maxLength={64} autoComplete="username" placeholder={t("Choose a username")} /></Field>
      <NewPassword label={t("Password")} />
      <FormError failure={failure} /><button className="button primary" disabled={busy}>{busy ? t("Creating…") : t("Create business workspace")}</button></form>
    <p className="fine-print">{t("Your business data is stored on this computer in an encrypted database. No internet is needed.")}{told.data?.vendorIsTold && <>{" "}{t("When it is online, the program tells its vendor your business name, this computer's number and the version: when you start, when the trial ends and once a week. Your records are never sent.")}</>}</p>{back}</AuthLayout>;
  if (way === "join") return <AuthLayout title={t("Join your business")} subtitle={t("For another branch of a business that already uses Business Manager.")}>
    <form className="form-stack" onSubmit={(event) => { event.preventDefault(); const invitation = readInvitation(textOf(new FormData(event.currentTarget), "invitation")); const password = raw(event, "password"); setIncomplete(!invitation); if (invitation) void submit(async () => { await joinService(invitation.address, invitation.code, password); onReady(t("This computer has joined. Sign in with the owner's username and the password you just chose.")); }); }}>
      <Field label={t("Invitation")} hint={t("Made in the main shop, under Business Settings, Computers. Paste the whole text.")} error={incomplete ? t("This is not the whole invitation. Copy the whole text again.") : undefined}><textarea name="invitation" className="long-text" required autoFocus rows={3} autoComplete="off" spellCheck={false} placeholder="https://… BM1-…" /></Field>
      <NewPassword label={t("Owner's password on this computer")} hint={t("Passwords are never sent between computers, so choose one here.")} />
      <FormError failure={failure} /><button className="button primary" disabled={busy}>{busy ? t("Joining, please wait…") : t("Join")}</button></form>{back}</AuthLayout>;
  if (way === "restore") return <AuthLayout title={t("Restore a backup")} subtitle={t("Brings your business back from a backup file, with your recovery code.")}><RestoreForm onDone={onReady} />{back}</AuthLayout>;
  return <AuthLayout title={t("Welcome")} subtitle={t("How do you want to start on this computer?")}><div className="choice-list">
    <button onClick={() => setWay("create")}><strong>{t("Set up a new business")}</strong><small>{t("For the first computer of your business")}</small></button>
    <button onClick={() => setWay("join")}><strong>{t("Join my business")}</strong><small>{t("For another branch, with an invitation")}</small></button>
    <button onClick={() => setWay("restore")}><strong>{t("Restore a backup")}</strong><small>{t("For a new or repaired computer")}</small></button></div></AuthLayout>;
}

/** `locked` keeps the open screen behind it for the person who was signed in. */
export function LoginScreen({ message, locked, onLogin }: { message: string | null; locked?: SessionInfo | null; onLogin: (session: SessionInfo) => void }) {
  const [forgot, setForgot] = useState(false);
  const [done, setDone] = useState<string | null>(null);
  const { busy, failure, submit } = useSubmit();
  if (forgot) return <ForgotPassword onBack={() => setForgot(false)} onDone={() => { setForgot(false); setDone(t("Password changed. Sign in with the new one.")); }} />;
  const notice = done ?? message;
  return <AuthLayout title={locked ? t("Signed out for safety") : t("Welcome back")} subtitle={locked ? t("{0}, enter your password to go on where you stopped.", locked.displayName) : t("Sign in to continue to your business workspace.")}>
    {notice && <div className="auth-notice success" role="status">{notice}</div>}
    <form className="form-stack" onSubmit={(event) => { event.preventDefault(); const [name, password] = [raw(event, "login"), raw(event, "password")]; void submit(async () => onLogin(await login(name, password))); }}>
      <Field label={t("Username")}><input name="login" required autoComplete="username" autoFocus placeholder={t("Your username")} /></Field>
      <Field label={t("Password")}><input name="password" type="password" required autoComplete="current-password" placeholder={t("Your password")} /></Field>
      <FormError failure={failure} /><button className="button primary" disabled={busy}>{busy ? t("Signing in…") : t("Sign in")}</button></form>
    <button type="button" className="text-button" onClick={() => { setDone(null); setForgot(true); }}>{t("Forgot your password?")}</button></AuthLayout>;
}

function ForgotPassword({ onBack, onDone }: { onBack: () => void; onDone: () => void }) {
  const { busy, failure, submit, errorFor } = useSubmit();
  return <AuthLayout title={t("Forgot your password?")} subtitle={t("Staff: ask the owner to give you a new temporary password. Owner: use your recovery code.")}>
    <form className="form-stack" onSubmit={(event) => { event.preventDefault(); const [code, password] = [raw(event, "code"), raw(event, "password")]; void submit(async () => { await resetOwnerPassword(code, password); onDone(); }); }}>
      <Field label={t("Recovery code")} error={errorFor("code")} hint={t("From the paper you wrote when you set up backups.")}><input name="code" required autoFocus autoComplete="off" spellCheck={false} /></Field>
      <NewPassword label={t("New owner password")} /><FormError failure={failure} shown={["code"]} /><button className="button primary" disabled={busy}>{busy ? t("Checking…") : t("Change the owner's password")}</button></form>
    <button type="button" className="text-button" onClick={onBack}>{t("← Back to sign in")}</button></AuthLayout>;
}

function PasswordForm({ currentLabel, button, onDone, children }: { currentLabel: string; button: string; onDone: (session: SessionInfo) => void; children?: ReactNode }) {
  const { busy, failure, submit } = useSubmit();
  // Here a wrong current password is not about the username.
  const shown = failure && failure.message === t("Username or password is incorrect.") ? { ...failure, message: t("The current password is not right.") } : failure;
  return <form className="form-stack" onSubmit={(event) => { event.preventDefault(); const [current, next] = [raw(event, "current"), raw(event, "password")]; void submit(async () => { await changePassword(current, next); onDone(await currentSession()); }); }}>
    <Field label={currentLabel}><input name="current" type="password" required autoFocus autoComplete="current-password" /></Field><NewPassword label={t("New password")} />
    <FormError failure={shown} /><div className="form-actions">{children}<button className="button primary" disabled={busy}>{busy ? t("Changing…") : button}</button></div></form>;
}
/** The first sign-in with a password that someone else chose. */
export function FirstPasswordScreen({ session, onDone, onSignOut }: { session: SessionInfo; onDone: (session: SessionInfo) => void; onSignOut: () => void }) {
  return <AuthLayout title={t("Welcome, {0}", session.displayName.split(/\s+/)[0])} subtitle={t("Choose your own password now, so that only you know it.")}><PasswordForm currentLabel={t("Temporary password")} button={t("Save and continue")} onDone={onDone} /><button type="button" className="text-button" onClick={onSignOut}>{t("Sign out")}</button></AuthLayout>;
}
export function ChangePasswordDialog({ onClose, onDone }: { onClose: () => void; onDone: () => void }) {
  return <Dialog label={t("Change your password")} onClose={onClose}><div className="form-stack"><div><h3>{t("Change your password")}</h3><p>{t("Use at least 12 characters. A few words together are easy to remember.")}</p></div><PasswordForm currentLabel={t("Current password")} button={t("Change password")} onDone={onDone}><button type="button" className="button secondary" onClick={onClose}>{t("Go back")}</button></PasswordForm></div></Dialog>;
}
