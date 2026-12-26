//! The few HTML pages the server writes itself.

use crate::http::Response;

const STYLE: &str = "body{font:16px/1.5 system-ui,sans-serif;max-width:60rem;margin:2rem auto;\
padding:0 1rem;color:#1b1f24;background:#fff}table{border-collapse:collapse;width:100%}\
th,td{text-align:left;padding:.4rem .6rem;border-bottom:1px solid #c8ccd1}\
label{display:block;padding:.4rem 0}button{font:inherit;padding:.5rem 1rem;margin-top:1rem}\
a,button,input{outline-offset:3px}";

/// Escape text for HTML content and quoted attributes.
pub(crate) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

/// A page with no script. `body` is HTML whose texts are already escaped.
pub(crate) fn page(status: u16, title: &str, body: &str) -> Response {
    page_with_policy(status, title, body, "")
}

/// A page whose only script carries `nonce`, a random base64url token.
pub(crate) fn page_with_script(title: &str, body: &str, script: &str, nonce: &str) -> Response {
    let body = format!("{body}<script nonce=\"{nonce}\">{script}</script>");
    page_with_policy(200, title, &body, &format!("; script-src 'nonce-{nonce}'"))
}

fn page_with_policy(status: u16, title: &str, body: &str, policy: &str) -> Response {
    let mut response = Response::html(
        status,
        format!(
            "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
<meta name=\"viewport\" content=\"width=device-width\"><title>{title}</title>\
<style>{STYLE}</style></head><body><main><h1>{title}</h1>{body}</main></body></html>",
            title = escape(title),
        ),
    );
    for (name, value) in [
        (
            "Content-Security-Policy",
            format!("default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'{policy}"),
        ),
        ("Cache-Control", "no-store".into()),
        ("X-Content-Type-Options", "nosniff".into()),
        ("Referrer-Policy", "strict-origin-when-cross-origin".into()),
    ] {
        response.headers.push((name.into(), value));
    }
    response
}
