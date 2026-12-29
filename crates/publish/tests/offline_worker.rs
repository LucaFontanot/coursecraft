//! Regression tests for the offline service worker (`offline.js` and `offline.rs`).

use std::process::Command;

fn run_node(script: &str) -> Result<(), String> {
    let worker_path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/offline.js");
    let out = Command::new("node")
        .arg("-e")
        .arg(script)
        .arg(worker_path)
        .output()
        .map_err(|e| format!("failed to run node: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "stdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ))
    }
}

const HARNESS: &str = r#"
const assert = require("assert");
const fs = require("fs");
const vm = require("vm");
const source = fs.readFileSync(process.argv[1], "utf8").replace("TRY_MS = 10000", "TRY_MS = 20");
const stores = new Map();
const address = (r) => (typeof r === "string" ? r : r.url);
let room = { quota: 100000, usage: 0, writes: Infinity };
const caches = {
  has: async (name) => stores.has(name),
  keys: async () => [...stores.keys()],
  delete: async (name) => stores.delete(name),
  open: async (name) => {
    if (!stores.has(name)) stores.set(name, new Map());
    const store = stores.get(name);
    return {
      match: async (at) => store.get(address(at))?.clone(),
      delete: async (at) => store.delete(address(at)),
      put: async (at, response) => {
        if (room.writes-- <= 0) throw Object.assign(new Error("full"), { name: "QuotaExceededError" });
        store.set(address(at), response);
      },
    };
  },
};
const page = (build) =>
  '<meta name="coursecraft-standard" content="web">' +
  (build ? `<meta name="coursecraft-offline" content="${build}">` : "");

function spawn(build, files, home, course, fetchFn, { estimate = true, byFolder = true, identity = "" } = {}) {
  const handlers = {};
  const self = {
    registration: { scope: home },
    navigator: estimate ? { storage: { estimate: async () => room } } : {},
    addEventListener: (type, handler) => { handlers[type] = handler; },
    skipWaiting() {},
    clients: { claim: async () => {} },
  };
  const filled = source
    .replace('/*COURSE*/ ""', JSON.stringify(course))
    .replace('/*VERSION*/ ""', JSON.stringify(build))
    .replace('/*IDENTITY*/ ""', JSON.stringify(identity))
    .replace("/*BY_FOLDER*/ true", byFolder ? "true" : "false")
    .replace("/*FILES*/ {}", JSON.stringify(files));
  vm.runInNewContext(filled, {
    self, caches, fetch: fetchFn, URL, Response, Headers, setTimeout, clearTimeout,
  });
  const run = async (type, event) => {
    let result;
    const set = (v) => { result = v; };
    handlers[type]({ ...event, waitUntil: set, respondWith: set });
    return result;
  };
  return {
    get: (path, { range, clientId, resultingClientId } = {}) =>
      run("fetch", {
        request: new Request(new URL(path, home).href, range ? { headers: { range } } : {}),
        clientId,
        resultingClientId,
      }),
    keep: async (version) => {
      let said;
      const from = { postMessage: (m) => { said = m.coursecraft; } };
      await run("message", { data: { coursecraft: "keep", version }, source: from });
      return said;
    },
    activate: () => run("activate", {}),
  };
}

// An LMS launch of a course: `course` is its key (title and all), `identity` is not.
const launch = (build, course, identity, folder, options = {}) =>
  spawn(build, { "index.html": 1 }, "https://host.test/launch/" + folder + "/", course,
    async () => new Response(page(build), { status: 200 }),
    { byFolder: false, identity, ...options });
// No room for as long as the copy named `name` is there: by the estimate, or on writing.
const fullWhile = (name) => ({
  quota: 1000,
  get usage() { return stores.has(name) ? 1000 : 0; },
  get writes() { return Infinity; },
});
const fullOnWriteWhile = (name) => ({
  quota: 1000,
  usage: 0,
  get writes() { return stores.has(name) ? 0 : Infinity; },
  set writes(_) {},
});
const OLD = "coursecraft-offline:old-title:v1";
"#;

