/** Native calls for startup, sign-in and administration. Milestone 5 calls live in operations/api.ts;
 *  no other file talks to native code. */
import { invoke } from "@tauri-apps/api/core";

export type StartupStep = "environment" | "database_initialize" | "database_verify" | "configuration";
export type DatabaseErrorCode =
  | "open_failed" | "locked" | "key_unavailable" | "migration_failed"
  | "integrity_failed" | "unsupported_schema" | "internal";
export type DatabaseState = { schemaVersion: number };
export type StartupReport =
  | { outcome: "started"; appVersion: string; database: DatabaseState; config: { language: "en" } }
  | { outcome: "failed"; step: StartupStep; code: DatabaseErrorCode };

export type SessionInfo = { userId: string; displayName: string; isOwner: boolean };
export type BusinessProfile = { id: string; name: string; currency: string; timeZone: string; locale: string };
export type Registration = { businessName: string; ownerName: string; login: string; password: string };
export type ProfileUpdate = { name: string; timeZone: string; locale: string };
export type Employee = {
  id: string; employee_number: string; full_name: string; phone: string | null;
  email: string | null; job_title: string | null; home_branch_id: string | null;
  linked_user_id: string | null; status: "active" | "inactive";
};
export type EmployeeInput = {
  employeeNumber: string; fullName: string; phone: string | null; email: string | null;
  jobTitle: string | null; homeBranchId: string | null; linkedUserId: string | null;
};
export type Role = { id: string; name: string; isSystem: boolean };
export type Permission = { code: string; label: string; description: string; sensitive: boolean };
export type AuditRecord = {
  id: string; actorUserId: string; action: string; entityType: string; entityId: string | null;
  occurredAt: string; reason: string | null; beforeJson: string | null; afterJson: string | null; hashHex: string;
};

export const appStartup = (): Promise<StartupReport> => invoke<StartupReport>("app_startup");
export const businessRegistered = (): Promise<boolean> => invoke("business_registered");
export const registerBusiness = (registration: Registration): Promise<void> => invoke("register_business", { registration });
export const login = (loginName: string, password: string): Promise<SessionInfo> =>
  invoke("login", { login: loginName, password });
export const logout = (): Promise<void> => invoke("logout");
export const currentSession = (): Promise<SessionInfo> => invoke("current_session");
export const businessProfile = (): Promise<BusinessProfile> => invoke("business_profile");
export const updateBusinessProfile = (update: ProfileUpdate): Promise<BusinessProfile> =>
  invoke("update_business_profile", { update });

export const listEmployees = (includeInactive = false): Promise<Employee[]> =>
  invoke("list_employees", { includeInactive });
export const createEmployee = (input: EmployeeInput): Promise<Employee> => invoke("create_employee", { input });
export const updateEmployee = (employeeId: string, input: EmployeeInput, reason: string | null): Promise<Employee> =>
  invoke("update_employee", { employeeId, input, reason });
export const setEmployeeActive = (employeeId: string, active: boolean, reason: string | null): Promise<Employee> =>
  invoke("set_employee_active", { employeeId, active, reason });
export const listRoles = (): Promise<Role[]> => invoke("list_roles");
export const listPermissions = (): Promise<Permission[]> => invoke("list_permissions");
export const rolePermissions = (roleId: string): Promise<string[]> => invoke("role_permissions", { roleId });
export const createRole = (name: string): Promise<Role> => invoke("create_role", { name });
export const setRolePermissions = (roleId: string, permissions: string[], reason: string | null): Promise<void> =>
  invoke("set_role_permissions", { roleId, permissions, reason });
export const listAudit = (limit = 100, offset = 0): Promise<AuditRecord[]> =>
  invoke("list_audit", { limit, offset });
