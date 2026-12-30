import { useState, type FormEvent } from "react";
import type { Employee, Role } from "../commands";
import type { Branch } from "../operations/api";
import { saveStaffAccount, type RoleChoice, type StaffAccount } from "../system/api";
import { Field, FormError, FormPanel, textOf, useSubmit } from "../ui";

/** Easy to read out and type: no letters that look like digits. */
function suggestPassword(): string {
  const letters = "abcdefghjkmnpqrstuvwxyz23456789";
  // 248 is the largest multiple of 31 in a byte; the rest would favour some letters.
  const picked: string[] = [];
  while (picked.length < 16) for (const byte of crypto.getRandomValues(new Uint8Array(32))) if (byte < 248 && picked.length < 16) picked.push(letters.charAt(byte % 31));
  return [0, 4, 8, 12].map((at) => picked.slice(at, at + 4).join("")).join("-");
}

/** Lets one employee sign in, with roles the business chose. */
export function SignInForm({ employee, account, roles, branches, onClose, onSaved }: { employee: Employee; account: StaffAccount | null; roles: Role[]; branches: Branch[]; onClose: () => void; onSaved: (text: string) => Promise<void> }) {
  const staffRoles = roles.filter((role) => !role.isSystem);
  const matching = staffRoles.find((role) => role.name === employee.job_title);
  const [chosen, setChosen] = useState<RoleChoice[]>(account ? account.roles.map(({ roleId, branchId }) => ({ roleId, branchId })) : matching ? [{ roleId: matching.id, branchId: null }] : []);
  const [password, setPassword] = useState("");
  const [given, setGiven] = useState<{ login: string; password: string } | null>(null);
  const { busy, failure, submit, errorFor } = useSubmit();
  const first = employee.full_name.trim().split(/\s+/)[0]!.toLowerCase().replace(/[^a-z0-9._-]/g, "");
  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const login = textOf(new FormData(event.currentTarget), "login");
    void submit(async () => {
      const saved = await saveStaffAccount({ employeeId: employee.id, login, temporaryPassword: password || null, roles: chosen });
      if (password) setGiven({ login: saved.login, password }); else await onSaved(`Sign-in changed for ${employee.full_name}.`);
    });
  }
  if (given) return <FormPanel title={`${employee.full_name} can sign in`} text="Give them these. They must choose their own password the first time, so it stays private." onClose={() => void onSaved(`${employee.full_name} can sign in.`)}><div className="form-stack">
    <p className="recovery-code small"><span>{given.login}</span><span>{given.password}</span></p><p className="inline-note">The password is shown only now. If it is lost, make a new one here.</p><div className="form-actions"><button className="button primary" onClick={() => void onSaved(`${employee.full_name} can sign in.`)}>Done</button></div></div></FormPanel>;
  const toggle = (roleId: string, on: boolean) => setChosen(on ? [...chosen, { roleId, branchId: null }] : chosen.filter((row) => row.roleId !== roleId));
  return <FormPanel title={account ? `Sign-in for ${employee.full_name}` : `Let ${employee.full_name} sign in`} text="They can do only what their roles allow. Change what a role allows under Roles & Permissions." onClose={onClose}><form className="employee-form" onSubmit={save}>
    <Field label="Username" error={errorFor("login")}><input name="login" required minLength={3} maxLength={64} autoComplete="off" defaultValue={account?.login ?? (first.length >= 3 ? first : "")} /></Field>
    <Field label={account ? "New temporary password (optional)" : "Temporary password"} error={errorFor("temporaryPassword")} hint={account ? "Fill this in only if they forgot theirs. It signs them out." : "They replace it when they first sign in."}><span className="with-button"><input value={password} required={!account} autoComplete="off" spellCheck={false} onChange={(event) => setPassword(event.target.value)} /><button type="button" className="button secondary" onClick={() => setPassword(suggestPassword())}>Suggest</button></span></Field>
    <fieldset className="detail-wide role-picks"><legend>Roles</legend>{staffRoles.length ? staffRoles.map((role) => { const picked = chosen.filter((row) => row.roleId === role.id); return <div key={role.id}><label className="check-row"><input type="checkbox" checked={picked.length > 0} onChange={(event) => toggle(role.id, event.target.checked)} /> {role.name}</label>
      {picked.length > 0 && branches.length > 1 && <select className="search-input" aria-label={`Where ${role.name} applies`} value={picked.length > 1 ? "several" : picked[0]!.branchId ?? ""} onChange={(event) => setChosen([...chosen.filter((row) => row.roleId !== role.id), { roleId: role.id, branchId: event.target.value || null }])}><option value="">All branches</option>{picked.length > 1 && <option value="several" disabled>Several branches</option>}{branches.map((branch) => <option key={branch.id} value={branch.id}>{branch.name} only</option>)}</select>}</div>; }) : <p className="empty-inline">Create a role first, under Roles & Permissions.</p>}{errorFor("roles") && <small className="field-error" role="alert">{errorFor("roles")}</small>}</fieldset>
    <FormError failure={failure} shown={["login", "temporaryPassword", "roles"]} />
    <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>Cancel</button><button className="button primary" disabled={busy || !chosen.length}>{busy ? "Saving…" : "Save sign-in"}</button></div>
  </form></FormPanel>;
}
