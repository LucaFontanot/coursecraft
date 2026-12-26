//! Autosave of the web editor in the browser's own storage (IndexedDB).
//!
//! While there are unsaved changes, the open course is written as a `.ccraft` every few
//! minutes under an id of this tab, and removed as soon as the course is saved or replaced.
//! A tab that closed or crashed leaves its record behind; the next start offers the newest
//! one. The store is bounded: one course of at most [`MAX_RECORD_BYTES`] per tab and
//! [`MAX_RECORDS`] courses in all.
//!
//! The rules are plain Rust, tested on every platform; only `store` touches the browser.

/// Largest course (its media and its text) kept in the browser.
pub const MAX_RECORD_BYTES: u64 = 64 * 1024 * 1024;

/// Most courses kept in the browser, this tab's included.
pub const MAX_RECORDS: usize = 3;

/// What is known about a stored course without reading it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AutosaveMeta {
    /// The tab that wrote it, which is also its key.
    pub id: String,
    /// The course title, for the question.
    pub title: String,
    /// The project file it was opened from or last downloaded as.
    #[serde(default)]
    pub file_name: Option<String>,
    /// When it was written, in milliseconds since 1970.
    pub saved_at_ms: u64,
}

/// Read stored descriptions, newest first. Unreadable ones are left out.
#[must_use]
pub fn newest_first(raw: &[String]) -> Vec<AutosaveMeta> {
    let mut metas: Vec<AutosaveMeta> = raw
        .iter()
        .filter_map(|text| serde_json::from_str(text).ok())
        .filter(|meta: &AutosaveMeta| !meta.id.is_empty())
        .collect();
    metas.sort_by(|a, b| {
        b.saved_at_ms
            .cmp(&a.saved_at_ms)
            .then_with(|| a.id.cmp(&b.id))
    });
    metas
}

/// The courses to remove so that at most [`MAX_RECORDS`] stay: the oldest, never `own`.
#[must_use]
pub fn to_prune(newest_first: &[AutosaveMeta], own: &str) -> Vec<String> {
    newest_first
        .iter()
        .filter(|meta| meta.id != own)
        .skip(MAX_RECORDS.saturating_sub(1))
        .map(|meta| meta.id.clone())
        .collect()
}

/// Whether media of these sizes, with the course text, may be kept in the browser.
#[must_use]
pub fn fits(sizes: impl IntoIterator<Item = usize>) -> bool {
    sizes
        .into_iter()
        .fold(0u64, |sum, size| sum.saturating_add(size as u64))
        <= MAX_RECORD_BYTES
}

/// Why the last autosave did not happen; each is told once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// The course is over [`MAX_RECORD_BYTES`].
    TooLarge,
    /// The browser refused, for example in a private window or with a full disk.
    Refused,
}

/// What an autosave held: the course revision and the stamp of text still being typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Content {
    /// `Session::revision`.
    pub revision: u64,
    /// `Editor::pending_inline_stamp`.
    pub typing: Option<u64>,
}

/// When this tab writes and removes its record.
#[derive(Debug)]
pub struct WebAutosave {
    /// Key of this tab's record.
    pub id: String,
    /// The stored course the author is being asked about.
    pub offer: Option<AutosaveMeta>,
    /// A record of this tab may exist.
    stored: bool,
    /// The store is working: nothing else is asked of it until it answers.
    busy: bool,
    last: Option<Content>,
    due_at: Option<f64>,
    told: Option<Problem>,
}

impl WebAutosave {
    /// A tab with nothing stored yet.
    #[must_use]
    pub fn new(id: String) -> Self {
        Self {
            id,
            offer: None,
            stored: false,
            busy: false,
            last: None,
            due_at: None,
            told: None,
        }
    }

    /// Whether to write the course now. The wait starts with the first change that is not
    /// stored yet; `minutes` of 0 turns autosave off.
    pub fn take_due(&mut self, now: f64, minutes: u32, dirty: bool, content: Content) -> bool {
        let unsaved = dirty || content.typing.is_some();
        if minutes == 0 || !unsaved || self.last == Some(content) {
            self.due_at = None;
            return false;
        }
        let due_at = *self
            .due_at
            .get_or_insert(now + f64::from(minutes).max(1.0) * 60.0);
        if self.busy || now < due_at {
            return false;
        }
        self.due_at = None;
        true
    }

