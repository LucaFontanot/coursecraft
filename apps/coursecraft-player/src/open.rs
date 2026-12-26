//! Opening links and packaged files for the learner. The runtime emits only addresses it has
//! checked: `http`, `https`, `mailto` or a safe path under `media/`
//! (`docs/spec/triggers.md` › Opening links and files). The desktop player opens such a path
//! from the folder of the course it plays, and nothing that leads outside that folder.

#[cfg(any(target_arch = "wasm32", test))]
use coursecraft_course::URL_WINDOW_RANGE;
use coursecraft_course::UrlWindow;
use std::path::Path;

/// The address of a link or a packaged file in this build of the player.
///
/// A review page plays exactly as published, external links included. Only a packaged path
/// is rewritten, to the copy embedded in the one file; anything else opens as it is, as in
/// a web package.
#[cfg(target_arch = "wasm32")]
fn address(url: &str) -> String {
    if let Some(local) = crate::review::local_url(url) {
        return local;
    }
    url.to_owned()
}

/// The address of a link, or of a packaged file in `media`, the course's own folder. `None`
/// when it is neither, or the file is not in that folder.
#[cfg(not(target_arch = "wasm32"))]
fn address(url: &str, media: Option<&Path>) -> Option<String> {
    if coursecraft_course::is_valid_link_url(url) {
        return Some(url.to_owned());
    }
    coursecraft_format::media_file_url(media?, url)
}

/// Where `url` opens. A mail address opens the mail program, so it never takes the place of
/// the course nor gets a window.
#[cfg(any(target_arch = "wasm32", test))]
fn window_for(url: &str, window: Option<UrlWindow>) -> Option<UrlWindow> {
    let mail = url
        .get(..7)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("mailto:"));
    window.filter(|_| !mail)
}

/// The features of a window of this size. `noopener` keeps the page away from the player.
#[cfg(any(target_arch = "wasm32", test))]
fn popup_features(width: u32, height: u32) -> String {
    let within = |size: u32| size.clamp(*URL_WINDOW_RANGE.start(), *URL_WINDOW_RANGE.end());
    format!(
        "popup,width={},height={},noopener",
        within(width),
        within(height)
    )
}

/// Open `url` where the action asks. `None` is a new tab. A page finds the course's files
/// beside itself, so it needs no folder.
#[cfg(target_arch = "wasm32")]
pub(crate) fn open_url(
    ctx: &egui::Context,
    url: &str,
    window: Option<UrlWindow>,
    _media: Option<&Path>,
) {
    match window_for(url, window) {
        Some(UrlWindow::Same) => {
            crate::lifecycle::leave_for_another_page();
            ctx.open_url(egui::OpenUrl::same_tab(address(url)));
        }
        Some(UrlWindow::Popup { width, height }) => {
            let opened = web_sys::window().and_then(|page| {
                page.open_with_url_and_target_and_features(
                    &address(url),
                    "_blank",
                    &popup_features(width, height),
                )
                .ok()
            });
            if opened.is_none() {
                ctx.open_url(egui::OpenUrl::new_tab(address(url)));
            }
        }
        None => ctx.open_url(egui::OpenUrl::new_tab(address(url))),
    }
}

/// The desktop player has no page of its own to replace: the browser opens the address.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn open_url(
    ctx: &egui::Context,
    url: &str,
    _window: Option<UrlWindow>,
    media: Option<&Path>,
) {
    match address(url, media) {
        Some(address) => ctx.open_url(egui::OpenUrl::new_tab(address)),
        None => log::warn!("not a file of this course, so it is not opened: {url:?}"),
    }
}

/// Save the packaged file at `url` as `name`. A browser that refuses opens it instead.
#[cfg(target_arch = "wasm32")]
pub(crate) fn download_file(ctx: &egui::Context, url: &str, name: &str, media: Option<&Path>) {
    if save_as(&address(url), name).is_none() {
        open_url(ctx, url, None, media);
    }
}

/// The desktop player has the file beside the course: it opens it.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn download_file(ctx: &egui::Context, url: &str, _name: &str, media: Option<&Path>) {
    open_url(ctx, url, None, media);
}

#[cfg(target_arch = "wasm32")]
fn save_as(url: &str, name: &str) -> Option<()> {
    use eframe::wasm_bindgen::JsCast as _;

    let document = web_sys::window()?.document()?;
    let body = document.body()?;
    let anchor = document
        .create_element("a")
        .ok()?
        .dyn_into::<web_sys::HtmlAnchorElement>()
        .ok()?;
    anchor.set_href(url);
    anchor.set_download(name);
    // Where the browser ignores `download`, the file must not replace the player.
    anchor.set_target("_blank");
    body.append_child(&anchor).ok()?;
    anchor.click();
    anchor.remove();
    Some(())
}

#[cfg(test)]
mod tests {
    use super::{popup_features, window_for};
    use coursecraft_course::UrlWindow;

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_packaged_file_opens_from_the_folder_of_the_course() {
        let dir =
            std::env::temp_dir().join(format!("coursecraft-open-file-{}", std::process::id()));
        let media = dir.join("media");
        std::fs::create_dir_all(&media).expect("folder");
        std::fs::write(media.join("my guide.pdf"), b"guide").expect("file");
        std::fs::write(dir.join("other.pdf"), b"other").expect("file");
        let opened = |url: &str| super::address(url, Some(&media));

        let guide = opened("media/my%20guide.pdf").expect("the course's file");
        assert!(
            guide.starts_with("file:///") && guide.ends_with("/media/my%20guide.pdf"),
            "{guide}"
        );
        assert_eq!(
            opened("https://example.com").as_deref(),
            Some("https://example.com")
        );
        for refused in ["media/../other.pdf", "media/none.pdf", "file:///etc/hosts"] {
            assert_eq!(opened(refused), None, "{refused}");
        }
        assert_eq!(super::address("media/my%20guide.pdf", None), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_mail_address_never_replaces_the_course() {
        let same = Some(UrlWindow::Same);
        assert_eq!(window_for("https://example.com", same), same);
        assert_eq!(window_for("MailTo:someone@example.com", same), None);
        assert_eq!(window_for("https://example.com", None), None);
    }

    #[test]
    fn a_window_has_a_sane_size_and_no_way_back_to_the_player() {
        assert_eq!(
            popup_features(800, 600),
            "popup,width=800,height=600,noopener"
        );
        assert_eq!(
            popup_features(0, u32::MAX),
            "popup,width=100,height=4000,noopener"
        );
    }
}
