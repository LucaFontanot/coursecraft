//! Opening links and packaged files for the learner. The runtime checks every address
//! before it emits the effect (`docs/spec/triggers.md` › Opening links and files).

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

/// Open `url` in a new tab.
pub(crate) fn open_url(ctx: &egui::Context, url: &str) {
    ctx.open_url(egui::OpenUrl::new_tab(address(url)));
}

/// Save the packaged file at `url` as `name`. A browser that refuses opens it instead.
#[cfg(target_arch = "wasm32")]
pub(crate) fn download_file(ctx: &egui::Context, url: &str, name: &str) {
    if save_as(&address(url), name).is_none() {
        open_url(ctx, url);
    }
}

/// The desktop player has the file beside the course: it opens it.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn download_file(ctx: &egui::Context, url: &str, _name: &str) {
    open_url(ctx, url);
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
