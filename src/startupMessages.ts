import type { DatabaseErrorCode, StartupStep } from "./commands";
import { t } from "./i18n";

export const stepNames: Record<StartupStep, string> = {
  environment: t("Preparing the local folder"),
  database_initialize: t("Opening the local database"),
  database_verify: t("Checking the local database"),
  configuration: t("Loading settings"),
};

export const errorAdvice: Record<DatabaseErrorCode, string> = {
  // SQLCipher cannot reliably distinguish a wrong key from a damaged encrypted file.
  // Do not tell the user to change files or assume a disk-space problem.
  open_failed:
    t("The local database could not be opened. The file may be damaged or may not match its protected key. Do not delete or replace either file. If you have a backup, you can restore it below."),
  locked: t("Another program is using the local database. Close it, then try again."),
  key_unavailable: t("The key that protects the local database is not available to this Windows account. Sign in to Windows as the person who set up the app, or restore a backup below."),
  migration_failed: t("The local database could not be updated. Do not delete any files. Contact support."),
  integrity_failed: t("The local database failed its safety check. Do not delete any files. If you have a backup, you can restore it below."),
  unsupported_schema: t("This database was created by a newer version. Install the newer version."),
  internal: t("An unexpected problem stopped startup. Try again, and contact support if it continues."),
};
