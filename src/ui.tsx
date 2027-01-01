/** Small pieces every screen shares, so the workspace reads as one application. */
import { createContext, useCallback, useContext, useEffect, useId, useRef, useState, type DependencyList, type FormEvent, type ReactNode } from "react";
import { dateStyle, say, t } from "./i18n";

export function Field({ label, error, hint, children }: { label: string; error?: string | undefined; hint?: string | undefined; children: ReactNode }) {
  // Hint and error sit outside the label so the control keeps a short accessible name.
  return <div className={error ? "field field-invalid" : "field"}><label><span>{label}</span>{children}</label>{hint && !error && <small className="field-hint">{hint}</small>}{error && <small className="field-error" role="alert">{error}</small>}</div>;
}
export function PageIntro({ title, subtitle, action }: { title: string; subtitle: string; action?: ReactNode }) {
  return <div className="page-intro"><div><h2>{title}</h2><p>{subtitle}</p></div>{action}</div>;
}
export function Status({ value }: { value: string }) {
  return <Pill tone={value === "active" ? "good" : "bad"}>{value === "active" ? t("Active") : t("Inactive")}</Pill>;
}
export type Tone = "good" | "bad" | "wait" | "plain";
const toneClass: Record<Tone, string> = { good: "active-status", bad: "inactive-status", wait: "waiting-status", plain: "plain-status" };
export function Pill({ tone, children }: { tone: Tone; children: ReactNode }) {
  return <span className={`status ${toneClass[tone]}`}>{children}</span>;
}
export function Empty({ title, text, action, onAction }: { title: string; text: string; action?: string; onAction?: () => void }) {
  return <div className="empty-state"><span>◇</span><strong>{title}</strong><p>{text}</p>{action && onAction && <button className="button secondary" onClick={onAction}>{action}</button>}</div>;
}

/** Errors arrive as `{code, message, field}`; sign-in sends `{code, detail}` and administration sends text. */
export function messageOf(error: unknown): string {
  if (typeof error === "object" && error !== null && !(error instanceof Error) && !isFailure(error)) return signInMessage(error as { code?: unknown; detail?: unknown });
  const raw = typeof error === "string" ? error : (error as { message: string }).message;
  if (raw.includes("permission denied")) return t("Your account does not have permission to perform this action.");
  if (raw === "record not found") return t("That record was not found. It may have been changed elsewhere.");
  if (raw.startsWith("record conflicts")) return t("Another record already uses that number or name.");
  if (raw === "local data operation failed" || raw === "local operation failed") return t("The operation could not be completed. Nothing was changed.");
  if (raw.startsWith("invalid input: ")) return t("Check the {0}.", say(raw.slice(15)));
  const text = raw.replace(/^Error: /, "");
  return say(text.charAt(0).toUpperCase() + text.slice(1));
}
function signInMessage({ code, detail }: { code?: unknown; detail?: unknown }): string {
  switch (code) {
    case "invalid_credentials": return t("Username or password is incorrect.");
    case "locked_out": {
      const seconds = Number((detail as { retry_after_seconds?: number } | undefined)?.retry_after_seconds ?? 60);
      return t("Too many wrong attempts. Try again in {0}.", seconds < 90 ? t("{0} seconds", seconds) : t("{0} minutes", Math.ceil(seconds / 60)));
    }
    case "already_registered": return t("A business is already registered on this computer.");
    case "not_authenticated": return SIGN_IN_AGAIN;
    case "forbidden": return t("Only the owner can do this.");
    case "invalid": return invalidText[String(detail)] ?? t("Check what you entered.");
    default: return t("The operation could not be completed.");
  }
}
const invalidText: Record<string, string> = {
  password: t("Use a password of at least 12 characters."), newPassword: t("Use at least 12 characters, and not the password you have now."),
  login: t("Use 3 to 64 letters, digits, dots, hyphens or underscores for the username."), businessName: t("Enter the business name."), ownerName: t("Enter your full name."),
};
const SIGN_IN_AGAIN = t("Sign in again to continue.");
/** Tells the frame when the sign-in or the licence ended behind a screen. */
function noteEnded(error: unknown) {
  const text = messageOf(error);
  if (text === SIGN_IN_AGAIN) window.dispatchEvent(new Event("signed-out"));
  const raw = typeof error === "string" ? error : String((error as { message?: unknown } | null)?.message ?? "");
  if (raw.startsWith("The licence has ended.") || raw.startsWith("This computer must connect to the internet.")) window.dispatchEvent(new Event("licence-changed"));
}

export type Failure = { code: string; message: string; field: string | null };
export function isFailure(error: unknown): error is Failure {
  return typeof error === "object" && error !== null && typeof (error as Failure).message === "string" && typeof (error as Failure).code === "string";
}

