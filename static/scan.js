// Scan page: scan a spool, then a bin, and the spool moves.
//
// Two input paths feed the same state machine: a USB HID scanner (keystrokes
// into the focused input) and the phone camera (BarcodeDetector where
// available, @zxing/browser everywhere else).
(function () {
  "use strict";

  var section = document.querySelector(".scan");
  if (!section) return;

  var form = document.getElementById("scan-form");
  var input = document.getElementById("scan-input");
  var status = document.getElementById("status");
  var messageEl = document.getElementById("status-message");
  var detailEl = document.getElementById("status-detail");
  var resetBtn = document.getElementById("reset-btn");
  var cameraBtn = document.getElementById("camera-btn");
  var insecureNote = document.getElementById("insecure-note");
  var overlay = document.getElementById("camera-overlay");
  var video = document.getElementById("camera-video");
  var cameraClose = document.getElementById("camera-close");
  var cameraHint = document.getElementById("camera-hint");
  var STORAGE_KEY = "spoolodex.scan_session";

  var sessionId = sessionStorage.getItem(STORAGE_KEY) || null;
  var camera = null;
  // Highest scan sequence already displayed, so polling never re-renders.
  var lastSeq = 0;

  function setSession(id) {
    sessionId = id || null;
    if (sessionId) {
      sessionStorage.setItem(STORAGE_KEY, sessionId);
    } else {
      sessionStorage.removeItem(STORAGE_KEY);
    }
  }

  function render(result, options) {
    var action = result.action || "idle";
    if (result.seq) lastSeq = Math.max(lastSeq, result.seq);
    status.className = "status status-" + action;
    messageEl.textContent = result.message || "";

    var detail = "";
    var contents = null;
    if (action === "moved" && result.to) {
      detail = result.spool.label + " → " + result.to.name + " (" + result.to.short_code + ")";
      if (result.from) detail += " · was in " + result.from.short_code;
    } else if (action === "info") {
      // The message already says where the spool is or what the bin holds; the
      // contents themselves go underneath as a list.
      contents = result.contents && result.contents.length ? result.contents : null;
    } else if (result.spool) {
      if (result.spool.label) detail = result.spool.label;
      if (result.from) detail += " · from " + result.from.short_code;
      if (result.to && action !== "moved") detail += " · → " + result.to.short_code;
    }
    detailEl.textContent = detail;
    if (contents) {
      var list = document.createElement("ul");
      list.className = "status-contents";
      contents.forEach(function (item) {
        list.appendChild(contentsEntry(item));
      });
      detailEl.appendChild(list);
    }

    // An unknown code is almost always a label waiting for its record, so offer
    // to create it with the exact code that was scanned. An info scan gets a
    // link to the record it just described instead.
    var createEl = document.getElementById("scan-create");
    if (createEl) {
      createEl.innerHTML = "";
      var suggestion = action === "unknown" ? result.suggest : null;
      var link = null;
      if (action === "info" && result.spool) {
        link = document.createElement("a");
        link.className = "button";
        link.textContent = "Open " + result.spool.short_code;
        link.href = "/spools/" + encodeURIComponent(result.spool.short_code);
      } else if (action === "info" && result.location) {
        link = document.createElement("a");
        link.className = "button";
        link.textContent = "Open " + result.location.short_code;
        link.href = "/locations/" + encodeURIComponent(result.location.short_code);
      } else if (suggestion && suggestion.code) {
        link = document.createElement("a");
        link.className = "button";
        link.textContent =
          suggestion.target === "spool"
            ? "Create spool " + suggestion.code
            : "Create " + (suggestion.kind || "location") + " " + suggestion.code;
        link.href =
          suggestion.target === "spool"
            ? "/spools?code=" + encodeURIComponent(suggestion.code) + "#add-spool"
            : "/locations?code=" +
              encodeURIComponent(suggestion.code) +
              "&kind=" +
              encodeURIComponent(suggestion.kind || "other") +
              "#add-location";
      }
      if (link) {
        createEl.appendChild(link);
        createEl.hidden = false;
      } else {
        createEl.hidden = true;
      }
    }

    // A scan made on another device must not take over this browser's session.
    if (!options || options.adopt !== false) setSession(result.session_id);

    if (action === "moved") {
      chime();
      setTimeout(resetStatus, 2600);
    }
  }

  // One spool inside a scanned place: its sticker code, then the filament it
  // actually holds, so a bin scan reads as a list of filaments rather than a
  // bare count.
  function contentsEntry(item) {
    var entry = document.createElement("li");

    if (item.color_hex) {
      var swatch = document.createElement("span");
      swatch.className = "swatch status-swatch";
      swatch.style.background = item.color_hex;
      entry.appendChild(swatch);
    }

    var link = document.createElement("a");
    link.href = "/spools/" + encodeURIComponent(item.short_code);
    link.textContent = item.short_code;
    entry.appendChild(link);

    var name = item.label && item.label !== "UNKNOWN" ? item.label : "no details recorded";
    entry.appendChild(document.createTextNode(" " + name));

    if (typeof item.remaining_g === "number") {
      entry.appendChild(document.createTextNode(" · " + item.remaining_g + " g left"));
    }

    return entry;
  }

  function resetStatus() {
    setSession(null);
    status.className = "status status-idle";
    messageEl.textContent = "Ready to scan";
    detailEl.textContent = "";
    var createEl = document.getElementById("scan-create");
    if (createEl) {
      createEl.innerHTML = "";
      createEl.hidden = true;
    }
    focusInput();
  }

  function focusInput() {
    if (input) {
      input.value = "";
      input.focus();
    }
  }

  function chime() {
    try {
      var Ctx = window.AudioContext || window.webkitAudioContext;
      if (!Ctx) return;
      var ctx = new Ctx();
      var osc = ctx.createOscillator();
      var gain = ctx.createGain();
      osc.type = "sine";
      osc.frequency.value = 880;
      gain.gain.setValueAtTime(0.0001, ctx.currentTime);
      gain.gain.exponentialRampToValueAtTime(0.15, ctx.currentTime + 0.02);
      gain.gain.exponentialRampToValueAtTime(0.0001, ctx.currentTime + 0.3);
      osc.connect(gain).connect(ctx.destination);
      osc.start();
      osc.stop(ctx.currentTime + 0.32);
    } catch (err) {
      /* audio is a nicety; never let it break a scan */
    }
  }

  function post(url, body) {
    return fetch(url, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body || {}),
    }).then(function (response) {
      if (response.status === 204) return null;
      return response.json().then(function (json) {
        if (!response.ok) throw new Error(json.error || "request failed");
        return json;
      });
    });
  }

  function submit(code) {
    if (!code) return Promise.resolve();
    return post("/api/scan", { code: code, session_id: sessionId })
      .then(render)
      .catch(function (err) {
        status.className = "status status-unknown";
        messageEl.textContent = err.message;
        detailEl.textContent = "";
      });
  }

  form.addEventListener("submit", function (event) {
    event.preventDefault();
    var code = input.value.trim();
    input.value = "";
    submit(code).then(focusInput);
  });

  if (resetBtn) {
    resetBtn.addEventListener("click", function () {
      post("/api/scan/reset", { session_id: sessionId })
        .catch(function () {})
        .then(resetStatus);
    });
  }

  // ---------- camera ----------

  var BARCODE_FORMATS = [
    "code_128",
    "code_39",
    "ean_13",
    "ean_8",
    "upc_a",
    "upc_e",
    "qr_code",
    "data_matrix",
  ];

  // Camera access requires a secure context; over plain http on a LAN the
  // browser refuses outright, so say why rather than failing mysteriously.
  var canUseCamera =
    window.isSecureContext && navigator.mediaDevices && navigator.mediaDevices.getUserMedia;

  if (!canUseCamera) {
    if (insecureNote && !window.isSecureContext) insecureNote.hidden = false;
    if (cameraBtn) {
      cameraBtn.disabled = true;
      cameraBtn.title = "Needs https:// or localhost";
    }
  }

  function loadZxing() {
    if (window.ZXingBrowser) return Promise.resolve();
    return new Promise(function (resolve, reject) {
      var script = document.createElement("script");
      script.src = "/static/vendor/zxing-browser.min.js";
      script.onload = function () {
        resolve();
      };
      script.onerror = function () {
        reject(new Error("barcode library failed to load"));
      };
      document.head.appendChild(script);
    });
  }

  function stopCamera() {
    if (camera) {
      try {
        if (camera.controls && camera.controls.stop) camera.controls.stop();
      } catch (err) {
        /* ignore */
      }
      if (camera.stream) {
        camera.stream.getTracks().forEach(function (track) {
          track.stop();
        });
      }
      if (camera.timer) clearInterval(camera.timer);
      camera = null;
    }
    if (video) video.srcObject = null;
    if (overlay) overlay.hidden = true;
  }

  function onDetected(raw) {
    var code = String(raw || "").trim();
    if (!code) return;
    stopCamera();
    navigator.vibrate && navigator.vibrate(40);
    submit(code).then(focusInput);
  }

  async function startDetectorLoop(stream) {
    var formats = BARCODE_FORMATS;
    if ("BarcodeDetector" in window && window.BarcodeDetector.getSupportedFormats) {
      try {
        var supported = await window.BarcodeDetector.getSupportedFormats();
        var usable = BARCODE_FORMATS.filter(function (f) {
          return supported.indexOf(f) !== -1;
        });
        if (usable.length) formats = usable;
      } catch (err) {
        /* fall through with the default list */
      }
    }

    var detector = new window.BarcodeDetector({ formats: formats });
    camera.timer = setInterval(async function () {
      if (!camera || !video || video.readyState < 2) return;
      try {
        var found = await detector.detect(video);
        if (found && found.length) onDetected(found[0].rawValue);
      } catch (err) {
        /* transient decode errors are normal while the camera focuses */
      }
    }, 200);
    camera.stream = stream;
  }

  async function startZxing(stream) {
    await loadZxing();
    if (!camera) return;
    var reader = new window.ZXingBrowser.BrowserMultiFormatReader();
    camera.controls = await reader.decodeFromConstraints(
      { video: { facingMode: { ideal: "environment" } } },
      video,
      function (result) {
        if (result) onDetected(result.getText());
      }
    );
    camera.stream = stream;
  }

  async function openCamera() {
    if (!canUseCamera) return;

    overlay.hidden = false;
    cameraHint.textContent = "Starting camera…";
    camera = {};

    try {
      var stream = await navigator.mediaDevices.getUserMedia({
        video: { facingMode: { ideal: "environment" }, width: { ideal: 1280 } },
        audio: false,
      });
      video.srcObject = stream;
      await video.play();
      cameraHint.textContent = "Point at a barcode or QR code";

      if ("BarcodeDetector" in window) {
        await startDetectorLoop(stream);
      } else {
        await startZxing(stream);
        // zxing opens its own stream; release the one we grabbed.
        stream.getTracks().forEach(function (track) {
          track.stop();
        });
      }
    } catch (err) {
      stopCamera();
      status.className = "status status-unknown";
      messageEl.textContent = "Camera unavailable";
      detailEl.textContent = err && err.message ? err.message : String(err);
    }
  }

  if (cameraBtn) {
    cameraBtn.addEventListener("click", function () {
      openCamera();
    });
  }
  if (cameraClose) cameraClose.addEventListener("click", stopCamera);
  document.addEventListener("visibilitychange", function () {
    if (document.hidden) stopCamera();
  });

  // ---------- scans from the on-device scanner ----------
  //
  // A USB scanner attached to the server posts to the API directly, so those
  // results never pass through this page's submit path. Poll for them.

  function pollForScans(primeOnly) {
    fetch("/api/scan/last")
      .then(function (response) {
        return response.json();
      })
      .then(function (result) {
        if (!result || !result.seq) return;
        // The first read only records where we are, so a result from before
        // this page loaded is not replayed as if it just happened.
        if (primeOnly) {
          lastSeq = result.seq;
          return;
        }
        if (result.seq <= lastSeq) return;
        render(result, { adopt: false });
      })
      .catch(function () {
        /* polling is best effort */
      });
  }

  pollForScans(true);
  setInterval(function () {
    if (document.hidden) return;
    pollForScans(false);
  }, 1500);

  // ---------- restore ----------

  var prefill = (section.getAttribute("data-prefill") || "").trim();

  if (prefill) {
    // An NFC tag or QR label landed here: consume the code, then drop it from
    // the URL so a refresh does not replay the scan.
    if (window.history && window.history.replaceState) {
      window.history.replaceState(null, "", "/scan");
    }
    submit(prefill).then(focusInput);
  } else if (sessionId) {
    fetch("/api/scan/state?session_id=" + encodeURIComponent(sessionId))
      .then(function (response) {
        return response.json();
      })
      .then(function (result) {
        if (result.action && result.action !== "idle") {
          render(result);
        } else {
          resetStatus();
        }
      })
      .catch(resetStatus);
  } else {
    focusInput();
  }
})();
