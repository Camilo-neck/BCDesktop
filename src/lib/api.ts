// Typed wrappers over the Tauri commands in src-tauri/src/commands.
import { invoke } from "@tauri-apps/api/core";
import { commandLogEntry, type CommandTiming } from "./diagnostics";
import { useUi } from "./store";
import type {
  AppInfo,
  CareerRef,
  ClientLogLevel,
  Course,
  CourseSummary,
  CoreError,
  CurriculumGraph,
  DropdownOption,
  FetchReport,
  GenerateRequest,
  GenerateResult,
  GoogleAccount,
  Library,
  PlanSummary,
  Progress,
  Professor,
  Projection,
  Schedule,
  Selection,
  StoredHistory,
  Term,
} from "./types";

export class ApiError extends Error {
  kind: string;
  constructor(e: CoreError) {
    super(e.message);
    this.kind = e.kind;
  }
}

/** Commands that report progress through `bc://progress`, and the task they report as. */
const LONG_TASKS: Partial<Record<string, Progress["task"]>> = {
  library_fetch: "courses",
  library_refresh: "courses",
  plan_fetch: "plan",
  google_export: "google",
};

/** Commands that stay open while the student acts outside the app: a save dialog, the Google sign-in page. */
const USER_WAIT_COMMANDS = new Set(["diagnostics_export", "google_connect"]);

function commandTiming(cmd: string): CommandTiming {
  if (USER_WAIT_COMMANDS.has(cmd)) return "user_wait";
  return cmd in LONG_TASKS ? "long_task" : "work";
}

export const isTauri = () => typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

/** Remove the indicator if it still shows the starting state of `task` (no event ever arrived). */
function clearIfStarting(task: Progress["task"]) {
  const { progress, setProgress } = useUi.getState();
  if (progress?.task === task && progress.total === 0) setProgress(null);
}

/** In the browser (`npm run dev` outside Tauri) the commands are answered by `dev/mock.ts`. */
const usesMock = () => import.meta.env.DEV && !isTauri();

async function send<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (usesMock()) {
    const { mockInvoke } = await import("../dev/mock");
    return mockInvoke<T>(cmd, args);
  }
  return invoke<T>(cmd, args);
}

const toCoreError = (e: unknown): CoreError =>
  e && typeof e === "object" && "message" in e ? (e as CoreError) : { kind: "external", message: String(e) };

/** Add a line to the app's log file. It never throws: failing to log must not break what was being logged. */
export function logClient(level: ClientLogLevel, message: string) {
  send<void>("diagnostics_log", { level, message }).catch(() => undefined);
}

/** Write down how `cmd` ended when it failed or took long. Every command passes through here. */
function logOutcome(cmd: string, startedAt: number, failure?: CoreError) {
  const entry = commandLogEntry(cmd, performance.now() - startedAt, commandTiming(cmd), failure);
  if (entry) logClient(entry.level, entry.message);
}

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const task = LONG_TASKS[cmd];
  const startedAt = performance.now();
  try {
    // Show the indicator at once: the first progress event can take seconds while the SIA sessions open.
    // The mock sends no progress events, so there it would never go away.
    if (task && !usesMock()) useUi.getState().setProgress({ task, done: 0, total: 0, current: "" });
    const result = await send<T>(cmd, args);
    // A task with nothing to do finishes without any event.
    if (task) clearIfStarting(task);
    logOutcome(cmd, startedAt);
    return result;
  } catch (e) {
    // A task that fails midway never sends its final progress event: clear the indicator here.
    if (task) useUi.getState().setProgress(null);
    const failure = toCoreError(e);
    logOutcome(cmd, startedAt, failure);
    throw new ApiError(failure);
  }
}

