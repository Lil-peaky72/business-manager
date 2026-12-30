/** Small pieces every screen shares, so the workspace reads as one application. */
import { useCallback, useEffect, useRef, useState, type DependencyList, type FormEvent, type ReactNode } from "react";

export function Field({ label, error, hint, children }: { label: string; error?: string | undefined; hint?: string | undefined; children: ReactNode }) {
  // Hint and error sit outside the label so the control keeps a short accessible name.
  return <div className={error ? "field field-invalid" : "field"}><label><span>{label}</span>{children}</label>{hint && !error && <small className="field-hint">{hint}</small>}{error && <small className="field-error" role="alert">{error}</small>}</div>;
}
export function PageIntro({ title, subtitle, action }: { title: string; subtitle: string; action?: ReactNode }) {
  return <div className="page-intro"><div><h2>{title}</h2><p>{subtitle}</p></div>{action}</div>;
}
export function Status({ value }: { value: string }) {
  return <Pill tone={value === "active" ? "good" : "bad"}>{value === "active" ? "Active" : "Inactive"}</Pill>;
}
export type Tone = "good" | "bad" | "wait" | "plain";
const toneClass: Record<Tone, string> = { good: "active-status", bad: "inactive-status", wait: "waiting-status", plain: "plain-status" };
export function Pill({ tone, children }: { tone: Tone; children: ReactNode }) {
  return <span className={`status ${toneClass[tone]}`}>{children}</span>;
}
export function Empty({ title, text, action, onAction }: { title: string; text: string; action?: string; onAction?: () => void }) {
  return <div className="empty-state"><span>◇</span><strong>{title}</strong><p>{text}</p>{action && onAction && <button className="button secondary" onClick={onAction}>{action}</button>}</div>;
}

/** Errors arrive as text from administration commands and as `{code, message, field}` from operations. */
export function messageOf(error: unknown): string {
  const raw = typeof error === "string" ? error
    : error instanceof Error ? error.message
    : isFailure(error) ? error.message
    : "The operation could not be completed.";
  if (raw.includes("permission denied")) return "Your account does not have permission to perform this action.";
  if (raw.includes("invalid credentials")) return "Username or password is incorrect.";
  if (raw.includes("already registered")) return "A business is already registered on this computer.";
  return raw.replace(/^Error: /, "");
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
      if (turn === latest.current) setState({ data: null, error: messageOf(error), loading: false });
    }
  }, deps);
  useEffect(() => { void reload(); return () => { latest.current += 1; }; }, [reload]);
  return { ...state, reload };
}
export function Loaded<T>({ from, children }: { from: { data: T | null; error: string | null; reload: () => Promise<void> }; children: (data: T) => ReactNode }) {
  if (from.error !== null) return <div className="load-error" role="alert"><p>{from.error}</p><button className="button secondary" onClick={() => void from.reload()}>Try again</button></div>;
  if (from.data === null) return <p className="empty-inline" role="status">Loading…</p>;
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
    catch (error) { setFailure(isFailure(error) ? error : { code: "unknown", message: messageOf(error), field: null }); }
    finally { running.current = false; setBusy(false); }
  }, []);
  const errorFor = (field: string) => (failure?.field === field ? failure.message : undefined);
  return { busy, failure, submit, errorFor };
}
export function FormError({ failure, shown = [] }: { failure: Failure | null; shown?: string[] }) {
  return failure && !(failure.field && shown.includes(failure.field)) ? <p className="form-error" role="alert">{failure.message}</p> : null;
}

/** A panel that holds one form. */
export function FormPanel({ title, text, onClose, children }: { title: string; text: string; onClose: () => void; children: ReactNode }) {
  return <section className="panel" aria-label={title}><div className="panel-heading"><div><h3>{title}</h3><p>{text}</p></div><button type="button" className="icon-button" aria-label="Close" onClick={onClose}>×</button></div>{children}</section>;
}

export type Ask = { title: string; text: string; confirm: string; reason: "required" | "optional" | "none"; run: (reason: string) => Promise<void> };
/** Confirms an action that needs a second look, and collects the reason kept in the audit history. */
export function ConfirmDialog({ ask, onClose }: { ask: Ask; onClose: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [reason, setReason] = useState("");
  const { busy, failure, submit } = useSubmit();
  useEffect(() => {
    const element = dialog.current;
    if (element && !element.open) { if (element.showModal) element.showModal(); else element.setAttribute("open", ""); }
  }, []);
  function confirm(event: FormEvent) {
    event.preventDefault();
    void submit(async () => { await ask.run(reason.trim()); onClose(); });
  }
  return <dialog ref={dialog} className="confirm-dialog" aria-label={ask.title} onCancel={(event) => { event.preventDefault(); if (!busy) onClose(); }}>
    <form className="form-stack" onSubmit={confirm}>
      <div><h3>{ask.title}</h3><p>{ask.text}</p></div>
      {ask.reason !== "none" && <Field label={ask.reason === "required" ? "Reason" : "Note (optional)"}><input autoFocus value={reason} maxLength={240} required={ask.reason === "required"} onChange={(event) => setReason(event.target.value)} /></Field>}
      <FormError failure={failure} />
      <div className="form-actions"><button type="button" className="button secondary" disabled={busy} onClick={onClose}>Go back</button><button className="button primary" disabled={busy}>{busy ? "Working…" : ask.confirm}</button></div>
    </form>
  </dialog>;
}

export function textOf(data: FormData, name: string): string { return String(data.get(name) ?? "").trim(); }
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
  const say = (count: number, unit: string) => `${count} ${unit}${count === 1 ? "" : "s"} ago`;
  if (minutes < 1) return "Just now";
  if (minutes < 60) return say(minutes, "minute");
  if (minutes < 24 * 60) return say(Math.floor(minutes / 60), "hour");
  if (minutes < 7 * 24 * 60) return say(Math.floor(minutes / (24 * 60)), "day");
  return new Date(then).toLocaleDateString("en-GB", { day: "numeric", month: "short", year: "numeric" });
}
/** 2026-12-07 as "7 Dec 2026", without shifting the day between time zones. */
export function longDate(date: string): string {
  const [year, month, day] = date.split("-").map(Number);
  if (!year || !month || !day) return date;
  return new Date(Date.UTC(year, month - 1, day)).toLocaleDateString("en-GB", { day: "numeric", month: "short", year: "numeric", timeZone: "UTC" });
}
