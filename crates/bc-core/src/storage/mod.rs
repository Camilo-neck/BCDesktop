//! Local persistence in one SQLite file.
//!
//! Replaces MongoDB (server) and `localStorage` (browser). Domain objects are
//! stored as JSON documents keyed by their natural id; the columns next to them
//! exist only for ordering and expiry. Migrations are versioned with
//! `PRAGMA user_version`.

use std::path::Path;

use chrono::{DateTime, Duration, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::academic::AcademicHistory;
use crate::error::Result;
use crate::model::{
    join_choice, join_group_parts, split_by_activity, Course, CoursePrereqs, CourseSource, Group,
};
use crate::scheduler::{Schedule, Selection};

const MIGRATIONS: &[&str] = &[
    // v1
    r#"
    CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
    CREATE TABLE courses (
        code TEXT PRIMARY KEY,
        data TEXT NOT NULL,
        color TEXT NOT NULL,
        added_at TEXT NOT NULL,
        updated_at TEXT NOT NULL
    );
    CREATE TABLE favorites (course_code TEXT NOT NULL, group_id TEXT NOT NULL, PRIMARY KEY (course_code, group_id));
    CREATE TABLE schedules (
        id TEXT PRIMARY KEY,
        position INTEGER NOT NULL,
        data TEXT NOT NULL
    );
    CREATE TABLE cache (key TEXT PRIMARY KEY, value TEXT NOT NULL, expires_at TEXT NOT NULL);
    CREATE TABLE histories (id INTEGER PRIMARY KEY AUTOINCREMENT, raw TEXT NOT NULL, parsed TEXT NOT NULL, created_at TEXT NOT NULL);
    CREATE TABLE prereqs (career_key TEXT PRIMARY KEY, career_name TEXT NOT NULL, data TEXT NOT NULL, fetched_at TEXT NOT NULL);
    "#,
    // v2: the student chooses the groups of this course activity by activity
    "ALTER TABLE courses ADD COLUMN by_activity INTEGER NOT NULL DEFAULT 0",
];

/// Colors assigned to new courses in order (same palette as the web app).
pub const PALETTE: [&str; 10] = [
    "#388e3c", "#1976d2", "#7b1fa2", "#d32f2f", "#f57c00", "#303f9f", "#00897b", "#c2185b",
    "#5d4037", "#0288d1",
];

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryCourse {
    pub course: Course,
    pub color: String,
    pub added_at: DateTime<Utc>,
    /// The same groups, one entry per activity, when the activities can be chosen apart.
    pub activities: Vec<Group>,
    /// The student chooses activity by activity instead of whole groups.
    pub by_activity: bool,
}

impl LibraryCourse {
    /// The group a selection names: one of the course, or the activities it lists.
    pub fn group(&self, id: &str) -> Option<Group> {
        self.course
            .group(id)
            .cloned()
            .or_else(|| join_choice(id, &self.activities))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredHistory {
    pub id: i64,
    pub history: AcademicHistory,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredPlan {
    pub career_key: String,
    pub career_name: String,
    pub courses: Vec<CoursePrereqs>,
    pub fetched_at: DateTime<Utc>,
}

/// How much the student has stored, without reading any of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DataCounts {
    pub courses: u32,
    pub schedules: u32,
    pub plans: u32,
    pub histories: u32,
}

pub struct Db {
    conn: Connection,
}

fn now() -> String {
    Utc::now().to_rfc3339()
}

fn parse_time(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s)
        .map(|d| d.with_timezone(&Utc))
        .unwrap_or_else(|_| Utc::now())
}

/// Let only the user's account read the database and the files SQLite keeps next to it: they hold
/// the academic history and, on systems without a keychain, the Google token.
#[cfg(unix)]
fn restrict_to_owner(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    const OWNER_ONLY: u32 = 0o600;
    // SQLite gives its new files the permissions of the database, so it has to be private first.
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(OWNER_ONLY)
        .open(path)?;
    for suffix in ["", "-wal", "-shm"] {
        let mut file = path.as_os_str().to_owned();
        file.push(suffix);
        if Path::new(&file).exists() {
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(OWNER_ONLY))?;
        }
    }
    Ok(())
}

/// On Windows the app data folder already belongs to the user's account only.
#[cfg(not(unix))]
fn restrict_to_owner(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

/// Delete every academic history but the last one loaded, the only one the app reads.
fn keep_latest_history(conn: &Connection) -> Result<usize> {
    Ok(conn.execute(
        "DELETE FROM histories WHERE id < (SELECT MAX(id) FROM histories)",
        [],
    )?)
}

/// Build a library entry from a stored course, whose groups are kept as the SIA splits them.
/// Courses typed by the student are left as they wrote them.
fn library_course(
    data: &str,
    color: String,
    added_at: &str,
    by_activity: bool,
) -> Result<LibraryCourse> {
    let mut course: Course = serde_json::from_str(data)?;
    let mut activities = Vec::new();
    if course.source == CourseSource::Sia {
        activities = split_by_activity(&course.groups);
        course.groups = join_group_parts(course.groups);
    }
    Ok(LibraryCourse {
        course,
        color,
        added_at: parse_time(added_at),
        by_activity: by_activity && !activities.is_empty(),
        activities,
    })
}

impl Db {
    pub fn open(path: &Path) -> Result<Db> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        // Some file systems have no permissions to set (a USB drive): the app still has to open.
        if let Err(e) = restrict_to_owner(path) {
            log::warn!("database permissions not restricted: {e}");
        }
        Self::init(Connection::open(path)?)
    }

    pub fn in_memory() -> Result<Db> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Db> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        for (i, sql) in MIGRATIONS.iter().enumerate().skip(version as usize) {
            conn.execute_batch(&format!(
                "BEGIN; {sql}; PRAGMA user_version = {}; COMMIT;",
                i + 1
            ))?;
        }
        let db = Db { conn };
        // Versions up to 0.2.1 kept every history ever loaded.
        if keep_latest_history(&db.conn)? > 0 {
            db.scrub_or_warn();
        }
        Ok(db)
    }

    /// Leave no trace of deleted rows in the files. SQLite only marks their pages as free: rebuild
    /// the database without them, and empty the write-ahead log, which keeps its own copy.
    fn scrub(&self) -> Result<()> {
        self.conn
            .execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);")?;
        Ok(())
    }

    /// `scrub` for when deleting is a side effect: what the student asked for already worked.
    fn scrub_or_warn(&self) {
        if let Err(e) = self.scrub() {
            log::warn!("deleted data may remain in the database files: {e}");
        }
    }

    /// Number of migrations applied to this database.
    pub fn schema_version(&self) -> Result<i64> {
        Ok(self
            .conn
            .pragma_query_value(None, "user_version", |r| r.get(0))?)
    }

    /// Rows per table, counted without parsing them: it still answers when a stored document is damaged.
    pub fn data_counts(&self) -> Result<DataCounts> {
        let count = |table: &str| -> Result<u32> {
            Ok(self
                .conn
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))?)
        };
        Ok(DataCounts {
            courses: count("courses")?,
            schedules: count("schedules")?,
            plans: count("prereqs")?,
            histories: count("histories")?,
        })
    }

    // ------------------------------------------------------------- settings

    pub fn settings(&self) -> Result<serde_json::Map<String, Value>> {
        let mut stmt = self.conn.prepare("SELECT key, value FROM settings")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut out = serde_json::Map::new();
        for row in rows {
            let (k, v) = row?;
            out.insert(k, serde_json::from_str(&v).unwrap_or(Value::Null));
        }
        Ok(out)
    }

    pub fn setting<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let v: Option<String> = self
            .conn
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .optional()?;
        Ok(v.and_then(|s| serde_json::from_str(&s).ok()))
    }

    pub fn set_setting(&self, key: &str, value: &Value) -> Result<()> {
        if value.is_null() {
            self.conn
                .execute("DELETE FROM settings WHERE key = ?1", [key])?;
        } else {
            self.conn.execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, value.to_string()],
            )?;
        }
        Ok(())
    }

    // ---------------------------------------------------------------- cache

    pub fn cache_get<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let row: Option<(String, String)> = self
            .conn
            .query_row(
                "SELECT value, expires_at FROM cache WHERE key = ?1",
                [key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        match row {
            Some((v, exp)) if parse_time(&exp) > Utc::now() => Ok(serde_json::from_str(&v).ok()),
            _ => Ok(None),
        }
    }

    pub fn cache_put<T: Serialize>(&self, key: &str, value: &T, ttl: Duration) -> Result<()> {
        self.conn.execute(
            "INSERT INTO cache (key, value, expires_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, expires_at = excluded.expires_at",
            params![key, serde_json::to_string(value)?, (Utc::now() + ttl).to_rfc3339()],
        )?;
        Ok(())
    }

    pub fn cache_clear(&self) -> Result<usize> {
        Ok(self.conn.execute("DELETE FROM cache", [])?)
    }

    pub fn cache_purge_expired(&self) -> Result<usize> {
        Ok(self
            .conn
            .execute("DELETE FROM cache WHERE expires_at < ?1", [now()])?)
    }

    // -------------------------------------------------------------- courses

    pub fn library(&self) -> Result<Vec<LibraryCourse>> {
        let mut stmt = self.conn.prepare(
            "SELECT data, color, added_at, by_activity FROM courses ORDER BY added_at, code",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, bool>(3)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (data, color, added_at, by_activity) = row?;
            out.push(library_course(&data, color, &added_at, by_activity)?);
        }
        Ok(out)
    }

    /// Insert or refresh courses, keeping the color and the way of choosing groups of those
    /// already present.
    pub fn upsert_courses(&mut self, courses: &[Course]) -> Result<()> {
        let tx = self.conn.transaction()?;
        let count: i64 = tx.query_row("SELECT COUNT(*) FROM courses", [], |r| r.get(0))?;
        let mut next = count as usize;
        for c in courses {
            let exists: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM courses WHERE code = ?1)",
                [&c.code],
                |r| r.get(0),
            )?;
            let data = serde_json::to_string(c)?;
            if exists {
                tx.execute(
                    "UPDATE courses SET data = ?2, updated_at = ?3 WHERE code = ?1",
                    params![c.code, data, now()],
                )?;
            } else {
                let color = PALETTE[next % PALETTE.len()];
                next += 1;
                tx.execute(
                    "INSERT INTO courses (code, data, color, added_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?4)",
                    params![c.code, data, color, now()],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn set_course_color(&self, code: &str, color: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE courses SET color = ?2 WHERE code = ?1",
            params![code, color],
        )?;
        Ok(())
    }

    pub fn set_by_activity(&self, code: &str, by_activity: bool) -> Result<()> {
        self.conn.execute(
            "UPDATE courses SET by_activity = ?2 WHERE code = ?1",
            params![code, by_activity],
        )?;
        Ok(())
    }

    /// Remove a course and every selection of it in every schedule.
    pub fn remove_course(&mut self, code: &str) -> Result<()> {
        let mut schedules = self.schedules()?;
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM courses WHERE code = ?1", [code])?;
        tx.execute("DELETE FROM favorites WHERE course_code = ?1", [code])?;
        for (pos, s) in schedules.iter_mut().enumerate() {
            let before = s.selections.len();
            s.selections.retain(|x| x.course_code != code);
            if s.selections.len() != before {
                s.updated_at = Utc::now();
                tx.execute(
                    "UPDATE schedules SET data = ?2, position = ?3 WHERE id = ?1",
                    params![s.id, serde_json::to_string(&s)?, pos as i64],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    // ------------------------------------------------------------ favorites

    pub fn favorites(&self) -> Result<Vec<Selection>> {
        let mut stmt = self
            .conn
            .prepare("SELECT course_code, group_id FROM favorites")?;
        let rows = stmt.query_map([], |r| {
            Ok(Selection {
                course_code: r.get(0)?,
                group_id: r.get(1)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn toggle_favorite(&self, sel: &Selection) -> Result<bool> {
        let removed = self.conn.execute(
            "DELETE FROM favorites WHERE course_code = ?1 AND group_id = ?2",
            params![sel.course_code, sel.group_id],
        )?;
        if removed == 0 {
            self.conn.execute(
                "INSERT INTO favorites (course_code, group_id) VALUES (?1, ?2)",
                params![sel.course_code, sel.group_id],
            )?;
        }
        Ok(removed == 0)
    }

    // ------------------------------------------------------------ schedules

    pub fn schedules(&self) -> Result<Vec<Schedule>> {
        let mut stmt = self
            .conn
            .prepare("SELECT data FROM schedules ORDER BY position")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(serde_json::from_str(&row?)?);
        }
        Ok(out)
    }

    pub fn save_schedule(&self, s: &Schedule) -> Result<()> {
        let pos: i64 = self
            .conn
            .query_row(
                "SELECT position FROM schedules WHERE id = ?1",
                [&s.id],
                |r| r.get(0),
            )
            .optional()?
            .map_or_else(
                || {
                    self.conn.query_row(
                        "SELECT COALESCE(MAX(position) + 1, 0) FROM schedules",
                        [],
                        |r| r.get(0),
                    )
                },
                Ok,
            )?;
        self.conn.execute(
            "INSERT INTO schedules (id, position, data) VALUES (?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET data = excluded.data",
            params![s.id, pos, serde_json::to_string(s)?],
        )?;
        Ok(())
    }

    pub fn delete_schedule(&self, id: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM schedules WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn reorder_schedules(&mut self, ids: &[String]) -> Result<()> {
        let tx = self.conn.transaction()?;
        for (i, id) in ids.iter().enumerate() {
            tx.execute(
                "UPDATE schedules SET position = ?2 WHERE id = ?1",
                params![id, i as i64],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    // ------------------------------------------------------------ histories

    /// Store the history just loaded in place of the previous one.
    pub fn save_history(&mut self, raw: &str, h: &AcademicHistory) -> Result<StoredHistory> {
        let at = now();
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO histories (raw, parsed, created_at) VALUES (?1, ?2, ?3)",
            params![raw, serde_json::to_string(h)?, at],
        )?;
        let id = tx.last_insert_rowid();
        let replaced = keep_latest_history(&tx)?;
        tx.commit()?;
        if replaced > 0 {
            self.scrub_or_warn();
        }
        Ok(StoredHistory {
            id,
            history: h.clone(),
            created_at: parse_time(&at),
        })
    }

    pub fn latest_history(&self) -> Result<Option<StoredHistory>> {
        let row: Option<(i64, String, String)> = self
            .conn
            .query_row(
                "SELECT id, parsed, created_at FROM histories ORDER BY id DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        row.map(|(id, p, at)| {
            Ok(StoredHistory {
                id,
                history: serde_json::from_str(&p)?,
                created_at: parse_time(&at),
            })
        })
        .transpose()
    }

    pub fn delete_histories(&self) -> Result<()> {
        self.conn.execute("DELETE FROM histories", [])?;
        self.scrub()
    }

    // -------------------------------------------------------------- prereqs

    pub fn plan(&self, career_key: &str) -> Result<Option<StoredPlan>> {
        let row: Option<(String, String, String)> = self
            .conn
            .query_row(
                "SELECT career_name, data, fetched_at FROM prereqs WHERE career_key = ?1",
                [career_key],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        row.map(|(name, data, at)| {
            Ok(StoredPlan {
                career_key: career_key.into(),
                career_name: name,
                courses: serde_json::from_str(&data)?,
                fetched_at: parse_time(&at),
            })
        })
        .transpose()
    }

    pub fn plans(&self) -> Result<Vec<(String, String, DateTime<Utc>)>> {
        let mut stmt = self.conn.prepare(
            "SELECT career_key, career_name, fetched_at FROM prereqs ORDER BY fetched_at DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        let mut out = Vec::new();
        for r in rows {
            let (k, n, t) = r?;
            out.push((k, n, parse_time(&t)));
        }
        Ok(out)
    }

    pub fn save_plan(
        &self,
        career_key: &str,
        career_name: &str,
        courses: &[CoursePrereqs],
    ) -> Result<()> {
        self.conn.execute(
            "INSERT INTO prereqs (career_key, career_name, data, fetched_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(career_key) DO UPDATE SET career_name = excluded.career_name, data = excluded.data, fetched_at = excluded.fetched_at",
            params![career_key, career_name, serde_json::to_string(courses)?, now()],
        )?;
        Ok(())
    }

    pub fn delete_plan(&self, career_key: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM prereqs WHERE career_key = ?1", [career_key])?;
        Ok(())
    }

    /// Delete everything the student created. Settings survive unless `settings` is true.
    pub fn reset(&self, settings: bool) -> Result<()> {
        self.conn.execute_batch(
            "DELETE FROM courses; DELETE FROM favorites; DELETE FROM schedules; DELETE FROM cache; DELETE FROM histories; DELETE FROM prereqs;",
        )?;
        if settings {
            self.conn.execute("DELETE FROM settings", [])?;
        }
        self.scrub()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Typology;

    fn course(code: &str) -> Course {
        Course {
            code: code.into(),
            name: code.into(),
            credits: 3,
            typology: Typology::Other,
            groups: vec![],
            fetched_at: Utc::now(),
            source: CourseSource::Sia,
            career: None,
        }
    }

    #[test]
    fn data_counts_work_on_rows_that_cannot_be_parsed() {
        let mut db = Db::in_memory().unwrap();
        db.upsert_courses(&[course("1000001"), course("1000002")])
            .unwrap();
        db.conn
            .execute(
                "UPDATE courses SET data = 'not json' WHERE code = '1000001'",
                [],
            )
            .unwrap();
        assert!(db.library().is_err());
        assert_eq!(
            db.data_counts().unwrap(),
            DataCounts {
                courses: 2,
                schedules: 0,
                plans: 0,
                histories: 0,
            }
        );
    }

    #[test]
    fn a_new_database_has_every_migration_applied() {
        let db = Db::in_memory().unwrap();
        assert_eq!(db.schema_version().unwrap(), MIGRATIONS.len() as i64);
    }

    #[test]
    fn courses_keep_color_and_cascade_delete() {
        let mut db = Db::in_memory().unwrap();
        db.upsert_courses(&[course("A"), course("B")]).unwrap();
        db.set_course_color("A", "#000000").unwrap();
        db.upsert_courses(&[course("A")]).unwrap();
        let lib = db.library().unwrap();
        assert_eq!(lib.len(), 2);
        assert_eq!(lib[0].color, "#000000");

        let mut s = Schedule::new("2026-2");
        s.selections.push(Selection {
            course_code: "A".into(),
            group_id: "1".into(),
        });
        db.save_schedule(&s).unwrap();
        db.remove_course("A").unwrap();
        assert!(db.schedules().unwrap()[0].selections.is_empty());
    }

    #[test]
    fn courses_saved_with_split_groups_are_joined_when_read() {
        let part = |day: &str| -> Group {
            serde_json::from_value(serde_json::json!({
                "id": "1",
                "label": "(1) Grupo 1",
                "sessions": [{ "day": day, "start": 420, "end": 540, "room": "" }],
            }))
            .unwrap()
        };
        let mut sia = course("A");
        sia.groups = vec![part("MON"), part("WED")];
        let mut manual = sia.clone();
        manual.code = "B".into();
        manual.source = CourseSource::Manual;
        let mut db = Db::in_memory().unwrap();
        db.upsert_courses(&[sia, manual]).unwrap();

        let lib = db.library().unwrap();
        assert_eq!(lib[0].course.groups.len(), 1);
        assert_eq!(lib[0].course.groups[0].sessions.len(), 2);
        assert!(lib[0].activities.is_empty());
        assert_eq!(lib[1].course.groups.len(), 2);
    }

    fn course_with_activities(code: &str) -> Course {
        let mut c = course(code);
        c.groups = serde_json::from_value(serde_json::json!([
            { "id": "1", "label": "(1) Grupo 1", "activity": "Taller", "sessions": [] },
            { "id": "1", "label": "(1) Grupo 1", "activity": "Laboratorio", "sessions": [] },
        ]))
        .unwrap();
        c
    }

    #[test]
    fn choosing_by_activity_is_kept_per_course_and_after_a_refresh() {
        let mut db = Db::in_memory().unwrap();
        let courses = [
            course_with_activities("A"),
            course_with_activities("B"),
            course("C"),
        ];
        db.upsert_courses(&courses).unwrap();
        // "C" has no activities to choose, so asking for it has no effect.
        db.set_by_activity("A", true).unwrap();
        db.set_by_activity("C", true).unwrap();
        db.upsert_courses(&courses).unwrap();

        let lib = db.library().unwrap();
        let modes: Vec<_> = lib.iter().map(|l| l.by_activity).collect();
        assert_eq!(modes, [true, false, false]);
        assert_eq!(lib[0].course.groups.len(), 1);
        assert_eq!(lib[0].activities.len(), 2);
    }

    #[test]
    fn a_database_from_v1_keeps_its_courses() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(MIGRATIONS[0]).unwrap();
        conn.pragma_update(None, "user_version", 1).unwrap();
        let data = serde_json::to_string(&course_with_activities("A")).unwrap();
        conn.execute(
            "INSERT INTO courses (code, data, color, added_at, updated_at) VALUES ('A', ?1, '#000000', ?2, ?2)",
            params![data, now()],
        )
        .unwrap();

        let lib = Db::init(conn).unwrap().library().unwrap();
        assert_eq!(lib.len(), 1);
        assert_eq!(lib[0].color, "#000000");
        assert!(!lib[0].by_activity);
    }

    #[test]
    fn cache_expires() {
        let db = Db::in_memory().unwrap();
        db.cache_put("k", &vec![1, 2], Duration::seconds(60))
            .unwrap();
        assert_eq!(db.cache_get::<Vec<i32>>("k").unwrap(), Some(vec![1, 2]));
        db.cache_put("old", &1, Duration::seconds(-1)).unwrap();
        assert_eq!(db.cache_get::<i32>("old").unwrap(), None);
    }

    #[test]
    fn favorites_toggle_and_schedule_order() {
        let mut db = Db::in_memory().unwrap();
        let sel = Selection {
            course_code: "A".into(),
            group_id: "1".into(),
        };
        assert!(db.toggle_favorite(&sel).unwrap());
        assert!(!db.toggle_favorite(&sel).unwrap());
        let (a, b) = (Schedule::new("a"), Schedule::new("b"));
        db.save_schedule(&a).unwrap();
        db.save_schedule(&b).unwrap();
        db.reorder_schedules(&[b.id.clone(), a.id.clone()]).unwrap();
        assert_eq!(db.schedules().unwrap()[0].name, "b");
    }

    /// A database in its own temporary folder, removed at the end of the test.
    struct TempDb(std::path::PathBuf);

    impl TempDb {
        fn new() -> TempDb {
            let dir = std::env::temp_dir().join(format!("bc-core-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir(&dir).unwrap();
            TempDb(dir)
        }

        fn path(&self) -> std::path::PathBuf {
            self.0.join("test.db")
        }

        fn files(&self) -> Vec<std::path::PathBuf> {
            std::fs::read_dir(&self.0)
                .unwrap()
                .map(|f| f.unwrap().path())
                .collect()
        }

        /// Whether `text` can be read in any of the files, as someone opening them would.
        fn contains(&self, text: &str) -> bool {
            self.files().iter().any(|f| {
                let bytes = std::fs::read(f).unwrap();
                bytes.windows(text.len()).any(|w| w == text.as_bytes())
            })
        }
    }

    impl Drop for TempDb {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn history() -> AcademicHistory {
        let sample = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/history_sample.txt"
        );
        crate::academic::parse(&std::fs::read_to_string(sample).unwrap()).unwrap()
    }

    /// Long enough to span several pages of the file.
    fn history_text(mark: &str) -> String {
        format!("{mark} ").repeat(2_000)
    }

    fn count_histories(db: &Db) -> i64 {
        db.conn
            .query_row("SELECT COUNT(*) FROM histories", [], |r| r.get(0))
            .unwrap()
    }

    #[test]
    fn a_new_history_replaces_the_previous_one() {
        let dir = TempDb::new();
        let mut db = Db::open(&dir.path()).unwrap();
        db.save_history(&history_text("PRIMERA"), &history())
            .unwrap();
        let second = db
            .save_history(&history_text("SEGUNDA"), &history())
            .unwrap();
        assert_eq!(count_histories(&db), 1);
        assert_eq!(db.latest_history().unwrap().unwrap().id, second.id);
        assert!(dir.contains("SEGUNDA"));
        assert!(!dir.contains("PRIMERA"));
    }

    #[test]
    fn opening_removes_the_histories_older_versions_accumulated() {
        let dir = TempDb::new();
        {
            let db = Db::open(&dir.path()).unwrap();
            let parsed = serde_json::to_string(&history()).unwrap();
            for mark in ["PRIMERA", "SEGUNDA"] {
                db.conn
                    .execute(
                        "INSERT INTO histories (raw, parsed, created_at) VALUES (?1, ?2, ?3)",
                        params![history_text(mark), parsed, now()],
                    )
                    .unwrap();
            }
        }
        assert!(dir.contains("PRIMERA"));
        let db = Db::open(&dir.path()).unwrap();
        assert_eq!(count_histories(&db), 1);
        assert!(db.latest_history().unwrap().is_some());
        assert!(dir.contains("SEGUNDA"));
        assert!(!dir.contains("PRIMERA"));
    }

    #[test]
    fn deleted_data_cannot_be_read_in_the_files() {
        let clears: [fn(&Db) -> Result<()>; 2] = [Db::delete_histories, |db| db.reset(false)];
        for clear in clears {
            let dir = TempDb::new();
            let mut db = Db::open(&dir.path()).unwrap();
            db.save_history(&history_text("PRIVADA"), &history())
                .unwrap();
            assert!(dir.contains("PRIVADA"));
            clear(&db).unwrap();
            assert!(!dir.contains("PRIVADA"));
        }
    }

    #[cfg(unix)]
    #[test]
    fn only_the_owner_can_read_the_database() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDb::new();
        // Earlier versions left the files readable by everyone.
        std::fs::write(dir.path(), "").unwrap();
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o644)).unwrap();
        let db = Db::open(&dir.path()).unwrap();
        db.set_setting("theme", &serde_json::json!("dark")).unwrap();
        let files = dir.files();
        assert!(files.len() > 1, "the -wal file should exist: {files:?}");
        for f in files {
            let mode = std::fs::metadata(&f).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "{f:?}");
        }
    }
}
