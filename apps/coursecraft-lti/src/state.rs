//! What the server remembers between runs: grades waiting for the LMS and how
//! far each learner got.
//!
//! Files hold user ids and results, never names. They are readable by the
//! server's own user only and are replaced in one step, so a crash leaves the
//! old file or the new one. A file that cannot be read is set aside, not lost.
//! One server at a time holds the folder, through a lock the system drops when
//! the server ends in any way.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{File, TryLockError};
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
/// Most learners whose last posted result is remembered.
const MAX_POSTED: usize = 10_000;
const MAX_WAITING: usize = 10_000;
/// Grades that were given up and are still remembered; the oldest goes first.
const MAX_FAILED: usize = 1_000;
const WAITING_FILE: &str = "waiting-grades.json";
const CLASSES_DIR: &str = "classes";
const LOCK_FILE: &str = "in-use.lock";
const TMP_MARK: &str = ".tmp-";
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
    /// When the learner reached the result, in Unix milliseconds.
    pub(crate) earned_ms: i64,
    /// The class and course it counts for, to mark it on the class page.
    #[serde(default)]
    class: Option<String>,
    #[serde(default)]
    course: String,
    tries: u32,
    next_try: i64,
    /// This exact result was posted and no answer came: the LMS may have it.
    #[serde(default)]
    unanswered: bool,
}

impl WaitingGrade {
    pub(crate) fn new(lineitem: &str, user_id: &str, report: GradeReport, earned_ms: i64) -> Self {
        Self {
            lineitem: lineitem.into(),
            user_id: user_id.into(),
            report,
            earned_ms,
            class: None,
            course: String::new(),
            tries: 0,
            next_try: 0,
            unanswered: false,
        }
    }

    pub(crate) fn of_class(mut self, class: Option<String>, course: &str) -> Self {
        self.class = class;
        self.course = course.into();
        self
    }

    /// Whether this same result was posted before and no answer came.
    pub(crate) fn may_be_taken(&self) -> bool {
        self.unanswered
    }

    fn is_same_result(&self, other: &Self) -> bool {
        self.report == other.report && self.earned_ms == other.earned_ms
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
    /// Grades that were given up.
    #[serde(default)]
    failed: Vec<WaitingGrade>,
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
    failed: BTreeMap<GradeKey, WaitingGrade>,
    sending: BTreeMap<GradeKey, Instant>,
    /// The time of the last result this server posted for a learner. Not kept
    /// over a restart.
    posted: BTreeMap<GradeKey, i64>,
    /// The last write failed: the file may hold a grade the LMS has since
    /// bettered, so it is written again at the next chance.
    behind: bool,
}

impl Grades {
    fn is_sending(&self, key: &GradeKey) -> bool {
        self.sending
            .get(key)
            .is_some_and(|started| started.elapsed() < SEND_LIMIT)
    }

    /// The LMS has `grade`, or may have it.
    fn note_posted(&mut self, grade: &WaitingGrade) {
        self.posted.insert(grade.key(), grade.earned_ms);
        if self.posted.len() > MAX_POSTED {
            let oldest = self.posted.iter().min_by_key(|(_, ms)| **ms);
            if let Some(key) = oldest.map(|(key, _)| key.clone()) {
                self.posted.remove(&key);
            }
        }
    }

    /// A time for `grade` just after our own last result, when that result is
    /// what it conflicts with: some platforms compare whole seconds. `None`
    /// when the LMS has a newer result from elsewhere, such as a grade the
    /// teacher typed, which must not be overwritten.
    fn time_after_our_own(&self, grade: &WaitingGrade) -> Option<i64> {
        let posted = *self.posted.get(&grade.key())?;
        (posted.div_euclid(1000) >= grade.earned_ms.div_euclid(1000))
            .then(|| posted.saturating_add(1000))
    }

