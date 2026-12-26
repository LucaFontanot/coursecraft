//! One still picture of a screen, window or area, chosen in the system's own picker.
//!
//! The app never reads the screen itself. On Linux it asks the desktop portal
//! (`org.freedesktop.portal.Screenshot`), which works the same on Wayland and X11 and
//! shows its own window to choose and to refuse. On macOS it runs the system's
//! `screencapture` in its interactive mode. Windows hands a picture back only through the
//! clipboard, so there the control is disabled and points at the shortcut.

use coursecraft_ui_egui::ScreenshotSupport;

/// PNG bytes, `None` when the author cancelled, or why it failed (for the author).
pub(crate) type Outcome = Result<Option<Vec<u8>>, String>;

/// The picker while it is open: the course it was opened for ([`Editor::course_epoch`]) and
/// where the answer comes.
///
/// [`Editor::course_epoch`]: coursecraft_ui_egui::Editor::course_epoch
pub(crate) type Job = (u64, std::sync::mpsc::Receiver<Outcome>);

/// Largest screenshot file read from disk.
#[cfg(any(target_os = "linux", target_os = "macos"))]
const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;

/// Whether this computer seems to have a picker to ask, without asking anyone.
/// [`probe`] says for certain.
#[must_use]
pub(crate) fn support() -> ScreenshotSupport {
    if cfg!(target_os = "macos") {
        ScreenshotSupport::Ready
    } else if cfg!(windows) {
        ScreenshotSupport::PasteOnWindows
    } else if cfg!(target_os = "linux") && has_session_bus() {
        ScreenshotSupport::Ready
    } else {
        ScreenshotSupport::NoPicker
    }
}

/// Whether this computer has a picker to ask. Runs on a worker thread: on Linux it asks the
/// desktop portal, which may have to start first.
#[must_use]
pub(crate) fn probe() -> ScreenshotSupport {
    #[cfg(target_os = "linux")]
    if support() == ScreenshotSupport::Ready {
        return portal::support_for(&portal::version());
    }
    support()
}

/// The portal is reached over the session bus.
fn has_session_bus() -> bool {
    std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some_and(|v| !v.is_empty())
        || std::env::var_os("XDG_RUNTIME_DIR")
            .is_some_and(|dir| std::path::Path::new(&dir).join("bus").exists())
}

/// Ask the system for one picture, waiting until the author chose or cancelled.
/// Runs on a worker thread.
#[cfg(target_os = "linux")]
pub(crate) fn take() -> Outcome {
    portal::take()
}

/// Ask the system for one picture, waiting until the author chose or cancelled.
/// Runs on a worker thread.
#[cfg(target_os = "macos")]
pub(crate) fn take() -> Outcome {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let path = std::env::temp_dir().join(format!(
        "coursecraft-screenshot-{}-{nanos}.png",
        std::process::id()
    ));
    // -i: choose an area or, with the space bar, a window. -x: no camera sound.
    let status = std::process::Command::new("/usr/sbin/screencapture")
        .args(["-i", "-x", "-t", "png"])
        .arg(&path)
        .status()
        .map_err(|e| e.to_string())?;
    // Cancelling writes no file.
    if !path.exists() {
        return if status.success() || status.code() == Some(1) {
            Ok(None)
        } else {
            Err(status.to_string())
        };
    }
    let bytes = read_capped(&path);
    let _ = std::fs::remove_file(&path);
    bytes.map(Some)
}

/// No picker here: the control is disabled, so this only answers a stray request.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub(crate) fn take() -> Outcome {
    Err("no system picker".to_owned())
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn read_capped(path: &std::path::Path) -> Result<Vec<u8>, String> {
    use std::io::Read as _;
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err("the picture is too large".to_owned());
    }
    Ok(bytes)
}

#[cfg(target_os = "linux")]
mod portal {
    use std::collections::HashMap;
    use std::path::PathBuf;

    use zbus::blocking::{Connection, Proxy};
    use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

    use coursecraft_ui_egui::ScreenshotSupport;

    use super::{Outcome, read_capped};

    /// The first version that lets the author choose what to take. An older one would take
    /// the whole screen at once.
    const FIRST_WITH_PICKER: u32 = 2;

