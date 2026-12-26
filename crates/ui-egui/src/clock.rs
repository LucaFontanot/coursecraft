//! The time of day in every build of the editor: `SystemTime` panics in a browser.

/// Seconds since 1970, UTC.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn unix_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// Seconds since 1970, UTC.
#[cfg(target_arch = "wasm32")]
pub(crate) fn unix_seconds() -> u64 {
    (js_sys::Date::now() / 1000.0).max(0.0) as u64
}
