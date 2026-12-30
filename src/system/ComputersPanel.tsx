import { useState, type FormEvent } from "react";
import { CircleAlert, CircleCheck, CloudOff } from "lucide-react";
import type { Access } from "../access";
import { listBranches, type Branch } from "../operations/api";
import { ConfirmDialog, Facts, Field, FormError, FormPanel, Loaded, Pill, textOf, timeAgo, useLoad, useSubmit, type Ask } from "../ui";
import { catchUpAfterRestore, connectService, disconnectComputer, finishRestore, inviteComputer, listComputers, listSyncConflicts, resolveSyncConflict, syncNow, syncStatus, type Computer, type Conflict, type Invitation, type SyncStatus } from "./api";

const words: Record<SyncStatus["state"], [string, string]> = {
  local_only: ["This computer works alone", "One shop on one computer needs nothing here. Connect it when you add a second branch."],
  synced: ["Up to date with your other computers", ""], pending: ["Sending changes", ""], failed: ["Not reaching the other computers", "You can keep working. Changes are kept here and sent later."],
  conflict: ["Something needs your decision", "Two computers changed the same thing. See below."], recovering: ["Finish restoring this computer", "Do this before you sell or receive goods here."], revoked: ["This computer was disconnected", "Its records stay here, but nothing is shared any more."],
};

export function ComputersPanel({ access, notify }: { access: Access; notify: (text: string) => void }) {
  const status = useLoad(syncStatus, []);
  const { busy, failure, submit } = useSubmit();
  const owner = access.me.isOwner;
  const now = () => submit(async () => { try { const done = await syncNow(); notify(`${done.sent} sent, ${done.received} received.`); } finally { await status.reload(); } });
  return <Loaded from={status}>{(data) => {
    const good = data.state === "synced" || data.state === "pending";
    const Icon = data.state === "local_only" ? CloudOff : good ? CircleCheck : CircleAlert;
    const connected = data.state !== "local_only" && data.state !== "revoked";
    return <>
      <div className={`panel state-panel ${data.state === "local_only" ? "" : good ? "good" : "warn"}`}><Icon size={38} aria-hidden="true" /><div><h3>{words[data.state][0]}</h3><p>{words[data.state][1] || (data.lastSuccessAt ? `Last exchange ${timeAgo(data.lastSuccessAt).toLowerCase()}` : "Not exchanged yet")}</p></div>{connected && data.state !== "recovering" && <button className="button primary" disabled={busy} onClick={() => void now()}>{busy ? "Exchanging…" : "Exchange now"}</button>}</div>
      <FormError failure={failure} />
      {connected && <div className="panel"><Facts items={[["Central service", data.serverUrl], ["Waiting to be sent", String(data.waiting)], ["Refused by the service", data.setAside ? String(data.setAside) : null], ["Last exchange", data.lastSuccessAt ? timeAgo(data.lastSuccessAt) : "Not yet"], ["Last problem", data.lastError]]} /></div>}
      {data.state === "recovering" && owner && <FinishRestore onDone={async (text) => { await status.reload(); notify(text); }} />}
      {data.state === "local_only" && owner && <Connect onDone={async () => { await status.reload(); notify("Connected. Your records are now being sent to your own central service."); }} />}
      {data.conflicts > 0 && access.canEverywhere("sync.resolve") && <Conflicts onDone={async () => { await status.reload(); notify("Decision recorded."); }} />}
      {connected && data.state !== "recovering" && access.can("device.view") && <Computers owner={owner} notify={notify} />}
    </>;
  }}</Loaded>;
}

function Connect({ onDone }: { onDone: () => Promise<void> }) {
  const { busy, failure, submit, errorFor } = useSubmit();
  const save = (event: FormEvent<HTMLFormElement>) => { event.preventDefault(); const data = new FormData(event.currentTarget); void submit(async () => { await connectService(textOf(data, "serverUrl"), textOf(data, "code")); await onDone(); }); };
  return <div className="panel"><div className="panel-heading"><div><h3>Connect to your central service</h3><p>It runs on a computer or server that you own and control. Your vendor has no access to it.</p></div></div><form className="employee-form" onSubmit={save}>
    <Field label="Address" error={errorFor("serverUrl")}><input name="serverUrl" required placeholder="https://" /></Field><Field label="Set-up code" error={errorFor("code")} hint="Made on your central service. It works once."><input name="code" required autoComplete="off" spellCheck={false} /></Field>
    <FormError failure={failure} shown={["serverUrl", "code"]} /><div className="form-actions"><button className="button primary" disabled={busy}>{busy ? "Connecting…" : "Connect"}</button></div></form></div>;
}

