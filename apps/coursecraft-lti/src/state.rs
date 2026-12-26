//! What the server remembers between runs: grades waiting for the LMS and how
//! far each learner got.
//!
//! Files hold user ids and results, never names. They are readable by the
//! server's own user only and are replaced in one step, so a crash leaves the
//! old file or the new one. A file that cannot be read is set aside, not lost.

use std::collections::BTreeMap;
use std::io::{ErrorKind, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use coursecraft_lti::{GradeReport, MAX_PAUSE_SECS, retry_pause_secs};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

const FORMAT_VERSION: u32 = 1;
const MAX_STATE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_WAITING: usize = 10_000;
const MAX_LEARNERS: usize = 20_000;
/// Classes kept when there is no folder to store them in.
const MAX_CLASSES_IN_MEMORY: usize = 1_000;
/// A send that takes longer than this is no longer running.
const SEND_LIMIT: Duration = Duration::from_secs(120);

/// The line item and the learner a grade belongs to.
type GradeKey = (String, String);

/// A grade the LMS has not taken yet.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct WaitingGrade {
    pub(crate) lineitem: String,
    pub(crate) user_id: String,
    pub(crate) report: GradeReport,
    /// When the learner reached the result, in Unix seconds.
    pub(crate) earned: i64,
    tries: u32,
    next_try: i64,
}

impl WaitingGrade {
    pub(crate) fn new(lineitem: &str, user_id: &str, report: GradeReport, now: i64) -> Self {
        Self {
            lineitem: lineitem.into(),
            user_id: user_id.into(),
            report,
            earned: now,
            tries: 0,
            next_try: now,
        }
    }

    fn key(&self) -> GradeKey {
        (self.lineitem.clone(), self.user_id.clone())
    }

    /// Combine with a newer grade for the same learner and line item. A
    /// result that improves nothing leaves this one as it is.
    fn improved_by(self, newer: Self) -> Self {
        let best = self.report.best(newer.report);
        if best == self.report {
            self
        } else {
            Self {
                report: best,
                ..newer
            }
        }
    }

    fn is_due(&self, now: i64) -> bool {
        // A time beyond the longest pause means the clock was set back.
        self.next_try <= now || self.next_try.saturating_sub(now) > MAX_PAUSE_SECS
    }
}

#[derive(Serialize, Deserialize)]
struct WaitingFile {
    version: u32,
    waiting: Vec<WaitingGrade>,
}

/// Results of one class: course segment, then user id.
#[derive(Clone, Default, Serialize, Deserialize)]
struct ClassProgress {
    version: u32,
    courses: BTreeMap<String, BTreeMap<String, GradeReport>>,
}

#[derive(Default)]
struct Grades {
    waiting: BTreeMap<GradeKey, WaitingGrade>,
    sending: BTreeMap<GradeKey, Instant>,
}

impl Grades {
    fn is_sending(&self, key: &GradeKey) -> bool {
        self.sending
            .get(key)
            .is_some_and(|started| started.elapsed() < SEND_LIMIT)
    }
}

/// What to do with a grade that was handed in.
pub(crate) enum HandIn {
    /// Send this one now, then call `sent`, `keep` or `release`.
    Send(WaitingGrade),
    /// An earlier grade of the same learner is being sent. `stored` says
    /// whether this one is safe on disk for the next try.
    Waits { stored: bool },
}

/// What happened to a waiting grade that could not be sent.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Postponed {
    Later,
    GivenUp,
}

pub(crate) struct StateStore {
    dir: Option<PathBuf>,
    grades: Mutex<Grades>,
    classes: Mutex<BTreeMap<String, ClassProgress>>,
}

impl StateStore {
    /// Remember for this run only.
    pub(crate) fn memory() -> Self {
        Self {
            dir: None,
            grades: Mutex::new(Grades::default()),
            classes: Mutex::new(BTreeMap::new()),
        }
    }

    /// Open the state folder, making it if needed, and read the waiting grades.
    pub(crate) fn open(dir: &Path) -> std::io::Result<Self> {
        make_private_dir(&dir.join("classes"))?;
        let file: Option<WaitingFile> =
            read_state(&dir.join("waiting-grades.json"), |file: &WaitingFile| {
                file.version == FORMAT_VERSION
            })?;
        let mut waiting = BTreeMap::new();
        for grade in file.map(|file| file.waiting).unwrap_or_default() {
            waiting.insert(grade.key(), grade);
        }
        Ok(Self {
            dir: Some(dir.to_path_buf()),
            grades: Mutex::new(Grades {
                waiting,
                sending: BTreeMap::new(),
            }),
            classes: Mutex::new(BTreeMap::new()),
        })
    }

