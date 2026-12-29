/** The only place the UI talks to native code. */
import { invoke } from "@tauri-apps/api/core";

export type StartupStep = "environment" | "database_initialize" | "database_verify" | "configuration";

export type DatabaseErrorCode =
  | "open_failed"
  | "locked"
  | "key_unavailable"
  | "migration_failed"
  | "integrity_failed"
  | "unsupported_schema"
  | "internal";

export type DatabaseState = { status: "ready"; schemaVersion: number } | { status: "not_installed" };

export type StartupReport =
  | { outcome: "started"; appVersion: string; database: DatabaseState; config: { language: "en" } }
  | { outcome: "failed"; step: StartupStep; code: DatabaseErrorCode };

export const appStartup = (): Promise<StartupReport> => invoke<StartupReport>("app_startup");
