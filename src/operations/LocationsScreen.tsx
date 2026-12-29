import { useState, type FormEvent } from "react";
import { ConfirmDialog, Empty, Field, FormError, FormPanel, Loaded, PageIntro, Status, textOf, optionalOf, useLoad, useSubmit, type Ask } from "../ui";
import { createBranch, createLocation, listBalances, listBranches, listLocations, setLocationActive, updateLocation, type Branch, type Location } from "./api";
import type { ScreenProps } from "./InventoryModule";

const kinds = { warehouse: "Warehouse", shopfloor: "Shop floor" } as const;

export function LocationsScreen({ access, notify }: ScreenProps) {
  const places = useLoad(async () => { const [branches, locations] = await Promise.all([listBranches(), listLocations()]); return { branches, locations }; }, []);
  const [editing, setEditing] = useState<Location | "new" | null>(null);
  const [addingBranch, setAddingBranch] = useState(false);
  const [openId, setOpenId] = useState<string | null>(null);
  const [ask, setAsk] = useState<Ask | null>(null);
  const manage = access.can("warehouse.manage");
  const done = async (text: string) => { setEditing(null); setAddingBranch(false); await places.reload(); notify(text); };

  function toggle(location: Location) {
    const active = !location.isActive;
    setAsk({
      title: `${active ? "Activate" : "Deactivate"} ${location.name}?`,
      text: active ? "Stock can be recorded here again." : "Only possible when it holds no stock and has no pending requests or transfers.",
      confirm: active ? "Activate" : "Deactivate", reason: "none",
      run: async () => { await setLocationActive(location.id, location.version, active); await done(active ? "Location activated." : "Location deactivated."); },
    });
  }

  return <section className="page-stack">
    <PageIntro title="Warehouses & locations" subtitle="Where stock is kept. Every location belongs to one branch." action={<div className="toolbar-actions">
      {access.canEverywhere("branch.create") && <button className="button secondary" onClick={() => setAddingBranch(true)}>＋ Add branch</button>}
      {manage && <button className="button primary" onClick={() => setEditing("new")}>＋ Add location</button>}</div>} />
    {addingBranch && <BranchForm onClose={() => setAddingBranch(false)} onSaved={() => done("Branch created.")} />}
    <Loaded from={places}>{({ branches, locations }) => {
      const open = locations.find((row) => row.id === openId);
      return <>
        {editing && <LocationForm key={editing === "new" ? "new" : editing.id} location={editing === "new" ? null : editing} branches={branches} onClose={() => setEditing(null)} onSaved={done} />}
        <div className="panel"><div className="panel-heading"><div><h3>All locations <span className="count">{locations.length}</span></h3><p>{branches.length} {branches.length === 1 ? "branch" : "branches"}: {branches.map((branch) => branch.name).join(", ")}</p></div></div>
          {locations.length ? <div className="table-wrap"><table><thead><tr><th>Location</th><th>Type</th><th>Branch</th><th className="number">Products in stock</th><th>Status</th><th /></tr></thead><tbody>{locations.map((row) => <tr key={row.id}>
            <td><strong>{row.name}</strong><small>{row.address || "No address"}</small></td><td>{kinds[row.kind]}</td><td>{row.branchName}</td><td className="number">{row.stockedProducts}</td><td><Status value={row.isActive ? "active" : "inactive"} /></td>
            <td className="row-actions"><button className="table-action" aria-expanded={openId === row.id} onClick={() => setOpenId(openId === row.id ? null : row.id)}>{openId === row.id ? "Close" : "Details"}</button>{manage && <><button className="table-action" onClick={() => setEditing(row)}>Edit</button><button className="table-action" onClick={() => toggle(row)}>{row.isActive ? "Deactivate" : "Activate"}</button></>}</td>
          </tr>)}</tbody></table></div> : <Empty title="No locations yet" text="Add your main warehouse or shop floor to start recording stock." />}
        </div>
        {open && <LocationDetails key={open.id} location={open} showStock={access.can("stock.view")} />}
      </>;
    }}</Loaded>
    {ask && <ConfirmDialog ask={ask} onClose={() => setAsk(null)} />}
  </section>;
}

