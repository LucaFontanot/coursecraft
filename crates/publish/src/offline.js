/* Keeps this course working when the connection drops.
 *
 * A service worker that looks after this folder only, and belongs to one build
 * of the course. The page asks it to keep the course, and it saves a copy of
 * each file listed below in this browser. The network always comes first; a
 * saved copy is used only when the host can't be reached, or takes too long to
 * answer. Addresses outside the
 * list are never touched, and the launch address's query (which can hold an
 * LMS's credentials) is never saved. A copy of another build is never served.
 *
 * Adapted from SCORMCraft (MIT License, Copyright (c) 2026 Jason Sutter and
 * SCORMCraft contributors).
 */
"use strict";
const COURSE = "coursecraft-offline:" + /*COURSE*/ "" + ":";
const VERSION = /*VERSION*/ "";
const BY_FOLDER = /*BY_FOLDER*/ true;
// Names the course whatever its title, for making room. A Web package's copies
// name none: they belong to their folder, which `dropOthers` looks after.
const IDENTITY = /*IDENTITY*/ "";
const CACHE = COURSE + VERSION;
// Each file and its size in bytes.
const FILES = /*FILES*/ {};

// How long the host has to start answering, when there is a copy to use instead.
const TRY_MS = 10000;

const HOME = new URL(self.registration.scope);
const known = new Set(Object.keys(FILES));

/** The listed file of this folder a URL names, or null. */
function fileAt(url) {
  const u = new URL(url);
  if (u.origin !== HOME.origin) return null;
  let path, home;
  try {
    path = decodeURIComponent(u.pathname);
    home = decodeURIComponent(HOME.pathname);
  } catch (e) {
    return null;
  }
  if (!path.startsWith(home)) return null;
  const file = path.slice(home.length) || "index.html";
  return known.has(file) ? file : null;
}

const encoded = (file) => file.split("/").map(encodeURIComponent).join("/");
const address = (file) => new URL(encoded(file), HOME).href;
// An LMS may serve each launch from a new folder: copies are kept by the file's
// name, so the next launch of the same build finds them.
const key = (file) => new URL("/coursecraft-offline/" + encoded(file), HOME).href;

/** Whether `html` is a launch page of ours, and whether it is this build's. */
const isLaunchPage = (html) => html.includes('name="coursecraft-standard"');
const isThisBuild = (html) => html.includes('name="coursecraft-offline" content="' + VERSION + '"');

/** Whether `url` is this folder's home address, ignoring percent-encoding hex case. */
function sameHome(url) {
  try {
    const u = new URL(url);
    return u.origin === HOME.origin && decodeURIComponent(u.pathname) === decodeURIComponent(HOME.pathname);
  } catch (e) {
    return false;
  }
}

/** Save `file`, unless it is saved already. */
async function keep(cache, file) {
  if (await cache.match(key(file))) return;
  const res = await fetch(address(file), { cache: "no-cache" });
  // A sign-in page answers for everything once a session has ended. Some hosts
  // do send index.html to the folder itself.
  const moved = res.redirected && !(file === "index.html" && sameHome(res.url));
  if (res.status !== 200 || moved) throw new Error(file + ": " + res.status);
  const body = await res.blob();
  // Some answer with a plain 200. A host may add to the page, not to the rest.
  const ours = file === "index.html" ? isThisBuild(await body.text()) : body.size === FILES[file];
  if (!ours) throw new Error(file + ": not the file that was published");
  const headers = new Headers(res.headers);
  for (const h of ["content-encoding", "content-length", "transfer-encoding"]) headers.delete(h);
  await cache.put(key(file), new Response(body, { headers }));
}

// In each copy, the folder it was made for: a course that got a new name still
// replaces its older copy.
const FOLDER = new URL("/coursecraft-offline//folder", HOME).href;
// In each LMS copy, its course's IDENTITY.
const SAME = new URL("/coursecraft-offline//identity", HOME).href;
// Written only once every listed file has been saved.
const COMPLETE = new URL("/coursecraft-offline//complete", HOME).href;

