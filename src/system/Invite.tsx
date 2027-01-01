import { useState, type FormEvent } from "react";
import { listBranches } from "../operations/api";
import { Field, FormError, FormPanel, Loaded, optionalOf, textOf, useLoad, useSubmit } from "../ui";
import { t, word } from "../i18n";
import { listStaffAccounts, openBranch, signInPlace, syncStatus, type Computer, type Invitation } from "./api";
import { DOWNLOAD } from "./invitation";

/** The name that the program gives this role; the owner may have renamed it. */
export const BRANCH_MANAGER = "Branch Manager";

/** A username to start from: the first name, without signs that do not belong. */
export function usernameFrom(name: string): string {
  const first = name.trim().split(/\s+/)[0]!.toLowerCase().replace(/[^a-z0-9._-]/g, "");
  return first.length >= 3 ? first : "";
}

/** The whole message, ready to send. */
export function InvitationMessage({ made, address, newDevice, notify }: { made: Invitation; address: string; newDevice: boolean; notify: (text: string) => void }) {
  const place = useLoad(signInPlace, []);
  const copy = (text: string) => void navigator.clipboard.writeText(text).then(() => notify(t("Invitation copied. Send it by WhatsApp.")), () => notify(t("It could not be copied. Try again.")));
  return <Loaded from={place}>{({ businessName }) => {
    const text = [
      t("{0}, you are invited to {1}, {2}.", made.person, businessName, made.branchName),
      ...(newDevice ? [t("1. Install Business Manager: {0}", DOWNLOAD), t("2. Open it, choose “Join my business”, and paste this whole message.")] : [t("On the phone or computer of your branch, open Business Manager. On the sign-in page choose “I have an invitation”, and paste this whole message.")]),
      t("Then choose your own password. Your username is {0}.", made.login), "", ...(newDevice ? [address] : []), made.code].join("\n");
    return <div className="form-stack"><p className="inline-note">{t("It works once, for one day.")} {t("Send it only to {0}. Whoever has it can choose the password.", made.person)}</p>
      <button type="button" className="button primary" onClick={() => copy(text)}>{t("Copy invitation")}</button>
      <textarea className="long-text message-text" aria-label={t("Invitation")} readOnly rows={9} value={text} onFocus={(event) => event.target.select()} /></div>;
  }}</Loaded>;
}

/** The owner opens a branch: its name, its manager, and the message for the manager. */
export function AddBranch({ computers, address, notify, onClose }: { computers: Computer[]; address: string; notify: (text: string) => void; onClose: () => void }) {
  const loaded = useLoad(async () => { const [branches, accounts, status] = await Promise.all([listBranches(), listStaffAccounts(), syncStatus()]); return { accounts, branches: branches.filter((row) => row.isActive && row.id !== status.branchId && !computers.some((c) => c.branchId === row.id && c.status !== "revoked")) }; }, []);
  const [made, setMade] = useState<Invitation | null>(null);
  const [branchId, setBranchId] = useState("");
  // Suggested from the names, until someone writes their own.
  const [name, setName] = useState("");
  const [person, setPerson] = useState("");
  const [prefix, setPrefix] = useState<string | null>(null);
  const [login, setLogin] = useState<string | null>(null);
  const { busy, failure, submit, errorFor } = useSubmit();
  if (made) return <FormPanel title={t("Add a branch")} text={t("{0} is ready. Now its manager sets up the phone or computer there.", made.branchName)} onClose={onClose}><InvitationMessage made={made} address={address} newDevice notify={notify} /></FormPanel>;
  return <FormPanel title={t("Add a branch")} text={t("You choose the manager. The manager adds the employees of that branch, and sees only that branch.")} onClose={onClose}><Loaded from={loaded}>{({ branches, accounts }) => {
    const existing = branches.find((row) => row.id === branchId);
    const manager = existing && accounts.find((row) => row.active && row.roles.some((role) => role.roleName === BRANCH_MANAGER && role.branchId === existing.id));
    const letters = prefix ?? (existing?.code ?? name).toUpperCase().replace(/[^A-Z0-9]/g, "").slice(0, 12);
    const save = (event: FormEvent<HTMLFormElement>) => {
      event.preventDefault();
      const data = new FormData(event.currentTarget);
      void submit(async () => setMade(await openBranch({ branchId: existing?.id ?? null, name: name.trim(), numberPrefix: letters, manager: { employeeId: manager?.employeeId ?? null, fullName: person.trim(), phone: optionalOf(data, "phone"), login: manager?.login ?? textOf(data, "login") } })));
    };
    return <form className="employee-form" onSubmit={save}>
      {branches.length > 0 && <Field label={t("Branch")} error={errorFor("branchId")}><select value={branchId} onChange={(event) => setBranchId(event.target.value)}><option value="">{t("A new branch")}</option>{branches.map((row) => <option key={row.id} value={row.id}>{row.name}</option>)}</select></Field>}
      {!existing && <Field label={t("Branch name")} error={errorFor("name") ?? errorFor("code")}><input required maxLength={160} value={name} placeholder="Arusha" onChange={(event) => setName(event.target.value)} /></Field>}
      {manager ? <Field label={word(BRANCH_MANAGER)}><input readOnly value={manager.login} /></Field> : <>
        <Field label={t("Manager's full name")} error={errorFor("fullName")}><input required maxLength={160} value={person} onChange={(event) => setPerson(event.target.value)} /></Field>
        <Field label={t("Phone number")} error={errorFor("phone")}><input name="phone" maxLength={40} placeholder="+255…" /></Field>
        <Field label={t("Username")} error={errorFor("login")}><input name="login" required minLength={3} maxLength={64} autoComplete="off" value={login ?? usernameFrom(person)} onChange={(event) => setLogin(event.target.value)} /></Field></>}
      <Field label={t("Start its document numbers with")} error={errorFor("numberPrefix")} hint={t("2 to 12 letters and digits, used by no other branch.")}><input required minLength={2} maxLength={12} value={letters} placeholder="ARUSHA" onChange={(event) => setPrefix(event.target.value.toUpperCase())} /></Field>
      <FormError failure={failure} shown={["branchId", "name", "code", "fullName", "phone", "login", "numberPrefix"]} /><div className="form-actions"><button className="button primary" disabled={busy}>{busy ? t("Making it…") : t("Make invitation")}</button></div></form>;
  }}</Loaded></FormPanel>;
}