function FinishRestore({ onDone }: { onDone: (text: string) => Promise<void> }) {
  const [caughtUp, setCaughtUp] = useState(false);
  const { busy, failure, submit, errorFor } = useSubmit();
  const catchUp = (event: FormEvent<HTMLFormElement>) => { event.preventDefault(); const code = textOf(new FormData(event.currentTarget), "code"); void submit(async () => { const done = await catchUpAfterRestore(code); setCaughtUp(true); await onDone(`${done.recovered} records brought back from the central service. New documents here start with ${done.numberPrefix}.`); }); };
  const finish = (event: FormEvent<HTMLFormElement>) => { event.preventDefault(); const note = textOf(new FormData(event.currentTarget), "note"); void submit(async () => { await finishRestore(note); await onDone("This computer is working again."); }); };
  return <><div className="panel"><div className="panel-heading"><div><h3>1. Bring back what the backup does not have</h3><p>Whoever looks after your central service makes a replacement code for this computer there.</p></div></div><form className="inline-create" onSubmit={catchUp}><Field label="Replacement code" error={errorFor("code")}><input name="code" required autoComplete="off" spellCheck={false} /></Field><button className="button primary" disabled={busy}>{busy ? "Working…" : "Bring back records"}</button></form></div>
    <div className="panel"><div className="panel-heading"><div><h3>2. Compare, then finish</h3><p>Count the cash and a few products. Record what you found, then start working.</p></div></div><form className="inline-create" onSubmit={finish}><Field label="What did you check?" error={errorFor("note")}><input name="note" required maxLength={240} /></Field><button className={caughtUp ? "button primary" : "button secondary"} disabled={busy}>Finish</button></form><FormError failure={failure} shown={["code", "note"]} /></div></>;
}

function Computers({ owner, notify }: { owner: boolean; notify: (text: string) => void }) {
  const loaded = useLoad(async () => { const [computers, branches] = await Promise.all([listComputers(), listBranches()]); return { computers, branches }; }, []);
  const [inviting, setInviting] = useState(false);
  const [ask, setAsk] = useState<Ask | null>(null);
  const cut = (row: Computer, branch: string) => setAsk({ title: `Disconnect the computer at ${branch}?`, text: "Use this for a computer that was lost, stolen or replaced. It can no longer send or receive anything.", confirm: "Disconnect", reason: "required", run: async (reason) => { await disconnectComputer(row.deviceId, reason); await loaded.reload(); notify("Computer disconnected."); } });
  return <div className="panel"><div className="panel-heading"><div><h3>Your computers</h3><p>One for each branch. Each keeps its own branch's stock and cash.</p></div>{owner && <button className="button secondary" onClick={() => setInviting(true)}>＋ Add a computer</button>}</div>
    <Loaded from={loaded}>{({ computers, branches }) => { const nameOf = (id: string) => branches.find((row) => row.id === id)?.name ?? "Unknown branch"; return <>
      {inviting && <Invite branches={branches.filter((row) => row.isActive)} onClose={() => setInviting(false)} />}
      <div className="table-wrap"><table><thead><tr><th>Branch</th><th>Document numbers start with</th><th>Last seen</th><th>State</th><th /></tr></thead><tbody>{computers.map((row) => <tr key={row.deviceId}><td><strong>{nameOf(row.branchId)}</strong><small>Since {timeAgo(row.enrolledAt).toLowerCase()}</small></td><td>{row.numberPrefix}</td><td>{row.lastSeenAt ? timeAgo(row.lastSeenAt) : "Never"}</td><td><Pill tone={row.status === "active" ? "good" : row.status === "recovering" ? "wait" : "bad"}>{row.status === "active" ? "Connected" : row.status === "recovering" ? "Restoring" : "Disconnected"}</Pill></td><td className="row-actions">{owner && row.status !== "revoked" && <button className="table-action" onClick={() => cut(row, nameOf(row.branchId))}>Disconnect</button>}</td></tr>)}</tbody></table></div></>; }}</Loaded>
    {ask && <ConfirmDialog ask={ask} onClose={() => setAsk(null)} />}</div>;
}
function Invite({ branches, onClose }: { branches: Branch[]; onClose: () => void }) {
  const [made, setMade] = useState<Invitation | null>(null);
  const { busy, failure, submit, errorFor } = useSubmit();
  const save = (event: FormEvent<HTMLFormElement>) => { event.preventDefault(); const data = new FormData(event.currentTarget); void submit(async () => setMade(await inviteComputer(textOf(data, "branchId"), textOf(data, "numberPrefix")))); };
  return <FormPanel title="Add a computer" text="Install Business Manager on the new computer, then choose “Join my business” there." onClose={onClose}>
    {made ? <div className="form-stack"><p>Code for {made.branchName}. It works once, for one day:</p><p className="recovery-code small" aria-label="Invitation code"><span>{made.code}</span></p><p className="inline-note">Give it only to the person setting up that computer. It gives access to your records.</p></div>
      : <form className="employee-form" onSubmit={save}><Field label="Branch" error={errorFor("branchId")}><select name="branchId">{branches.map((row) => <option key={row.id} value={row.id}>{row.name}</option>)}</select></Field><Field label="Start its document numbers with" error={errorFor("numberPrefix")} hint="2 to 12 letters and digits, used by no other computer."><input name="numberPrefix" required maxLength={12} placeholder="ARUSHA" /></Field><FormError failure={failure} shown={["branchId", "numberPrefix"]} /><div className="form-actions"><button className="button primary" disabled={busy}>{busy ? "Making it…" : "Make invitation code"}</button></div></form>}</FormPanel>;
}