    /// Seconds until [`Self::take_due`] may answer yes, so an idle page wakes for it.
    #[must_use]
    pub fn wait(&self, now: f64) -> Option<f64> {
        self.due_at.map(|at| (at - now).max(1.0))
    }

    /// Whether to remove this tab's record: everything in it is saved or was given up.
    pub fn take_removal(&mut self, dirty: bool, typing: bool) -> bool {
        if dirty || typing || !self.stored || self.busy {
            return false;
        }
        self.stored = false;
        self.last = None;
        true
    }

    /// The course is being written.
    pub fn writing(&mut self) {
        self.busy = true;
        // Even a failed write may have left something.
        self.stored = true;
    }

    /// The store answered a write of `content`.
    pub fn written(&mut self, content: Content) {
        self.busy = false;
        self.last = Some(content);
        self.told = None;
    }

    /// An autosave did not happen. Not tried again until the course changes; `true` when
    /// the author has not been told yet.
    pub fn failed(&mut self, content: Content, problem: Problem) -> bool {
        self.busy = false;
        self.last = Some(content);
        self.told.replace(problem) != Some(problem)
    }

    /// Go on under a restored record, so that it is replaced and not left behind.
    pub fn adopt(&mut self, id: String) {
        self.id = id;
        self.stored = true;
        self.last = None;
        self.due_at = None;
    }
}

/// An answer from the browser's storage.
#[cfg(target_arch = "wasm32")]
pub(crate) enum Msg {
    /// A course a closed tab left behind.
    Found(AutosaveMeta),
    /// The bytes of a course the author wants back.
    Loaded(AutosaveMeta, Result<Vec<u8>, String>),
    /// A write ended.
    Written(Content, Result<(), String>),
}

