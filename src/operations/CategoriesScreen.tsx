import { useState, type FormEvent } from "react";
import { ConfirmDialog, Empty, Field, FormError, FormPanel, Loaded, PageIntro, Status, textOf, optionalOf, useLoad, useSubmit, type Ask } from "../ui";
import { createCategory, createUnit, listCategories, listUnits, setCategoryActive, updateCategory, updateUnit, type Category, type Unit } from "./api";
import type { ScreenProps } from "../access";
import { t } from "../i18n";

export function CategoriesScreen({ access, notify }: ScreenProps) {
  const categories = useLoad(listCategories, []);
  const units = useLoad(listUnits, []);
  const [editing, setEditing] = useState<Category | "new" | null>(null);
  const [editingUnit, setEditingUnit] = useState<Unit | "new" | null>(null);
  const [search, setSearch] = useState("");
  const [ask, setAsk] = useState<Ask | null>(null);
  const manage = access.canEverywhere("category.manage");
  const manageUnits = access.canEverywhere("product.update");
  const query = search.trim().toLowerCase();

  function toggle(category: Category) {
    const active = !category.isActive;
    setAsk({
      title: `${active ? t("Reactivate") : t("Deactivate")} ${category.name}?`,
      text: active ? t("Products can be placed in it again.") : t("It stays on existing records but cannot be chosen for products."),
      confirm: active ? t("Reactivate") : t("Deactivate"), reason: "none",
      run: async () => { await setCategoryActive(category.id, category.version, active); await categories.reload(); notify(active ? t("Category reactivated.") : t("Category deactivated.")); },
    });
  }

  return <section className="page-stack">
    <PageIntro title={t("Categories & units")} subtitle={t("Group products, and name the units they are counted, bought and sold in.")} />
    {editing && <CategoryForm key={editing === "new" ? "new" : editing.id} category={editing === "new" ? null : editing} categories={categories.data ?? []} onClose={() => setEditing(null)}
      onSaved={async (text) => { setEditing(null); await categories.reload(); notify(text); }} />}
    <div className="panel"><div className="table-toolbar"><div><h3>{t("Categories")}{" "}<span className="count">{categories.data?.length ?? 0}</span></h3><p>{t("Subcategories are indented under their parent")}</p></div>
      <div className="toolbar-actions"><input className="search-input" aria-label={t("Search categories")} placeholder={t("Search categories…")} value={search} onChange={(event) => setSearch(event.target.value)} />{manage && <button className="button primary" onClick={() => setEditing("new")}>{t("＋ Add category")}</button>}</div></div>
      <Loaded from={categories}>{(rows) => {
        const shown = rows.filter((row) => !query || row.path.toLowerCase().includes(query));
        return shown.length ? <div className="table-wrap"><table><thead><tr><th>{t("Category")}</th><th className="number">{t("Products")}</th><th>{t("Status")}</th><th /></tr></thead><tbody>{shown.map((row) => <tr key={row.id}>
          <td style={{ paddingLeft: 18 + (row.depth - 1) * 22 }}><strong>{row.depth > 1 && <span aria-hidden="true" className="tree-mark">└ </span>}{row.name}</strong>{row.depth > 1 && <small>{row.path}</small>}</td>
          <td className="number">{row.productCount}</td><td><Status value={row.isActive ? "active" : "inactive"} /></td>
          <td className="row-actions">{manage && <><button className="table-action" onClick={() => setEditing(row)}>{t("Edit")}</button><button className="table-action" onClick={() => toggle(row)}>{row.isActive ? t("Deactivate") : t("Reactivate")}</button></>}</td>
        </tr>)}</tbody></table></div> : <Empty title={rows.length ? t("No matching categories") : t("No categories yet")} text={rows.length ? t("Try another search.") : t("Categories are optional. Add one to group and filter products.")} />;
      }}</Loaded>
    </div>
    {editingUnit && <UnitForm key={editingUnit === "new" ? "new" : editingUnit.id} unit={editingUnit === "new" ? null : editingUnit} onClose={() => setEditingUnit(null)}
      onSaved={async (text) => { setEditingUnit(null); await units.reload(); notify(text); }} />}
    <div className="panel"><div className="table-toolbar"><div><h3>{t("Units")}{" "}<span className="count">{units.data?.length ?? 0}</span></h3><p>{t("Conversions are set on each product, because a carton differs between products")}</p></div>{manageUnits && <button className="button primary" onClick={() => setEditingUnit("new")}>{t("＋ Add unit")}</button>}</div>
      <Loaded from={units}>{(rows) => rows.length ? <div className="table-wrap"><table><thead><tr><th>{t("Unit")}</th><th>{t("Symbol")}</th><th /></tr></thead><tbody>{rows.map((row) => <tr key={row.id}><td><strong>{row.name}</strong></td><td>{row.symbol}</td><td className="row-actions">{manageUnits && <button className="table-action" onClick={() => setEditingUnit(row)}>{t("Edit")}</button>}</td></tr>)}</tbody></table></div>
        : <Empty title={t("No units yet")} text={t("Add at least one unit, such as Piece, before creating products.")} />}</Loaded>
    </div>
    {ask && <ConfirmDialog ask={ask} onClose={() => setAsk(null)} />}
  </section>;
}

