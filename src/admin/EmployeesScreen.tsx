import { useState, type FormEvent } from "react";
import type { ScreenProps } from "../access";
import { createEmployee, listEmployees, listRoles, setEmployeeActive, updateEmployee, type Employee, type EmployeeInput } from "../commands";
import { listBranches } from "../operations/api";
import { listStaffAccounts, type StaffAccount } from "../system/api";
import { ConfirmDialog, Empty, Field, FormError, FormPanel, Loaded, PageIntro, Status, optionalOf, textOf, timeAgo, useLoad, useSubmit, type Ask } from "../ui";
import { SignInForm } from "./SignInForm";
import { t, word } from "../i18n";

export function EmployeesScreen({ access, notify, adding = false, search: startSearch = "" }: ScreenProps & { adding?: boolean; search?: string | undefined }) {
  // Giving someone a sign-in is for the owner, or a role trusted with it for the whole business.
  const assigns = access.canEverywhere("role.assign");
  const loaded = useLoad(async () => {
    const [employees, roles, accounts, branches] = await Promise.all([listEmployees(true), access.can("role.view") || assigns ? listRoles() : [], assigns ? listStaffAccounts() : [], assigns ? listBranches() : []]);
    return { employees, roles, accounts: new Map(accounts.map((account) => [account.employeeId, account])), branches: branches.filter((row) => row.isActive) };
  }, []);
  const [signIn, setSignIn] = useState<Employee | null>(null);
  const [editing, setEditing] = useState<Employee | "new" | null>(adding ? "new" : null);
  const [search, setSearch] = useState(startSearch);
  const [ask, setAsk] = useState<Ask | null>(null);
  const query = search.trim().toLowerCase();

  function toggle(employee: Employee) {
    const active = employee.status !== "active";
    setAsk({
      title: `${active ? t("Reactivate") : t("Deactivate")} ${employee.full_name}?`, text: active ? t("They count as active staff again, and can sign in if they had a username.") : t("They can no longer sign in. Their record and history are kept."), confirm: active ? t("Reactivate") : t("Deactivate"), reason: "optional",
      run: async (reason) => { await setEmployeeActive(employee.id, active, reason || null); await loaded.reload(); notify(active ? t("Employee reactivated.") : t("Employee deactivated.")); },
    });
  }

  return <section className="page-stack">
    <PageIntro title={t("Employees")} subtitle={t("Staff details, and who may sign in with which roles.")} action={access.can("employee.create") && <button className="button primary" onClick={() => { setSignIn(null); setEditing("new"); }}>{t("＋ Add employee")}</button>} />
    <Loaded from={loaded}>{({ employees, roles, accounts, branches }) => {
      const shown = employees.filter((row) => !query || [row.full_name, row.employee_number, row.phone ?? "", row.job_title ?? ""].some((value) => value.toLowerCase().includes(query)));
      return <>
        {editing && <EmployeeForm key={editing === "new" ? "new" : editing.id} employee={editing === "new" ? null : editing} positions={roles.filter((role) => !role.isSystem).map((role) => role.name)} onClose={() => setEditing(null)} onSaved={async (text) => { setEditing(null); await loaded.reload(); notify(text); }} />}
        {signIn && <SignInForm key={signIn.id} employee={signIn} account={accounts.get(signIn.id) ?? null} roles={roles} branches={branches} onClose={() => setSignIn(null)} onSaved={async (text) => { setSignIn(null); await loaded.reload(); notify(text); }} />}
        <div className="panel"><div className="table-toolbar"><div><h3>{t("All employees")}{" "}<span className="count">{employees.length}</span></h3><p>{t("The owner's own account is not in this list")}</p></div><div className="toolbar-actions"><input className="search-input" type="search" aria-label={t("Search employees")} value={search} onChange={(event) => setSearch(event.target.value)} placeholder={t("Search employees…")} /></div></div>
          {shown.length ? <div className="table-wrap"><table><thead><tr><th>{t("Employee")}</th><th>{t("Contact")}</th><th>{t("Position")}</th>{assigns && <th>{t("Sign-in")}</th>}<th>{t("Status")}</th><th /></tr></thead><tbody>{shown.map((row) => <tr key={row.id}><td><strong>{row.full_name}</strong><small>{row.employee_number}</small></td><td>{row.phone || "—"}<small>{row.email || t("No email")}</small></td><td>{row.job_title ? word(row.job_title) : t("Not set")}</td>{assigns && <td><SignInCell account={accounts.get(row.id)} /></td>}<td><Status value={row.status} /></td><td className="row-actions">{access.can("employee.update") && <button className="table-action" onClick={() => { setSignIn(null); setEditing(row); }}>{t("Edit")}</button>}{assigns && row.status === "active" && <button className="table-action" aria-label={t("Sign-in for {0}", row.full_name)} onClick={() => { setEditing(null); setSignIn(row); }}>{accounts.has(row.id) ? t("Sign-in") : t("Let sign in")}</button>}{access.can(row.status === "active" ? "employee.deactivate" : "employee.reactivate") && <button className="table-action" onClick={() => toggle(row)}>{row.status === "active" ? t("Deactivate") : t("Reactivate")}</button>}</td></tr>)}</tbody></table></div>
            : <Empty title={employees.length ? t("No matching employees") : t("No employees yet")} text={employees.length ? t("Try another search.") : t("Add your first team member.")} />}
        </div>
        <p className="inline-note">{t("A position is the employee's job title. What someone may do in the program comes from the roles of their sign-in.")}</p>
      </>;
    }}</Loaded>
    {ask && <ConfirmDialog ask={ask} onClose={() => setAsk(null)} />}
  </section>;
}