    fn give_up(&mut self, grade: WaitingGrade) {
        let key = grade.key();
        self.waiting.remove(&key);
        self.failed.insert(key, grade);
        while self.failed.len() > MAX_FAILED {
            let Some(oldest) = self
                .failed
                .iter()
                .min_by_key(|(_, grade)| grade.earned_ms)
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            self.failed.remove(&oldest);
        }
    }
}

/// What to do with a grade that was handed in.
pub(crate) enum HandIn {
    /// Send this one now, then call `sent`, `postpone` or `refuse`. `waited`
    /// says whether a grade of the same learner was waiting before.
    Send { grade: WaitingGrade, waited: bool },
    /// An earlier grade of the same learner is being sent, or a grade at least
    /// as good is already waiting on its retry pause. `stored` says whether the
    /// waiting grade is safe on disk for the next try.
    Waits { stored: bool },
}

/// Why the LMS did not take a grade.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NotTaken {
    /// It cannot be reached, is busy or gives no access.
    Later,
    /// The grade was posted, but no answer came.
    Unanswered,
    /// It has a result that is not older than this one.
    Conflict,
    /// It answered no.
    Refused,
}

/// What happened to a grade that was not taken.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Postponed {
    /// It waits for its next try. `stored` says whether it is safe on disk.
    Later {
        stored: bool,
    },
    GivenUp,
}

/// Why a state folder cannot be used.
#[derive(Debug, thiserror::Error)]
pub(crate) enum OpenError {
    /// Another server holds the folder.
    #[error("{0}")]
    InUse(String),
    /// The disk has no locks, as some network disks.
    #[error("{0}")]
    NoLocks(String),
    #[error("{0}")]
    Folder(#[from] std::io::Error),
}

pub(crate) struct StateStore {
    dir: Option<PathBuf>,
    /// Open, and so locked, for as long as the store lives.
    _lock: Option<File>,
    last_stamp: Mutex<i64>,
    grades: Mutex<Grades>,
    classes: Mutex<BTreeMap<String, ClassProgress>>,
}

impl StateStore {
    /// Remember for this run only.
    pub(crate) fn memory() -> Self {
        Self {
            dir: None,
            _lock: None,
            last_stamp: Mutex::new(0),
            grades: Mutex::new(Grades::default()),
            classes: Mutex::new(BTreeMap::new()),
        }
    }

    /// Open the state folder, making it if needed, and read the waiting grades.
    pub(crate) fn open(dir: &Path) -> Result<Self, OpenError> {
        Self::open_with(dir, File::try_lock)
    }

    /// `open` with the given way to lock a file.
    pub(crate) fn open_with(
        dir: &Path,
        try_lock: impl Fn(&File) -> Result<(), TryLockError>,
    ) -> Result<Self, OpenError> {
        make_private_dir(&dir.join(CLASSES_DIR))?;
        let lock = lock_folder(dir, try_lock)?;
        remove_leftovers(dir);
        remove_leftovers(&dir.join(CLASSES_DIR));
        let file: Option<WaitingFile> =
            read_state(&dir.join(WAITING_FILE), |file: &WaitingFile| {
                file.version == FORMAT_VERSION
            })?;
        let mut waiting = BTreeMap::new();
        let mut failed = BTreeMap::new();
        if let Some(file) = file {
            for mut grade in file.waiting {
                // A restart often follows a repair, so nothing waits out its old pause.
                grade.next_try = 0;
                waiting.insert(grade.key(), grade);
            }
            for grade in file.failed {
                failed.insert(grade.key(), grade);
            }
        }
        Ok(Self {
            dir: Some(dir.to_path_buf()),
            _lock: Some(lock),
            last_stamp: Mutex::new(0),
            grades: Mutex::new(Grades {
                waiting,
                failed,
                sending: BTreeMap::new(),
                posted: BTreeMap::new(),
                behind: false,
            }),
            classes: Mutex::new(BTreeMap::new()),
        })
    }

    /// The time to give a new result. Each is later than the one before, also
    /// within a millisecond: an LMS refuses a score that is not newer.
    pub(crate) fn stamp(&self, now_ms: i64) -> i64 {
        let mut last = lock(&self.last_stamp);
        *last = now_ms.max(last.saturating_add(1));
        *last
    }

