//! Domain types shared by every module and sent to the UI as camelCase JSON.

use std::collections::HashSet;

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::text::normalize;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Day {
    Mon,
    Tue,
    Wed,
    Thu,
    Fri,
    Sat,
    Sun,
}

impl Day {
    pub const ALL: [Day; 7] = [
        Day::Mon,
        Day::Tue,
        Day::Wed,
        Day::Thu,
        Day::Fri,
        Day::Sat,
        Day::Sun,
    ];

    /// 0 = Monday … 6 = Sunday.
    pub fn index(self) -> usize {
        self as usize
    }

    pub fn from_spanish(s: &str) -> Option<Day> {
        Some(match normalize(s).as_str() {
            "LUNES" => Day::Mon,
            "MARTES" => Day::Tue,
            "MIERCOLES" => Day::Wed,
            "JUEVES" => Day::Thu,
            "VIERNES" => Day::Fri,
            "SABADO" => Day::Sat,
            "DOMINGO" => Day::Sun,
            _ => return None,
        })
    }

    pub fn spanish(self) -> &'static str {
        [
            "Lunes",
            "Martes",
            "Miércoles",
            "Jueves",
            "Viernes",
            "Sábado",
            "Domingo",
        ][self.index()]
    }

    pub fn ical(self) -> &'static str {
        ["MO", "TU", "WE", "TH", "FR", "SA", "SU"][self.index()]
    }

    pub fn chrono(self) -> chrono::Weekday {
        use chrono::Weekday::*;
        [Mon, Tue, Wed, Thu, Fri, Sat, Sun][self.index()]
    }
}

/// One weekly meeting of a group. Times are minutes since midnight, `end` exclusive.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub day: Day,
    pub start: u16,
    pub end: u16,
    #[serde(default)]
    pub room: String,
}

impl Session {
    pub fn overlaps(&self, other: &Session) -> bool {
        self.day == other.day && self.start < other.end && other.start < self.end
    }

    pub fn duration(&self) -> u16 {
        self.end.saturating_sub(self.start)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    /// Stable key inside its course: the SIA group number ("1", "SUMA-02", "33C").
    pub id: String,
    /// Full SIA label, e.g. "(1) Grupo 1 - BIOLOGIA".
    pub label: String,
    /// Activity its classes belong to ("Taller"), or empty when they span several or the SIA
    /// did not name it.
    #[serde(default)]
    pub activity: String,
    #[serde(default)]
    pub professors: Vec<String>,
    #[serde(default)]
    pub faculty: String,
    #[serde(default)]
    pub sessions: Vec<Session>,
    #[serde(default)]
    pub duration: String,
    #[serde(default)]
    pub shift: String,
    /// `None` when the SIA does not publish spots for the group.
    #[serde(default)]
    pub spots: Option<u32>,
    #[serde(default)]
    pub starts_on: Option<NaiveDate>,
    #[serde(default)]
    pub ends_on: Option<NaiveDate>,
}

impl Group {
    /// Add the classes, professors and dates of `part`, another activity of this same group.
    fn absorb(&mut self, part: Group) {
        if self.activity != part.activity {
            self.activity.clear();
        }
        self.sessions.extend(part.sessions);
        self.sessions.sort_by_key(|s| (s.day, s.start));
        for professor in part.professors {
            if !self.professors.contains(&professor) {
                self.professors.push(professor);
            }
        }
        for (field, value) in [
            (&mut self.faculty, part.faculty),
            (&mut self.duration, part.duration),
            (&mut self.shift, part.shift),
        ] {
            if field.is_empty() {
                *field = value;
            }
        }
        // A student enrolls in every activity at once, so the fullest one sets the limit.
        self.spots = self.spots.into_iter().chain(part.spots).min();
        self.starts_on = self.starts_on.into_iter().chain(part.starts_on).min();
        self.ends_on = self.ends_on.into_iter().chain(part.ends_on).max();
    }
}

/// Separates the rooms of a class that changes room during the semester.
const ROOM_SEPARATOR: &str = " / ";

/// Undo how the SIA splits a group. It lists a course by activity (workshop, lecture,
/// laboratory) and repeats every group under each one, with only that activity's classes; and
/// when the semester is published in two periods, it repeats the class in each. The result has
/// one entry per group id, in order of first appearance, and one session per weekly class.
pub fn join_group_parts(groups: Vec<Group>) -> Vec<Group> {
    let mut joined: Vec<Group> = Vec::with_capacity(groups.len());
    for part in groups {
        match joined.iter_mut().find(|g| g.id == part.id) {
            Some(group) => group.absorb(part),
            None => joined.push(part),
        }
    }
    for group in &mut joined {
        group.sessions = join_repeated_classes(std::mem::take(&mut group.sessions));
    }
    joined
}

/// Between the group and the activity in the id of one activity of a group: "1 · Taller".
const ACTIVITY_SEPARATOR: &str = " · ";
/// Between the activities of a selection that takes them from different groups:
/// "1 · Taller + 5 · Laboratorio". `src/lib/activities.ts` writes and reads the same ids.
const CHOICE_SEPARATOR: &str = " + ";

/// The groups of a course as one entry per group and activity, so each activity can be chosen on
/// its own. Empty when there is nothing to choose apart: no group has two activities, or the
/// course was saved before their names were kept.
pub fn split_by_activity(parts: &[Group]) -> Vec<Group> {
    if parts.iter().any(|p| p.activity.is_empty()) {
        return Vec::new();
    }
    let groups: HashSet<&str> = parts.iter().map(|p| p.id.as_str()).collect();
    let activities = join_group_parts(
        parts
            .iter()
            .map(|p| Group {
                id: format!("{}{ACTIVITY_SEPARATOR}{}", p.id, p.activity),
                ..p.clone()
            })
            .collect(),
    );
    if activities.len() == groups.len() {
        return Vec::new();
    }
    activities
}

/// The activities listed in `choice` as one group, skipping those no longer offered.
pub fn join_choice(choice: &str, activities: &[Group]) -> Option<Group> {
    let chosen = choice
        .split(CHOICE_SEPARATOR)
        .filter_map(|id| activities.iter().find(|a| a.id == id))
        .map(|a| Group {
            id: choice.to_owned(),
            ..a.clone()
        })
        .collect();
    join_group_parts(chosen).pop()
}

/// Keep one session per day and time, with every room it is held in.
fn join_repeated_classes(sessions: Vec<Session>) -> Vec<Session> {
    let mut joined: Vec<Session> = Vec::with_capacity(sessions.len());
    for session in sessions {
        let time = (session.day, session.start, session.end);
        match joined.iter_mut().find(|s| (s.day, s.start, s.end) == time) {
            Some(class) => add_room(&mut class.room, &session.room),
            None => joined.push(session),
        }
    }
    joined
}

fn add_room(rooms: &mut String, room: &str) {
    if room.is_empty() || rooms.split(ROOM_SEPARATOR).any(|known| known == room) {
        return;
    }
    if !rooms.is_empty() {
        rooms.push_str(ROOM_SEPARATOR);
    }
    rooms.push_str(room);
}

impl Group {
    pub fn professor_line(&self) -> String {
        if self.professors.is_empty() {
            "No informado".into()
        } else {
            self.professors.join(", ")
        }
    }