    const BUS: &str = "org.freedesktop.portal.Desktop";
    const DESKTOP: &str = "/org/freedesktop/portal/desktop";
    const SCREENSHOT: &str = "org.freedesktop.portal.Screenshot";
    const REQUEST: &str = "org.freedesktop.portal.Request";

    pub(super) fn take() -> Outcome {
        match ask() {
            Ok(Some(uri)) => {
                let path = file_path(&uri).ok_or_else(|| "no picture file".to_owned())?;
                read_capped(&path).map(Some)
            }
            Ok(None) => Ok(None),
            Err(error) => Err(error.to_string()),
        }
    }

    /// The version of the portal's screenshot service; an error when there is none.
    pub(super) fn version() -> zbus::Result<u32> {
        let conn = Connection::session()?;
        Proxy::new(&conn, BUS, DESKTOP, SCREENSHOT)?.get_property("version")
    }

    /// The control is disabled only when the service is known to be missing or too old. After
    /// any other error, such as a desktop slow to start, it stays on and a click reports
    /// what is wrong.
    pub(super) fn support_for(version: &zbus::Result<u32>) -> ScreenshotSupport {
        let unusable = match version {
            Ok(version) => *version < FIRST_WITH_PICKER,
            Err(error) => is_missing(error),
        };
        if unusable {
            ScreenshotSupport::NoPicker
        } else {
            ScreenshotSupport::Ready
        }
    }

    /// Whether the bus answered that there is no portal, or no screenshot service in it.
    fn is_missing(error: &zbus::Error) -> bool {
        use zbus::fdo::Error as Fdo;
        match error {
            zbus::Error::InterfaceNotFound => true,
            zbus::Error::FDO(error) => matches!(
                **error,
                Fdo::ServiceUnknown(_)
                    | Fdo::UnknownObject(_)
                    | Fdo::UnknownInterface(_)
                    | Fdo::UnknownProperty(_)
                    // What GLib services answer for an interface they do not have.
                    | Fdo::InvalidArgs(_)
            ),
            zbus::Error::MethodError(name, _, _) => matches!(
                name.as_str(),
                "org.freedesktop.DBus.Error.ServiceUnknown"
                    | "org.freedesktop.DBus.Error.UnknownObject"
                    | "org.freedesktop.DBus.Error.UnknownInterface"
                    | "org.freedesktop.DBus.Error.UnknownProperty"
                    | "org.freedesktop.DBus.Error.InvalidArgs"
            ),
            _ => false,
        }
    }

    /// What the portal's answer means: the address of the picture, or `None` when the
    /// author cancelled (code 1).
    pub(super) fn picked(code: u32, uri: Option<String>) -> Result<Option<String>, String> {
        match (code, uri) {
            (0, Some(uri)) => Ok(Some(uri)),
            (0, None) => Err("no picture in the answer".to_owned()),
            (1, _) => Ok(None),
            _ => Err(format!("the system's picker ended with code {code}")),
        }
    }

