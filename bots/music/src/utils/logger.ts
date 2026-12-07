export type LogLevel = "debug" | "info" | "warn" | "error";

const order: Record<LogLevel, number> = { debug: 10, info: 20, warn: 30, error: 40 };
const sensitiveKey = /(key|token|password|secret|cookie|authorization|header|invitation|signature|ticket)/i;
// Signed googlevideo query strings and bearer values are credentials in practice.
const sensitiveText = [
  /\bBearer\s+[A-Za-z0-9._~+/=-]+/gi,
  /https?:\/\/[^\s"']*googlevideo\.com[^\s"']*/gi,
  /([?&](?:sig|signature|lsig|n|pot|key|token)=)[^&\s"']+/gi,
];

export function redactText(value: string): string {
  return sensitiveText.reduce((text, pattern) => text.replace(pattern, (match, prefix?: string) =>
    typeof prefix === "string" && match.startsWith(prefix) ? `${prefix}[redacted]` : "[redacted]"), value);
}

function redact(value: unknown, depth = 0): unknown {
  if (value instanceof Error) return { name: value.name, message: redactText(value.message), ...(value.cause ? { cause: redact(value.cause, depth + 1) } : {}) };
  if (typeof value === "string") return redactText(value);
  if (!value || typeof value !== "object" || depth > 4) return value;
  if (Array.isArray(value)) return value.slice(0, 20).map((entry) => redact(entry, depth + 1));
  return Object.fromEntries(Object.entries(value).map(([key, entry]) =>
    [key, sensitiveKey.test(key) ? "[redacted]" : redact(entry, depth + 1)]));
}

export interface Logger {
  debug(message: string, context?: Record<string, unknown>): void;
  info(message: string, context?: Record<string, unknown>): void;
  warn(message: string, context?: Record<string, unknown>): void;
  error(message: string, context?: Record<string, unknown>): void;
  child(scope: string): Logger;
}

export interface LoggerOptions {
  level?: LogLevel;
  json?: boolean;
  write?: (line: string, level: LogLevel) => void;
}

const defaultWrite = (line: string, level: LogLevel) => {
  (level === "error" || level === "warn" ? process.stderr : process.stdout).write(line + "\n");
};

export function createLogger({ level = "info", json = false, write = defaultWrite }: LoggerOptions = {}, scope = "bot"): Logger {
  const log = (entryLevel: LogLevel, message: string, context?: Record<string, unknown>) => {
    if (order[entryLevel] < order[level]) return;
    const safe = context ? redact(context) as Record<string, unknown> : undefined;
    const time = new Date().toISOString();
    if (json) {
      write(JSON.stringify({ time, level: entryLevel, scope, message: redactText(message), ...safe }), entryLevel);
      return;
    }
    const details = safe && Object.keys(safe).length ? " " + JSON.stringify(safe) : "";
    write(`${time} ${entryLevel.toUpperCase().padEnd(5)} [${scope}] ${redactText(message)}${details}`, entryLevel);
  };
  return {
    debug: (message, context) => log("debug", message, context),
    info: (message, context) => log("info", message, context),
    warn: (message, context) => log("warn", message, context),
    error: (message, context) => log("error", message, context),
    child: (child) => createLogger({ level, json, write }, `${scope}:${child}`),
  };
}

export const silentLogger: Logger = {
  debug() {}, info() {}, warn() {}, error() {},
  child() { return silentLogger; },
};

export function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}
