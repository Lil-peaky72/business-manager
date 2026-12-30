import { useState } from "react";
import { FileDown, FileUp } from "lucide-react";
import { Field, FormError, FormPanel, useLoad, useSubmit } from "../ui";
import { listBranches, listLocations } from "../operations/api";
import { chooseImportFile, importList, saveImportExample, type ImportKind, type ImportResult } from "./api";

const words: Record<ImportKind, { many: string; one: string }> = {
  products: { many: "products", one: "product" }, customers: { many: "customers", one: "customer" }, suppliers: { many: "suppliers", one: "supplier" },
};
const say = (count: number, one: string, many: string) => `${count.toLocaleString("en-GB")} ${count === 1 ? one : many}`;

/** Brings in a whole list from Excel: example file, choose, look, then import. */
export function ImportPanel({ kind, onClose, onDone }: { kind: ImportKind; onClose: () => void; onDone: (text: string) => void }) {
  const { many, one } = words[kind];
  const places = useLoad(async () => (kind === "products" ? (await listLocations()).filter((row) => row.isActive).map((row) => ({ id: row.id, name: `${row.name} · ${row.branchName}` })) : (await listBranches()).filter((row) => row.isActive).map((row) => ({ id: row.id, name: row.name }))), [kind]);
  const [placeId, setPlaceId] = useState("");
  const [file, setFile] = useState<{ path: string; result: ImportResult | null } | null>(null);
  const [saved, setSaved] = useState("");
  const { busy, failure, submit } = useSubmit();
  const place = placeId || places.data?.[0]?.id || null;
  const options = (id: string | null) => ({ kind, locationId: kind === "products" ? id : null, branchId: kind === "products" ? null : id });

  const example = () => submit(async () => { const path = await saveImportExample(kind); if (path) setSaved(path); });
  const look = (path: string, id: string | null) => submit(async () => { setFile({ path, result: null }); setFile({ path, result: await importList(path, options(id), false) }); });
  const choose = () => submit(async () => {
    const path = await chooseImportFile();
    if (!path) return;
    setFile({ path, result: null });
    setFile({ path, result: await importList(path, options(place), false) });
  });
  const bring = () => submit(async () => {
    if (!file) return;
    const result = await importList(file.path, options(place), true);
    if (result.done) onDone(`${say(result.added, one, many)} imported.`); else setFile({ path: file.path, result });
  });
  const result = file?.result ?? null;
  const name = file?.path.split(/[\\/]/).pop();

  return <FormPanel title={`Import ${many} from Excel`} text="Everything in the file comes in together, or nothing does." onClose={onClose}>
    <ol className="import-steps">
      <li><div><strong>Fill in the example file</strong><p>It has the right columns, and a second sheet that explains each one. Your own file also works if its first row names the columns.</p>{saved && <p className="import-saved" role="status">Saved to {saved}</p>}</div>
        <button type="button" className="button secondary" disabled={busy} onClick={() => void example()}><FileDown size={16} aria-hidden="true" /> Save example file</button></li>
      <li><div><strong>{kind === "products" ? "Where is this stock now?" : "Which branch do old debts belong to?"}</strong><p>{kind === "products" ? "Used only if the file has a Stock now column." : `Used only if the file says what ${kind === "customers" ? "customers owe you" : "you owe suppliers"}.`}</p></div>
        <Field label={kind === "products" ? "Location" : "Branch"}><select value={place ?? ""} disabled={busy} onChange={(event) => { setPlaceId(event.target.value); if (file) void look(file.path, event.target.value); }}>{places.data?.length ? places.data.map((row) => <option key={row.id} value={row.id}>{row.name}</option>) : <option value="">None yet</option>}</select></Field></li>
      <li><div><strong>Choose your file</strong><p>{name ?? "Excel (.xlsx, .xls), LibreOffice (.ods) or CSV. Nothing is saved yet."}</p></div>
        <button type="button" className={result ? "button secondary" : "button primary"} disabled={busy || places.loading} onClick={() => void choose()}><FileUp size={16} aria-hidden="true" /> {busy && !result ? "Reading…" : file ? "Choose again" : "Choose file"}</button></li>
    </ol>
    <FormError failure={failure} />
    {result && result.problems.length > 0 && <div className="import-result bad" role="alert"><strong>{say(result.problems.length, "row needs", "rows need")} a correction. Nothing was imported.</strong><p>Correct them in Excel, save the file, then choose it again.</p>
      <div className="table-wrap inset"><table><thead><tr><th className="number">Row</th><th>Column</th><th>What is wrong</th></tr></thead><tbody>{result.problems.map((problem, index) => <tr key={index}><td className="number">{problem.row}</td><td>{problem.column ?? "—"}</td><td className="wrap">{problem.message}</td></tr>)}</tbody></table></div></div>}
    {result && result.problems.length === 0 && <div className="import-result" role="status"><strong>{result.added ? `Ready to add ${say(result.added, one, many)}` : `Every ${one} in this file is already here`}</strong>
      <ul>{[
        result.skipped > 0 && `${say(result.skipped, "row is", "rows are")} already here and will be left as they are`,
        result.newCategories > 0 && say(result.newCategories, "new category", "new categories"),
        result.newUnits > 0 && say(result.newUnits, "new unit", "new units"),
        result.prices > 0 && say(result.prices, "price", "prices"),
        result.stockLines > 0 && `Opening stock for ${say(result.stockLines, "product", "products")}`,
        result.debts > 0 && `${say(result.debts, "old debt", "old debts")}, ${result.debtsTotal} in total`,
        result.ignoredColumns.length > 0 && `Not used: ${result.ignoredColumns.join(", ")}`,
      ].filter(Boolean).map((text) => <li key={String(text)}>{text}</li>)}</ul></div>}
    <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>Cancel</button><button type="button" className="button primary" disabled={busy || !result || result.problems.length > 0 || result.added === 0} onClick={() => void bring()}>{busy && result ? "Importing…" : `Import ${result?.added ? say(result.added, one, many) : many}`}</button></div>
  </FormPanel>;
}
