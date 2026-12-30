import { useEffect, useState, type FormEvent } from "react";
import type { ScreenProps } from "../access";
import { createRole, listPermissions, listRoles, rolePermissions, setRolePermissions, type Permission, type Role } from "../commands";
import { Field, FormError, Loaded, PageIntro, textOf, useLoad, useSubmit } from "../ui";
import { t, word } from "../i18n";

const groups = [t("Products & categories"), t("Prices"), t("Branches & locations"), t("Stock"), t("Sales & customers"), t("Payments & returns"), t("Suppliers & purchasing"), t("Cash & expenses"), t("Reports"), t("Administration")] as const;
function groupOf(code: string): (typeof groups)[number] {
  const area = code.split(".")[0] ?? "";
  if (area === "product" || area === "category") return t("Products & categories");
  if (area === "price") return t("Prices");
  if (area === "warehouse" || area === "branch") return t("Branches & locations");
  if (area === "stock") return t("Stock");
  if (area === "sale" || area === "customer") return t("Sales & customers");
  if (["supplier", "purchase", "goods_receipt", "supplier_invoice", "supplier_payment", "supplier_return", "cost"].includes(area)) return t("Suppliers & purchasing");
  if (area === "cash" || area === "expense") return t("Cash & expenses");
  if (area === "report") return t("Reports");
  return area === "payment" || area === "return" || area === "refund" ? t("Payments & returns") : t("Administration");
}

export function RolesScreen({ notify, creating = false }: ScreenProps & { creating?: boolean }) {
  const loaded = useLoad(async () => { const [roles, permissions] = await Promise.all([listRoles(), listPermissions()]); return { roles, permissions }; }, []);
  const [chosen, setChosen] = useState<string | null>(null);
  const { busy, failure, submit } = useSubmit();
  function create(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const name = textOf(new FormData(form), "roleName");
    void submit(async () => { const role = await createRole(name); await loaded.reload(); setChosen(role.id); form.reset(); notify(t("{0} created. Choose its permissions below.", role.name)); });
  }
  return <section className="page-stack">
    <PageIntro title={t("Roles & Permissions")} subtitle={t("What each kind of staff member may do. The owner always has every permission.")} />
    <div className="panel"><form className="inline-create" onSubmit={create}><Field label={t("Create a role")}><input name="roleName" required maxLength={80} autoFocus={creating} placeholder={t("e.g. Warehouse Supervisor")} /></Field><button className="button primary" disabled={busy}>{t("＋ Create role")}</button></form><FormError failure={failure} /></div>
    <Loaded from={loaded}>{({ roles, permissions }) => {
      const role = roles.find((row) => row.id === chosen) ?? roles.find((row) => !row.isSystem) ?? roles[0];
      return <div className="role-layout"><div className="panel role-list"><div className="panel-heading"><div><h3>{t("Business roles")}</h3><p>{t("{0} roles", roles.length)}</p></div></div>{roles.map((row) => <button key={row.id} aria-pressed={row === role} className={row === role ? "role-choice selected" : "role-choice"} onClick={() => setChosen(row.id)}><span><strong>{word(row.name)}</strong><small>{row.isSystem ? t("Protected, has every permission") : t("Staff role")}</small></span></button>)}</div>
        {role && <RolePermissions key={role.id} role={role} permissions={permissions} notify={notify} />}</div>;
    }}</Loaded>
  </section>;
}

function RolePermissions({ role, permissions, notify }: { role: Role; permissions: Permission[]; notify: (text: string) => void }) {
  const assigned = useLoad(() => rolePermissions(role.id), [role.id]);
  const [selected, setSelected] = useState<string[]>([]);
  const { busy, failure, submit } = useSubmit();
  useEffect(() => { if (assigned.data) setSelected(assigned.data); }, [assigned.data]);
  const save = () => submit(async () => { await setRolePermissions(role.id, selected, "Updated in Roles & Permissions"); notify(t("Permissions saved for {0}.", word(role.name))); });
  return <div className="panel permission-panel"><div className="panel-heading"><div><h3>{word(role.name)}</h3><p>{role.isSystem ? t("The owner role cannot be changed.") : t("Tick what this role may do, then save.")}</p></div>{!role.isSystem && <button className="button primary" disabled={busy || !assigned.data} onClick={() => void save()}>{busy ? t("Saving…") : t("Save permissions")}</button>}</div>
    <FormError failure={failure} />
    <Loaded from={assigned}>{() => <>{groups.map((group) => {
      const rows = permissions.filter((permission) => groupOf(permission.code) === group);
      return rows.length > 0 && <section key={group} className="permission-group"><h4>{group}</h4><div className="permission-list">{rows.map((permission) => <label key={permission.code} className="permission-row"><input type="checkbox" checked={role.isSystem || selected.includes(permission.code)} disabled={role.isSystem} onChange={(event) => setSelected((old) => (event.target.checked ? [...old, permission.code] : old.filter((code) => code !== permission.code)))} /><span><strong>{word(permission.label)}</strong><small>{word(permission.description)}</small></span>{permission.sensitive && <em>{t("Sensitive")}</em>}</label>)}</div></section>;
    })}</>}</Loaded>
    <p className="inline-note">{t("Changes take effect at once for everyone with this role. Give someone a role under Employees, Sign-in.")}</p>
  </div>;
}
