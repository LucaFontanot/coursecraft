// Until the player removes the loading screen, anything that goes wrong shows
// a readable message and a Reload button instead of a spinner that never stops.
// Once the screen is gone these do nothing (the player has its own error overlay).
// The first failure shown wins: a later timeout must never replace an earlier,
// more exact message (for example that this browser has no WebGL).
(function () {
  var LOAD_TIMEOUT_MS = 90000;
  var shown = false;
  function fail(message) {
    if (shown) { return; }
    var overlay = document.getElementById("coursecraft_loading");
    if (!overlay) { return; }
    if (overlay.classList && overlay.classList.contains("cc-failed")) {
      shown = true;
      return;
    }
    shown = true;
    var text = document.getElementById("coursecraft_loading_text");
    if (text) { text.textContent = message; }
    overlay.className = "cc-failed";
    overlay.setAttribute("role", "alert");
  }
  window.addEventListener("error", function () {
    fail("Something went wrong while loading the course. Reload the page to try again.");
  });
  window.addEventListener("unhandledrejection", function () {
    fail("Something went wrong while loading the course. Reload the page to try again.");
  });
  var reload = document.getElementById("coursecraft_loading_reload");
  if (reload) { reload.addEventListener("click", function () { location.reload(); }); }
  window.setTimeout(function () {
    fail("The course is taking too long to load. Reload the page to try again.");
  }, LOAD_TIMEOUT_MS);
})();

// Works offline. A package published that way names its build in a meta tag, and
// carries a service worker that keeps the course's own files in this browser.
// Without the tag, a worker that an earlier publish left in this folder is removed.
// Nothing here may fail the page: every error ends in a console warning at most.
(function () {
  var WORKER = "coursecraft-offline.js";
  // Not for a file opened from disk, and not in a sandboxed frame, where the origin
  // is "null" and only asking for the workers is an error.
  if (!/^https?:$/.test(location.protocol) || window.origin === "null" || !window.isSecureContext) { return; }
  var workers;
  try { workers = navigator.serviceWorker; } catch (e) { return; }
  if (!workers) { return; }
  var tag = document.querySelector('meta[name="coursecraft-offline"]');
  var version = tag && tag.getAttribute("content");
  var home = new URL(".", location.href).href;

  function forget() {
    workers.getRegistrations().then(function (found) {
      found.forEach(function (registration) {
        var worker = registration.active || registration.waiting || registration.installing;
        if (registration.scope === home && worker && worker.scriptURL === home + WORKER) {
          registration.unregister().catch(function () {});
        }
      });
    }).catch(function () {});
    if (window.caches) {
      var folderKey = new URL("/coursecraft-offline//folder", home).href;
      caches.keys().then(function (names) {
        names.forEach(function (name) {
          if (name.indexOf("coursecraft-offline:") !== 0) { return; }
          caches.open(name).then(function (cache) {
            return cache.match(folderKey);
          }).then(function (res) {
            return res ? res.text() : null;
          }).then(function (text) {
            if (text === home) { return caches.delete(name); }
          }).catch(function () {});
        });
      }).catch(function () {});
    }
  }

  // This folder's own registration. A course above this folder has another.
  var ours = null;

  function keep() {
    // An older build's worker ignores this: it is not its version.
    if (ours && ours.active) { ours.active.postMessage({ coursecraft: "keep", version: version }); }
  }

  function start() {
    workers.addEventListener("message", function (e) {
      if (!e.data || e.data.version !== version) { return; }
      if (e.data.coursecraft === "not-kept") {
        console.warn("coursecraft: not every file could be kept for offline use");
      } else if (e.data.coursecraft === "no-room") {
        console.warn("coursecraft: not enough free storage to keep the course for offline use");
      }
    });
    // A new build of the course brings a new worker, with nothing kept yet.
    workers.addEventListener("controllerchange", keep);
    window.addEventListener("online", keep);
    workers.register(WORKER, { updateViaCache: "none" }).then(function (registration) {
      ours = registration;
      var next = registration.installing || registration.waiting;
      if (next) { next.addEventListener("statechange", keep); }
      keep();
    }).catch(function () {
      console.warn("coursecraft: this browser won't keep the course for offline use");
    });
  }

  // After the course's own files, so that they load first.
  window.addEventListener("load", version ? start : forget);
})();
