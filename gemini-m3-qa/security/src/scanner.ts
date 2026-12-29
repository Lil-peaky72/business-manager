export type Rule =
  | "PLAINTEXT_DATABASE_FALLBACK"
  | "KEY_MATERIAL_IN_FRONTEND"
  | "SENSITIVE_VALUE_LOGGING"
  | "RAW_SQL_COMMAND"
  | "DESTRUCTIVE_DATABASE_RECREATE";

export interface Finding {
  rule: Rule;
  line: number;
  snippet: string;
}

/**
 * Heuristic regression scanner only. It is not a security audit and cannot
 * prove the absence of unsafe patterns, especially indirect/dynamic usage.
 */
const RULES: Array<{ rule: Rule; pattern: RegExp }> = [
  { rule: "PLAINTEXT_DATABASE_FALLBACK", pattern: /open_unencrypted|plaintext.{0,30}(database|sqlite)|fallback.{0,30}(unencrypted|plaintext)/i },
  { rule: "KEY_MATERIAL_IN_FRONTEND", pattern: /pragma\s+(key|cipher_key)|sqlcipher_key|encryption_key/i },
  { rule: "SENSITIVE_VALUE_LOGGING", pattern: /(console\.(log|warn|error)|tracing::|log::).{0,80}(passphrase|secret|db_key|encryption_key)/i },
  { rule: "RAW_SQL_COMMAND", pattern: /(invoke|command).{0,80}(execute_sql|raw_sql|run_query)/i },
  { rule: "DESTRUCTIVE_DATABASE_RECREATE", pattern: /(remove_file|delete_file).{0,80}(\.db|database)|delete_and_recreate/i }
];

export function scanSourceContent(source: string): Finding[] {
  const findings: Finding[] = [];
  source.split(/\r?\n/).forEach((line, index) => {
    for (const { rule, pattern } of RULES) {
      if (pattern.test(line)) findings.push({ rule, line: index + 1, snippet: line.trim() });
    }
  });
  return findings;
}