#[cfg(target_arch = "wasm32")]
impl crate::EditorApp {
    /// Write or remove this tab's record when it is time, and take the store's answers.
    pub(crate) fn step_web_autosave(&mut self, ctx: &egui::Context) {
        use coursecraft_ui_egui::i18n::{ltr, translate_with};

        while let Ok(msg) = self.autosave_rx.try_recv() {
            match msg {
                Msg::Found(meta) => self.web_autosave.offer = Some(meta),
                Msg::Loaded(meta, Ok(bytes)) => self.restore_web_autosave(meta, &bytes),
                Msg::Loaded(_, Err(error)) => self.editor.set_status(translate_with(
                    "Couldn't restore the unsaved changes: {error}",
                    &[("error", &ltr(&error))],
                )),
                Msg::Written(content, Ok(())) => self.web_autosave.written(content),
                Msg::Written(content, Err(error)) => {
                    if self.web_autosave.failed(content, Problem::Refused) {
                        self.editor.set_status(translate_with(
                            "This browser couldn't autosave: {error}. Save to download a copy.",
                            &[("error", &ltr(&error))],
                        ));
                    }
                }
            }
        }

        let content = Content {
            revision: self.editor.session.revision,
            typing: self.editor.pending_inline_stamp(),
        };
        let dirty = self.editor.ui.has_loaded_course && self.web_unsaved.is_dirty(content.revision);
        if self
            .web_autosave
            .take_removal(dirty, content.typing.is_some())
        {
            store::remove(self.web_autosave.id.clone());
            return;
        }
        let now = ctx.input(|i| i.time);
        // Writing the file stops the page for a moment: never in the middle of a drag.
        if !ctx.input(|i| i.pointer.any_down())
            && self.web_autosave.take_due(
                now,
                self.editor.ui.prefs.autosave_minutes,
                dirty,
                content,
            )
        {
            self.write_web_autosave(content, ctx);
        }
        if let Some(wait) = self.web_autosave.wait(now) {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait));
        }
    }

    fn write_web_autosave(&mut self, content: Content, ctx: &egui::Context) {
        let media = self.editor.used_media();
        let bytes = if fits(media.iter().map(|(_, bytes)| bytes.len())) {
            coursecraft_format::save_project(&self.editor.course_for_autosave(), &media)
                .map_err(|e| e.to_string())
        } else {
            Ok(Vec::new())
        };
        match bytes {
            Ok(bytes) if !bytes.is_empty() && fits([bytes.len()]) => {
                let meta = AutosaveMeta {
                    id: self.web_autosave.id.clone(),
                    title: self.editor.session.course.title.clone(),
                    file_name: self.web_unsaved.file_name.clone(),
                    saved_at_ms: js_sys::Date::now().max(0.0) as u64,
                };
                self.web_autosave.writing();
                store::write(meta, bytes, content, self.autosave_tx.clone(), ctx.clone());
            }
            Ok(_) => {
                if self.web_autosave.failed(content, Problem::TooLarge) {
                    self.editor.set_status(coursecraft_ui_egui::tl!(
                        "This course is too large to autosave in the browser. Save to download a copy."
                    ));
                }
            }
            Err(error) => {
                let _ = self.autosave_tx.send(Msg::Written(content, Err(error)));
                ctx.request_repaint();
            }
        }
    }

    fn restore_web_autosave(&mut self, meta: AutosaveMeta, bytes: &[u8]) {
        match coursecraft_format::open_project(bytes) {
            Ok(project) => {
                self.editor.replace_course(project.course);
                self.editor.set_media(crate::into_arc_media(project.media));
                self.web_unsaved.mark_dirty_after_import();
                self.web_unsaved.file_name = meta.file_name;
                store::hold(&meta.id);
                self.web_autosave.adopt(meta.id);
                self.editor
                    .set_status(coursecraft_ui_egui::tl!("Restored from autosave"));
            }
            Err(error) => self
                .editor
                .set_status(coursecraft_ui_egui::i18n::translate_with(
                    "Couldn't restore the unsaved changes: {error}",
                    &[("error", &error.to_string())],
                )),
        }
    }

    /// Offer the course a closed tab left behind. Escape asks again at the next start.
    pub(crate) fn ask_web_restore(&mut self, ctx: &egui::Context) {
        // Work already begun in this tab is never replaced by an old question.
        if self.web_unsaved.pending.is_some()
            || self.web_unsaved.show_download_notice
            || (self.editor.ui.has_loaded_course
                && self.web_unsaved.is_dirty(self.editor.session.revision))
        {
            return;
        }
        let Some(meta) = self.web_autosave.offer.clone() else {
            return;
        };
        let message = coursecraft_ui_egui::i18n::translate_with(
            "“{name}” has unsaved changes from {time}, kept in this browser.",
            &[
                ("name", &coursecraft_ui_egui::i18n::ltr(&meta.title)),
                (
                    "time",
                    &coursecraft_ui_egui::i18n::ltr(&store::time_text(meta.saved_at_ms)),
                ),
            ],
        );
        let answer = coursecraft_ui_egui::dialog::confirm_blocking(
            ctx,
            egui::Id::unique("web_restore_autosave_modal"),
            coursecraft_ui_egui::tl!("Restore unsaved changes?"),
            &message,
            coursecraft_ui_egui::dialog::Actions::new()
                .other(coursecraft_ui_egui::tl!("Discard"))
                .primary(coursecraft_ui_egui::tl!("Restore")),
        );
        match answer {
            Some(coursecraft_ui_egui::dialog::Action::Primary) => {
                store::load(meta, self.autosave_tx.clone(), ctx.clone());
            }
            Some(coursecraft_ui_egui::dialog::Action::Other(_)) => store::remove(meta.id),
            Some(coursecraft_ui_egui::dialog::Action::Cancel) => {}
            None => return,
        }
        self.web_autosave.offer = None;
    }
}

/// The browser side: IndexedDB for the courses, Web Locks to tell a closed tab from a live one.
#[cfg(target_arch = "wasm32")]
pub(crate) mod store {
    use std::sync::mpsc::Sender;

    use eframe::wasm_bindgen::{JsCast as _, JsValue, closure::Closure};
    use wasm_bindgen_futures::{JsFuture, spawn_local};
    use web_sys::{IdbDatabase, IdbRequest, IdbTransaction, IdbTransactionMode};

    use super::{AutosaveMeta, Content, Msg, newest_first, to_prune};

    const DATABASE: &str = "coursecraft-autosave";
    /// Descriptions ([`AutosaveMeta`] as JSON), so listing never reads a whole course.
    const META: &str = "meta";
    /// The `.ccraft` files.
    const DATA: &str = "data";

    /// A new id for this tab.
    pub(crate) fn new_id() -> String {
        format!(
            "{:.0}-{:.0}",
            js_sys::Date::now(),
            js_sys::Math::random() * 1e12
        )
    }

    /// A stored time in the computer's time zone.
    pub(crate) fn time_text(ms: u64) -> String {
        let date = js_sys::Date::new(&JsValue::from_f64(ms as f64));
        format!(
            "{}-{:02}-{:02} {:02}:{:02}",
            date.get_full_year(),
            date.get_month() + 1,
            date.get_date(),
            date.get_hours(),
            date.get_minutes()
        )
    }