#[test]
fn partial_download_is_never_served_and_never_mixes_builds() {
    let script = format!(
        r#"{HARNESS}
(async () => {{
  const HOME = "https://host.test/c/";
  const files = {{ "app_bg.wasm": 4, "index.html": 1 }};
  let host = {{ "index.html": page("v1"), "app_bg.wasm": "WASM" }};
  let failWasm = true;
  let slowIndex = false;
  const fetchFn = async (req) => {{
    const url = address(req);
    const file = decodeURIComponent(new URL(url).pathname).slice("/c/".length) || "index.html";
    if (file === "app_bg.wasm" && failWasm) throw new TypeError("connection dropped");
    if (file === "index.html" && slowIndex) await new Promise((r) => setTimeout(r, 80));
    return new Response(host[file], {{ status: 200 }});
  }};
  const w = spawn("v1", files, HOME, "k", fetchFn);
  assert.equal(await w.keep("v1"), "not-kept");

  failWasm = false;
  slowIndex = true;
  host = {{ "index.html": page("v2"), "app_bg.wasm": "NEW2" }};
  const html = await (await w.get("", {{ resultingClientId: "tab1" }})).text();
  const wasm = await (await w.get("app_bg.wasm", {{ clientId: "tab1" }})).text();
  assert.equal(html, page("v2"));
  assert.equal(wasm, "NEW2");
}})().catch((e) => {{ console.error(e); process.exit(1); }});
"#
    );
    run_node(&script).expect("partial download should never mix builds");
}

#[test]
fn finished_copy_from_older_worker_without_marker_still_serves_offline() {
    let script = format!(
        r#"{HARNESS}
(async () => {{
  const HOME = "https://host.test/c/";
  const files = {{ "index.html": 1, "a.bin": 3 }};
  // Pre-populate cache exactly as an older worker build did (all files + FOLDER, no COMPLETE marker).
  const cache = await caches.open("coursecraft-offline:k:v1");
  await cache.put("https://host.test/coursecraft-offline//folder", new Response(HOME));
  await cache.put("https://host.test/coursecraft-offline/index.html", new Response(page("v1")));
  await cache.put("https://host.test/coursecraft-offline/a.bin", new Response("OLD"));

  const offlineFetch = async () => {{ throw new TypeError("offline"); }};
  const w = spawn("v1", files, HOME, "k", offlineFetch);
  const html = await (await w.get("", {{ resultingClientId: "tab1" }})).text();
  const bin = await (await w.get("a.bin", {{ clientId: "tab1" }})).text();
  assert.equal(html, page("v1"));
  assert.equal(bin, "OLD");
}})().catch((e) => {{ console.error(e); process.exit(1); }});
"#
    );
    run_node(&script).expect("finished legacy cache must still serve while offline");
}

#[test]
fn late_republish_response_stops_new_tabs_while_open_tab_keeps_assets() {
    let script = format!(
        r#"{HARNESS}
(async () => {{
  const HOME = "https://host.test/c/";
  const files = {{ "index.html": 1, "a.bin": 3 }};
  let host = {{ "index.html": page("v1"), "a.bin": "OLD" }};
  let mode = "up";
  const fetchFn = async (req) => {{
    if (mode === "down") throw new TypeError("offline");
    if (mode === "slow") await new Promise((r) => setTimeout(r, 50));
    const file = decodeURIComponent(new URL(address(req)).pathname).slice("/c/".length) || "index.html";
    return new Response(host[file], {{ status: 200 }});
  }};
  stores.clear();
  const w = spawn("v1", files, HOME, "k", fetchFn);
  assert.equal(await w.keep("v1"), "kept");

  host = {{ "index.html": page("v2"), "a.bin": "NEW" }};
  mode = "slow";
  const tab1Html = await (await w.get("", {{ resultingClientId: "tab1" }})).text();
  assert.equal(tab1Html, page("v1"));
  await new Promise((r) => setTimeout(r, 80));

  // Tab 1 (already open from v1 copy) still gets v1's assets while offline.
  mode = "down";
  assert.equal(await (await w.get("a.bin", {{ clientId: "tab1" }})).text(), "OLD");
  // Brand-new Tab 2 must not be served stale v1.
  const tab2Res = await w.get("", {{ resultingClientId: "tab2" }});
  assert.equal(tab2Res.type, "error");
}})().catch((e) => {{ console.error(e); process.exit(1); }});
"#
    );
    run_node(&script).expect("late republish should stop new tabs while keeping open tab assets");
}

