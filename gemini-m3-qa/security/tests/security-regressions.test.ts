import { scanSourceContent } from "../src/scanner";

describe("Security static regression checks", () => {
  it("flags disallowed patterns in simulated offending code", () => {
    const badCode = [
      'const db = open_unencrypted("local.db");',
      'invoke<unknown>("raw_sql", { sql: "SELECT 1" });',
      'console.error("failed with encryption_key", key);'
    ].join("\n");

    const findings = scanSourceContent(badCode);
    expect(findings.map((f) => f.rule)).toEqual(
      expect.arrayContaining(["PLAINTEXT_DB_FALLBACK", "GENERIC_SQL_IPC", "SENSITIVE_LOG"])
    );
  });

  it("passes clean frontend and adapter code", () => {
    const cleanCode = [
      'const status = await invoke<{ ready: boolean }>("get_startup_status");',
      'console.info("Startup check completed");'
    ].join("\n");

    expect(scanSourceContent(cleanCode)).toHaveLength(0);
  });
});