const conflictText: Record<string, [string, string]> = {
  edited_elsewhere: ["Changed on two computers", "Choose which version to keep."], name_taken: ["Same name or number used twice", "Rename the record on this computer first, then keep it."],
  stock_negative: ["Stock went below zero", "Count this product and record the difference, then note it here."], over_credit_limit: ["A customer went over their limit", "Another branch also sold to them on credit. Note what you decided."], cannot_apply: ["A record could not be stored here", "Rename the record here that uses the same name or number. The other one is then stored by itself."],
};
const readable = (key: string) => { const text = key.replace(/([a-z])([A-Z])/g, "$1 $2").replaceAll("_", " ").toLowerCase(); return text.charAt(0).toUpperCase() + text.slice(1); };
const hidden = (key: string) => /(^|_)(id|version|hash)$|Id$|_at$/.test(key);
const record = (value: unknown) => (typeof value === "object" && value !== null && !Array.isArray(value) ? (value as Record<string, unknown>) : {});
const shown = (value: unknown) => (value === null || value === undefined || value === "" ? "—" : typeof value === "object" ? JSON.stringify(value) : String(value));

function Conflicts({ onDone }: { onDone: () => Promise<void> }) {
  const conflicts = useLoad(listSyncConflicts, []);
  const [ask, setAsk] = useState<Ask | null>(null);
  const decide = (row: Conflict, keep: "mine" | "theirs" | "noted") => setAsk({ title: keep === "noted" ? "Mark as dealt with?" : keep === "mine" ? "Keep this computer's version?" : "Keep the other version?", text: "Say in a few words what you decided. It is kept in the audit history.", confirm: "Record decision", reason: "required", run: async (note) => { await resolveSyncConflict(row.id, keep, note); await conflicts.reload(); await onDone(); } });
  return <div className="panel"><div className="panel-heading"><div><h3>Needs your decision</h3><p>Nothing was overwritten. Both versions are kept until you choose.</p></div></div><Loaded from={conflicts}>{(rows) => <ul className="conflict-list">{rows.map((row) => {
    const [title, text] = conflictText[row.kind] ?? [readable(row.kind), ""];
    const detail = record(row.detail);
    const [mine, theirs] = [record(detail.mine), record(detail.theirs)];
    const keys = [...new Set([...Object.keys(mine), ...Object.keys(theirs)])].filter((key) => !hidden(key) && (!("theirs" in detail) || !("mine" in detail) || shown(mine[key]) !== shown(theirs[key])));
    return <li key={row.id}><div className="panel-heading"><div><h3>{title}</h3><p>{text} {timeAgo(row.createdAt)}.</p></div>{row.needsChoice ? <div className="toolbar-actions"><button className="button secondary" onClick={() => decide(row, "mine")}>Keep this computer's</button>{row.kind === "edited_elsewhere" && <button className="button secondary" onClick={() => decide(row, "theirs")}>Keep the other</button>}</div> : row.kind !== "cannot_apply" && <button className="button secondary" onClick={() => decide(row, "noted")}>Mark as dealt with</button>}</div>
      {keys.length > 0 && <div className="table-wrap inset"><table><thead><tr><th>Detail</th><th>This computer</th><th>Other computer</th></tr></thead><tbody>{keys.map((key) => <tr key={key}><td>{readable(key)}</td><td>{shown(mine[key])}</td><td>{shown(theirs[key])}</td></tr>)}</tbody></table></div>}</li>;
  })}</ul>}</Loaded>{ask && <ConfirmDialog ask={ask} onClose={() => setAsk(null)} />}</div>;
}
