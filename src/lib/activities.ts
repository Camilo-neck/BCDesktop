// Choosing the groups of a course activity by activity (workshop, lecture, laboratory).
// A schedule still holds one selection per course; its group id names either a whole group ("1")
// or the chosen activities ("1 · Taller + 5 · Laboratorio"). Pure helpers, no React.
import { DAYS, type Group, type LibraryCourse } from "./types";

// Same separators as `split_by_activity` and `join_choice` in crates/bc-core/src/model.rs: keep
// both sides in step, exports read these ids there.
const ACTIVITY_SEPARATOR = " · ";
const CHOICE_SEPARATOR = " + ";

const activityId = (groupId: string, activity: string) => `${groupId}${ACTIVITY_SEPARATOR}${activity}`;

/** The SIA groups a selection takes its classes from: "1 · Taller + 5 · Laboratorio" gives 1 and 5. */
export function sourceGroups(groupId: string): string[] {
  return [...new Set(groupId.split(CHOICE_SEPARATOR).map((id) => id.split(ACTIVITY_SEPARATOR)[0]))];
}

/** Activity names of a course, in the order the SIA lists them. */
export function activityNames(item: LibraryCourse): string[] {
  return [...new Set(item.activities.map((a) => a.activity))];
}

/** The activities a selection includes: all those of a whole group, or the ones it lists. */
export function chosenActivities(item: LibraryCourse, groupId: string | undefined): Group[] {
  if (groupId === undefined) return [];
  const ids = new Set(groupId.split(CHOICE_SEPARATOR));
  return item.activities.filter((a) => ids.has(a.id) || a.id === activityId(groupId, a.activity));
}

/** Activities of the course the selection has no group for. A whole group is never incomplete. */
export function missingActivities(item: LibraryCourse, groupId: string): string[] {
  if (item.course.groups.some((g) => g.id === groupId)) return [];
  const chosen = new Set(chosenActivities(item, groupId).map((a) => a.activity));
  return activityNames(item).filter((name) => !chosen.has(name));
}

/** The whole group that `chosen` is exactly, or the list of its activities. */
function choiceId(item: LibraryCourse, chosen: Group[]): string | null {
  if (chosen.length === 0) return null;
  const ids = chosen.map((a) => a.id).join(CHOICE_SEPARATOR);
  const whole = item.course.groups.find((g) => chosenActivities(item, g.id).map((a) => a.id).join(CHOICE_SEPARATOR) === ids);
  return whole?.id ?? ids;
}

/** Selection after pressing `activity`: it replaces the chosen one of its kind, or is taken off
 *  if it was already chosen. Null when nothing is left. */
export function toggleActivity(item: LibraryCourse, groupId: string | undefined, activity: Group): string | null {
  const chosen = new Set(chosenActivities(item, groupId).map((a) => a.id));
  const next = item.activities.filter((a) => (a.activity === activity.activity ? a.id === activity.id && !chosen.has(a.id) : chosen.has(a.id)));
  return choiceId(item, next);
}

/** The only group the selection takes activities from, if it doesn't mix several. */
export function wholeGroupOf(item: LibraryCourse, groupId: string): string | null {
  const sources = sourceGroups(groupId);
  return sources.length === 1 && item.course.groups.some((g) => g.id === sources[0]) ? sources[0] : null;
}

const known = <T,>(values: (T | null)[]) => values.filter((v): v is T => v !== null);

/** Several activities as one group, so the rest of the planner treats them like any other. */
function joinActivities(id: string, chosen: Group[]): Group {
  const dates = (pick: (g: Group) => string | null) => known(chosen.map(pick)).sort();
  const spots = known(chosen.map((g) => g.spots));
  return {
    ...chosen[0],
    id,
    label: [...new Set(chosen.map((g) => g.label))].join(CHOICE_SEPARATOR),
    activity: "",
    professors: [...new Set(chosen.flatMap((g) => g.professors))],
    sessions: chosen.flatMap((g) => g.sessions).sort((a, b) => DAYS.indexOf(a.day) - DAYS.indexOf(b.day) || a.start - b.start),
    spots: spots.length ? Math.min(...spots) : null,
    startsOn: dates((g) => g.startsOn)[0] ?? null,
    endsOn: dates((g) => g.endsOn).at(-1) ?? null,
  };
}

/** The group a selection names. Activities no longer offered are skipped. */
export function findGroup(item: LibraryCourse, groupId: string): Group | undefined {
  const whole = item.course.groups.find((g) => g.id === groupId);
  if (whole) return whole;
  const chosen = chosenActivities(item, groupId);
  if (chosen.length === 0) return undefined;
  return chosen.length === 1 && chosen[0].id === groupId ? chosen[0] : joinActivities(groupId, chosen);
}
