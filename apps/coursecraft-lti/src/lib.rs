//! CourseCraft LTI 1.3 tool server (standalone app).
//!
//! A small HTTP/1.1 server that lets an LTI 1.3 platform launch a published
//! CourseCraft course and receive scores back through Assignment and Grade
//! Services. It speaks plain HTTP on loopback; the user's reverse proxy adds
//! HTTPS. The protocol itself lives in `coursecraft-lti`.

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

mod class_page;
pub mod courses;
pub mod http;
mod pages;
mod pick;
mod sending;
pub mod server;
mod state;
pub mod strict_platform;

#[cfg(test)]
mod class_tests;
#[cfg(test)]
mod tests;

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use coursecraft_lti::ToolConfig;
use serde::Deserialize;

use crate::courses::ServedCourse;
use crate::server::{Server, Serving};
use crate::state::{OpenError, StateStore};

/// A configuration file larger than this is refused without parsing.
const MAX_CONFIG_BYTES: u64 = 1024 * 1024;
/// A private key file larger than this is refused without parsing.
const MAX_KEY_BYTES: u64 = 64 * 1024;

/// `lti.json`: one platform registration and the tool's own key.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub issuer: String,
    pub client_id: String,
    pub deployment_id: String,
    pub auth_login_url: String,
    pub auth_token_url: String,
    pub jwks_url: String,
    /// Public HTTPS origin plus path prefix, without a trailing slash.
    pub tool_url: String,
    /// PKCS#8 DER, or PEM with base64 between the `-----` lines.
    pub private_key_file: PathBuf,
    pub key_id: String,
    #[serde(default = "default_listen")]
    pub listen: String,
    /// A folder produced by `coursecraft-cli publish --standard lti -o <dir>`,
    /// or any folder with a published course. Relative paths resolve against
    /// the configuration file.
    ///
    /// Without `courses` this is the only course, `./published` when left out.
    /// With `courses` it stays the first one, so links made before still work.
    #[serde(default)]
    pub course_dir: Option<PathBuf>,
    /// More courses, for an instructor to pick from inside the LMS.
    #[serde(default)]
    pub courses: Vec<CourseConfig>,
    /// Where waiting grades and progress are kept. When left out it is
    /// named after this file: `./lti-state` for `lti.json`. It must be outside
    /// every course folder. One server per folder.
    #[serde(default)]
    pub state_dir: Option<PathBuf>,
    /// An instructor who opens a course link sees the class list first.
    #[serde(default)]
    pub class_list_first: bool,
    #[serde(skip)]
    base_dir: PathBuf,
    /// The name of the file this was read from.
    #[serde(skip)]
    file_name: OsString,
}

/// One entry of `courses`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CourseConfig {
    /// Lowercase letters, digits and hyphens. It is part of every link made
    /// for this course, so it must not change later.
    pub id: String,
    /// The name instructors see; the course's own title when left out.
    #[serde(default)]
    pub title: Option<String>,
    /// The published folder, resolved against the configuration file.
    pub dir: PathBuf,
}

/// Configuration failures, never a panic.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("config: {0}")]
    Io(String),
    #[error("config JSON: {0}")]
    Json(String),
    #[error("private key: {0}")]
    Key(String),
    #[error("courses: {0}")]
    Courses(String),
    #[error("state folder: {0}")]
    State(String),
    #[error("listen: {0}")]
    Listen(String),
}

fn default_listen() -> String {
    "127.0.0.1:8787".into()
}

fn default_course_dir() -> PathBuf {
    PathBuf::from("./published")
}

