/** Typed calls for staff sign-in, the licence, backup and recovery, and other computers. */
import { invoke } from "@tauri-apps/api/core";
import type { SessionInfo } from "../commands";
import type { BusinessDetails, CostingMethod } from "../operations/api";

export type RoleChoice = { roleId: string; branchId: string | null };
export type StaffAccount = { employeeId: string; userId: string; login: string; active: boolean; hasPassword: boolean; mustChangePassword: boolean; lastSignInAt: string | null; roles: { roleId: string; roleName: string; branchId: string | null; branchName: string | null }[] };
export const listStaffAccounts = () => invoke<StaffAccount[]>("list_staff_accounts");
export const saveStaffAccount = (input: { employeeId: string; login: string; temporaryPassword: string | null; roles: RoleChoice[] }) => invoke<StaffAccount>("save_staff_account", { input });
export const changePassword = (current: string, newPassword: string) => invoke<SessionInfo>("change_password", { current, newPassword });
export const setCostingMethod = (method: CostingMethod) => invoke<BusinessDetails>("set_costing_method", { method });

/** Windows' own dialogs. `null` when the person closed them. */
export const chooseFolder = () => invoke<string | null>("choose_folder");
export const chooseBackupFile = () => invoke<string | null>("choose_backup_file");

export type LicenceNotice = { closed: boolean; closesOn: string | null; daysLeft: number | null; show: boolean; trial: boolean; message: string | null; contact: string | null; /** Closed only until this computer reaches the internet once. */ needsInternet: boolean; /** Set in the last days before that. */ connectBy: string | null; connectDaysLeft: number | null };
export type LicenceStatus = {
  state: "none" | "valid" | "refresh_due" | "grace" | "expired" | "not_started" | "suspended" | "revoked" | "other_computer" | "needs_internet"; licenceId: string | null; edition: string | null; modules: string[];
  limits: { branches: number | null; computers: number | null; users: number | null } | null; usage: { branches: number; computers: number; users: number }; overLimit: string[];
  endsOn: string | null; closesOn: string | null; closed: boolean; daysLeft: number | null; clockSetBack: boolean; canImport: boolean; trial: boolean; message: string | null; contact: string | null; canFetch: boolean; connectBy: string | null;
};
/** The vendor's email and phone; also without signing in. */
export type SupportContact = { email: string | null; phone: string | null; /** This build tells the vendor that the program is in use. */ vendorIsTold: boolean };
export const supportContact = () => invoke<SupportContact>("support_contact");
export const openSupport = (by: "whatsApp" | "email", message: string) => invoke<void>("open_support", { by, message });
export const licenceNotice = () => invoke<LicenceNotice>("licence_notice");
export const licenceNoticeSeen = () => invoke<void>("licence_notice_seen");
export const licenceStatus = () => invoke<LicenceStatus>("licence_status");
export const licenceRequest = () => invoke<string>("licence_request");
/** Asks the vendor's address for a newer approval now. */
export const fetchLicence = () => invoke<LicenceStatus>("fetch_licence");
export const importLicence = (text: string) => invoke<LicenceStatus>("import_licence", { text });

export type BackupSettings = { folder: string; everyDays: number | null; keepLast: number | null };
export type BackupFile = { id: string; folder: string; fileName: string; sizeBytes: number; automatic: boolean; createdAt: string; found: boolean; currentCode: boolean };
export type BackupStatus = { codeConfirmedAt: string | null; settings: BackupSettings | null; sameDrive: boolean | null; overdue: boolean; backups: BackupFile[] };
export type BackupDetails = { manifest: { backupId: string; createdAt: string; appVersion: string; sizeBytes: number }; businessName: string; completeUntil: string | null; sales: number; products: number; customers: number; wasConnected: boolean };
export type RestoreReport = { details: BackupDetails; numberPrefix: string | null; mustCatchUp: boolean };
export type ExportResult = { folder: string; files: number; rows: number };
export const backupStatus = () => invoke<BackupStatus>("backup_status");
export const newRecoveryCode = () => invoke<{ id: string; code: string }>("new_recovery_code");
export const confirmRecoveryCode = (id: string, code: string) => invoke<void>("confirm_recovery_code", { id, code });
export const setBackupSettings = (input: BackupSettings) => invoke<void>("set_backup_settings", { input });
export const backUpNow = () => invoke<BackupFile>("back_up_now");
export const inspectBackup = (path: string, code: string) => invoke<BackupDetails>("inspect_backup", { path, code });
export const restoreBackup = (path: string, code: string) => invoke<RestoreReport>("restore_backup", { path, code });
export const changeDatabaseKey = () => invoke<void>("change_database_key");
export const exportAllRecords = (folder: string) => invoke<ExportResult>("export_all_records", { folder });
export const resetOwnerPassword = (code: string, newPassword: string) => invoke<void>("reset_owner_password", { code, newPassword });

