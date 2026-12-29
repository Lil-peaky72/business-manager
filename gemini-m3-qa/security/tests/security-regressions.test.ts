import { scanSourceContent } from "../src/scanner";

describe("heuristic security regression scanner", () => {
  it("flags representative unsafe patterns", () => {
    const source = [
      'const db = open_unencrypted("local.db");',
      'invoke("raw_sql", { sql: "SELECT 1" });',
      'console.error("failed", encryption_key);'
    ].join("\n");

    expect(scanSourceContent(source).map((finding) => finding.rule)).toEqual(
      expect.arrayContaining([
        "PLAINTEXT_DATABASE_FALLBACK",
        "RAW_SQL_COMMAND",
        "SENSITIVE_VALUE_LOGGING"
      ])
    );
  });

  it("does not flag ordinary typed IPC or non-sensitive logs", () => {
    const source = [
      'invoke("get_startup_status");',
      'console.info("Startup check completed");'
    ].join("\n");
    expect(scanSourceContent(source)).toEqual([]);
  });
});
