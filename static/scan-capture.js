// Capture a barcode scan on any page.
//
// A keyboard-wedge scanner types into whatever has focus and then presses
// Enter. On the scan page that is exactly what the state machine wants;
// everywhere else those keystrokes would be lost, so a plausible scan is handed
// to the scan page instead.
//
// Speed is what separates a scan from typing: a scanner delivers a character in
// milliseconds, a person takes far longer. A scan landing in a focused, empty
// box is captured too, because that is the common case on the spools page; a
// box somebody is already typing in is left alone.
(function () {
  "use strict";

  // The scan page runs its own state machine and polling; leave it alone.
  if (document.querySelector(".scan")) return;

  var MIN_CODE_LENGTH = 3;
  var MAX_CODE_LENGTH = 64;
  var MAX_MS_PER_CHAR = 60; // a scan is far faster than this
  var BURST_GAP_MS = 1000; // a pause this long starts a new code

  var buffer = "";
  var startedAt = 0;
  var lastKeyAt = 0;
  // Whether the burst began in a focused box that was empty at the time. The
  // box fills up as the scanner types, so this has to be remembered, not
  // re-checked on Enter.
  var startedInEmptyBox = false;

  function editable(element) {
    if (!element) return false;
    var tag = element.tagName;
    if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return true;
    return element.isContentEditable === true;
  }

  function reset() {
    buffer = "";
    startedAt = 0;
    lastKeyAt = 0;
    startedInEmptyBox = false;
  }

  function plausible() {
    if (buffer.length < MIN_CODE_LENGTH || buffer.length > MAX_CODE_LENGTH) {
      return false;
    }
    var elapsed = Date.now() - startedAt;
    return elapsed / buffer.length <= MAX_MS_PER_CHAR;
  }

  document.addEventListener(
    "keydown",
    function (event) {
      if (event.isComposing || event.ctrlKey || event.metaKey || event.altKey) {
        return;
      }

      var now = Date.now();
      var key = event.key;

      if (key === "Enter") {
        var scanned = buffer.trim();
        var fast = plausible();
        var hijack = startedInEmptyBox;
        reset();

        if (fast && scanned) {
          // Submitting the page's own form is not what the scan meant.
          if (hijack) event.preventDefault();
          window.location.assign("/scan/" + encodeURIComponent(scanned));
        }
        return;
      }

      if (key === "Backspace") {
        buffer = buffer.slice(0, -1);
        lastKeyAt = now;
        return;
      }

      if (key.length !== 1) return;

      var focused = event.target;
      var inField = editable(focused);

      if (inField && focused.value) {
        // A scan that began in this empty box may keep filling it; anything
        // else is somebody typing in a field that already has content.
        var continuing = buffer !== "" && now - lastKeyAt <= BURST_GAP_MS;
        if (!continuing) {
          reset();
          return;
        }
      }

      if (now - lastKeyAt > BURST_GAP_MS) {
        buffer = "";
      }
      if (!buffer) {
        startedAt = now;
        startedInEmptyBox = inField && !focused.value;
      }
      lastKeyAt = now;
      if (buffer.length < MAX_CODE_LENGTH) buffer += key;
    },
    true
  );

  // ---------- scans from the server-side bridge ----------
  //
  // A scanner attached to the Pi posts straight to the API and never reaches
  // this browser. Following the sequence means those scans still pull up the
  // result instead of leaving the user on whichever page they were reading.

  var lastSeq = 0;

  function pollForScans() {
    if (document.hidden) return;
    fetch("/api/scan/last")
      .then(function (response) {
        return response.json();
      })
      .then(function (result) {
        if (!result || !result.seq) return;
        // The first read only records where we are, so a scan from before this
        // page loaded is not replayed as if it just happened.
        if (!lastSeq) {
          lastSeq = result.seq;
          return;
        }
        if (result.seq > lastSeq) {
          window.location.assign("/scan");
        }
      })
      .catch(function () {
        /* polling is best effort */
      });
  }

  pollForScans();
  setInterval(pollForScans, 2000);
})();