impl Config {
    /// Read `lti.json`. Relative key and course paths resolve against its folder.
    ///
    /// # Errors
    /// Returns [`ConfigError`] when the file is missing, oversized, not valid
    /// JSON, or has unknown fields.
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let bytes = std::fs::read(path).map_err(|e| ConfigError::Io(e.to_string()))?;
        if bytes.len() as u64 > MAX_CONFIG_BYTES {
            return Err(ConfigError::Io(format!(
                "file is larger than {MAX_CONFIG_BYTES} bytes"
            )));
        }
        let mut config: Self =
            serde_json::from_slice(&bytes).map_err(|e| ConfigError::Json(e.to_string()))?;
        config.base_dir = path.parent().unwrap_or(Path::new(".")).to_path_buf();
        config.file_name = path.file_name().unwrap_or_default().to_os_string();
        Ok(config)
    }

    /// Read the private key and turn this file into a [`ToolConfig`].
    ///
    /// # Errors
    /// Returns [`ConfigError`] when the key file is missing, oversized or not
    /// valid PKCS#8 DER/PEM.
    pub fn tool_config(&self) -> Result<ToolConfig, ConfigError> {
        let key_path = resolve(&self.base_dir, &self.private_key_file);
        let private_key_pkcs8 = read_private_key(&key_path)?;
        Ok(ToolConfig {
            issuer: self.issuer.clone(),
            client_id: self.client_id.clone(),
            deployment_id: self.deployment_id.clone(),
            auth_login_url: self.auth_login_url.clone(),
            auth_token_url: self.auth_token_url.clone(),
            jwks_url: self.jwks_url.clone(),
            tool_url: self.tool_url.clone(),
            private_key_pkcs8,
            key_id: self.key_id.clone(),
        })
    }

    /// The course folder, resolved against the configuration file.
    #[must_use]
    pub fn course_dir(&self) -> PathBuf {
        match &self.course_dir {
            Some(dir) => resolve(&self.base_dir, dir),
            None => resolve(&self.base_dir, &default_course_dir()),
        }
    }

    /// Every course this server serves, the one in `course_dir` first.
    ///
    /// # Errors
    /// Returns [`ConfigError::Courses`] for an invalid or repeated id.
    pub fn served_courses(&self) -> Result<Vec<ServedCourse>, ConfigError> {
        let mut served = Vec::new();
        if self.course_dir.is_some() || self.courses.is_empty() {
            served.push(ServedCourse::single(self.course_dir()));
        }
        for course in &self.courses {
            let dir = resolve(&self.base_dir, &course.dir);
            let Some(listed) = ServedCourse::listed(&course.id, course.title.as_deref(), dir)
            else {
                return Err(ConfigError::Courses(format!(
                    "id {:?} must be 1 to 64 lowercase letters, digits or hyphens",
                    course.id
                )));
            };
            if served
                .iter()
                .any(|other: &ServedCourse| other.segment() == listed.segment())
            {
                return Err(ConfigError::Courses(format!(
                    "id {:?} is there twice",
                    course.id
                )));
            }
            served.push(listed);
        }
        Ok(served)
    }

    /// Bind a server for this configuration, with its state folder open.
    ///
    /// # Errors
    /// Returns [`ConfigError`] when a part of the configuration cannot be used.
    pub fn server(&self) -> Result<Server, ConfigError> {
        let courses = self.served_courses()?;
        let state = self.open_state(&courses)?;
        let serving = Serving {
            courses,
            state,
            class_list_first: self.class_list_first,
        };
        Server::bind_with(self.tool_config()?, serving, &self.listen)
            .map_err(|error| ConfigError::Listen(error.to_string()))
    }

    /// Open the state folder.
    fn open_state(&self, courses: &[ServedCourse]) -> Result<StateStore, ConfigError> {
        let named = self.state_dir.as_deref();
        let dir = match named {
            Some(dir) => resolve(&self.base_dir, dir),
            None => self.base_dir.join(default_state_dir(&self.file_name)),
        };
        let inside_err = || {
            OpenError::Folder(std::io::Error::other(
                "it is inside a course folder, where anyone could read it",
            ))
        };
        let opened = if is_in_a_course(&dir, courses) {
            Err(inside_err())
        } else {
            StateStore::open(&dir).and_then(|state| {
                if is_in_a_course(&dir, courses) {
                    Err(inside_err())
                } else {
                    Ok(state)
                }
            })
        };
        state_or_memory(opened, named.is_some())
    }
}