    pub fn has_spots(&self) -> bool {
        self.spots.is_none_or(|s| s > 0)
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Typology {
    FundObligatoria,
    FundOptativa,
    DiscObligatoria,
    DiscOptativa,
    LibreEleccion,
    Nivelacion,
    TrabajoGrado,
    Other,
}

impl Typology {
    pub fn parse(s: &str) -> Typology {
        let n = normalize(s);
        let has = |w: &str| n.contains(w);
        if has("NIVELACION") {
            Typology::Nivelacion
        } else if has("TRABAJO DE GRADO") {
            Typology::TrabajoGrado
        } else if has("LIBRE") {
            Typology::LibreEleccion
        } else if has("FUND") {
            if has("OPTATIVA") {
                Typology::FundOptativa
            } else {
                Typology::FundObligatoria
            }
        } else if has("DISCIPLINAR") || has("PROFESIONAL") {
            if has("OPTATIVA") {
                Typology::DiscOptativa
            } else {
                Typology::DiscObligatoria
            }
        } else {
            Typology::Other
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Typology::FundObligatoria => "FUND. OBLIGATORIA",
            Typology::FundOptativa => "FUND. OPTATIVA",
            Typology::DiscObligatoria => "DISCIPLINAR OBLIGATORIA",
            Typology::DiscOptativa => "DISCIPLINAR OPTATIVA",
            Typology::LibreEleccion => "LIBRE ELECCIÓN",
            Typology::Nivelacion => "NIVELACIÓN",
            Typology::TrabajoGrado => "TRABAJO DE GRADO",
            Typology::Other => "OTRA",
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum CourseSource {
    #[default]
    Sia,
    Manual,
}

/// The four dropdown values that identify a study plan in the SIA catalog, plus how
/// it was looked up. `key` is the familiar "level-campus-faculty-plan" search code.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CareerRef {
    pub level: String,
    pub campus: String,
    pub faculty: String,
    pub plan: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub electives: bool,
}

impl CareerRef {
    pub fn key(&self) -> String {
        format!(
            "{}-{}-{}-{}{}",
            self.level,
            self.campus,
            self.faculty,
            self.plan,
            if self.electives { "-E" } else { "" }
        )
    }

    /// Build from a legacy search code such as "0-2-8-3".
    pub fn from_search_code(code: &str, electives: bool) -> Option<CareerRef> {
        let parts: Vec<&str> = code.split('-').collect();
        if parts.len() != 4 || parts.iter().any(|p| p.parse::<u32>().is_err()) {
            return None;
        }
        Some(CareerRef {
            level: parts[0].into(),
            campus: parts[1].into(),
            faculty: parts[2].into(),
            plan: parts[3].into(),
            name: String::new(),
            electives,
        })
    }
}

/// A row of the catalog table, before the course page is opened.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CourseSummary {
    pub code: String,
    pub name: String,
    pub credits: Option<u8>,
    pub typology: Typology,
    /// Position of the row in the SIA table; needed to open the course page.
    pub row: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Course {
    pub code: String,
    pub name: String,
    pub credits: u8,
    pub typology: Typology,
    pub groups: Vec<Group>,
    pub fetched_at: DateTime<Utc>,
    #[serde(default)]
    pub source: CourseSource,
    #[serde(default)]
    pub career: Option<CareerRef>,
}

impl Course {
    pub fn group(&self, id: &str) -> Option<&Group> {
        self.groups.iter().find(|g| g.id == id)
    }

    pub fn available_spots(&self) -> u32 {
        self.groups.iter().filter_map(|g| g.spots).sum()
    }

    pub fn title(&self) -> String {
        format!("{} ({})", self.name, self.code)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrereqRef {
    pub code: String,
    pub name: String,
}

/// Kind letters used by the SIA for prerequisite conditions.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Condition {
    pub number: u32,
    /// M, O, A, I, E, D or Y.
    pub kind: String,
    /// `true` when every listed course is required ("¿Todas? [S]").
    pub all: bool,
    /// How many of the listed courses are required when `all` is false.
    pub required: Option<u32>,
    pub courses: Vec<PrereqRef>,
}

impl Condition {
    pub fn is_corequisite(&self) -> bool {
        matches!(self.kind.as_str(), "I" | "E" | "D")
    }

    pub fn needed(&self) -> usize {
        if self.all {
            self.courses.len()
        } else {
            self.required
                .map(|r| r as usize)
                .unwrap_or(1)
                .min(self.courses.len())
        }
    }

    pub fn description(&self) -> &'static str {
        match self.kind.as_str() {
            "M" => "No se puede matricular sin superar el prerrequisito",
            "O" => "Se puede matricular, pero no ser calificada sin superar el prerrequisito",
            "A" => "Anulación por incompatibilidad si no se supera la asignatura llave",
            "I" => "Asignaturas incluyentes",
            "E" => "Asignaturas excluyentes",
            "D" => "Diferido",
            _ => "Sin descripción",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoursePrereqs {
    pub code: String,
    pub name: String,
    pub credits: u8,
    pub typology: Typology,
    pub conditions: Vec<Condition>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typologies_from_sia_labels() {
        assert_eq!(
            Typology::parse("FUND. OBLIGATORIA (B)"),
            Typology::FundObligatoria
        );
        assert_eq!(
            Typology::parse(" DISCIPLINAR OPTATIVA"),
            Typology::DiscOptativa
        );
        assert_eq!(
            Typology::parse("LIBRE ELECCIÓN (L)"),
            Typology::LibreEleccion
        );
        assert_eq!(Typology::parse("NIVELACIÓN"), Typology::Nivelacion);
    }

    fn activity(id: &str, day: Day, spots: Option<u32>) -> Group {
        Group {
            id: id.into(),
            label: format!("({id}) Grupo {id}"),
            activity: String::new(),
            professors: vec!["Ana".into()],
            faculty: String::new(),
            sessions: vec![Session {
                day,
                start: 420,
                end: 540,
                room: String::new(),
            }],
            duration: String::new(),
            shift: String::new(),
            spots,
            starts_on: None,
            ends_on: None,
        }
    }

    #[test]
    fn activities_of_a_group_become_one_group() {
        let mut lab = activity("1", Day::Mon, Some(2));
        lab.professors = vec!["Ana".into(), "Luis".into()];
        lab.faculty = "FACULTAD DE CIENCIAS".into();
        lab.starts_on = NaiveDate::from_ymd_opt(2026, 8, 24);
        let groups = join_group_parts(vec![
            activity("1", Day::Thu, Some(5)),
            activity("2", Day::Tue, None),
            lab,
        ]);

        let ids: Vec<_> = groups.iter().map(|g| g.id.as_str()).collect();
        assert_eq!(ids, ["1", "2"]);
        let days: Vec<_> = groups[0].sessions.iter().map(|s| s.day).collect();
        assert_eq!(days, [Day::Mon, Day::Thu]);
        assert_eq!(groups[0].professors, ["Ana", "Luis"]);
        assert_eq!(groups[0].faculty, "FACULTAD DE CIENCIAS");
        assert_eq!(groups[0].spots, Some(2));
        assert_eq!(groups[0].starts_on, NaiveDate::from_ymd_opt(2026, 8, 24));
        assert_eq!(groups[1], activity("2", Day::Tue, None));
    }

    fn named(id: &str, name: &str, day: Day) -> Group {
        Group {
            activity: name.into(),
            ..activity(id, day, None)
        }
    }

    #[test]
    fn groups_split_by_activity_only_when_some_group_has_two() {
        let parts = [
            named("1", "Taller", Day::Mon),
            named("2", "Taller", Day::Tue),
            named("1", "Laboratorio", Day::Wed),
            // The same activity published in two periods stays one entry.
            named("1", "Laboratorio", Day::Wed),
        ];
        let split = split_by_activity(&parts);
        let ids: Vec<_> = split.iter().map(|g| g.id.as_str()).collect();
        assert_eq!(ids, ["1 · Taller", "2 · Taller", "1 · Laboratorio"]);
        assert_eq!(split[2].sessions.len(), 1);

        assert!(split_by_activity(&parts[..2]).is_empty());
        let unnamed = [activity("1", Day::Mon, None), activity("1", Day::Tue, None)];
        assert!(split_by_activity(&unnamed).is_empty());
    }

    #[test]
    fn a_choice_joins_activities_of_different_groups() {
        let activities = split_by_activity(&[
            named("1", "Taller", Day::Mon),
            named("1", "Laboratorio", Day::Wed),
            named("5", "Laboratorio", Day::Fri),
        ]);
        let choice = "1 · Taller + 5 · Laboratorio";
        let group = join_choice(choice, &activities).unwrap();
        assert_eq!(group.id, choice);
        assert_eq!(group.activity, "");
        let days: Vec<_> = group.sessions.iter().map(|s| s.day).collect();
        assert_eq!(days, [Day::Mon, Day::Fri]);

        // Group 9 was withdrawn: the rest of the choice still stands.
        let partial = join_choice("1 · Taller + 9 · Laboratorio", &activities).unwrap();
        assert_eq!(partial.sessions.len(), 1);
        assert_eq!(join_choice("9 · Taller", &activities), None);
    }

    fn rooms_of_repeated_class(rooms: &[&str]) -> Vec<String> {
        let mut group = activity("1", Day::Tue, None);
        let class = group.sessions[0].clone();
        group.sessions = rooms
            .iter()
            .map(|room| Session {
                room: (*room).into(),
                ..class.clone()
            })
            .collect();
        let joined = join_group_parts(vec![group]);
        joined[0].sessions.iter().map(|s| s.room.clone()).collect()
    }

    #[test]
    fn a_class_repeated_per_period_appears_once() {
        assert_eq!(rooms_of_repeated_class(&["Lab", "Lab"]), ["Lab"]);
        assert_eq!(rooms_of_repeated_class(&["Lab", ""]), ["Lab"]);
        assert_eq!(rooms_of_repeated_class(&["", "Lab"]), ["Lab"]);
        assert_eq!(
            rooms_of_repeated_class(&["Lab", "Aula", "Lab"]),
            ["Lab / Aula"]
        );
    }

    #[test]
    fn classes_at_different_times_are_kept_apart() {
        let mut group = activity("1", Day::Tue, None);
        let mut longer = group.sessions[0].clone();
        longer.end += 60;
        group.sessions.push(longer);
        assert_eq!(join_group_parts(vec![group.clone()]), [group]);
    }

    #[test]
    fn joining_parts_twice_changes_nothing() {
        let once = join_group_parts(vec![
            activity("1", Day::Thu, Some(5)),
            activity("1", Day::Mon, None),
        ]);
        assert_eq!(join_group_parts(once.clone()), once);
    }

    #[test]
    fn days_from_spanish() {
        assert_eq!(Day::from_spanish("MIÉRCOLES"), Some(Day::Wed));
        assert_eq!(Day::from_spanish("sabado"), Some(Day::Sat));
        assert_eq!(Day::from_spanish("x"), None);
    }

    #[test]
    fn career_keys_round_trip() {
        let c = CareerRef::from_search_code("0-2-8-3", false).unwrap();
        assert_eq!(c.key(), "0-2-8-3");
        assert!(CareerRef::from_search_code("0-2-8", false).is_none());
    }
}