    /// The address of the picture file, or `None` when the author cancelled.
    fn ask() -> zbus::Result<Option<String>> {
        let conn = Connection::session()?;
        let desktop = Proxy::new(&conn, BUS, DESKTOP, SCREENSHOT)?;
        // Starts the portal when it is not running, and fails here when it takes no pictures.
        let version: u32 = desktop.get_property("version")?;
        if version < FIRST_WITH_PICKER {
            return Err(zbus::Error::Failure(
                "this system's screenshot service is too old".to_owned(),
            ));
        }

        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let token = format!("coursecraft_{}_{nanos}", std::process::id());
        let sender = conn
            .unique_name()
            .map(|name| name.as_str().to_owned())
            .unwrap_or_default();
        // Listen before asking, so a quick answer is not missed.
        let expected = request_path(&sender, &token);
        let request = Proxy::new(&conn, BUS, expected.as_str(), REQUEST)?;
        let mut answers = request.receive_signal("Response")?;

        let options: HashMap<&str, Value<'_>> = HashMap::from([
            ("handle_token", Value::from(token.as_str())),
            ("interactive", Value::from(true)),
            ("modal", Value::from(true)),
        ]);
        let handle: OwnedObjectPath = desktop.call("Screenshot", &("", options))?;
        if handle.as_str() != expected {
            // Portals from before handle tokens choose the path themselves.
            let request = Proxy::new(&conn, BUS, handle.as_str(), REQUEST)?;
            answers = request.receive_signal("Response")?;
        }
        let Some(message) = answers.next() else {
            return Err(zbus::Error::Failure(
                "the system's picker stopped".to_owned(),
            ));
        };
        let body = message.body();
        let (code, results): (u32, HashMap<String, OwnedValue>) = body.deserialize()?;
        let uri = match results.get("uri") {
            Some(uri) => Some(<&str>::try_from(uri)?.to_owned()),
            None => None,
        };
        picked(code, uri).map_err(zbus::Error::Failure)
    }

    /// Where the portal says it will answer a request with this token.
    pub(super) fn request_path(sender: &str, token: &str) -> String {
        let sender = sender.trim_start_matches(':').replace('.', "_");
        format!("/org/freedesktop/portal/desktop/request/{sender}/{token}")
    }

    /// The local file behind a `file://` address; `None` for any other address.
    pub(super) fn file_path(uri: &str) -> Option<PathBuf> {
        use std::os::unix::ffi::OsStringExt as _;
        let rest = uri.strip_prefix("file://")?;
        let rest = rest.strip_prefix("localhost").unwrap_or(rest);
        if !rest.starts_with('/') {
            return None;
        }
        let mut out = Vec::with_capacity(rest.len());
        let mut bytes = rest.bytes();
        while let Some(byte) = bytes.next() {
            if byte == b'%' {
                let high = char::from(bytes.next()?).to_digit(16)?;
                let low = char::from(bytes.next()?).to_digit(16)?;
                let value = u8::try_from(high * 16 + low).ok()?;
                if value == 0 {
                    return None;
                }
                out.push(value);
            } else {
                out.push(byte);
            }
        }
        Some(PathBuf::from(std::ffi::OsString::from_vec(out)))
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::portal::{file_path, picked, request_path, support_for};
    use coursecraft_ui_egui::ScreenshotSupport;
    use std::path::PathBuf;

    #[test]
    fn the_answer_is_expected_at_the_portal_s_path() {
        assert_eq!(
            request_path(":1.42", "abc"),
            "/org/freedesktop/portal/desktop/request/1_42/abc"
        );
    }

    #[test]
    fn only_a_cancel_is_silent() {
        let uri = Some("file:///a.png".to_owned());
        assert_eq!(picked(0, uri.clone()), Ok(uri.clone()));
        assert_eq!(picked(1, None), Ok(None));
        assert!(picked(0, None).is_err());
        assert!(picked(2, None).is_err());
        assert!(picked(7, uri).is_err());
    }

    #[test]
    fn only_a_missing_or_old_portal_disables_the_control() {
        use zbus::fdo::Error as Fdo;
        let failed = |error| support_for(&Err(zbus::Error::FDO(Box::new(error))));
        assert_eq!(support_for(&Ok(1)), ScreenshotSupport::NoPicker);
        assert_eq!(support_for(&Ok(2)), ScreenshotSupport::Ready);
        for missing in [
            Fdo::ServiceUnknown(String::new()),
            Fdo::UnknownInterface(String::new()),
            Fdo::InvalidArgs(String::new()),
        ] {
            assert_eq!(failed(missing), ScreenshotSupport::NoPicker);
        }
        for passing in [
            Fdo::NoReply(String::new()),
            Fdo::Timeout(String::new()),
            Fdo::Failed(String::new()),
        ] {
            assert_eq!(failed(passing), ScreenshotSupport::Ready);
        }
        let other = zbus::Error::Failure("slow".to_owned());
        assert_eq!(support_for(&Err(other)), ScreenshotSupport::Ready);
    }

    #[test]
    fn a_file_address_becomes_a_path_and_nothing_else_does() {
        assert_eq!(
            file_path("file:///home/a/My%20Shot%C3%A9.png"),
            Some(PathBuf::from("/home/a/My Shoté.png"))
        );
        assert_eq!(
            file_path("file://localhost/tmp/a.png"),
            Some(PathBuf::from("/tmp/a.png"))
        );
        for bad in [
            "https://example.com/a.png",
            "file://server/a.png",
            "file:///a%",
            "file:///a%2",
            "file:///a%zz",
            "file:///a%00.png",
            "",
        ] {
            assert_eq!(file_path(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_missing_picture_file_is_an_error_not_a_crash() {
        assert!(super::read_capped(std::path::Path::new("/nonexistent/shot.png")).is_err());
    }
}