    /// Hold this record's lock until the tab closes, so other tabs know it is in use.
    pub(crate) fn hold(id: &str) {
        let keep = Closure::<dyn FnMut(JsValue) -> JsValue>::once_into_js(
            move |_lock: JsValue| -> JsValue {
                // A promise that never ends keeps the lock.
                js_sys::Promise::new(&mut |_resolve, _reject| {}).into()
            },
        );
        let _ = request_lock(id, &js_sys::Object::new().into(), &keep);
    }

    /// Look for a course left by a tab that is gone, newest first.
    pub(crate) fn find(own: String, tx: Sender<Msg>, ctx: egui::Context) {
        spawn_local(async move {
            let Ok(metas) = list().await else {
                return;
            };
            for meta in metas {
                if meta.id != own && is_free(&meta.id).await {
                    let _ = tx.send(Msg::Found(meta));
                    ctx.request_repaint();
                    return;
                }
            }
        });
    }

    /// Read one stored course.
    pub(crate) fn load(meta: AutosaveMeta, tx: Sender<Msg>, ctx: egui::Context) {
        spawn_local(async move {
            let bytes = read(&meta.id).await.map_err(|e| text_of(&e));
            let _ = tx.send(Msg::Loaded(meta, bytes));
            ctx.request_repaint();
        });
    }

    /// Store one course and drop the oldest over the limit.
    pub(crate) fn write(
        meta: AutosaveMeta,
        bytes: Vec<u8>,
        content: Content,
        tx: Sender<Msg>,
        ctx: egui::Context,
    ) {
        spawn_local(async move {
            let result = put(&meta, &bytes).await;
            if result.is_ok()
                && let Ok(metas) = list().await
            {
                for id in to_prune(&metas, &meta.id) {
                    if is_free(&id).await {
                        let _ = delete(&id).await;
                    }
                }
            }
            let _ = tx.send(Msg::Written(content, result.map_err(|e| text_of(&e))));
            ctx.request_repaint();
        });
    }

    /// Remove one stored course. Best effort: what stays is offered again.
    pub(crate) fn remove(id: String) {
        spawn_local(async move {
            let _ = delete(&id).await;
        });
    }

    fn text_of(error: &JsValue) -> String {
        js_sys::Reflect::get(error, &JsValue::from_str("message"))
            .ok()
            .and_then(|m| m.as_string())
            .or_else(|| error.as_string())
            .unwrap_or_else(|| "browser storage".to_owned())
    }

    /// The end of a request as a future of its result.
    async fn done(request: &IdbRequest) -> Result<JsValue, JsValue> {
        let promise = js_sys::Promise::new(&mut |resolve, reject| {
            request.set_onsuccess(Some(&resolve));
            request.set_onerror(Some(&reject));
        });
        match JsFuture::from(promise).await {
            Ok(_event) => request.result(),
            Err(_event) => Err(request
                .error()
                .ok()
                .flatten()
                .map_or(JsValue::UNDEFINED, JsValue::from)),
        }
    }

    /// The end of a transaction: only then is the data on disk.
    async fn committed(transaction: &IdbTransaction) -> Result<(), JsValue> {
        let promise = js_sys::Promise::new(&mut |resolve, reject| {
            transaction.set_oncomplete(Some(&resolve));
            transaction.set_onabort(Some(&reject));
            transaction.set_onerror(Some(&reject));
        });
        match JsFuture::from(promise).await {
            Ok(_event) => Ok(()),
            Err(_event) => Err(transaction
                .error()
                .map_or(JsValue::UNDEFINED, JsValue::from)),
        }
    }

    async fn open() -> Result<IdbDatabase, JsValue> {
        let factory = web_sys::window()
            .ok_or(JsValue::UNDEFINED)?
            .indexed_db()?
            .ok_or(JsValue::UNDEFINED)?;
        let request = factory.open_with_u32(DATABASE, 1)?;
        let upgrading = request.clone();
        let upgrade = Closure::<dyn FnMut(JsValue)>::once_into_js(move |_event: JsValue| {
            if let Ok(database) = upgrading.result()
                && let Ok(database) = database.dyn_into::<IdbDatabase>()
            {
                let _ = database.create_object_store(META);
                let _ = database.create_object_store(DATA);
            }
        });
        request.set_onupgradeneeded(Some(upgrade.unchecked_ref()));
        done(&request).await?.dyn_into::<IdbDatabase>()
    }