    /// Hand in a new grade. A better one replaces the one that waits.
    pub(crate) fn hand_in(&self, new: WaitingGrade) -> HandIn {
        let mut grades = lock(&self.grades);
        let key = new.key();
        let best = match grades.waiting.get(&key) {
            Some(waiting) => waiting.clone().improved_by(new),
            None => new,
        };
        if grades.is_sending(&key) {
            return HandIn::Waits {
                stored: self.store(&mut grades, best),
            };
        }
        grades.sending.insert(key, Instant::now());
        HandIn::Send(best)
    }

    /// Take one waiting grade whose pause is over.
    pub(crate) fn take_due(&self, now: i64) -> Option<WaitingGrade> {
        let mut grades = lock(&self.grades);
        let grade = grades
            .waiting
            .iter()
            .filter(|(key, grade)| grade.is_due(now) && !grades.is_sending(key))
            .min_by_key(|(_, grade)| grade.next_try)
            .map(|(_, grade)| grade.clone())?;
        grades.sending.insert(grade.key(), Instant::now());
        Some(grade)
    }

    /// The LMS took `grade`. A better one that arrived meanwhile stays.
    pub(crate) fn sent(&self, grade: &WaitingGrade, now: i64) {
        let mut grades = lock(&self.grades);
        let key = grade.key();
        grades.sending.remove(&key);
        let Some(waiting) = grades.waiting.get_mut(&key) else {
            return;
        };
        if grade.report.best(waiting.report) == grade.report {
            grades.waiting.remove(&key);
        } else {
            waiting.next_try = now;
        }
        // If this fails, the same grade is sent once more after a restart.
        self.save_or_warn(&grades);
    }

    /// The LMS could not be reached for a grade that was just handed in: keep
    /// it. Returns whether it is safe on disk.
    pub(crate) fn keep(&self, mut grade: WaitingGrade, now: i64) -> bool {
        let mut grades = lock(&self.grades);
        let key = grade.key();
        grades.sending.remove(&key);
        if let Some(waiting) = grades.waiting.get(&key) {
            grade = grade.improved_by(waiting.clone());
        }
        grade.tries = 1;
        grade.next_try = now.saturating_add(retry_pause_secs(1).unwrap_or(MAX_PAUSE_SECS));
        self.store(&mut grades, grade)
    }

    /// The LMS refused a grade that was just handed in. What waited still waits.
    pub(crate) fn release(&self, grade: &WaitingGrade) {
        lock(&self.grades).sending.remove(&grade.key());
    }

    /// A waiting grade could not be sent: wait longer, or give it up.
    pub(crate) fn postpone(&self, grade: &WaitingGrade, now: i64) -> Postponed {
        let mut grades = lock(&self.grades);
        let key = grade.key();
        grades.sending.remove(&key);
        let Some(waiting) = grades.waiting.get_mut(&key) else {
            return Postponed::Later;
        };
        // A better grade that arrived meanwhile starts its own count.
        waiting.tries = if waiting.report == grade.report {
            waiting.tries.saturating_add(1)
        } else {
            1
        };
        let result = match retry_pause_secs(waiting.tries) {
            Some(pause) => {
                waiting.next_try = now.saturating_add(pause);
                Postponed::Later
            }
            None => {
                grades.waiting.remove(&key);
                Postponed::GivenUp
            }
        };
        self.save_or_warn(&grades);
        result
    }

    /// Forget a waiting grade that must not be sent.
    pub(crate) fn discard(&self, grade: &WaitingGrade) {
        let mut grades = lock(&self.grades);
        let key = grade.key();
        grades.sending.remove(&key);
        grades.waiting.remove(&key);
        self.save_or_warn(&grades);
    }

    fn store(&self, grades: &mut Grades, grade: WaitingGrade) -> bool {
        let key = grade.key();
        if grades.waiting.len() >= MAX_WAITING && !grades.waiting.contains_key(&key) {
            return false;
        }
        grades.waiting.insert(key, grade);
        self.dir.is_some() && self.save_or_warn(grades)
    }