/// The state folder of a configuration file that names none: `lti-state` for
/// `lti.json`. Two files in one folder get two folders.
fn default_state_dir(file_name: &OsStr) -> OsString {
    let file = Path::new(file_name);
    let is_json = file
        .extension()
        .is_some_and(|extension| extension == "json");
    let name = if is_json { file.file_stem() } else { None };
    let name = name.unwrap_or(file_name);
    let mut dir = if name.is_empty() {
        OsString::from("lti")
    } else {
        name.to_os_string()
    };
    dir.push("-state");
    dir
}

/// An older file names no folder: when the default cannot be used, the server
/// still runs and says what it lacks. A folder that another server holds, or
/// one the owner named, stops the start.
fn state_or_memory(
    opened: Result<StateStore, OpenError>,
    named: bool,
) -> Result<StateStore, ConfigError> {
    match opened {
        Ok(state) => Ok(state),
        Err(error) if named || matches!(error, OpenError::InUse(_)) => {
            Err(ConfigError::State(error.to_string()))
        }
        Err(error) => {
            eprintln!(
                "coursecraft-lti: no state folder ({error}); waiting grades and progress are lost when the server stops"
            );
            Ok(StateStore::memory())
        }
    }
}

/// The URLs and key id to paste into the platform registration.
#[must_use]
pub fn check_text(cfg: &ToolConfig) -> String {
    let base = cfg.tool_url.trim_end_matches('/');
    format!(
        "login  {base}/lti/login\nlaunch {base}/lti/launch\npick   {base}/lti/launch (Deep Linking)\nJWKS   {base}/.well-known/jwks.json\nkey id {}\n",
        cfg.key_id
    )
}

/// Resolve `path` component by component, canonicalizing every existing prefix and
/// collapsing `.` and `..` so non-existent intermediate segments cannot hide a course folder.
fn resolve_for_check(path: &Path) -> PathBuf {
    let mut cur = if path.is_absolute() {
        PathBuf::new()
    } else {
        std::env::current_dir()
            .ok()
            .map(|cwd| std::fs::canonicalize(&cwd).unwrap_or(cwd))
            .unwrap_or_default()
    };
    for component in path.components() {
        match component {
            std::path::Component::Prefix(prefix) => cur.push(prefix.as_os_str()),
            std::path::Component::RootDir => cur.push(std::path::Component::RootDir.as_os_str()),
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                cur.pop();
                if let Ok(canon) = std::fs::canonicalize(&cur) {
                    cur = canon;
                }
            }
            std::path::Component::Normal(part) => {
                cur.push(part);
                if let Ok(canon) = std::fs::canonicalize(&cur) {
                    cur = canon;
                }
            }
        }
    }
    cur
}

/// Whether `dir` resolves inside any served course folder.
fn is_in_a_course(dir: &Path, courses: &[ServedCourse]) -> bool {
    let resolved = resolve_for_check(dir);
    courses.iter().any(|course| {
        let course_dir = resolve_for_check(course.dir());
        resolved.starts_with(course_dir)
    })
}

fn resolve(base: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    }
}

fn read_private_key(path: &Path) -> Result<Vec<u8>, ConfigError> {
    let bytes = std::fs::read(path).map_err(|e| ConfigError::Key(e.to_string()))?;
    if bytes.len() as u64 > MAX_KEY_BYTES {
        return Err(ConfigError::Key(format!(
            "file is larger than {MAX_KEY_BYTES} bytes"
        )));
    }
    if !bytes.starts_with(b"-----BEGIN") {
        return Ok(bytes);
    }
    let text =
        std::str::from_utf8(&bytes).map_err(|_| ConfigError::Key("PEM is not UTF-8".into()))?;
    let body: String = text
        .lines()
        .filter(|line| !line.trim_start().starts_with("-----"))
        .map(str::trim)
        .collect();
    STANDARD
        .decode(body)
        .map_err(|e| ConfigError::Key(format!("PEM base64: {e}")))
}
