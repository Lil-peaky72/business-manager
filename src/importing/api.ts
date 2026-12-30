/** Bringing in a list from a spreadsheet. The rules are in business_manager_operations::import. */
import { invoke } from "@tauri-apps/api/core";

export type ImportKind = "products" | "customers" | "suppliers";
export type ImportOptions = { kind: ImportKind; locationId: string | null; branchId: string | null };
export type ImportResult = {
  rows: number; added: number; skipped: number; newCategories: number; newUnits: number; prices: number; stockLines: number; debts: number; debtsTotal: string | null;
  ignoredColumns: string[]; problems: { row: number; column: string | null; message: string }[]; done: boolean;
};
export const saveImportExample = (kind: ImportKind) => invoke<string | null>("save_import_example", { kind });
export const chooseImportFile = () => invoke<string | null>("choose_import_file");
/** Without `commit` nothing is written; the answer says what would happen. */
export const importList = (path: string, options: ImportOptions, commit: boolean) => invoke<ImportResult>("import_list", { path, options, commit });
