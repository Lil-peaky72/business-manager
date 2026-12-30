import { useState } from "react";
import { FileDown, FileUp } from "lucide-react";
import { Field, FormError, FormPanel, useLoad, useSubmit } from "../ui";
import { listBranches, listLocations } from "../operations/api";
import { chooseImportFile, importList, saveImportExample, type ImportKind, type ImportResult } from "./api";
import { say, t } from "../i18n";

const words: Record<ImportKind, { many: string; one: string }> = {
  products: { many: t("products"), one: t("product") }, customers: { many: t("customers"), one: t("customer") }, suppliers: { many: t("suppliers"), one: t("supplier") },
};
const amount = (count: number, one: string, many: string) => t("{0} {1}", count.toLocaleString("en-GB"), count === 1 ? one : many);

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
    if (result.done) onDone(t("{0} imported.", amount(result.added, one, many))); else setFile({ path: file.path, result });
  });
  const result = file?.result ?? null;
  const name = file?.path.split(/[\\/]/).pop();

  return <FormPanel title={t("Import {0} from Excel", many)} text={t("Everything in the file comes in together, or nothing does.")} onClose={onClose}>
    <ol className="import-steps">
      <li><div><strong>{t("Fill in the example file")}</strong><p>{t("It has the right columns, and a second sheet that explains each one. Your own file also works if its first row names the columns.")}</p>{saved && <p className="import-saved" role="status">{t("Saved to {0}", saved)}</p>}</div>
        <button type="button" className="button secondary" disabled={busy} onClick={() => void example()}><FileDown size={16} aria-hidden="true" />{" "}{t("Save example file")}</button></li>
      <li><div><strong>{kind === "products" ? t("Where is this stock now?") : t("Which branch do old debts belong to?")}</strong><p>{kind === "products" ? t("Used only if the file has a Stock now column.") : (kind === "customers" ? t("Used only if the file says what customers owe you.") : t("Used only if the file says what you owe suppliers."))}</p></div>
        <Field label={kind === "products" ? t("Location") : t("Branch")}><select value={place ?? ""} disabled={busy} onChange={(event) => { setPlaceId(event.target.value); if (file) void look(file.path, event.target.value); }}>{places.data?.length ? places.data.map((row) => <option key={row.id} value={row.id}>{row.name}</option>) : <option value="">{t("None yet")}</option>}</select></Field></li>
      <li><div><strong>{t("Choose your file")}</strong><p>{name ?? t("Excel (.xlsx, .xls), LibreOffice (.ods) or CSV. Nothing is saved yet.")}</p></div>
        <button type="button" className={result ? "button secondary" : "button primary"} disabled={busy || places.loading} onClick={() => void choose()}><FileUp size={16} aria-hidden="true" /> {busy && !result ? t("Reading…") : file ? t("Choose again") : t("Choose file")}</button></li>
    </ol>
    <FormError failure={failure} />
    {result && result.problems.length > 0 && <div className="import-result bad" role="alert"><strong>{result.problems.length === 1 ? t("1 row needs a correction. Nothing was imported.") : t("{0} rows need a correction. Nothing was imported.", result.problems.length)}</strong><p>{t("Correct them in Excel, save the file, then choose it again.")}</p>
      <div className="table-wrap inset"><table><thead><tr><th className="number">{t("Row")}</th><th>{t("Column")}</th><th>{t("What is wrong")}</th></tr></thead><tbody>{result.problems.map((problem, index) => <tr key={index}><td className="number">{problem.row}</td><td>{problem.column ?? "—"}</td><td className="wrap">{say(problem.message)}</td></tr>)}</tbody></table></div></div>}
    {result && result.problems.length === 0 && <div className="import-result" role="status"><strong>{result.added ? t("Ready to add {0}", amount(result.added, one, many)) : t("Every {0} in this file is already here", one)}</strong>
      <ul>{[
        result.skipped > 0 && (result.skipped === 1 ? t("1 row is already here and will be left as it is") : t("{0} rows are already here and will be left as they are", result.skipped)),
        result.newCategories > 0 && amount(result.newCategories, t("new category"), t("new categories")),
        result.newUnits > 0 && amount(result.newUnits, t("new unit"), t("new units")),
        result.prices > 0 && amount(result.prices, t("price"), t("prices")),
        result.stockLines > 0 && t("Opening stock for {0}", amount(result.stockLines, t("product"), t("products"))),
        result.debts > 0 && t("{0}, {1} in total", amount(result.debts, t("old debt"), t("old debts")), result.debtsTotal),
        result.ignoredColumns.length > 0 && t("Not used: {0}", result.ignoredColumns.join(", ")),
      ].filter(Boolean).map((text) => <li key={String(text)}>{text}</li>)}</ul></div>}
    <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>{t("Cancel")}</button><button type="button" className="button primary" disabled={busy || !result || result.problems.length > 0 || result.added === 0} onClick={() => void bring()}>{busy && result ? t("Importing…") : t("Import {0}", result?.added ? amount(result.added, one, many) : many)}</button></div>
  </FormPanel>;
}
