import type { DatabaseErrorCode, StartupStep } from "./commands";

export const stepNames: Record<StartupStep, string> = {
  environment: "Preparing the local folder",
  database_initialize: "Opening the local database",
  database_verify: "Checking the local database",
  configuration: "Loading settings",
};

export const errorAdvice: Record<DatabaseErrorCode, string> = {
  open_failed: "The local database could not be opened. Check that the disk is connected and has free space.",
  locked: "Another program is using the local database. Close it, then try again.",
  key_unavailable: "The key that protects the local database is not available to this Windows account.",
  migration_failed: "The local database could not be updated. Do not delete any files. Contact support.",
  integrity_failed: "The local database failed its safety check. Do not delete any files. Contact support.",
  unsupported_schema: "This database was created by a newer version. Install the newer version.",
  internal: "An unexpected problem stopped startup. Try again, and contact support if it continues.",
};
