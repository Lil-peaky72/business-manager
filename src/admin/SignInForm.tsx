import { useState, type FormEvent } from "react";
import type { Employee, Role } from "../commands";
import type { Branch } from "../operations/api";
import { invitePerson, saveStaffAccount, type Invitation, type RoleChoice, type StaffAccount } from "../system/api";
import { BRANCH_MANAGER, InvitationMessage, usernameFrom } from "../system/Invite";
import { Field, FormError, FormPanel, textOf, useSubmit } from "../ui";
import { t, word } from "../i18n";

/** Easy to read out and type: no letters that look like digits. */
function suggestPassword(): string {
  const letters = "abcdefghjkmnpqrstuvwxyz23456789";
  // 248 is the largest multiple of 31 in a byte; the rest would favour some letters.
  const picked: string[] = [];
  while (picked.length < 16) for (const byte of crypto.getRandomValues(new Uint8Array(32))) if (byte < 248 && picked.length < 16) picked.push(letters.charAt(byte % 31));
  return [0, 4, 8, 12].map((at) => picked.slice(at, at + 4).join("")).join("-");
}

/** Lets one employee sign in, with roles the business chose. Someone who works
 *  `elsewhere`, on the computer of another branch, gets an invitation and no password. */
export function SignInForm({ employee, account, roles, branches, owner, elsewhere, notify, onClose, onSaved }: { employee: Employee; account: StaffAccount | null; roles: Role[]; branches: Branch[]; owner: boolean; elsewhere: boolean; notify: (text: string) => void; onClose: () => void; onSaved: (text: string) => Promise<void> }) {
  // Only the owner chooses who manages a branch.
  const staffRoles = roles.filter((role) => !role.isSystem && (owner || role.name !== BRANCH_MANAGER));
  const home = elsewhere ? employee.home_branch_id : null;
  const matching = staffRoles.find((role) => role.name === employee.job_title);
  const [chosen, setChosen] = useState<RoleChoice[]>(account ? account.roles.map(({ roleId, branchId }) => ({ roleId, branchId })) : matching ? [{ roleId: matching.id, branchId: home }] : []);
  const [password, setPassword] = useState("");
  const [given, setGiven] = useState<{ login: string; password: string } | null>(null);
  const [invites, setInvites] = useState(elsewhere && !account);
  const [made, setMade] = useState<Invitation | null>(null);
  const { busy, failure, submit, errorFor } = useSubmit();
  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const login = textOf(new FormData(event.currentTarget), "login");
    void submit(async () => {
      const saved = await saveStaffAccount({ employeeId: employee.id, login, temporaryPassword: password || null, roles: chosen });
      if (invites && home) setMade(await invitePerson(saved.userId, home));
      else if (password) setGiven({ login: saved.login, password }); else await onSaved(t("Sign-in changed for {0}.", employee.full_name));
    });
  }
  if (given) return <FormPanel title={t("{0} can sign in", employee.full_name)} text={t("Give them these. They must choose their own password the first time, so it stays private.")} onClose={() => void onSaved(t("{0} can sign in.", employee.full_name))}><div className="form-stack">
    <p className="recovery-code small"><span>{given.login}</span><span>{given.password}</span></p><p className="inline-note">{t("The password is shown only now. If it is lost, make a new one here.")}</p><div className="form-actions"><button className="button primary" onClick={() => void onSaved(t("{0} can sign in.", employee.full_name))}>{t("Done")}</button></div></div></FormPanel>;
  if (made) return <FormPanel title={t("{0} can sign in", employee.full_name)} text={t("They choose their own password at {0}.", made.branchName)} onClose={() => void onSaved(t("{0} can sign in.", employee.full_name))}><InvitationMessage made={made} address="" newDevice={false} notify={notify} /></FormPanel>;
  const toggle = (roleId: string, on: boolean) => setChosen(on ? [...chosen, { roleId, branchId: home }] : chosen.filter((row) => row.roleId !== roleId));
  return <FormPanel title={account ? t("Sign-in for {0}", employee.full_name) : t("Let {0} sign in", employee.full_name)} text={t("They can do only what their roles allow. Change what a role allows under Roles & Permissions.")} onClose={onClose}><form className="employee-form" onSubmit={save}>
    <Field label={t("Username")} error={errorFor("login")}><input name="login" required minLength={3} maxLength={64} autoComplete="off" defaultValue={account?.login ?? usernameFrom(employee.full_name)} /></Field>
    {elsewhere ? <div className="detail-wide"><label className="check-row"><input type="checkbox" checked={invites} onChange={(event) => setInvites(event.target.checked)} /> {t("Make an invitation, with which they choose a password there")}</label><p className="inline-note">{t("They sign in on the phone or computer of their own branch. Make one also when they forgot their password.")}</p></div>
      : <Field label={account ? t("New temporary password (optional)") : t("Temporary password")} error={errorFor("temporaryPassword")} hint={account ? t("Fill this in only if they forgot theirs. It signs them out.") : t("They replace it when they first sign in.")}><span className="with-button"><input value={password} required={!account} autoComplete="off" spellCheck={false} onChange={(event) => setPassword(event.target.value)} /><button type="button" className="button secondary" onClick={() => setPassword(suggestPassword())}>{t("Suggest")}</button></span></Field>}
    <fieldset className="detail-wide role-picks"><legend>{t("Roles")}</legend>{staffRoles.length ? staffRoles.map((role) => { const picked = chosen.filter((row) => row.roleId === role.id); return <div key={role.id}><label className="check-row"><input type="checkbox" checked={picked.length > 0} onChange={(event) => toggle(role.id, event.target.checked)} /> {word(role.name)}</label>
      {picked.length > 0 && branches.length > 1 && <select className="search-input" aria-label={t("Where {0} applies", role.name)} value={picked.length > 1 ? "several" : picked[0]!.branchId ?? ""} onChange={(event) => setChosen([...chosen.filter((row) => row.roleId !== role.id), { roleId: role.id, branchId: event.target.value || null }])}><option value="">{t("All branches")}</option>{picked.length > 1 && <option value="several" disabled>{t("Several branches")}</option>}{branches.map((branch) => <option key={branch.id} value={branch.id}>{t("{0} only", branch.name)}</option>)}</select>}</div>; }) : <p className="empty-inline">{t("Create a role first, under Roles & Permissions.")}</p>}{errorFor("roles") && <small className="field-error" role="alert">{errorFor("roles")}</small>}</fieldset>
    <FormError failure={failure} shown={["login", "temporaryPassword", "roles"]} />
    <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>{t("Cancel")}</button><button className="button primary" disabled={busy || !chosen.length}>{busy ? t("Saving…") : t("Save sign-in")}</button></div>
  </form></FormPanel>;
}