    fn save_or_warn(&self, grades: &Grades) -> bool {
        let Some(dir) = &self.dir else {
            return true;
        };
        let file = WaitingFile {
            version: FORMAT_VERSION,
            waiting: grades.waiting.values().cloned().collect(),
        };
        match write_state(&dir.join("waiting-grades.json"), &file) {
            Ok(()) => true,
            Err(error) => {
                eprintln!("coursecraft-lti: waiting grades could not be saved: {error}");
                false
            }
        }
    }

    /// Remember a learner's result, if it is better than the known one.
    pub(crate) fn record(
        &self,
        class: &str,
        course: &str,
        user_id: &str,
        report: GradeReport,
    ) -> std::io::Result<()> {
        let mut classes = lock(&self.classes);
        let mut progress = self.load_class(&classes, class)?;
        let learners = progress.courses.entry(course.into()).or_default();
        let best = match learners.get(user_id) {
            Some(known) if known.best(report) == *known => return Ok(()),
            Some(known) => known.best(report),
            None if learners.len() >= MAX_LEARNERS => return Ok(()),
            None => report,
        };
        learners.insert(user_id.into(), best);
        progress.version = FORMAT_VERSION;
        match self.class_file(class) {
            Some(path) => write_state(&path, &progress),
            None => {
                if classes.len() >= MAX_CLASSES_IN_MEMORY && !classes.contains_key(class) {
                    classes.pop_first();
                }
                classes.insert(class.into(), progress);
                Ok(())
            }
        }
    }

    /// The known results of one course in one class, by user id.
    pub(crate) fn results(
        &self,
        class: &str,
        course: &str,
    ) -> std::io::Result<BTreeMap<String, GradeReport>> {
        let classes = lock(&self.classes);
        let mut progress = self.load_class(&classes, class)?;
        Ok(progress.courses.remove(course).unwrap_or_default())
    }

    fn class_file(&self, class: &str) -> Option<PathBuf> {
        let dir = self.dir.as_ref()?;
        Some(dir.join("classes").join(format!("{class}.json")))
    }

    fn load_class(
        &self,
        classes: &BTreeMap<String, ClassProgress>,
        class: &str,
    ) -> std::io::Result<ClassProgress> {
        match self.class_file(class) {
            Some(path) => {
                Ok(
                    read_state(&path, |file: &ClassProgress| file.version == FORMAT_VERSION)?
                        .unwrap_or_default(),
                )
            }
            None => Ok(classes.get(class).cloned().unwrap_or_default()),
        }
    }
}

/// The name of a class in the state folder: a hash of the platform, the
/// deployment and the context, so two contexts never share a file.
pub(crate) fn class_key(issuer: &str, deployment_id: &str, context_id: &str) -> String {
    let name = serde_json::json!([issuer, deployment_id, context_id]).to_string();
    ring::digest::digest(&ring::digest::SHA256, name.as_bytes())
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn make_private_dir(dir: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        builder.mode(0o700);
    }
    builder.create(dir)
}

/// Read a state file. A missing one gives `None`; one that is damaged, too
/// large or of another version is renamed and gives `None`.
fn read_state<T: DeserializeOwned>(
    path: &Path,
    is_current: impl Fn(&T) -> bool,
) -> std::io::Result<Option<T>> {
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut bytes = Vec::new();
    file.take(MAX_STATE_BYTES.saturating_add(1))
        .read_to_end(&mut bytes)?;
    let value = if bytes.len() as u64 > MAX_STATE_BYTES {
        None
    } else {
        serde_json::from_slice::<T>(&bytes).ok().filter(is_current)
    };
    if value.is_none() {
        let mut aside = path.as_os_str().to_owned();
        aside.push(format!(".unreadable-{}", crate::server::unix_now()));
        std::fs::rename(path, &aside)?;
        eprintln!("coursecraft-lti: a state file could not be read and was set aside");
    }
    Ok(value)
}

/// Replace a state file in one step, readable by this user only.
fn write_state<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let bytes = serde_json::to_vec(value)?;
    if bytes.len() as u64 > MAX_STATE_BYTES {
        return Err(std::io::Error::other("the state file would be too large"));
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(
        ".tmp-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let tmp = PathBuf::from(tmp);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let mut file = options.open(&tmp)?;
    let written = file.write_all(&bytes).and_then(|()| file.sync_all());
    drop(file);
    let result = written.and_then(|()| std::fs::rename(&tmp, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
        return result;
    }
    // Make the rename itself last through a power cut, where folders can be synced.
    if let Some(parent) = path.parent()
        && let Ok(folder) = std::fs::File::open(parent)
    {
        let _ = folder.sync_all();
    }
    Ok(())
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