function LocationDetails({ location, showStock }: { location: Location; showStock: boolean }) {
  const stock = useLoad(async () => (showStock ? listBalances({ locationId: location.id }) : null), [location.id, showStock]);
  return <section className="panel" aria-label={`${location.name} details`}><div className="panel-heading"><div><h3>{location.name}</h3><p>{kinds[location.kind]} · {location.branchName}</p></div></div>
    <dl className="detail-list"><div><dt>Address</dt><dd>{location.address || "—"}</dd></div><div><dt>Notes</dt><dd>{location.notes || "—"}</dd></div></dl>
    {showStock && <Loaded from={stock}>{(page) => page?.items.length ? <div className="table-wrap"><table><thead><tr><th>Product</th><th className="number">On hand</th></tr></thead><tbody>{page.items.map((row) => <tr key={row.productId}><td><strong>{row.productName}</strong><small>{row.sku}</small></td><td className="number"><strong>{row.onHand} {row.unit}</strong>{row.equivalent && <small>{row.equivalent}</small>}</td></tr>)}</tbody></table></div> : <p className="empty-inline">No stock here.</p>}</Loaded>}
  </section>;
}

function LocationForm({ location, branches, onClose, onSaved }: { location: Location | null; branches: Branch[]; onClose: () => void; onSaved: (text: string) => Promise<void> }) {
  const { busy, failure, submit, errorFor } = useSubmit();
  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    const input = { branchId: textOf(data, "branchId"), kind: textOf(data, "kind"), name: textOf(data, "name"), address: optionalOf(data, "address"), notes: optionalOf(data, "notes") };
    void submit(async () => {
      if (location) await updateLocation(location.id, location.version, input); else await createLocation(input);
      await onSaved(location ? "Location updated." : "Location created.");
    });
  }
  return <FormPanel title={location ? "Edit location" : "New location"} text="The branch is fixed once stock has been recorded here." onClose={onClose}>
    <form className="employee-form" onSubmit={save}>
      <Field label="Location name" error={errorFor("name")}><input name="name" required maxLength={80} defaultValue={location?.name ?? ""} placeholder="e.g. Main warehouse" /></Field>
      <Field label="Type" error={errorFor("kind")}><select name="kind" defaultValue={location?.kind ?? "warehouse"}><option value="warehouse">Warehouse</option><option value="shopfloor">Shop floor</option></select></Field>
      <Field label="Branch" error={errorFor("branchId")}><select name="branchId" defaultValue={location?.branchId ?? branches[0]?.id}>{branches.map((row) => <option key={row.id} value={row.id}>{row.name}</option>)}</select></Field>
      <Field label="Address" error={errorFor("address")}><input name="address" maxLength={240} defaultValue={location?.address ?? ""} /></Field>
      <Field label="Notes" error={errorFor("notes")}><input name="notes" maxLength={500} defaultValue={location?.notes ?? ""} /></Field>
      <FormError failure={failure} shown={["name", "kind", "branchId", "address", "notes"]} />
      <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>Cancel</button><button className="button primary" disabled={busy}>{busy ? "Saving…" : "Save location"}</button></div>
    </form>
  </FormPanel>;
}

function BranchForm({ onClose, onSaved }: { onClose: () => void; onSaved: () => Promise<void> }) {
  const { busy, failure, submit, errorFor } = useSubmit();
  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    void submit(async () => { await createBranch(textOf(data, "code"), textOf(data, "name")); await onSaved(); });
  }
  return <FormPanel title="New branch" text="A separate site of the same business." onClose={onClose}>
    <form className="employee-form" onSubmit={save}>
      <Field label="Branch name" error={errorFor("name")}><input name="name" required maxLength={160} /></Field>
      <Field label="Branch code" error={errorFor("code")} hint="Short and permanent, for example ARUSHA."><input name="code" required maxLength={12} /></Field>
      <FormError failure={failure} shown={["name", "code"]} />
      <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>Cancel</button><button className="button primary" disabled={busy}>{busy ? "Saving…" : "Save branch"}</button></div>
    </form>
  </FormPanel>;
}