export const api = {
  appInfo: () => call<AppInfo>("app_info"),
  settings: () => call<Record<string, unknown>>("settings_get"),
  setSetting: (key: string, value: unknown) => call<void>("settings_set", { key, value }),
  clearCache: () => call<number>("cache_clear"),
  resetData: (includeSettings: boolean) => call<void>("data_reset", { includeSettings }),
  /** Resolves to the path of the saved report, or `null` when the save dialog was closed. */
  exportDiagnostics: () => call<string | null>("diagnostics_export"),

  levels: (force = false) => call<DropdownOption[]>("catalog_levels", { force }),
  campuses: (level: string, force = false) => call<DropdownOption[]>("catalog_campuses", { level, force }),
  faculties: (level: string, campus: string, force = false) =>
    call<DropdownOption[]>("catalog_faculties", { level, campus, force }),
  plans: (level: string, campus: string, faculty: string, force = false) =>
    call<DropdownOption[]>("catalog_plans", { level, campus, faculty, force }),
  catalogCourses: (career: CareerRef, force = false) =>
    call<{ career: CareerRef; courses: CourseSummary[] }>("catalog_courses", { career, force }),
  cancel: () => call<void>("sia_cancel"),

  library: () => call<Library>("library_list"),
  fetchCourses: (career: CareerRef, codes: string[]) => call<FetchReport>("library_fetch", { career, codes }),
  refreshCourses: (codes?: string[]) => call<FetchReport>("library_refresh", { codes: codes ?? null }),
  saveManualCourse: (course: Course) => call<Library>("library_save_manual", { course }),
  removeCourse: (code: string) => call<Library>("library_remove", { code }),
  setCourseColor: (code: string, color: string) => call<void>("library_set_color", { code, color }),
  setByActivity: (code: string, byActivity: boolean) => call<void>("library_set_by_activity", { code, byActivity }),
  toggleFavorite: (selection: Selection) => call<boolean>("favorites_toggle", { selection }),

  schedules: () => call<Schedule[]>("schedules_list"),
  createSchedule: (name: string) => call<Schedule>("schedule_create", { name }),
  saveSchedule: (schedule: Schedule) => call<Schedule>("schedule_save", { schedule }),
  duplicateSchedule: (id: string) => call<Schedule>("schedule_duplicate", { id }),
  deleteSchedule: (id: string) => call<void>("schedule_delete", { id }),
  reorderSchedules: (ids: string[]) => call<void>("schedules_reorder", { ids }),
  generate: (request: GenerateRequest) => call<GenerateResult>("schedules_generate", { request }),

  parseHistory: (text: string) => call<StoredHistory>("history_parse", { text }),
  latestHistory: () => call<StoredHistory | null>("history_latest"),
  clearHistory: () => call<void>("history_clear"),
  papaAfter: (papi: number, credits: number) => call<Projection>("calc_papa_after", { papi, credits }),
  papiFor: (target: number, credits: number) => call<Projection>("calc_papi_for", { target, credits }),
  maxPapa: () => call<Projection>("calc_max_papa"),

  downloadedPlans: () =>call<PlanSummary[]>("plans_list"),
  fetchPlan: (career: CareerRef) => call<PlanSummary>("plan_fetch", { career }),
  deletePlan: (careerKey: string) => call<void>("plan_delete", { careerKey }),
  planGraph: (careerKey: string, options: { hideLeveling: boolean; hideExternal: boolean }, withHistory: boolean) =>
    call<CurriculumGraph>("plan_graph", { careerKey, options, withHistory }),

  professor: (name: string) => call<Professor | null>("professor_lookup", { name }),
  inscriptionStats: (careerName: string, courseCode: string) =>
    call<unknown>("stats_inscriptions", { careerName, courseCode }),
  exportIcs: (scheduleId: string, term: Term, path: string) => call<string>("export_ics", { scheduleId, term, path }),
  googleStatus: () => call<GoogleAccount | null>("google_status"),
  googleConnect: () => call<GoogleAccount>("google_connect"),
  googleDisconnect: () => call<void>("google_disconnect"),
  googleExport: (scheduleId: string, term: Term) =>
    call<{ calendarId: string; created: number; failed: number }>("google_export", { scheduleId, term }),
};

export const errorMessage = (e: unknown) => (e instanceof Error ? e.message : String(e));