export type SyncStatus = { state: "local_only" | "synced" | "pending" | "failed" | "conflict" | "recovering" | "revoked"; joined: boolean; branchId: string | null; serverUrl: string | null; waiting: number; setAside: number; conflicts: number; lastSuccessAt: string | null; lastError: string | null };
export type Computer = { deviceId: string; branchId: string; numberPrefix: string; status: "active" | "recovering" | "revoked"; enrolledAt: string; lastSeenAt: string | null };
export type Conflict = { id: string; kind: string; createdAt: string; detail: unknown; needsChoice: boolean };
export type Invitation = { code: string; branchName: string; person: string; login: string; expiresAt: string };
export type BranchInput = { branchId: string | null; name: string; numberPrefix: string; manager: { employeeId: string | null; fullName: string; phone: string | null; login: string } };
export type SignInPlace = { businessName: string; branchName: string | null; takesInvitations: boolean; /** A branch manager looks after this computer, not the owner. */ byManager: boolean };
export type RecoveryReport = { recovered: number; resent: number; completeUntil: string | null; numberPrefix: string };
export type BranchRow = { branchId: string; name: string; isHere: boolean; sales: number; sold: string; returned: string; net: string; cash: string; bank: string; mobileMoney: string; lastSaleAt: string | null; lastSeenAt: string | null };
/** Added up by the central service; only for the owner, on the first computer. */
/** The service adds up every branch only for the owner, on the computer that first connected. */
export async function overseesBranches(isOwner: boolean): Promise<boolean> {
  if (!isOwner) return false;
  const { state, joined } = await syncStatus();
  return !joined && !["local_only", "revoked"].includes(state);
}
export const allBranches = (dateFrom: string, dateTo: string) => invoke<{ currency: string; branches: BranchRow[]; total: BranchRow }>("all_branches", { dateFrom, dateTo });
export const stockEverywhere = (search: string) => invoke<{ branches: { id: string; name: string }[]; products: { productId: string; sku: string; name: string; unit: string; quantities: string[]; total: string }[]; more: boolean }>("stock_everywhere", { search });
export const syncStatus = () => invoke<SyncStatus>("sync_status");
export const syncNow = () => invoke<{ sent: number; received: number; conflicts: number }>("sync_now");
export const connectService = (serverUrl: string, code: string) => invoke<void>("connect_service", { serverUrl, code });
/** Both return the username to sign in with. */
export const joinService = (serverUrl: string, code: string, password: string) => invoke<string>("join_service", { serverUrl, code, password });
export const acceptInvitation = (code: string, password: string) => invoke<string>("accept_invitation", { code, password });
export const signInPlace = () => invoke<SignInPlace>("sign_in_place");
export const openBranch = (input: BranchInput) => invoke<Invitation>("open_branch", { input });
/** Without a person, for the owner who asks. */
export const invitePerson = (userId: string | null, branchId: string) => invoke<Invitation>("invite_person", { userId, branchId });
export const listComputers = () => invoke<Computer[]>("list_computers");
export const disconnectComputer = (deviceId: string, reason: string) => invoke<void>("disconnect_computer", { deviceId, reason });
export const listSyncConflicts = () => invoke<Conflict[]>("list_sync_conflicts");
export const resolveSyncConflict = (id: string, keep: "mine" | "theirs" | "noted", note: string) => invoke<void>("resolve_sync_conflict", { id, keep, note });
export const catchUpAfterRestore = (code: string) => invoke<RecoveryReport>("catch_up_after_restore", { code });
export const finishRestore = (note: string) => invoke<void>("finish_restore", { note });
