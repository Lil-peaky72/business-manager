import { useState, type FormEvent } from "react";
import type { ScreenProps } from "../access";
import { createEmployee, listEmployees, listRoles, setEmployeeActive, updateEmployee, type Employee, type EmployeeInput } from "../commands";
import { listBranches } from "../operations/api";
import { listStaffAccounts, type StaffAccount } from "../system/api";
import { ConfirmDialog, Empty, Field, FormError, FormPanel, Loaded, PageIntro, Status, optionalOf, textOf, timeAgo, useLoad, useSubmit, type Ask } from "../ui";
import { SignInForm } from "./SignInForm";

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
      title: `${active ? "Reactivate" : "Deactivate"} ${employee.full_name}?`, text: active ? "They count as active staff again, and can sign in if they had a username." : "They can no longer sign in. Their record and history are kept.", confirm: active ? "Reactivate" : "Deactivate", reason: "optional",
      run: async (reason) => { await setEmployeeActive(employee.id, active, reason || null); await loaded.reload(); notify(active ? "Employee reactivated." : "Employee deactivated."); },
    });
  }

  return <section className="page-stack">
    <PageIntro title="Employees" subtitle="Staff details, and who may sign in with which roles." action={access.can("employee.create") && <button className="button primary" onClick={() => { setSignIn(null); setEditing("new"); }}>＋ Add employee</button>} />
    <Loaded from={loaded}>{({ employees, roles, accounts, branches }) => {
      const shown = employees.filter((row) => !query || [row.full_name, row.employee_number, row.phone ?? "", row.job_title ?? ""].some((value) => value.toLowerCase().includes(query)));
      return <>
        {editing && <EmployeeForm key={editing === "new" ? "new" : editing.id} employee={editing === "new" ? null : editing} positions={roles.filter((role) => !role.isSystem).map((role) => role.name)} onClose={() => setEditing(null)} onSaved={async (text) => { setEditing(null); await loaded.reload(); notify(text); }} />}
        {signIn && <SignInForm key={signIn.id} employee={signIn} account={accounts.get(signIn.id) ?? null} roles={roles} branches={branches} onClose={() => setSignIn(null)} onSaved={async (text) => { setSignIn(null); await loaded.reload(); notify(text); }} />}
        <div className="panel"><div className="table-toolbar"><div><h3>All employees <span className="count">{employees.length}</span></h3><p>The owner's own account is not in this list</p></div><div className="toolbar-actions"><input className="search-input" type="search" aria-label="Search employees" value={search} onChange={(event) => setSearch(event.target.value)} placeholder="Search employees…" /></div></div>
          {shown.length ? <div className="table-wrap"><table><thead><tr><th>Employee</th><th>Contact</th><th>Position</th>{assigns && <th>Sign-in</th>}<th>Status</th><th /></tr></thead><tbody>{shown.map((row) => <tr key={row.id}><td><strong>{row.full_name}</strong><small>{row.employee_number}</small></td><td>{row.phone || "—"}<small>{row.email || "No email"}</small></td><td>{row.job_title || "Not set"}</td>{assigns && <td><SignInCell account={accounts.get(row.id)} /></td>}<td><Status value={row.status} /></td><td className="row-actions">{access.can("employee.update") && <button className="table-action" onClick={() => { setSignIn(null); setEditing(row); }}>Edit</button>}{assigns && row.status === "active" && <button className="table-action" aria-label={`Sign-in for ${row.full_name}`} onClick={() => { setEditing(null); setSignIn(row); }}>{accounts.has(row.id) ? "Sign-in" : "Let sign in"}</button>}{access.can(row.status === "active" ? "employee.deactivate" : "employee.reactivate") && <button className="table-action" onClick={() => toggle(row)}>{row.status === "active" ? "Deactivate" : "Reactivate"}</button>}</td></tr>)}</tbody></table></div>
            : <Empty title={employees.length ? "No matching employees" : "No employees yet"} text={employees.length ? "Try another search." : "Add your first team member."} />}
        </div>
        <p className="inline-note">A position is the employee's job title. What someone may do in the program comes from the roles of their sign-in.</p>
      </>;
    }}</Loaded>
    {ask && <ConfirmDialog ask={ask} onClose={() => setAsk(null)} />}
  </section>;
}

function SignInCell({ account }: { account: StaffAccount | undefined }) {
  if (!account) return <>None</>;
  return <><strong>{account.login}</strong><small>{account.roles.map((role) => (role.branchName ? `${role.roleName} (${role.branchName})` : role.roleName)).join(", ") || "No roles"}</small><small>{!account.hasPassword ? "No password on this computer" : account.mustChangePassword ? "Waiting for first sign-in" : account.lastSignInAt ? `Last in ${timeAgo(account.lastSignInAt).toLowerCase()}` : "Never signed in"}</small></>;
}

function EmployeeForm({ employee, positions, onClose, onSaved }: { employee: Employee | null; positions: string[]; onClose: () => void; onSaved: (text: string) => Promise<void> }) {
  const { busy, failure, submit } = useSubmit();
  const current = employee?.job_title ?? "";
  const options = [...new Set([...positions, "Other", ...(current ? [current] : [])])];
  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    const input: EmployeeInput = {
      employeeNumber: textOf(data, "employeeNumber"), fullName: textOf(data, "fullName"), phone: optionalOf(data, "phone"), email: optionalOf(data, "email"), jobTitle: optionalOf(data, "jobTitle"),
      homeBranchId: employee?.home_branch_id ?? null,
    };
    void submit(async () => {
      if (employee) await updateEmployee(employee.id, input, "Updated in employee directory"); else await createEmployee(input);
      await onSaved(employee ? "Employee details updated." : "Employee added.");
    });
  }
  return <FormPanel title={employee ? "Edit employee" : "New employee"} text={employee ? "Update this employee's details." : "Enter the employee's details and position."} onClose={onClose}><form className="employee-form" onSubmit={save}>
    <Field label="Employee number"><input name="employeeNumber" required maxLength={40} defaultValue={employee?.employee_number ?? ""} placeholder="EMP-001" /></Field>
    <Field label="Full name"><input name="fullName" required maxLength={160} defaultValue={employee?.full_name ?? ""} /></Field>
    <Field label="Phone number"><input name="phone" maxLength={40} defaultValue={employee?.phone ?? ""} placeholder="+255…" /></Field>
    <Field label="Email"><input name="email" type="email" defaultValue={employee?.email ?? ""} placeholder="name@example.com" /></Field>
    <Field label="Position"><select name="jobTitle" defaultValue={current}><option value="">Choose position</option>{options.map((name) => <option key={name} value={name}>{name}</option>)}</select></Field>
    <FormError failure={failure} />
    <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>Cancel</button><button className="button primary" disabled={busy}>{busy ? "Saving…" : employee ? "Save changes" : "Save employee"}</button></div>
  </form></FormPanel>;
}
