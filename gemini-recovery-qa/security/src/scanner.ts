export type RecoverySecurityRule =
  | "PLAINTEXT_SQLITE_FILE"
  | "HARDCODED_ENCRYPTION_KEY"
  | "SENSITIVE_LOG_OUTPUT"
  | "UNSAFE_DB_RECREATION"
  | "GENERIC_SQL_COMMAND";

export interface RecoverySecurityFinding {
  rule: RecoverySecurityRule;
  line: number;
  snippet: string;
}

const RULES: Array<{ rule: RecoverySecurityRule; pattern: RegExp }> = [
  { rule: "PLAINTEXT_SQLITE_FILE", pattern: /SQLite format 3|open_plaintext|unencrypted_sqlite/i },
  {
    rule: "HARDCODED_ENCRYPTION_KEY",
    pattern: /(PRAGMA\s+key\s*=\s*['"][^'"]+['"]|const\s+(dbKey|encryptionKey|cipherKey)\s*=\s*['"][^'"]+['"])/i
  },
  { rule: "SENSITIVE_LOG_OUTPUT", pattern: /(console\.(log|warn|error)|tracing::|log::).*(key|passphrase|secret|cipher)/i },
  { rule: "UNSAFE_DB_RECREATION", pattern: /(remove_file.*db.*create|delete_db_on_error|recreate_empty_db)/i },
  { rule: "GENERIC_SQL_COMMAND", pattern: /invoke\s*<\s*[^>]*>\s*\(\s*["'](execute_sql|raw_sql|exec_sql|run_query)["']/i }
];

export function scanRecoverySource(source: string): RecoverySecurityFinding[] {
  const findings: RecoverySecurityFinding[] = [];
  const lines = source.split(/\r?\n/);
  lines.forEach((lineText, index) => {
    for (const { rule, pattern } of RULES) {
      if (pattern.test(lineText)) {
        findings.push({ rule, line: index + 1, snippet: lineText.trim() });
      }
    }
  });
  return findings;
}
