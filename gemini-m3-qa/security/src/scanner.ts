export interface SecurityFinding {
  rule:
    | "PLAINTEXT_DB_FALLBACK"
    | "KEY_IN_FRONTEND"
    | "SENSITIVE_LOG"
    | "GENERIC_SQL_IPC"
    | "SILENT_DB_RECREATE";
  line: number;
  snippet: string;
}

const RULES: Array<{ rule: SecurityFinding["rule"]; pattern: RegExp }> = [
  { rule: "PLAINTEXT_DB_FALLBACK", pattern: /fallback.*sqlite|open_unencrypted|plaintext.*db/i },
  { rule: "KEY_IN_FRONTEND", pattern: /PRAGMA\s+key|cipher_key|sqlcipher_key/i },
  { rule: "SENSITIVE_LOG", pattern: /(console\.(log|warn|error)|tracing::|log::).*(passphrase|secret|db_key|encryption_key)/i },
  { rule: "GENERIC_SQL_IPC", pattern: /invoke\s*<\s*[^>]*>\s*\(\s*["'](execute_sql|raw_sql|run_query)["']/i },
  { rule: "SILENT_DB_RECREATE", pattern: /remove_file.*db.*create|delete_and_recreate/i }
];

export function scanSourceContent(source: string): SecurityFinding[] {
  const findings: SecurityFinding[] = [];
  const lines = source.split(/\r?\n/);
  lines.forEach((lineText, idx) => {
    for (const { rule, pattern } of RULES) {
      if (pattern.test(lineText)) {
        findings.push({ rule, line: idx + 1, snippet: lineText.trim() });
      }
    }
  });
  return findings;
}