    fn both(database: &IdbDatabase) -> Result<IdbTransaction, JsValue> {
        let stores = js_sys::Array::new();
        stores.push(&JsValue::from_str(META));
        stores.push(&JsValue::from_str(DATA));
        database.transaction_with_str_sequence_and_mode(&stores, IdbTransactionMode::Readwrite)
    }

    async fn put(meta: &AutosaveMeta, bytes: &[u8]) -> Result<(), JsValue> {
        let described =
            serde_json::to_string(meta).map_err(|e| JsValue::from_str(&e.to_string()))?;
        let database = open().await?;
        let transaction = both(&database)?;
        let key = JsValue::from_str(&meta.id);
        let data: JsValue = js_sys::Uint8Array::from(bytes).into();
        transaction.object_store(DATA)?.put_with_key(&data, &key)?;
        transaction
            .object_store(META)?
            .put_with_key(&JsValue::from_str(&described), &key)?;
        let result = committed(&transaction).await;
        database.close();
        result
    }

    async fn delete(id: &str) -> Result<(), JsValue> {
        let database = open().await?;
        let transaction = both(&database)?;
        let key = JsValue::from_str(id);
        transaction.object_store(DATA)?.delete(&key)?;
        transaction.object_store(META)?.delete(&key)?;
        let result = committed(&transaction).await;
        database.close();
        result
    }

    async fn read(id: &str) -> Result<Vec<u8>, JsValue> {
        let database = open().await?;
        let request = database
            .transaction_with_str(DATA)?
            .object_store(DATA)?
            .get(&JsValue::from_str(id))?;
        let value = done(&request).await?;
        database.close();
        Ok(value.dyn_into::<js_sys::Uint8Array>()?.to_vec())
    }

    async fn list() -> Result<Vec<AutosaveMeta>, JsValue> {
        let database = open().await?;
        let request = database
            .transaction_with_str(META)?
            .object_store(META)?
            .get_all()?;
        let value = done(&request).await?;
        database.close();
        let raw: Vec<String> = js_sys::Array::from(&value)
            .iter()
            .filter_map(|v| v.as_string())
            .collect();
        Ok(newest_first(&raw))
    }

    /// `navigator.locks.request`, or `None` where the browser has no locks.
    fn request_lock(id: &str, options: &JsValue, callback: &JsValue) -> Option<js_sys::Promise> {
        let window = web_sys::window()?;
        let navigator =
            js_sys::Reflect::get(window.as_ref(), &JsValue::from_str("navigator")).ok()?;
        let locks = js_sys::Reflect::get(&navigator, &JsValue::from_str("locks")).ok()?;
        let request: js_sys::Function = js_sys::Reflect::get(&locks, &JsValue::from_str("request"))
            .ok()?
            .dyn_into()
            .ok()?;
        let arguments = js_sys::Array::new();
        arguments.push(&JsValue::from_str(&format!("coursecraft-autosave-{id}")));
        arguments.push(options);
        arguments.push(callback);
        request
            .apply(&locks, &arguments)
            .ok()?
            .dyn_into::<js_sys::Promise>()
            .ok()
    }

