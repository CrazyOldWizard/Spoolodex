// Write an NFC tag (or copy the URL when Web NFC is unavailable).
//
// The tag holds an NDEF URL record pointing at /scan/{code}, so tapping it with
// any phone opens the app straight to that spool or bin. No server-side NFC
// reader is involved.
(function () {
  "use strict";

  var writeBtn = document.getElementById("nfc-write");
  if (!writeBtn) return;

  var statusEl = document.getElementById("nfc-status");
  var copyBtn = document.getElementById("nfc-copy");
  var urlEl = document.getElementById("scan-url");
  var code = writeBtn.getAttribute("data-code") || "";
  var url = window.location.origin + "/scan/" + encodeURIComponent(code);

  if (urlEl) urlEl.textContent = url;

  function say(message) {
    if (statusEl) statusEl.textContent = message;
  }

  var hasNfc = "NDEFReader" in window && window.isSecureContext;

  if (!hasNfc) {
    writeBtn.disabled = true;
    writeBtn.title = "Web NFC needs Android Chrome over https://";
    say(
      window.isSecureContext
        ? "This browser has no Web NFC. Use the QR code, or copy the URL into a tag-writer app."
        : "Web NFC needs a secure context (https://). Use the QR code for now."
    );
  }

  if (writeBtn && hasNfc) {
    writeBtn.addEventListener("click", async function () {
      writeBtn.disabled = true;
      say("Hold a blank NFC tag against the back of your phone…");
      try {
        var writer = new window.NDEFReader();
        await writer.write({
          records: [{ recordType: "url", data: url }],
        });
        say("Tag written. Tap it any time to open this page.");
        if (navigator.vibrate) navigator.vibrate([40, 60, 40]);
      } catch (err) {
        say("Could not write the tag: " + (err && err.message ? err.message : String(err)));
      } finally {
        writeBtn.disabled = false;
      }
    });
  }

  if (copyBtn) {
    copyBtn.addEventListener("click", function () {
      if (navigator.clipboard && navigator.clipboard.writeText) {
        navigator.clipboard.writeText(url).then(
          function () {
            say("URL copied.");
          },
          function () {
            say(url);
          }
        );
      } else {
        say(url);
      }
    });
  }
})();