#[test]
fn lowercase_percent_encoded_directory_redirect_is_cached() {
    let script = format!(
        r#"{HARNESS}
(async () => {{
  const HOME = "https://host.test/My%20Courses/%E6%97%A5%E6%9C%AC%E8%AA%9E/";
  const files = {{ "index.html": 1, "media/café 1.bin": 3 }};
  const fetchFn = async (req) => {{
    const url = address(req);
    const decoded = decodeURIComponent(new URL(url).pathname);
    if (decoded.endsWith("/index.html")) {{
      const res = new Response(page("v1"), {{ status: 200 }});
      Object.defineProperty(res, "redirected", {{ value: true }});
      Object.defineProperty(res, "url", {{ value: "https://host.test/My%20Courses/%e6%97%a5%e6%9c%ac%e8%aa%9e/" }});
      return res;
    }}
    return new Response("abc", {{ status: 200 }});
  }};
  const w = spawn("v1", files, HOME, "k", fetchFn);
  assert.equal(await w.keep("v1"), "kept");
}})().catch((e) => {{ console.error(e); process.exit(1); }});
"#
    );
    run_node(&script).expect("lowercase percent-encoded directory redirect should cache");
}

#[test]
fn storage_quota_errors_leave_no_empty_cache_and_report_no_room() {
    let script = format!(
        r#"{HARNESS}
(async () => {{
  const HOME = "https://host.test/c/";
  const files = {{ "index.html": 1, "big.bin": 500 }};
  const fetchFn = async () => new Response(page("v1"), {{ status: 200 }});

  // 1. storage.estimate() rejects before opening any cache.
  stores.clear();
  room = {{ quota: 10, usage: 0, writes: Infinity }};
  const w1 = spawn("v1", files, HOME, "k", fetchFn, {{ estimate: true }});
  assert.equal(await w1.keep("v1"), "no-room");
  assert.deepEqual([...stores.keys()], []);

  // 2. QuotaExceededError on FOLDER put deletes cache and reports no-room.
  stores.clear();
  room = {{ quota: 100000, usage: 0, writes: 0 }};
  const w2 = spawn("v2", files, HOME, "k", fetchFn, {{ estimate: false }});
  assert.equal(await w2.keep("v2"), "no-room");
  assert.deepEqual([...stores.keys()], []);

  // 3. QuotaExceededError on COMPLETE marker deletes cache and reports no-room.
  stores.clear();
  room = {{ quota: 100000, usage: 0, writes: 2 }};
  const w3 = spawn("v3", {{ "index.html": 1 }}, HOME, "k", async () => new Response(page("v3"), {{ status: 200 }}), {{ estimate: false }});
  assert.equal(await w3.keep("v3"), "no-room");
  assert.deepEqual([...stores.keys()], []);
}})().catch((e) => {{ console.error(e); process.exit(1); }});
"#
    );
    run_node(&script).expect("quota errors should leave no empty cache and report no-room");
}

#[test]
fn web_two_folder_deployments_keep_separate_caches_while_lms_cleans_old_launch() {
    let script = format!(
        r#"{HARNESS}
(async () => {{
  const files = {{ "index.html": 1 }};
  const fetchV1 = async () => new Response(page("v1"), {{ status: 200 }});
  const fetchV2 = async () => new Response(page("v2"), {{ status: 200 }});

  // Web packages (byFolder = true): /staging/c/ does not wipe /prod/c/.
  stores.clear();
  const prod = spawn("v1", files, "https://host.test/prod/c/", "k", fetchV1, {{ byFolder: true }});
  assert.equal(await prod.keep("v1"), "kept");
  const staging = spawn("v2", files, "https://host.test/staging/c/", "k", fetchV2, {{ byFolder: true }});
  await staging.activate();
  assert.ok(stores.has("coursecraft-offline:k:v1"));

  // LMS packages (byFolder = false): a new launch folder cleans up the older build of the same course.
  stores.clear();
  const oldLaunch = spawn("v1", files, "https://host.test/launch/1/", "k", fetchV1, {{ byFolder: false }});
  assert.equal(await oldLaunch.keep("v1"), "kept");
  const newLaunch = spawn("v2", files, "https://host.test/launch/2/", "k", fetchV2, {{ byFolder: false }});
  await newLaunch.activate();
  assert.ok(!stores.has("coursecraft-offline:k:v1"));
}})().catch((e) => {{ console.error(e); process.exit(1); }});
"#
    );
    run_node(&script).expect("Web folders should stay isolated while LMS cleans old launches");
}