    /// Hand in a new grade. A better one replaces the one that waits and tries
    /// at once; a lower or equal one leaves a grade that waits on disk on its retry pause.
    /// A grade that was given up gets another chance. It is stored before it is
    /// sent, so a crash cannot leave an older, worse one behind.
    pub(crate) fn hand_in(&self, new: WaitingGrade) -> HandIn {
        let mut grades = lock(&self.grades);
        let key = new.key();
        let as_good = grades
            .waiting
            .get(&key)
            .filter(|waiting| waiting.report.best(new.report) == waiting.report)
            .cloned();
        // Only a grade that is safe on disk may wait. Without a state folder the player
        // hands the same grade in again, and that try must reach the LMS.
        if self.dir.is_some()
            && let Some(waiting) = as_good
            && self.store(&mut grades, waiting)
        {
            return HandIn::Waits { stored: true };
        }
        let waited = grades.waiting.contains_key(&key);
        let known = grades.waiting.get(&key).or(grades.failed.get(&key));
        let mut best = match known {
            Some(known) => known.clone().improved_by(new),
            None => new,
        };
        if grades.is_sending(&key) {
            return HandIn::Waits {
                stored: self.store(&mut grades, best),
            };
        }
        best.tries = 0;
        grades.sending.insert(key, Instant::now());
        // A failed write is told by `postpone`, if the grade is not taken now.
        self.store(&mut grades, best.clone());
        HandIn::Send {
            grade: best,
            waited,
        }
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
        grades.note_posted(grade);
        let was_failed = grades.failed.remove(&key).is_some();
        let Some(waiting) = grades.waiting.get_mut(&key) else {
            if was_failed || grades.behind {
                self.save_or_warn(&mut grades);
            }
            return;
        };
        if grade.report.best(waiting.report) == grade.report {
            grades.waiting.remove(&key);
        } else {
            waiting.next_try = now;
        }
        // If this fails, the same grade is sent once more after a restart.
        self.save_or_warn(&mut grades);
    }

    /// The LMS refused a grade that was just handed in: mark it as failed. A
    /// better one that arrived meanwhile goes next.
    pub(crate) fn refuse(&self, grade: &WaitingGrade, now: i64) {
        let mut grades = lock(&self.grades);
        let key = grade.key();
        grades.sending.remove(&key);
        let better = grades
            .waiting
            .get_mut(&key)
            .filter(|waiting| !waiting.is_same_result(grade));
        if let Some(better) = better {
            better.next_try = now;
        } else {
            grades.give_up(grade.clone());
        }
        self.save_or_warn(&mut grades);
    }

    /// The LMS did not take a grade: wait longer, or give it up.
    pub(crate) fn postpone(&self, grade: &WaitingGrade, now: i64, why: NotTaken) -> Postponed {
        let mut grades = lock(&self.grades);
        let key = grade.key();
        grades.sending.remove(&key);
        if why == NotTaken::Unanswered {
            grades.note_posted(grade);
        }
        let mut waiting = match grades.waiting.get(&key) {
            Some(waiting) => waiting.clone(),
            // It was just handed in and there was no room for it.
            None if grade.tries == 0 => grade.clone(),
            None => return Postponed::Later { stored: false },
        };
        if waiting.is_same_result(grade) {
            waiting.tries = waiting.tries.saturating_add(1);
            match why {
                NotTaken::Unanswered => waiting.unanswered = true,
                NotTaken::Conflict => {
                    waiting.unanswered = false;
                    let Some(later) = grades.time_after_our_own(&waiting) else {
                        grades.give_up(waiting);
                        self.save_or_warn(&mut grades);
                        return Postponed::GivenUp;
                    };
                    waiting.earned_ms = later;
                }
                NotTaken::Later | NotTaken::Refused => {}
            }
        } else {
            // A better grade that arrived meanwhile starts its own count.
            waiting.tries = 1;
        }
        let Some(pause) = retry_pause_secs(waiting.tries) else {
            grades.give_up(waiting);
            self.save_or_warn(&mut grades);
            return Postponed::GivenUp;
        };
        waiting.next_try = now.saturating_add(pause);
        Postponed::Later {
            stored: self.store(&mut grades, waiting),
        }
    }

