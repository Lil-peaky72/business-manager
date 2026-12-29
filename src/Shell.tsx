import { useCallback, useEffect, useMemo, useState, type FormEvent, type ReactNode } from "react";
import { modules, type ModuleId } from "./navigation";
import {
  businessRegistered, businessProfile, createEmployee, createRole, currentSession,
  listAudit, listEmployees, listPermissions, listRoles, login, logout, registerBusiness,
  rolePermissions, setEmployeeActive, setRolePermissions, updateBusinessProfile,
  type AuditRecord, type BusinessProfile, type Employee, type EmployeeInput,
  type Permission, type Role, type SessionInfo,
} from "./commands";

type Gate = "loading" | "setup" | "login" | "ready";
type AdminPage = "employees" | "roles" | "audit" | "profile";
type Page = ModuleId;
const moduleIcons: Record<ModuleId, string> = { dashboard: "⌂", administration: "⚙", inventory: "▦", sales: "↗", purchasing: "▤", cash: "◉", reports: "◷" };

export function Shell({ appVersion }: { appVersion: string }) {
  const [gate, setGate] = useState<Gate>("loading");
  const [session, setSession] = useState<SessionInfo | null>(null);
  const [profile, setProfile] = useState<BusinessProfile | null>(null);
  const [page, setPage] = useState<Page>("dashboard");
  const [adminPage, setAdminPage] = useState<AdminPage>("employees");
  const activeModule = modules.find((item) => item.id === page) ?? modules[0];
  const [employees, setEmployees] = useState<Employee[]>([]);
  const [roles, setRoles] = useState<Role[]>([]);
  const [permissions, setPermissions] = useState<Permission[]>([]);
  const [audit, setAudit] = useState<AuditRecord[]>([]);
  const [selectedRole, setSelectedRole] = useState("");
  const [selectedPermissions, setSelectedPermissions] = useState<string[]>([]);
  const [loading, setLoading] = useState(false);
  const [notice, setNotice] = useState<{ kind: "success" | "error"; text: string } | null>(null);
  const [showEmployeeForm, setShowEmployeeForm] = useState(false);
  const [employeeSearch, setEmployeeSearch] = useState("");

  const bootstrap = useCallback(async () => {
    setGate("loading");
    try {
      const registered = await businessRegistered();
      if (!registered) {
        setGate("setup");
        return;
      }
      try {
        const current = await currentSession();
        setSession(current);
        setGate("ready");
      } catch {
        setGate("login");
      }
    } catch {
      setNotice({ kind: "error", text: "Could not check local business setup. Restart the desktop app and try again." });
      setGate("login");
    }
  }, []);

  useEffect(() => { void bootstrap(); }, [bootstrap]);

  const refreshCore = useCallback(async () => {
    setLoading(true);
    try {
      const [business, staff, roleRows] = await Promise.all([businessProfile(), listEmployees(true), listRoles()]);
      setProfile(business);
      setEmployees(staff);
      setRoles(roleRows);
      const firstEditableRole = roleRows.find((role) => !role.isSystem) ?? roleRows.at(0);
      if (!selectedRole && firstEditableRole) setSelectedRole(firstEditableRole.id);
    } catch (error) {
      setNotice({ kind: "error", text: messageOf(error) });
    } finally {
      setLoading(false);
    }
  }, [selectedRole]);

  useEffect(() => {
    if (gate === "ready") void refreshCore();
  }, [gate, refreshCore]);

  useEffect(() => {
    if (gate !== "ready") return;
    if (page === "administration" && adminPage === "roles") {
      Promise.all([listPermissions(), selectedRole ? rolePermissions(selectedRole) : Promise.resolve([])])
        .then(([catalog, assigned]) => { setPermissions(catalog); setSelectedPermissions(assigned); })
        .catch((error: unknown) => setNotice({ kind: "error", text: messageOf(error) }));
    }
    if (page === "administration" && adminPage === "audit") {
      listAudit(100, 0).then(setAudit)
        .catch((error: unknown) => setNotice({ kind: "error", text: messageOf(error) }));
    }
  }, [gate, page, adminPage, selectedRole]);

  const filteredEmployees = useMemo(() => {
    const q = employeeSearch.trim().toLowerCase();
    return employees.filter((employee) =>
      !q || [employee.full_name, employee.employee_number, employee.phone ?? "", employee.job_title ?? ""]
        .some((value) => value.toLowerCase().includes(q)),
    );
  }, [employees, employeeSearch]);

  async function handleSetup(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    setLoading(true);
    try {
      await registerBusiness({
        businessName: String(data.get("businessName") ?? ""),
        ownerName: String(data.get("ownerName") ?? ""),
        login: String(data.get("login") ?? ""),
        password: String(data.get("password") ?? ""),
      });
      setNotice({ kind: "success", text: "Business created on this computer. Sign in with your owner account." });
      setGate("login");
    } catch (error) {
      setNotice({ kind: "error", text: messageOf(error) });
    } finally {
      setLoading(false);
    }
  }

  async function handleLogin(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    setLoading(true);
    try {
      const current = await login(String(data.get("login") ?? ""), String(data.get("password") ?? ""));
      setSession(current);
      setGate("ready");
      setNotice({ kind: "success", text: "Signed in to your local workspace." });
    } catch (error) {
      setNotice({ kind: "error", text: messageOf(error) });
    } finally {
      setLoading(false);
    }
  }

  async function handleLogout() {
    try {
      await logout();
      setSession(null);
      setGate("login");
      setPage("dashboard");
      setNotice(null);
    } catch (error) {
      setNotice({ kind: "error", text: messageOf(error) });
    }
  }

  async function handleCreateEmployee(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const data = new FormData(event.currentTarget);
    const input: EmployeeInput = {
      employeeNumber: String(data.get("employeeNumber") ?? ""),
      fullName: String(data.get("fullName") ?? ""),
      phone: optional(data.get("phone")),
      email: optional(data.get("email")),
      jobTitle: optional(data.get("jobTitle")),
      homeBranchId: null,
      linkedUserId: null,
    };
    setLoading(true);
    try {
      await createEmployee(input);
      setShowEmployeeForm(false);
      form.reset();
      await refreshCore();
      setNotice({ kind: "success", text: "Employee saved to the encrypted local database." });
    } catch (error) {
      setNotice({ kind: "error", text: messageOf(error) });
    } finally {
      setLoading(false);
    }
  }

  async function toggleEmployee(employee: Employee) {
    const active = employee.status !== "active";
    const reason = window.prompt(active ? "Reason for reactivating this employee:" : "Reason for deactivating this employee:");
    if (reason === null) return;
    try {
      await setEmployeeActive(employee.id, active, reason.trim() || null);
      await refreshCore();
      setNotice({ kind: "success", text: active ? "Employee reactivated." : "Employee deactivated." });
    } catch (error) {
      setNotice({ kind: "error", text: messageOf(error) });
    }
  }

  async function handleCreateRole(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const data = new FormData(event.currentTarget);
    const name = String(data.get("roleName") ?? "").trim();
    if (!name) return;
    try {
      const role = await createRole(name);
      const next = await listRoles();
      setRoles(next);
      setSelectedRole(role.id);
      setNotice({ kind: "success", text: "Role created." });
      form.reset();
    } catch (error) {
      setNotice({ kind: "error", text: messageOf(error) });
    }
  }

  async function savePermissions() {
    try {
      await setRolePermissions(selectedRole, selectedPermissions, "Updated in Roles & Permissions");
      setNotice({ kind: "success", text: "Role permissions saved and recorded in audit history." });
    } catch (error) {
      setNotice({ kind: "error", text: messageOf(error) });
    }
  }

  async function handleProfile(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    try {
      const next = await updateBusinessProfile({
        name: String(data.get("name") ?? ""),
        timeZone: String(data.get("timeZone") ?? ""),
        locale: String(data.get("locale") ?? ""),
      });
      setProfile(next);
      setNotice({ kind: "success", text: "Business profile updated." });
    } catch (error) {
      setNotice({ kind: "error", text: messageOf(error) });
    }
  }

  if (gate === "loading") return <main className="gate"><div className="brand-mark">BM</div><h1>Business Manager</h1><p>Preparing your local workspace…</p></main>;
  if (gate === "setup") return <AuthLayout title="Set up your business" subtitle="Create the owner account and initialise this computer's private workspace.">
    <form className="form-stack" onSubmit={handleSetup}>
      <Field label="Business name"><input name="businessName" required maxLength={160} placeholder="e.g. Mlimani Wholesale" /></Field>
      <Field label="Owner full name"><input name="ownerName" required maxLength={160} placeholder="Your full name" /></Field>
      <Field label="Owner username"><input name="login" required minLength={3} maxLength={64} autoComplete="username" placeholder="Choose a username" /></Field>
      <Field label="Password"><input name="password" type="password" required minLength={12} autoComplete="new-password" placeholder="At least 12 characters" /></Field>
      <button className="button primary" disabled={loading}>{loading ? "Creating…" : "Create business workspace"}</button>
    </form>
    <p className="fine-print">Your business data is stored locally in an encrypted database. This step does not require internet access.</p>
    <Notice notice={notice} />
  </AuthLayout>;
  if (gate === "login") return <AuthLayout title="Welcome back" subtitle="Sign in to continue to your business workspace.">
    <form className="form-stack" onSubmit={handleLogin}>
      <Field label="Username"><input name="login" required autoComplete="username" placeholder="Owner username" /></Field>
      <Field label="Password"><input name="password" type="password" required autoComplete="current-password" placeholder="Your password" /></Field>
      <button className="button primary" disabled={loading}>{loading ? "Signing in…" : "Sign in"}</button>
    </form>
    <button className="text-button" onClick={() => setGate("setup")}>Set up a new business on this computer</button>
    <Notice notice={notice} />
  </AuthLayout>;

  return <div className="app-shell">
    <aside className="sidebar">
      <div className="brand"><div className="brand-mark">BM</div><div><strong>Business Manager</strong><small>Wholesale workspace</small></div></div>
      <div className="business-chip"><span className="online-dot" />{profile?.name ?? "Local business"}<small>{profile?.currency ?? "TZS"} · Offline-first</small></div>
      <div className="nav-caption">WORKSPACE</div>
      <nav className="side-nav" aria-label="Main navigation">
        {modules.map((item) => <button key={item.id} className={page === item.id ? "active" : ""} aria-current={page === item.id ? "page" : undefined} onClick={() => setPage(item.id)}>
          <span className="nav-icon" aria-hidden="true">{moduleIcons[item.id]}</span><span>{item.name}</span>{page === item.id && <span className="nav-active" />}
        </button>)}
      </nav>
      <div className="sidebar-bottom">
        <div className="user-avatar">{(session?.displayName ?? "O").slice(0, 1).toUpperCase()}</div>
        <div className="user-meta"><strong>{session?.displayName ?? "Owner"}</strong><small>Business owner</small></div>
        <button className="logout-button" onClick={() => void handleLogout()} aria-label="Sign out" title="Sign out">↪</button>
      </div>
      <div className="version">Version {appVersion}</div>
    </aside>
    <section className="workspace">
      <header className="topbar">
        <div><span className="eyebrow">BUSINESS WORKSPACE</span><h1>{activeModule.name}</h1></div>
        <div className="topbar-right"><span className="local-pill"><span className="online-dot" />Local database ready</span><span className="date-label">This computer</span></div>
      </header>
      {notice && <div className={`notice-bar ${notice.kind}`} role="status"><span>{notice.text}</span><button onClick={() => setNotice(null)} aria-label="Dismiss">×</button></div>}
      {page === "administration" && <div className="admin-tabs">{([["employees","Employees"],["roles","Roles & permissions"],["audit","Audit history"],["profile","Business profile"]] as [AdminPage,string][]).map(([id,label]) => <button key={id} className={adminPage === id ? "selected" : ""} onClick={() => setAdminPage(id)}>{label}</button>)}</div>}
      <main className="page-content">
        {page === "dashboard" && <section className="page-stack">
          <div className="welcome-row"><div><h2>Good to see you, {session?.displayName?.split(" ")[0] ?? "Owner"}.</h2><p>Your business workspace is ready. Your day-to-day records stay on this computer.</p></div><span className="status-tag"><span className="online-dot" />Offline mode active</span></div>
          <div className="stat-grid">
            <Stat label="Employees" value={employees.length} detail="Staff records" icon="♙" />
            <Stat label="Active staff" value={employees.filter((e) => e.status === "active").length} detail="Currently active" icon="✓" />
            <Stat label="Business roles" value={roles.length} detail="Available role profiles" icon="◇" />
            <Stat label="Currency" value={profile?.currency ?? "TZS"} detail="Business base currency" icon="◉" />
          </div>
          <div className="panel-grid">
            <div className="panel"><div className="panel-heading"><div><h3>Quick actions</h3><p>Common administration tasks</p></div></div>
              <div className="quick-actions"><button onClick={() => { setPage("administration"); setAdminPage("employees"); setShowEmployeeForm(true); }}><b>＋</b><span><strong>Add employee</strong><small>Register a staff member</small></span></button><button onClick={() => { setPage("administration"); setAdminPage("roles"); }}><b>◇</b><span><strong>Manage roles</strong><small>Review access permissions</small></span></button><button onClick={() => { setPage("administration"); setAdminPage("audit"); }}><b>◷</b><span><strong>View audit history</strong><small>Review recent changes</small></span></button></div>
            </div>
            <div className="panel"><div className="panel-heading"><div><h3>Workspace status</h3><p>Local operating environment</p></div><span className="status-tag">Ready</span></div>
              <div className="status-list"><div><span>Encrypted local database</span><strong className="good">Ready</strong></div><div><span>Internet connection</span><strong>Not required</strong></div><div><span>Signed in as</span><strong>{session?.displayName}</strong></div></div>
            </div>
          </div>
          <div className="panel"><div className="panel-heading"><div><h3>Recent employees</h3><p>Latest staff records</p></div><button className="text-button" onClick={() => { setPage("administration"); setAdminPage("employees"); }}>View directory →</button></div>
            {employees.length ? <div className="compact-list">{employees.slice(0, 5).map((e) => <div key={e.id}><div className="mini-avatar">{e.full_name.slice(0,1).toUpperCase()}</div><span><strong>{e.full_name}</strong><small>{e.job_title || "Position not set"}</small></span><Status value={e.status} /></div>)}</div> : <Empty title="No employees yet" text="Add your first staff member to start building your team." action="Add employee" onAction={() => { setPage("administration"); setAdminPage("employees"); setShowEmployeeForm(true); }} />}
          </div>
        </section>}
        {page === "administration" && adminPage === "employees" && <section className="page-stack">
          <PageIntro title="Employee directory" subtitle="Maintain staff details and employment status on this computer." action={<button className="button primary" onClick={() => setShowEmployeeForm((v) => !v)}>＋ Add employee</button>} />
          {showEmployeeForm && <div className="panel"><div className="panel-heading"><div><h3>New employee</h3><p>Enter the employee's details and position.</p></div><button className="icon-button" onClick={() => setShowEmployeeForm(false)}>×</button></div>
            <form className="employee-form" onSubmit={handleCreateEmployee}>
              <Field label="Employee number"><input name="employeeNumber" required placeholder="EMP-001" /></Field>
              <Field label="Full name"><input name="fullName" required placeholder="Employee full name" /></Field>
              <Field label="Phone number"><input name="phone" placeholder="+255…" /></Field>
              <Field label="Email"><input name="email" type="email" placeholder="name@example.com" /></Field>
              <Field label="Position"><select name="jobTitle" defaultValue=""><option value="">Choose position</option>{roles.filter((role) => !role.isSystem).map((role) => <option key={role.id} value={role.name}>{role.name}</option>)}<option value="Other">Other</option></select></Field>
              <div className="form-actions"><button type="button" className="button secondary" onClick={() => setShowEmployeeForm(false)}>Cancel</button><button className="button primary" disabled={loading}>{loading ? "Saving…" : "Save employee"}</button></div>
            </form>
          </div>}
          <div className="panel"><div className="table-toolbar"><div><h3>All employees <span className="count">{employees.length}</span></h3><p>Employee details and status</p></div><input className="search-input" value={employeeSearch} onChange={(e) => setEmployeeSearch(e.target.value)} placeholder="Search employees…" /></div>
            {filteredEmployees.length ? <div className="table-wrap"><table><thead><tr><th>Employee</th><th>Contact</th><th>Position</th><th>Status</th><th /></tr></thead><tbody>{filteredEmployees.map((employee) => <tr key={employee.id}><td><strong>{employee.full_name}</strong><small>{employee.employee_number}</small></td><td>{employee.phone || "—"}<small>{employee.email || "No email"}</small></td><td>{employee.job_title || "Not set"}</td><td><Status value={employee.status} /></td><td><button className="table-action" onClick={() => void toggleEmployee(employee)}>{employee.status === "active" ? "Deactivate" : "Reactivate"}</button></td></tr>)}</tbody></table></div> : <Empty title="No matching employees" text="Try another search or add a new employee." />}
          </div>
          <p className="inline-note">Employee positions include Seller, Cashier, Store Manager and Inventory Clerk. Account sign-in and linking permissions to individual staff are handled in a later identity extension; this screen does not pretend to create staff login accounts.</p>
        </section>}
        {page === "administration" && adminPage === "roles" && <section className="page-stack">
          <PageIntro title="Roles & permissions" subtitle="Create role profiles and manage the permissions currently supported by the local backend." />
          <div className="panel"><form className="inline-create" onSubmit={handleCreateRole}><Field label="Create a role"><input name="roleName" required maxLength={80} placeholder="e.g. Warehouse Supervisor" /></Field><button className="button primary">＋ Create role</button></form></div>
          <div className="role-layout"><div className="panel role-list"><div className="panel-heading"><div><h3>Business roles</h3><p>{roles.length} role profiles</p></div></div>{roles.map((role) => <button key={role.id} className={selectedRole === role.id ? "role-choice selected" : "role-choice"} onClick={() => setSelectedRole(role.id)}><span><strong>{role.name}</strong><small>{role.isSystem ? "Protected system role" : "Business role"}</small></span><span>{role.isSystem ? "●" : "›"}</span></button>)}</div>
            <div className="panel permission-panel"><div className="panel-heading"><div><h3>{roles.find((r) => r.id === selectedRole)?.name ?? "Select a role"}</h3><p>Choose which supported capabilities this role can use.</p></div><button className="button primary" disabled={!selectedRole || roles.find((r) => r.id === selectedRole)?.isSystem} onClick={() => void savePermissions()}>Save permissions</button></div>
              {permissions.length ? <div className="permission-list">{permissions.map((permission) => <label key={permission.code} className="permission-row"><input type="checkbox" checked={selectedPermissions.includes(permission.code)} disabled={roles.find((r) => r.id === selectedRole)?.isSystem} onChange={(event) => setSelectedPermissions((old) => event.target.checked ? [...old, permission.code] : old.filter((code) => code !== permission.code))} /><span><strong>{permission.label}</strong><small>{permission.description}</small></span>{permission.sensitive && <em>Sensitive</em>}</label>)}</div> : <p className="empty-inline">Loading permission catalogue…</p>}
              <p className="inline-note">The current backend catalogue covers employee, role and audit administration. Sales, inventory and purchasing permissions will appear when those operational modules are implemented. No placeholder permissions are saved.</p>
            </div>
          </div>
        </section>}
        {page === "administration" && adminPage === "audit" && <section className="page-stack"><PageIntro title="Audit history" subtitle="Read-only history of employee and role administration changes." />
          <div className="panel"><div className="panel-heading"><div><h3>Recent activity</h3><p>Latest 100 records · newest first</p></div><span className="status-tag">Read only</span></div>
            {audit.length ? <div className="table-wrap"><table><thead><tr><th>Time (UTC)</th><th>Actor</th><th>Action</th><th>Record</th><th>Reason</th></tr></thead><tbody>{audit.map((item) => <tr key={item.id}><td>{item.occurredAt}</td><td>{item.actorUserId.slice(0, 8)}</td><td>{item.action}</td><td>{item.entityType} {item.entityId?.slice(0, 8) ?? ""}</td><td>{item.reason || "—"}</td></tr>)}</tbody></table></div> : <Empty title="No audit events yet" text="Changes made through employee and role administration will appear here." />}
          </div>
        </section>}
        {page !== "dashboard" && page !== "administration" && <section className="page-stack"><PageIntro title={activeModule.name} subtitle={activeModule.areas} /><div className="panel"><Empty title="This workspace is being built" text="The navigation is in place. This module will be connected as its milestone is implemented." /></div></section>}
        {page === "administration" && adminPage === "profile" && <section className="page-stack"><PageIntro title="Business profile" subtitle="Manage the identity details used by this local workspace." />
          {profile && <div className="panel profile-panel"><form className="form-stack" onSubmit={handleProfile}><Field label="Business name"><input name="name" required maxLength={160} defaultValue={profile.name} /></Field><Field label="Currency"><input value={profile.currency} readOnly /></Field><Field label="Time zone"><input name="timeZone" required defaultValue={profile.timeZone} /></Field><Field label="Locale"><input name="locale" required defaultValue={profile.locale} /></Field><div className="form-actions"><button className="button primary">Save profile</button></div></form></div>}
        </section>}
      </main>
      <footer className="workspace-footer"><span>Business Manager · Local workspace</span><span>{loading ? "Working…" : "All changes saved locally"} </span></footer>
    </section>
  </div>;
}