function SignInCell({ account }: { account: StaffAccount | undefined }) {
  if (!account) return <>{t("None")}</>;
  return <><strong>{account.login}</strong><small>{account.roles.map((role) => (role.branchName ? `${word(role.roleName)} (${role.branchName})` : word(role.roleName))).join(", ") || t("No roles")}</small><small>{!account.hasPassword ? t("No password on this computer") : account.mustChangePassword ? t("Waiting for first sign-in") : account.lastSignInAt ? t("Last in {0}", timeAgo(account.lastSignInAt).toLowerCase()) : t("Never signed in")}</small></>;
}

function EmployeeForm({ employee, positions, onClose, onSaved }: { employee: Employee | null; positions: string[]; onClose: () => void; onSaved: (text: string) => Promise<void> }) {
  const { busy, failure, submit } = useSubmit();
  const current = employee?.job_title ?? "";
  const options = [...new Set([...positions, t("Other"), ...(current ? [current] : [])])];
  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    const input: EmployeeInput = {
      employeeNumber: textOf(data, "employeeNumber"), fullName: textOf(data, "fullName"), phone: optionalOf(data, "phone"), email: optionalOf(data, "email"), jobTitle: optionalOf(data, "jobTitle"),
      homeBranchId: employee?.home_branch_id ?? null,
    };
    void submit(async () => {
      if (employee) await updateEmployee(employee.id, input, "Updated in employee directory"); else await createEmployee(input);
      await onSaved(employee ? t("Employee details updated.") : t("Employee added."));
    });
  }
  return <FormPanel title={employee ? t("Edit employee") : t("New employee")} text={employee ? t("Update this employee's details.") : t("Enter the employee's details and position.")} onClose={onClose}><form className="employee-form" onSubmit={save}>
    <Field label={t("Employee number")}><input name="employeeNumber" required maxLength={40} defaultValue={employee?.employee_number ?? ""} placeholder="EMP-001" /></Field>
    <Field label={t("Full name")}><input name="fullName" required maxLength={160} defaultValue={employee?.full_name ?? ""} /></Field>
    <Field label={t("Phone number")}><input name="phone" maxLength={40} defaultValue={employee?.phone ?? ""} placeholder="+255…" /></Field>
    <Field label={t("Email")}><input name="email" type="email" defaultValue={employee?.email ?? ""} placeholder="name@example.com" /></Field>
    <Field label={t("Position")}><select name="jobTitle" defaultValue={current}><option value="">{t("Choose position")}</option>{options.map((name) => <option key={name} value={name}>{word(name)}</option>)}</select></Field>
    <FormError failure={failure} />
    <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>{t("Cancel")}</button><button className="button primary" disabled={busy}>{busy ? t("Saving…") : employee ? t("Save changes") : t("Save employee")}</button></div>
  </form></FormPanel>;
}