    /// Leave a waiting grade alone for the longest pause, without counting a try.
    pub(crate) fn skip(&self, grade: &WaitingGrade, now: i64) {
        let mut grades = lock(&self.grades);
        let key = grade.key();
        grades.sending.remove(&key);
        if let Some(waiting) = grades.waiting.get_mut(&key) {
            waiting.next_try = now.saturating_add(MAX_PAUSE_SECS);
        }
    }

    /// The learners whose grade for this course was given up.
    pub(crate) fn not_in_gradebook(&self, class: &str, course: &str) -> BTreeSet<String> {
        lock(&self.grades)
            .failed
            .values()
            .filter(|grade| grade.class.as_deref() == Some(class) && grade.course == course)
            .map(|grade| grade.user_id.clone())
            .collect()
    }

    fn store(&self, grades: &mut Grades, grade: WaitingGrade) -> bool {
        let key = grade.key();
        if grades.waiting.len() >= MAX_WAITING && !grades.waiting.contains_key(&key) {
            return false;
        }
        grades.waiting.insert(key, grade);
        self.dir.is_some() && self.save_or_warn(grades)
    }

    /// Write the grades again if the file is behind them.
    pub(crate) fn catch_up(&self) {
        let mut grades = lock(&self.grades);
        if grades.behind {
            self.save_or_warn(&mut grades);
        }
    }

    fn save_or_warn(&self, grades: &mut Grades) -> bool {
        let Some(dir) = &self.dir else {
            return true;
        };
        let file = WaitingFile {
            version: FORMAT_VERSION,
            waiting: grades.waiting.values().cloned().collect(),
            failed: grades.failed.values().cloned().collect(),
        };
        let written = write_state(&dir.join(WAITING_FILE), &file);
        // Once for each time it starts to fail: it is tried again every few seconds.
        if let Err(error) = &written
            && !grades.behind
        {
            eprintln!("coursecraft-lti: waiting grades could not be saved: {error}");
        }
        grades.behind = written.is_err();
        written.is_ok()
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
        Some(dir.join(CLASSES_DIR).join(format!("{class}.json")))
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

/// A server that stops writes what a failed write left out. One that is killed
/// cannot: then only the writes while it ran count.
impl Drop for StateStore {
    fn drop(&mut self) {
        self.catch_up();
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

/// Take the folder for this server. The system frees the lock when the file is
/// closed, so a crash never leaves the folder locked.
fn lock_folder(
    dir: &Path,
    try_lock: impl Fn(&File) -> Result<(), TryLockError>,
) -> Result<File, OpenError> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let file = options.open(dir.join(LOCK_FILE))?;
    match try_lock(&file) {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(OpenError::InUse(format!(
            "another server is using {}; stop it, or give this one its own state_dir",
            dir.display()
        ))),
        Err(TryLockError::Error(error)) => Err(OpenError::NoLocks(format!(
            "{} cannot be locked ({error}); put state_dir on a disk that can",
            dir.display()
        ))),
    }
}

/// Remove files that a crash left half written. Only the lock holder may do it.
fn remove_leftovers(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let is_file = entry.file_type().is_ok_and(|kind| kind.is_file());
        if is_file && entry.file_name().to_str().is_some_and(is_leftover) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Whether `name` is `<state file>.tmp-<process>-<number>`, as `write_state` makes it.
fn is_leftover(name: &str) -> bool {
    let Some((base, rest)) = name.split_once(TMP_MARK) else {
        return false;
    };
    let is_class = base
        .strip_suffix(".json")
        .is_some_and(|hash| hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()));
    let is_number = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    (base == WAITING_FILE || is_class)
        && rest
            .split_once('-')
            .is_some_and(|(process, number)| is_number(process) && is_number(number))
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
        eprintln!(
            "coursecraft-lti: the state file {} could not be read; it may hold grades and is kept as {}",
            path.display(),
            Path::new(&aside).display()
        );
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
        "{TMP_MARK}{}-{}",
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
