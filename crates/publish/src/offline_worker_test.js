// Runs offline.js against a pretend host and browser. Started by offline_tests.rs:
// node offline_worker_test.js <path of offline.js>
"use strict";
const assert = require("assert");
const fs = require("fs");
const vm = require("vm");

if (typeof Response === "undefined") {
  console.log("skipped: this Node has no Response");
  process.exit(0);
}

const source = fs.readFileSync(process.argv[2], "utf8").replace("TRY_MS = 10000", "TRY_MS = 20");
const HOME = "https://host.test/c/";
const stores = new Map();
const address = (request) => (typeof request === "string" ? request : request.url);
const room = { quota: 1000, usage: 0, writes: Infinity };
const caches = {
  has: async (name) => stores.has(name),
  keys: async () => [...stores.keys()],
  delete: async (name) => stores.delete(name),
  open: async (name) => {
    if (!stores.has(name)) stores.set(name, new Map());
    const store = stores.get(name);
    return {
      match: async (at) => store.get(address(at))?.clone(),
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
let host = {};
let mode = "up";
const asked = [];
async function fetchFile(request) {
  asked.push(address(request));
  if (mode === "down") throw new TypeError("no connection");
  if (mode === "slow") await new Promise((done) => setTimeout(done, 80));
  if (mode === "proxy") return new Response("", { status: 503 });
  const file = decodeURIComponent(new URL(address(request)).pathname).replace("/c/", "") || "index.html";
  return new Response(host[file] ?? "no", { status: host[file] === undefined ? 404 : 200 });
}

function worker(build, files, home = HOME, course = "k", lms = undefined) {
  const handlers = {};
  const self = {
    registration: { scope: home },
    navigator: { storage: { estimate: async () => room } },
    addEventListener: (type, handler) => { handlers[type] = handler; },
    skipWaiting() {},
    clients: { claim: async () => {} },
  };
  // `lms` is the course's identity without its title, for a package an LMS serves.
  const filled = source
    .replace("/*BY_FOLDER*/ true", lms === undefined ? "true" : "false")
    .replace('/*IDENTITY*/ ""', JSON.stringify(lms ?? ""))
    .replace('/*COURSE*/ ""', JSON.stringify(course))
    .replace('/*VERSION*/ ""', JSON.stringify(build))
    .replace("/*FILES*/ {}", JSON.stringify(files));
  vm.runInNewContext(filled, {
    self, caches, fetch: fetchFile, URL, Response, Headers, setTimeout, clearTimeout,
  });
  const run = async (type, event) => {
    let result;
    const set = (value) => { result = value; };
    handlers[type]({ ...event, waitUntil: set, respondWith: set });
    return result;
  };
  return {
    get: (path, { range, clientId, resultingClientId } = {}) =>
      run("fetch", {
        request: new Request(home + path, range ? { headers: { range } } : {}),
        clientId,
        resultingClientId,
      }),
    keep: async (version) => {
      let said;
      const from = { postMessage: (message) => { said = message.coursecraft; } };
      await run("message", { data: { coursecraft: "keep", version }, source: from });
      return said;
    },
    activate: () => run("activate", {}),
  };
}

const names = () => [...stores.keys()];
const text = async (response) => (await response).text();

(async () => {
  const files = { "index.html": 1, "a b.bin": 5 };
  host = { "index.html": page("v1"), "a b.bin": "12345" };
  const first = worker("v1", files);
  assert.equal(await first.keep("v2"), undefined, "another build's page is not answered");
  assert.equal(await first.keep("v1"), "kept");
  assert.equal(await first.get("other.txt"), undefined, "a file not listed goes past the worker");

  // Offline: the page without its query, a file, and parts of one.
  mode = "down";
  assert.equal(await text(first.get("?token=1")), page("v1"));
  assert.ok([...stores.get(names()[0]).keys()].every((at) => !at.includes("?")), "no query is kept");
  const part = await first.get("a%20b.bin", { range: "bytes=1-2" });
  assert.equal(part.status, 206);
  assert.equal(await part.text(), "23");
  assert.equal((await first.get("a%20b.bin", { range: "bytes=9-" })).status, 416);
  mode = "proxy";
  assert.equal(await text(first.get("a%20b.bin")), "12345");

  // A host that takes too long: the copy, and the page stays with it.
  mode = "slow";
  host["a b.bin"] = "fresh";
  assert.equal(await text(first.get("", { resultingClientId: "p1" })), page("v1"));
  mode = "up";
  assert.equal(await text(first.get("a%20b.bin", { clientId: "p1" })), "12345");
  assert.equal(await text(first.get("a%20b.bin", { clientId: "p2" })), "fresh");
  mode = "slow";
  const empty = worker("v0", files, HOME, "nothing kept");
  assert.equal(await text(empty.get("a%20b.bin")), "fresh", "waits when there is no copy");
  mode = "up";

  // Another build on the host: the old copy is gone at once.
  host = { "index.html": page("v2"), "a b.bin": "abcdef" };
  assert.equal(await text(first.get("")), page("v2"));
  mode = "down";
  assert.equal((await first.get("a%20b.bin", { clientId: "p2" })).type, "error");
  mode = "up";

  // A new worker drops older copies of its course or folder, and nothing else.
  stores.clear();
  const folder = async (name, home) => {
    await (await caches.open(name)).put("https://host.test/coursecraft-offline//folder", new Response(home));
  };
  await folder("coursecraft-offline:k:v1", HOME);
  await folder("coursecraft-offline:renamed:v1", HOME);
  await folder("coursecraft-offline:translated:v1", "https://host.test/it/");
  await folder("someone else's", HOME);
  const newer = { "index.html": 1, "a b.bin": 6 };
  const second = worker("v2", newer);
  await second.activate();
  assert.deepEqual(names(), ["coursecraft-offline:translated:v1", "someone else's"]);
  assert.equal(await second.keep("v2"), "kept");

  // Published again without "Works offline".
  host["index.html"] = page("");
  await second.get("index.html");
  assert.ok(!names().includes("coursecraft-offline:k:v2"));

  // A sign-in page is not kept as the course.
  host = { "index.html": "<form>sign in", "a b.bin": "abcdef" };
  assert.equal(await worker("v3", newer).keep("v3"), "not-kept");

  // No room: nothing is downloaded. Full on the way: nothing stays.
  stores.clear();
  host = { "index.html": page("v4"), "a b.bin": "abcdef" };
  room.quota = 3;
  asked.length = 0;
  assert.equal(await worker("v4", newer).keep("v4"), "no-room");
  assert.equal(asked.length, 0);
  room.quota = 1000;
  room.writes = 2;
  assert.equal(await worker("v4", newer).keep("v4"), "no-room");
  assert.deepEqual(names(), []);

  // A renamed course in an LMS: its old copy goes only to make room.
  room.writes = Infinity;
  await worker("v4", newer, HOME, "before", "id").keep("v4");
  const renamed = worker("v4", newer, HOME, "after", "id");
  assert.equal(await renamed.keep("v4"), "kept");
  assert.equal(names().length, 2);
  stores.delete("coursecraft-offline:after:v4");
  const taken = () => (stores.has("coursecraft-offline:before:v4") ? 1000 : 0);
  Object.defineProperty(room, "usage", { get: taken, configurable: true });
  assert.equal(await renamed.keep("v4"), "kept");
  assert.deepEqual(names(), ["coursecraft-offline:after:v4"]);
  console.log("ok");
})().catch((error) => {
  console.error(error);
  process.exit(1);
});
