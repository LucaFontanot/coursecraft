//! Opening links and packaged files for the learner. The runtime checks every address
//! before it emits the effect (`docs/spec/triggers.md` › Opening links and files).

#[cfg(any(target_arch = "wasm32", test))]
use coursecraft_course::URL_WINDOW_RANGE;
use coursecraft_course::UrlWindow;

/// The address of a link or a packaged file in this build of the player.
///
/// A review page plays exactly as published, external links included. Only a packaged path
/// is rewritten, to the copy embedded in the one file; anything else opens as it is, as in
/// a web package.
fn address(url: &str) -> String {
    #[cfg(target_arch = "wasm32")]
    if let Some(local) = crate::review::local_url(url) {
        return local;
    }
    url.to_owned()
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

/// Open `url` where the action asks. `None` is a new tab.
#[cfg(target_arch = "wasm32")]
pub(crate) fn open_url(ctx: &egui::Context, url: &str, window: Option<UrlWindow>) {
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
pub(crate) fn open_url(ctx: &egui::Context, url: &str, _window: Option<UrlWindow>) {
    ctx.open_url(egui::OpenUrl::new_tab(address(url)));
}

/// Save the packaged file at `url` as `name`. A browser that refuses opens it instead.
#[cfg(target_arch = "wasm32")]
pub(crate) fn download_file(ctx: &egui::Context, url: &str, name: &str) {
    if save_as(&address(url), name).is_none() {
        open_url(ctx, url, None);
    }
}

/// The desktop player has the file beside the course: it opens it.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn download_file(ctx: &egui::Context, url: &str, _name: &str) {
    open_url(ctx, url, None);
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