/** Delete what was kept of other builds of this course. */
async function dropOthers() {
  for (const name of await caches.keys()) {
    if (name === CACHE || !name.startsWith("coursecraft-offline:")) continue;
    let ours = !BY_FOLDER && name.startsWith(COURSE);
    if (!ours) {
      const folder = await (await caches.open(name)).match(FOLDER);
      ours = !!folder && (await folder.text()) === HOME.href;
    }
    if (ours) await caches.delete(name);
  }
}

/** Delete other copies of this course, under any title. Says whether there was one. */
async function dropSame() {
  if (BY_FOLDER || !IDENTITY || replaced || stale) return false;
  let dropped = false;
  for (const name of await caches.keys()) {
    if (name === CACHE || !name.startsWith("coursecraft-offline:")) continue;
    const identity = await (await caches.open(name)).match(SAME);
    if (identity && (await identity.text()) === IDENTITY) {
      await caches.delete(name);
      dropped = true;
    }
  }
  return dropped;
}

const full = () => Object.assign(new Error("not enough free storage"), { full: true });

/** Fail when what is still missing does not fit in this browser. */
async function checkRoom() {
  const cache = (await caches.has(CACHE)) ? await caches.open(CACHE) : null;
  let missing = 0;
  for (const file of known) {
    if (!cache || !(await cache.match(key(file)))) missing += FILES[file];
  }
  const storage = self.navigator && self.navigator.storage;
  if (!missing || !storage || !storage.estimate) return;
  const { quota, usage } = await storage.estimate();
  if (typeof quota === "number" && quota - (usage || 0) < missing) throw full();
}

// The build was replaced on the host: nothing more is kept or served.
let replaced = false;
// A late launch page showed another build: already-open copy pages keep their files,
// but no new navigation may open this copy.
let stale = false;
let verifiedComplete = false;

/** Whether `cache` holds every listed file. Accepts a finished copy saved by an older worker
 * build that did not write `COMPLETE`. */
async function isComplete(cache) {
  if (verifiedComplete) return true;
  if (await cache.match(COMPLETE)) {
    verifiedComplete = true;
    return true;
  }
  for (const file of known) {
    if (!(await cache.match(key(file)))) return false;
  }
  verifiedComplete = true;
  return true;
}

async function putOrDrop(cache, at, response) {
  try {
    await cache.put(at, response);
  } catch (e) {
    if (e.full || e.name === "QuotaExceededError") {
      verifiedComplete = false;
      await caches.delete(CACHE);
      throw full();
    }
    throw e;
  }
}

let keeping = null;
async function keepAll() {
  try {
    await keepOnce();
  } catch (e) {
    // Only for want of room does an older title's copy go.
    if (!e.full || !(await dropSame())) throw e;
    await keepOnce();
  }
}

async function keepOnce() {
  if (replaced || stale) throw new Error("replaced by another build");
  await checkRoom();
  const cache = await caches.open(CACHE);
  await putOrDrop(cache, FOLDER, new Response(HOME.href));
  if (!BY_FOLDER && IDENTITY) await putOrDrop(cache, SAME, new Response(IDENTITY));
  let failed = null;
  for (const file of known) {
    if (replaced || stale) throw new Error("replaced by another build");
    // One file the host changes doesn't keep the others from being saved.
    try {
      await keep(cache, file);
    } catch (e) {
      // A full storage stays full, and part of a course is of no use.
      if (e.full || e.name === "QuotaExceededError") {
        verifiedComplete = false;
        await caches.delete(CACHE);
        throw full();
      }
      failed = e;
    }
  }
  if (failed) throw failed;
  if (replaced || stale) throw new Error("replaced by another build");
  await putOrDrop(cache, COMPLETE, new Response("1"));
  verifiedComplete = true;
}