    /// Whether no open tab uses this record. A browser without locks cannot tell: then the
    /// record counts as free, and at worst a tab still open writes it again.
    async fn is_free(id: &str) -> bool {
        let options = js_sys::Object::new();
        let _ = js_sys::Reflect::set(&options, &JsValue::from_str("ifAvailable"), &JsValue::TRUE);
        let answer =
            Closure::<dyn FnMut(JsValue) -> JsValue>::once_into_js(|lock: JsValue| -> JsValue {
                JsValue::from_bool(!lock.is_null())
            });
        let Some(promise) = request_lock(id, &options.into(), &answer) else {
            return true;
        };
        match JsFuture::from(promise).await {
            Ok(free) => free.as_bool().unwrap_or(true),
            Err(_) => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AutosaveMeta, Content, MAX_RECORD_BYTES, MAX_RECORDS, Problem, WebAutosave, fits,
        newest_first, to_prune,
    };

    fn meta(id: &str, saved_at_ms: u64) -> AutosaveMeta {
        AutosaveMeta {
            id: id.to_owned(),
            title: "Course".to_owned(),
            file_name: None,
            saved_at_ms,
        }
    }

    fn at(revision: u64) -> Content {
        Content {
            revision,
            typing: None,
        }
    }

    #[test]
    fn a_change_is_written_once_after_the_wait() {
        let mut tab = WebAutosave::new("tab".to_owned());
        assert!(!tab.take_due(0.0, 1, false, at(1)), "nothing unsaved");
        assert_eq!(tab.wait(0.0), None);
        assert!(!tab.take_due(10.0, 1, true, at(2)));
        assert_eq!(tab.wait(10.0), Some(60.0));
        // More changes do not push the save away.
        assert!(!tab.take_due(50.0, 1, true, at(3)));
        assert!(tab.take_due(70.0, 1, true, at(4)));
        tab.writing();
        tab.written(at(4));
        assert!(!tab.take_due(500.0, 1, true, at(4)), "already stored");
        assert_eq!(tab.wait(500.0), None);
        // Text being typed counts as a change, with the same revision.
        let typing = Content {
            revision: 4,
            typing: Some(7),
        };
        assert!(!tab.take_due(500.0, 1, true, typing));
        assert!(tab.take_due(560.0, 1, true, typing));
    }

    #[test]
    fn autosave_can_be_off_and_never_runs_twice_at_once() {
        let mut tab = WebAutosave::new("tab".to_owned());
        assert!(!tab.take_due(0.0, 0, true, at(1)));
        assert!(!tab.take_due(9999.0, 0, true, at(1)));
        assert!(!tab.take_due(0.0, 1, true, at(1)));
        tab.writing();
        assert!(!tab.take_due(100.0, 1, true, at(2)), "one write is running");
        tab.written(at(1));
        assert!(tab.take_due(101.0, 1, true, at(2)));
    }

    #[test]
    fn the_record_goes_when_the_work_is_saved_and_not_before() {
        let mut tab = WebAutosave::new("tab".to_owned());
        assert!(!tab.take_removal(false, false), "nothing was stored");
        tab.writing();
        assert!(!tab.take_removal(false, false), "wait for the write");
        tab.written(at(1));
        assert!(!tab.take_removal(true, false));
        assert!(!tab.take_removal(false, true));
        assert!(tab.take_removal(false, false));
        assert!(!tab.take_removal(false, false), "once");
    }

    #[test]
    fn a_problem_is_told_once_until_a_save_works() {
        let mut tab = WebAutosave::new("tab".to_owned());
        assert!(tab.failed(at(1), Problem::TooLarge));
        assert!(!tab.failed(at(2), Problem::TooLarge));
        assert!(tab.failed(at(3), Problem::Refused));
        tab.written(at(4));
        assert!(tab.failed(at(5), Problem::Refused));
        assert!(!tab.take_due(0.0, 1, true, at(5)), "not tried again as is");
    }

    #[test]
    fn a_restored_record_is_taken_over() {
        let mut tab = WebAutosave::new("new".to_owned());
        tab.adopt("old".to_owned());
        assert_eq!(tab.id, "old");
        assert!(tab.offer.is_none());
        assert!(tab.take_removal(false, false), "saving removes it");
    }

    #[test]
    fn the_newest_readable_course_comes_first() {
        let raw = vec![
            serde_json::to_string(&meta("a", 5)).expect("json"),
            "{broken".to_owned(),
            r#"{"id":"","title":"x","saved_at_ms":99}"#.to_owned(),
            r#"{"id":"b","title":"x","saved_at_ms":9,"later":true}"#.to_owned(),
            r#"{"id":"c","title":"x","saved_at_ms":-1}"#.to_owned(),
        ];
        let ids: Vec<String> = newest_first(&raw).into_iter().map(|m| m.id).collect();
        assert_eq!(ids, ["b", "a"]);
    }

    #[test]
    fn the_store_stays_bounded_and_keeps_this_tab() {
        let metas: Vec<AutosaveMeta> = (0..6).map(|n| meta(&format!("t{n}"), 100 - n)).collect();
        assert_eq!(to_prune(&metas, "t5"), ["t2", "t3", "t4"]);
        assert_eq!(to_prune(&metas, "t0"), ["t3", "t4", "t5"]);
        assert!(to_prune(&metas[..MAX_RECORDS], "t0").is_empty());

        assert!(fits([MAX_RECORD_BYTES as usize]));
        assert!(!fits([MAX_RECORD_BYTES as usize, 1]));
        assert!(!fits([usize::MAX, usize::MAX]));
    }
}