#[test]
fn a_duplicates_copy_survives_when_there_is_room() {
    let script = format!(
        r#"{HARNESS}
(async () => {{
  assert.equal(await launch("v1", "old-title", "same", 1).keep("v1"), "kept");
  assert.equal(await launch("v2", "new-title", "same", 2).keep("v2"), "kept");
  assert.ok(stores.has(OLD));
}})().catch((e) => {{ console.error(e); process.exit(1); }});
"#
    );
    run_node(&script).expect("with room nothing extra is deleted");
}

#[test]
fn a_renamed_courses_old_copy_goes_when_there_is_no_room() {
    let script = format!(
        r#"{HARNESS}
(async () => {{
  for (const [full, estimate] of [[fullWhile, true], [fullOnWriteWhile, false]]) {{
    stores.clear();
    room = {{ quota: 1000, usage: 0, writes: Infinity }};
    assert.equal(await launch("v1", "old-title", "same", 1).keep("v1"), "kept");
    room = full(OLD);
    assert.equal(await launch("v2", "new-title", "same", 2, {{ estimate }}).keep("v2"), "kept");
    assert.deepEqual([...stores.keys()], ["coursecraft-offline:new-title:v2"]);
  }}
}})().catch((e) => {{ console.error(e); process.exit(1); }});
"#
    );
    run_node(&script).expect("a renamed course's old copy should make room");
}

#[test]
fn another_courses_copy_never_goes_for_room() {
    let script = format!(
        r#"{HARNESS}
(async () => {{
  assert.equal(await launch("v1", "old-title", "other", 1).keep("v1"), "kept");
  room = fullWhile(OLD);
  assert.equal(await launch("v2", "new-title", "same", 2).keep("v2"), "no-room");
  assert.deepEqual([...stores.keys()], [OLD]);
}})().catch((e) => {{ console.error(e); process.exit(1); }});
"#
    );
    run_node(&script).expect("an unrelated course's copy must stay");
}

#[test]
fn a_copy_without_an_identity_is_left() {
    let script = format!(
        r#"{HARNESS}
(async () => {{
  assert.equal(await launch("v1", "old-title", "same", 1).keep("v1"), "kept");
  stores.get(OLD).delete("https://host.test/coursecraft-offline//identity");
  room = fullWhile(OLD);
  assert.equal(await launch("v2", "new-title", "same", 2).keep("v2"), "no-room");
  assert.deepEqual([...stores.keys()], [OLD]);
}})().catch((e) => {{ console.error(e); process.exit(1); }});
"#
    );
    run_node(&script).expect("a copy made by an earlier build must stay");
}

#[test]
fn a_web_copy_in_another_folder_never_goes_for_room() {
    let script = format!(
        r#"{HARNESS}
(async () => {{
  for (const byFolder of [true, false]) {{
    stores.clear();
    room = {{ quota: 1000, usage: 0, writes: Infinity }};
    assert.equal(await launch("v1", "old-title", "same", "staging", {{ byFolder: true }}).keep("v1"), "kept");
    room = fullWhile(OLD);
    assert.equal(await launch("v2", "new-title", "same", "prod", {{ byFolder }}).keep("v2"), "no-room");
    assert.deepEqual([...stores.keys()], [OLD]);
  }}
}})().catch((e) => {{ console.error(e); process.exit(1); }});
"#
    );
    run_node(&script).expect("another folder's Web copy must stay");
}