/** Loads data for a screen and ignores answers that arrive after the question changed. */
export function useLoad<T>(load: () => Promise<T>, deps: DependencyList) {
  const [state, setState] = useState<{ data: T | null; error: string | null; loading: boolean }>({ data: null, error: null, loading: true });
  const latest = useRef(0);
  // The caller lists what the query depends on, exactly as with useEffect.
  const reload = useCallback(async () => {
    const turn = ++latest.current;
    setState((old) => ({ ...old, loading: true }));
    try {
      const data = await load();
      if (turn === latest.current) setState({ data, error: null, loading: false });
    } catch (error) {
      noteEnded(error);
      if (turn === latest.current) setState({ data: null, error: messageOf(error), loading: false });
    }
  }, deps);
  useEffect(() => { void reload(); return () => { latest.current += 1; }; }, [reload]);
  return { ...state, reload };
}
export function Loaded<T>({ from, children }: { from: { data: T | null; error: string | null; reload: () => Promise<void> }; children: (data: T) => ReactNode }) {
  if (from.error !== null) return <div className="load-error" role="alert"><p>{from.error}</p><button className="button secondary" onClick={() => void from.reload()}>{t("Try again")}</button></div>;
  if (from.data === null) return <p className="empty-inline" role="status">{t("Loading…")}</p>;
  return <>{children(from.data)}</>;
}

/** Runs a form's operation: blocks double submission and keeps the error beside the form. */
export function useSubmit() {
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<Failure | null>(null);
  const running = useRef(false);
  const submit = useCallback(async (operation: () => Promise<void>) => {
    if (running.current) return;
    running.current = true;
    setBusy(true);
    setFailure(null);
    try { await operation(); }
    catch (error) { noteEnded(error); setFailure(isFailure(error) ? error : { code: "unknown", message: messageOf(error), field: null }); }
    finally { running.current = false; setBusy(false); }
  }, []);
  const errorFor = (field: string) => (failure?.field === field ? say(failure.message) : undefined);
  return { busy, failure, submit, errorFor };
}
export function FormError({ failure, shown = [] }: { failure: Failure | null; shown?: string[] }) {
  return failure && !(failure.field && shown.includes(failure.field)) ? <p className="form-error" role="alert">{say(failure.message)}</p> : null;
}

/** A panel that holds one form. */
export function FormPanel({ title, text, onClose, children }: { title: string; text: string; onClose: () => void; children: ReactNode }) {
  // It opens above a list, which may be scrolled far down by then.
  const panel = useRef<HTMLElement>(null);
  useEffect(() => {
    const top = panel.current?.getBoundingClientRect().top ?? 0;
    if (top < 70 || top > window.innerHeight * 0.6) panel.current?.scrollIntoView?.({ block: "start" });
  }, [title, text]);
  return <section className="panel form-panel" aria-label={title} ref={panel}><div className="panel-heading"><div><h3>{title}</h3><p>{text}</p></div><button type="button" className="icon-button" aria-label={t("Close")} onClick={onClose}>×</button></div>{children}</section>;
}

/** True while the sign-in page covers what someone left open. */
export const Covered = createContext(false);
/** A window over the page. `onClose` is left out when it must be answered. */
export function Dialog({ label, onClose, className = "", children }: { label: string; onClose?: (() => void) | undefined; className?: string; children: ReactNode }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const covered = useContext(Covered);
  // An open window keeps every key and click for itself, even one that cannot be
  // seen, so nobody could sign in again. It steps aside and comes back as it was.
  useEffect(() => {
    const element = dialog.current;
    if (!element || element.open !== covered) return;
    if (covered) { if (element.close) element.close(); else element.removeAttribute("open"); }
    else if (element.showModal) element.showModal(); else element.setAttribute("open", "");
  }, [covered]);
  return <dialog ref={dialog} className={`confirm-dialog ${className}`} aria-label={label} onCancel={(event) => { event.preventDefault(); onClose?.(); }}>{children}</dialog>;
}

export type Ask = { title: string; text: string; confirm: string; reason: "required" | "optional" | "none"; run: (reason: string) => Promise<void> };
/** Confirms an action that needs a second look, and collects the reason kept in the audit history. */
export function ConfirmDialog({ ask, onClose }: { ask: Ask; onClose: () => void }) {
  const [reason, setReason] = useState("");
  const { busy, failure, submit } = useSubmit();
  function confirm(event: FormEvent) {
    event.preventDefault();
    void submit(async () => { await ask.run(reason.trim()); onClose(); });
  }
  return <Dialog label={ask.title} onClose={busy ? undefined : onClose}>
    <form className="form-stack" onSubmit={confirm}>
      <div><h3>{ask.title}</h3><p>{ask.text}</p></div>
      {ask.reason !== "none" && <Field label={ask.reason === "required" ? t("Reason") : t("Note (optional)")}><input autoFocus value={reason} maxLength={240} required={ask.reason === "required"} onChange={(event) => setReason(event.target.value)} /></Field>}
      <FormError failure={failure} />
      <div className="form-actions"><button type="button" className="button secondary" disabled={busy} onClick={onClose}>{t("Go back")}</button><button className="button primary" disabled={busy}>{busy ? t("Working…") : ask.confirm}</button></div>
    </form>
  </Dialog>;
}

