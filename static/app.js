// Scan page: scan a spool, then a bin, and the spool moves.
// Everything else on the site is plain server-rendered HTML.
(function () {
  "use strict";

  var form = document.getElementById("scan-form");
  if (!form) return;

  var input = document.getElementById("scan-input");
  var status = document.getElementById("status");
  var messageEl = document.getElementById("status-message");
  var detailEl = document.getElementById("status-detail");
  var resetBtn = document.getElementById("reset-btn");
  var STORAGE_KEY = "spoolodex.scan_session";

  var sessionId = sessionStorage.getItem(STORAGE_KEY) || null;

  function setSession(id) {
    sessionId = id || null;
    if (sessionId) {
      sessionStorage.setItem(STORAGE_KEY, sessionId);
    } else {
      sessionStorage.removeItem(STORAGE_KEY);
    }
  }

  function describe(result) {
    var parts = [];
    if (result.spool && result.spool.label) parts.push(result.spool.label);
    if (result.from) parts.push("from " + result.from.short_code);
    if (result.to && result.action !== "moved") parts.push("→ " + result.to.short_code);
    return parts.join(" · ");
  }

  function render(result) {
    var action = result.action || "idle";
    status.className = "status status-" + action;
    messageEl.textContent = result.message || "";

    var detail = "";
    if (action === "moved" && result.to) {
      detail = result.spool.label + " → " + result.to.name + " (" + result.to.short_code + ")";
      if (result.from) detail += " · was in " + result.from.short_code;
    } else {
      detail = describe(result);
    }
    detailEl.textContent = detail;

    setSession(result.session_id);

    if (action === "moved") {
      chime();
      setTimeout(function () {
        resetStatus();
      }, 2600);
    }
  }

  function resetStatus() {
    setSession(null);
    status.className = "status status-idle";
    messageEl.textContent = "Ready to scan";
    detailEl.textContent = "";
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
        .catch(function () {
          /* clearing locally is enough */
        })
        .then(resetStatus);
    });
  }

  // Restore an in-flight scan after a refresh.
  if (sessionId) {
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
