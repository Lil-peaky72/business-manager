/** Typed calls for reports. See docs/architecture/REPORT_DEFINITIONS.md. */
import { invoke } from "@tauri-apps/api/core";

export type ReportRequest = { kind: string; dateFrom: string | null; dateTo: string | null; branchId: string | null };
export type ReportChoice = { kind: string; title: string; group: string; asAtNow: boolean };
export type Report = {
  kind: string; title: string; dateFrom: string | null; dateTo: string | null; branches: string[]; currency: string; generatedAt: string; generatedBy: string;
  columns: { key: string; label: string; type: "text" | "money" | "quantity" | "count" }[];
  rows: { link: { kind: string; id: string } | null; cells: (string | null)[] }[];
  totals: (string | null)[]; notes: string[];
};
export const availableReports = () => invoke<ReportChoice[]>("available_reports");
export const runReport = (request: ReportRequest) => invoke<Report>("run_report", { request });
/** Opens the save dialog. `null` when it was closed without saving. */
export const saveReport = (request: ReportRequest) => invoke<string | null>("save_report", { request });
