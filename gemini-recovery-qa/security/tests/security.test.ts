import { scanRecoverySource } from "../src/scanner";

describe("Database Recovery Security Regression Scanner", () => {
  it("detects plaintext SQLite headers, hardcoded keys, sensitive logs, unsafe recreation, and generic SQL IPC", () => {
    const sample = [
      'const header = "SQLite format 3";',
      'const encryptionKey = "literal-demo-key";',
      'console.error("failed to unlock cipher", encryptionKey);',
      "delete_db_on_error();",
      'await invoke<unknown>("raw_sql", { sql: "DELETE FROM ledger" });'
    ].join("\n");

    const findings = scanRecoverySource(sample);
    const rules = findings.map((f) => f.rule);

    expect(rules).toEqual(
      expect.arrayContaining([
        "PLAINTEXT_SQLITE_FILE",
        "HARDCODED_ENCRYPTION_KEY",
        "SENSITIVE_LOG_OUTPUT",
        "UNSAFE_DB_RECREATION",
        "GENERIC_SQL_COMMAND"
      ])
    );
  });

  it("returns zero findings for safe recovery code", () => {
    const safe = [
      'const state = await invoke<{ code: string }>("get_recovery_status");',
      'console.warn("Database recovery required", { code: state.code });'
    ].join("\n");

    expect(scanRecoverySource(safe)).toHaveLength(0);
  });
});
