// What the interface writes to the app's log file. The helpers are pure, so they can be tested
// once the frontend has a test runner; `installErrorReporting` is the only part with effects.
import type { ClientLogLevel, CoreError } from "./types";

export interface LogEntry {
  level: ClientLogLevel;
  message: string;
}

export type LogFn = (level: ClientLogLevel, message: string) => void;

/** A command that takes this long is written to the log even when it succeeds. */
const SLOW_COMMAND_MS = 1000;

/** Failures that point to a defect or to a change in the SIA, not to the student's input or network. */
const FAULT_KINDS = new Set(["storage", "sia_layout", "sia_state", "external"]);

/**
 * The log line for a finished command, or `null` when it is not worth keeping: a quick success, or
 * a task the student cancelled. Arguments and results are never part of it.
 */
export function commandLogEntry(cmd: string, elapsedMs: number, isLongTask: boolean, failure?: CoreError): LogEntry | null {
  const ms = Math.round(elapsedMs);
  if (failure) {
    if (failure.kind === "cancelled") return null;
    const level = FAULT_KINDS.has(failure.kind) ? "error" : "warn";
    return { level, message: `${cmd} failed after ${ms} ms (${failure.kind}): ${failure.message}` };
  }
  if (isLongTask || ms >= SLOW_COMMAND_MS) return { level: "info", message: `${cmd} finished in ${ms} ms` };
  return null;
}

/** Name, message and stack of anything that was thrown. WebKit leaves the message out of `stack`. */
export function describeError(error: unknown): string {
  if (!(error instanceof Error)) return String(error);
  const title = `${error.name}: ${error.message}`;
  if (!error.stack) return title;
  return error.stack.startsWith(title) ? error.stack : `${title}\n${error.stack}`;
}

/** Send to the log the errors nothing caught: without it they only reach a console nobody sees. */
export function installErrorReporting(log: LogFn) {
  let lastReported = "";
  const report = (source: string, error: unknown) => {
    const message = `${source}: ${describeError(error)}`;
    // A failing render or timer can repeat the same error many times a second.
    if (message === lastReported) return;
    lastReported = message;
    log("error", message);
  };
  window.addEventListener("error", (event) => report("uncaught error", event.error ?? event.message));
  window.addEventListener("unhandledrejection", (event) => report("unhandled rejection", event.reason));
}
