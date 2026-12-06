import { spawn, type ChildProcess, type SpawnOptions } from "node:child_process";
import { redactText } from "./logger.ts";

export interface RunOptions {
  timeoutMs?: number;
  signal?: AbortSignal;
  /** Stdout is collected up to this many bytes; more is an error. */
  maxStdoutBytes?: number;
  env?: NodeJS.ProcessEnv;
}

export interface RunResult {
  code: number | null;
  signal: NodeJS.Signals | null;
  stdout: string;
  stderr: string;
}

export class ProcessError extends Error {
  override name = "ProcessError";
  readonly code: number | null;
  readonly stderr: string;
  readonly reason: "exit" | "timeout" | "aborted" | "spawn" | "output";

  constructor(message: string, reason: ProcessError["reason"], code: number | null = null, stderr = "") {
    super(message);
    this.reason = reason;
    this.code = code;
    this.stderr = stderr;
  }
}

/** Keeps only the last `limit` characters, so a chatty tool cannot grow memory without bound. */
export class Tail {
  private value = "";
  private readonly limit: number;

  constructor(limit = 8192) {
    this.limit = limit;
  }

  push(chunk: string) {
    this.value = (this.value + chunk).slice(-this.limit);
  }

  toString() { return redactText(this.value); }
}

const spawnDefaults: SpawnOptions = {
  shell: false,
  windowsHide: true,
  // A new process group lets us stop helpers the tool starts (yt-dlp runs Deno and FFmpeg).
  detached: process.platform !== "win32",
};

/** Sends SIGTERM to the child's process group, then SIGKILL if it is still running after `graceMs`. */
export function terminate(child: ChildProcess, graceMs = 2000) {
  if (child.exitCode !== null || child.signalCode !== null) return Promise.resolve();
  const exited = new Promise<void>((done) => child.once("exit", () => done()));
  const signal = (name: NodeJS.Signals) => {
    try {
      if (child.pid && spawnDefaults.detached) process.kill(-child.pid, name);
      else child.kill(name);
    } catch {
      // Already gone.
    }
  };
  signal("SIGTERM");
  const timer = setTimeout(() => signal("SIGKILL"), graceMs);
  timer.unref();
  return exited.finally(() => clearTimeout(timer));
}

export interface StreamProcess {
  child: ChildProcess;
  stderr: Tail;
}

/**
 * Starts a long-running tool whose stdout is consumed as a stream, optionally reading another process's stdout.
 * Arguments are never passed through a shell.
 */
export function spawnStream(command: string, args: readonly string[], input?: NodeJS.ReadableStream): StreamProcess {
  const child = spawn(command, args, { ...spawnDefaults, stdio: [input ? "pipe" : "ignore", "pipe", "pipe"] });
  const stderr = new Tail();
  child.stderr?.setEncoding("utf8").on("data", (chunk: string) => stderr.push(chunk));
  if (input && child.stdin) {
    // The reader exiting first (stop, or a decode error) is expected; it is reported through its exit status.
    child.stdin.on("error", () => {});
    input.pipe(child.stdin);
  }
  return { child, stderr };
}

/** Runs a tool to completion and collects its output. */
export function run(command: string, args: readonly string[], options: RunOptions = {}): Promise<RunResult> {
  const { timeoutMs = 60_000, signal, maxStdoutBytes = 16 * 1024 * 1024, env } = options;
  return new Promise((resolve, reject) => {
    if (signal?.aborted) return reject(new ProcessError(`${command} was cancelled`, "aborted"));
    let child: ChildProcess;
    try {
      child = spawn(command, args, { ...spawnDefaults, stdio: ["ignore", "pipe", "pipe"], env: env ?? process.env });
    } catch (error) {
      return reject(new ProcessError(`Could not start ${command}: ${(error as Error).message}`, "spawn"));
    }
    const chunks: Buffer[] = [];
    let size = 0;
    const stderr = new Tail();
    let failure: ProcessError | undefined;
    const stop = (error: ProcessError) => {
      failure ??= error;
      void terminate(child);
    };
    child.stdout!.on("data", (chunk: Buffer) => {
      size += chunk.length;
      if (size > maxStdoutBytes) stop(new ProcessError(`${command} produced too much output`, "output"));
      else chunks.push(chunk);
    });
    child.stderr!.setEncoding("utf8").on("data", (chunk: string) => stderr.push(chunk));
    const timer = setTimeout(() => stop(new ProcessError(`${command} timed out after ${Math.round(timeoutMs / 1000)}s`, "timeout")), timeoutMs);
    const abort = () => stop(new ProcessError(`${command} was cancelled`, "aborted"));
    signal?.addEventListener("abort", abort, { once: true });
    child.once("error", (error: NodeJS.ErrnoException) => {
      failure ??= new ProcessError(error.code === "ENOENT" ? `${command} is not installed or not on PATH` : `Could not run ${command}: ${error.message}`, "spawn");
    });
    child.once("close", (code, exitSignal) => {
      clearTimeout(timer);
      signal?.removeEventListener("abort", abort);
      if (failure) {
        const error = failure;
        reject(new ProcessError(error.message, error.reason, code, stderr.toString()));
        return;
      }
      resolve({ code, signal: exitSignal, stdout: Buffer.concat(chunks).toString("utf8"), stderr: stderr.toString() });
    });
  });
}