function CategoryForm({ category, categories, onClose, onSaved }: { category: Category | null; categories: Category[]; onClose: () => void; onSaved: (text: string) => Promise<void> }) {
  const { busy, failure, submit, errorFor } = useSubmit();
  // Its own subtree cannot be its parent; Rust checks this too.
  const parents = categories.filter((row) => row.id === category?.parentId || (row.isActive && (!category || !(row.path === category.path || row.path.startsWith(`${category.path} / `)))));
  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    const input = { name: textOf(data, "name"), parentId: optionalOf(data, "parentId") };
    void submit(async () => {
      if (category) await updateCategory(category.id, category.version, input); else await createCategory(input);
      await onSaved(category ? t("Category updated.") : t("Category created."));
    });
  }
  return <FormPanel title={category ? t("Edit category") : t("New category")} text={t("Names must be unique within the same parent.")} onClose={onClose}>
    <form className="employee-form" onSubmit={save}>
      <Field label={t("Category name")} error={errorFor("name")}><input name="name" required maxLength={80} defaultValue={category?.name ?? ""} /></Field>
      <Field label={t("Parent category")} error={errorFor("parentId")}><select name="parentId" defaultValue={category?.parentId ?? ""}><option value="">{t("None (top level)")}</option>{parents.map((row) => <option key={row.id} value={row.id}>{row.path}</option>)}</select></Field>
      <FormError failure={failure} shown={["name", "parentId"]} />
      <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>{t("Cancel")}</button><button className="button primary" disabled={busy}>{busy ? t("Saving…") : t("Save category")}</button></div>
    </form>
  </FormPanel>;
}

function UnitForm({ unit, onClose, onSaved }: { unit: Unit | null; onClose: () => void; onSaved: (text: string) => Promise<void> }) {
  const { busy, failure, submit, errorFor } = useSubmit();
  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    const input = { name: textOf(data, "name"), symbol: textOf(data, "symbol") };
    void submit(async () => {
      if (unit) await updateUnit(unit.id, input); else await createUnit(input);
      await onSaved(unit ? t("Unit updated.") : t("Unit created."));
    });
  }
  return <FormPanel title={unit ? t("Edit unit") : t("New unit")} text={unit ? t("Posted stock records keep the name they were written with.") : t("For example Piece (pc), Carton (ctn) or Kilogram (kg).")} onClose={onClose}>
    <form className="employee-form" onSubmit={save}>
      <Field label={t("Unit name")} error={errorFor("name")}><input name="name" required maxLength={40} defaultValue={unit?.name ?? ""} /></Field>
      <Field label={t("Symbol")} error={errorFor("symbol")}><input name="symbol" required maxLength={12} defaultValue={unit?.symbol ?? ""} /></Field>
      <FormError failure={failure} shown={["name", "symbol"]} />
      <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>{t("Cancel")}</button><button className="button primary" disabled={busy}>{busy ? t("Saving…") : t("Save unit")}</button></div>
    </form>
  </FormPanel>;
}
