import { useState, type FormEvent } from "react";
import type { ScreenProps } from "../access";
import { createEmployee, listEmployees, listRoles, setEmployeeActive, updateEmployee, type Employee, type EmployeeInput } from "../commands";
import { ConfirmDialog, Empty, Field, FormError, FormPanel, Loaded, PageIntro, Status, optionalOf, textOf, useLoad, useSubmit, type Ask } from "../ui";

export function EmployeesScreen({ access, notify, adding = false, search: startSearch = "" }: ScreenProps & { adding?: boolean; search?: string | undefined }) {
  const loaded = useLoad(async () => { const [employees, roles] = await Promise.all([listEmployees(true), access.can("role.view") ? listRoles() : []]); return { employees, roles }; }, []);
  const [editing, setEditing] = useState<Employee | "new" | null>(adding ? "new" : null);
  const [search, setSearch] = useState(startSearch);
  const [ask, setAsk] = useState<Ask | null>(null);
  const query = search.trim().toLowerCase();

  function toggle(employee: Employee) {
    const active = employee.status !== "active";
    setAsk({
      title: `${active ? "Reactivate" : "Deactivate"} ${employee.full_name}?`, text: active ? "They count as active staff again." : "Their record and history are kept.", confirm: active ? "Reactivate" : "Deactivate", reason: "optional",
      run: async (reason) => { await setEmployeeActive(employee.id, active, reason || null); await loaded.reload(); notify(active ? "Employee reactivated." : "Employee deactivated."); },
    });
  }

  return <section className="page-stack">
    <PageIntro title="Employees" subtitle="Staff details, positions and employment status." action={access.can("employee.create") && <button className="button primary" onClick={() => setEditing("new")}>＋ Add employee</button>} />
    <Loaded from={loaded}>{({ employees, roles }) => {
      const shown = employees.filter((row) => !query || [row.full_name, row.employee_number, row.phone ?? "", row.job_title ?? ""].some((value) => value.toLowerCase().includes(query)));
      return <>
        {editing && <EmployeeForm key={editing === "new" ? "new" : editing.id} employee={editing === "new" ? null : editing} positions={roles.filter((role) => !role.isSystem).map((role) => role.name)} onClose={() => setEditing(null)} onSaved={async (text) => { setEditing(null); await loaded.reload(); notify(text); }} />}
        <div className="panel"><div className="table-toolbar"><div><h3>All employees <span className="count">{employees.length}</span></h3><p>The owner's own account is not in this list</p></div><div className="toolbar-actions"><input className="search-input" type="search" aria-label="Search employees" value={search} onChange={(event) => setSearch(event.target.value)} placeholder="Search employees…" /></div></div>
          {shown.length ? <div className="table-wrap"><table><thead><tr><th>Employee</th><th>Contact</th><th>Position</th><th>Status</th><th /></tr></thead><tbody>{shown.map((row) => <tr key={row.id}><td><strong>{row.full_name}</strong><small>{row.employee_number}</small></td><td>{row.phone || "—"}<small>{row.email || "No email"}</small></td><td>{row.job_title || "Not set"}</td><td><Status value={row.status} /></td><td className="row-actions">{access.can("employee.update") && <button className="table-action" onClick={() => setEditing(row)}>Edit</button>}{access.can(row.status === "active" ? "employee.deactivate" : "employee.reactivate") && <button className="table-action" onClick={() => toggle(row)}>{row.status === "active" ? "Deactivate" : "Reactivate"}</button>}</td></tr>)}</tbody></table></div>
            : <Empty title={employees.length ? "No matching employees" : "No employees yet"} text={employees.length ? "Try another search." : "Add your first team member."} />}
        </div>
        <p className="inline-note">A position describes the employee's job. Staff cannot sign in with their own account yet; that is a later step.</p>
      </>;
    }}</Loaded>
    {ask && <ConfirmDialog ask={ask} onClose={() => setAsk(null)} />}
  </section>;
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
      homeBranchId: employee?.home_branch_id ?? null, linkedUserId: employee?.linked_user_id ?? null,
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
