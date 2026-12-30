/** Typed calls for money accounts, expenses and cash counts. */
import { invoke } from "@tauri-apps/api/core";
import type { Page, RecordRef } from "../purchasing/api";

export type Kind = "cash" | "bank" | "mobile_money";
export type Shift = { id: string; accountId: string; accountName: string; status: string; opening: string; openedByName: string; openedAt: string; closedByName: string | null; closedAt: string | null; businessDate: string };
export type Account = { id: string; name: string; kind: Kind; branchId: string; branchName: string; isDefault: boolean; isActive: boolean; version: number; balance: string | null; hasOpening: boolean; openShift: Shift | null; countPending: boolean };
export type AccountInput = { name: string; branchId: string; kind: Kind; isDefault: boolean };
export type ExpenseCategory = { id: string; name: string; isActive: boolean; version: number };
export type RecordType = "opening" | "expense" | "transfer" | "contribution" | "drawing";
export type RecordInput = { docType: RecordType; accountId: string; toAccountId: string | null; categoryId: string | null; amount: string; payee: string | null; reference: string | null; note: string | null; postNow: boolean };
export type MoneyRecord = {
  id: string; number: string; docType: RecordType; status: "pending" | "posted" | "rejected" | "reversed"; branchId: string; branchName: string; accountId: string; accountName: string; toAccountName: string | null; categoryName: string | null;
  payee: string; reference: string; note: string; currency: string; amount: string; businessDate: string; postedDate: string | null; createdByName: string; decidedByName: string | null; decisionNote: string | null;
  reversedByName: string | null; reversalReason: string | null; canApprove: boolean; canReject: boolean; canReverse: boolean;
};
export type MoneyFilter = { search?: string; branchId?: string; accountId?: string; kind?: string; status?: string; dateFrom?: string; dateTo?: string; limit?: number; offset?: number };
export type CountInput = { accountId: string; counted: string; reason: string | null; closeShift: boolean; acceptNow: boolean };
export type Count = {
  id: string; number: string; accountId: string; accountName: string; branchId: string; shiftId: string | null; status: "pending" | "posted" | "rejected"; expected: string; counted: string; difference: string; reason: string;
  businessDate: string; createdByName: string; decidedByName: string | null; decisionNote: string | null; canDecide: boolean;
};
export type CashEntry = { id: string; localTime: string; businessDate: string; accountName: string; branchName: string; entryType: string; amount: string; sourceType: string; sourceId: string; sourceNumber: string; detail: string; reference: string; actorName: string; isReversed: boolean };
export type CashPosition = {
  dateFrom: string; dateTo: string; currency: string; generatedAt: string; opening: string; closing: string; pendingExpenses: string;
  accounts: { accountId: string; accountName: string; kind: Kind; branchName: string; opening: string; moneyIn: string; moneyOut: string; closing: string; movements: { entryType: string; amount: string }[] }[];
};

export const listAccounts = () => invoke<Account[]>("list_money_accounts");
export const saveAccount = (account: RecordRef | null, input: AccountInput) => invoke<Account>("save_money_account", { account, input });
export const setAccountActive = (id: string, version: number, active: boolean) => invoke<Account>("set_money_account_active", { id, version, active });
export const listExpenseCategories = () => invoke<ExpenseCategory[]>("list_expense_categories");
export const saveExpenseCategory = (category: RecordRef | null, name: string, active: boolean) => invoke<ExpenseCategory[]>("save_expense_category", { category, name, active });
export const listMoneyRecords = (filter: MoneyFilter) => invoke<Page<MoneyRecord>>("list_money_records", { filter });
export const recordMoney = (requestId: string, input: RecordInput) => invoke<MoneyRecord>("record_money", { requestId, input });
export const decideExpense = (id: string, approve: boolean, note: string | null) => invoke<MoneyRecord>("decide_expense", { id, approve, note });
export const reverseMoneyRecord = (id: string, reason: string) => invoke<MoneyRecord>("reverse_money_record", { id, reason });
export const openShift = (requestId: string, accountId: string, counted: string) => invoke<Shift>("open_cash_shift", { requestId, accountId, counted });
export const submitCount = (requestId: string, input: CountInput) => invoke<Count>("submit_money_count", { requestId, input });
export const decideCount = (id: string, accept: boolean, note: string | null) => invoke<Count>("decide_money_count", { id, accept, note });
export const listCounts = (filter: MoneyFilter) => invoke<Count[]>("list_money_counts", { filter });
export const listEntries = (filter: MoneyFilter) => invoke<Page<CashEntry>>("list_money_movements", { filter });
export const cashPosition = (dateFrom: string, dateTo: string) => invoke<CashPosition>("cash_position", { dateFrom, dateTo });
