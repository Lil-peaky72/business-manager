import React from "react";

export interface RecoveryFixtureProps {
  code:
    | "MISSING_DATABASE"
    | "MISSING_KEY"
    | "KEY_PROVIDER_UNAVAILABLE"
    | "INVALID_KEY_OR_CORRUPT"
    | "MIGRATION_FAILED"
    | "CORRUPTED_DATABASE"
    | "SILENT_RECREATE_BLOCKED";
  detail: string;
  onRestoreBackup: () => void;
  onRetryStartup: () => void;
}

export const RecoveryFixture: React.FC<RecoveryFixtureProps> = ({
  code,
  detail,
  onRestoreBackup,
  onRetryStartup
}) => {
  return (
    <section role="alert" aria-labelledby="recovery-heading" data-testid="recovery-state">
      <h1 id="recovery-heading">Recovery Required: {code}</h1>
      <p data-testid="recovery-detail">{detail}</p>
      <div>
        <button type="button" onClick={onRestoreBackup}>Restore from Backup</button>
        <button type="button" onClick={onRetryStartup}>Retry Startup</button>
      </div>
    </section>
  );
};