/** Labelled facts about one record. Empty ones are left out. */
export function Facts({ items }: { items: [string, ReactNode][] }) {
  return <dl className="detail-list">{items.filter(([, value]) => value !== null && value !== undefined && value !== "" && value !== false).map(([name, value]) => <div key={name}><dt>{name}</dt><dd>{value}</dd></div>)}</dl>;
}
/** One choice out of a few, shown side by side. */
export function Segmented<T extends string>({ label, options, value, onChange }: { label: string; options: [T, string][]; value: T; onChange: (value: T) => void }) {
  return <div className="segmented" role="radiogroup" aria-label={label}>{options.map(([id, text]) => <button key={id} type="button" role="radio" aria-checked={value === id} className={value === id ? "selected" : ""} onClick={() => onChange(id)}>{text}</button>)}</div>;
}
export function BackLink({ onClick, children }: { onClick: () => void; children: ReactNode }) {
  return <button type="button" className="text-button back-link" onClick={onClick}>← {children}</button>;
}
/** Moves through a long list a page at a time. */
export function Pager({ offset, size, hasMore, onMove }: { offset: number; size: number; hasMore: boolean; onMove: (offset: number) => void }) {
  if (!offset && !hasMore) return null;
  return <div className="pager"><button className="button secondary" disabled={!offset} onClick={() => onMove(Math.max(0, offset - size))}>{t("← Newer")}</button><span>{t("Page {0}", offset / size + 1)}</span><button className="button secondary" disabled={!hasMore} onClick={() => onMove(offset + size)}>{t("Older →")}</button></div>;
}

/** Finds a record by typing part of its name; for lists too long for a menu. */
export function RecordPicker<T extends { id: string }>({ label, value, onChange, search, labelOf, placeholder, hint }: { label: string; value: T | null; onChange: (record: T | null) => void; search: (term: string) => Promise<T[]>; labelOf: (record: T) => string; placeholder: string; hint: string }) {
  const list = useId();
  const [text, setText] = useState(value ? labelOf(value) : "");
  const term = text.split(" · ")[0]?.trim() ?? "";
  const found = useLoad(() => search(term), [term]);
  const options = found.data ?? [];
  const match = options.find((record) => labelOf(record).toLowerCase() === text.trim().toLowerCase()) ?? null;
  // The answer can arrive after the last keystroke, so the choice follows the match, not the typing.
  useEffect(() => { if (text.trim() && match && match.id !== value?.id) onChange(match); }, [text, match?.id]);
  return <><input aria-label={label} list={list} value={text} placeholder={placeholder} autoComplete="off" onChange={(event) => { setText(event.target.value); if (value) onChange(null); }} />
    <datalist id={list}>{options.map((record) => <option key={record.id} value={labelOf(record)} />)}</datalist>
    {text.trim() && !value && !match && found.data && !found.loading && <small className="field-hint">{hint}</small>}</>;
}

export function textOf(data: FormData, name: string): string { return String(data.get(name) ?? "").trim(); }
/** Exactly as typed, for passwords. */
export function rawOf(event: FormEvent<HTMLFormElement>, name: string): string { return String(new FormData(event.currentTarget).get(name) ?? ""); }
export function optionalOf(data: FormData, name: string): string | null { return textOf(data, name) || null; }

export type Tab = { id: string; label: string };
export function ModuleTabs({ label, tabs, current, onSelect }: { label: string; tabs: Tab[]; current: string; onSelect: (id: string) => void }) {
  return <div className="module-tabs" role="tablist" aria-label={label}>{tabs.map((tab) => <button key={tab.id} role="tab" aria-selected={tab.id === current} className={tab.id === current ? "selected" : ""} onClick={() => onSelect(tab.id)}>{tab.label}</button>)}</div>;
}

/** "2 hours ago"; a plain date once it is older than a week. */
export function timeAgo(utc: string, now = Date.now()): string {
  const then = Date.parse(utc);
  if (Number.isNaN(then)) return utc;
  const minutes = Math.floor(Math.max(0, now - then) / 60000);
  if (minutes < 1) return t("Just now");
  if (minutes < 60) return minutes === 1 ? t("1 minute ago") : t("{0} minutes ago", minutes);
  const [hours, days] = [Math.floor(minutes / 60), Math.floor(minutes / (24 * 60))];
  if (hours < 24) return hours === 1 ? t("1 hour ago") : t("{0} hours ago", hours);
  if (days < 7) return days === 1 ? t("1 day ago") : t("{0} days ago", days);
  return new Date(then).toLocaleDateString(dateStyle, { day: "numeric", month: "short", year: "numeric" });
}
/** 2026-12-07 as "7 Dec 2026", without shifting the day between time zones. */
export function longDate(date: string): string {
  const [year, month, day] = date.split("-").map(Number);
  if (!year || !month || !day) return date;
  return new Date(Date.UTC(year, month - 1, day)).toLocaleDateString(dateStyle, { day: "numeric", month: "short", year: "numeric", timeZone: "UTC" });
}