function AuthLayout({ title, subtitle, children }: { title: string; subtitle: string; children: ReactNode }) {
  return <main className="auth-screen"><div className="auth-card"><div className="auth-brand"><div className="brand-mark">BM</div><span>BUSINESS MANAGER</span></div><h1>{title}</h1><p className="auth-subtitle">{subtitle}</p>{children}<div className="auth-foot"><span className="online-dot" /> Private local workspace · Offline-first</div></div></main>;
}
function Field({ label, children }: { label: string; children: React.ReactNode }) { return <label className="field"><span>{label}</span>{children}</label>; }
function Notice({ notice }: { notice: { kind: "success" | "error"; text: string } | null }) { return notice ? <div className={`auth-notice ${notice.kind}`}>{notice.text}</div> : null; }
function PageIntro({ title, subtitle, action }: { title: string; subtitle: string; action?: ReactNode }) { return <div className="page-intro"><div><h2>{title}</h2><p>{subtitle}</p></div>{action}</div>; }
function Stat({ label, value, detail, icon }: { label: string; value: string | number; detail: string; icon: string }) { return <div className="stat-card"><span className="stat-icon">{icon}</span><span className="stat-label">{label}</span><strong>{value}</strong><small>{detail}</small></div>; }
function Status({ value }: { value: string }) { return <span className={value === "active" ? "status active-status" : "status inactive-status"}>{value === "active" ? "Active" : "Inactive"}</span>; }
function Empty({ title, text, action, onAction }: { title: string; text: string; action?: string; onAction?: () => void }) { return <div className="empty-state"><span>◇</span><strong>{title}</strong><p>{text}</p>{action && onAction && <button className="button secondary" onClick={onAction}>{action}</button>}</div>; }
function optional(value: FormDataEntryValue | null): string | null { const text = String(value ?? "").trim(); return text || null; }
function messageOf(error: unknown): string {
  const raw = typeof error === "string" ? error : error instanceof Error ? error.message : "The operation could not be completed.";
  if (raw.includes("permission denied")) return "Your account does not have permission to perform this action.";
  if (raw.includes("invalid credentials")) return "Username or password is incorrect.";
  if (raw.includes("already registered")) return "A business is already registered on this computer.";
  return raw.replace(/^Error: /, "");
}