/** The saved copy, whole or the part a video or sound asked for. */
async function saved(file, request, fromSavedPage) {
  if (replaced || (!fromSavedPage && stale) || !(await caches.has(CACHE))) return undefined;
  const cache = await caches.open(CACHE);
  if (!(await isComplete(cache))) return undefined;
  const res = await cache.match(key(file));
  const range = /^bytes=(\d*)-(\d*)$/.exec(request.headers.get("range") || "");
  if (!res || !range || (!range[1] && !range[2])) return res;
  const blob = await res.blob();
  const from = range[1] ? Number(range[1]) : Math.max(0, blob.size - Number(range[2]));
  const to = range[1] && range[2] ? Math.min(Number(range[2]), blob.size - 1) : blob.size - 1;
  const headers = new Headers(res.headers);
  headers.set("accept-ranges", "bytes");
  if (from > to) {
    headers.set("content-range", "bytes */" + blob.size);
    return new Response(null, { status: 416, headers });
  }
  headers.set("content-range", "bytes " + from + "-" + to + "/" + blob.size);
  return new Response(blob.slice(from, to + 1, blob.type), { status: 206, headers });
}

/** The host sent a launch page: if it is another build's, this one is over. If the page
 * came too late and the kept one is open already, keep assets for that page but stop new
 * navigations from opening the stale copy. */
async function look(res, attempt) {
  try {
    const html = await res.clone().text();
    if (res.status !== 200 || !isLaunchPage(html) || isThisBuild(html)) return;
    if (attempt.late) {
      stale = true;
      if (await caches.has(CACHE)) {
        const cache = await caches.open(CACHE);
        if (typeof cache.delete === "function") await cache.delete(key("index.html"));
      }
      return;
    }
    replaced = true;
    verifiedComplete = false;
    await caches.delete(CACHE);
  } catch (e) { /* the page is still the host's answer */ }
}

// Pages opened from the copy. They stay with it: the host may have another build by now.
const fromCopy = new Set();

async function answer(file, request, page, opened) {
  if (page && fromCopy.has(page)) {
    const copy = await saved(file, request, true);
    if (copy) return copy;
  }
  const attempt = { late: false };
  const network = (async () => {
    const res = await fetch(request);
    if (file === "index.html") await look(res, attempt);
    return res;
  })();
  network.catch(() => {});
  let res;
  let timer;
  try {
    res = await Promise.race([network, new Promise((done) => { timer = setTimeout(done, TRY_MS); })]);
    // What a proxy says when it can't reach the host.
    if (res && ![502, 503, 504].includes(res.status)) return res;
    if (!res) attempt.late = true;
  } catch (e) { /* no connection */ } finally { clearTimeout(timer); }
  const copy = await saved(file, request, false);
  if (copy) {
    if (opened) fromCopy.add(opened);
    return copy;
  }
  // Slow, and nothing to use instead: wait for it.
  attempt.late = false;
  try { return await network; } catch (e) { return res || Response.error(); }
}

self.addEventListener("install", () => self.skipWaiting());
self.addEventListener("activate", (e) => e.waitUntil(dropOthers().then(() => self.clients.claim())));
self.addEventListener("fetch", (e) => {
  const file = e.request.method === "GET" ? fileAt(e.request.url) : null;
  if (file) e.respondWith(answer(file, e.request, e.clientId, e.resultingClientId));
});
self.addEventListener("message", (e) => {
  // Only for a page of this build: a newer one waits for its own worker.
  if (!e.data || e.data.coursecraft !== "keep" || e.data.version !== VERSION || !e.source) return;
  keeping = keeping || keepAll().finally(() => { keeping = null; });
  const say = (word) => e.source.postMessage({ coursecraft: word, version: VERSION });
  e.waitUntil(keeping.then(() => say("kept"), (error) => say(error.full ? "no-room" : "not-kept")));
});
