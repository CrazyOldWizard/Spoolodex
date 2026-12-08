// Add-spool helpers: tab switching and prefilling the manual form from a
// barcode lookup or a photo recognition result.
(function () {
  "use strict";

  var section = document.querySelector("section[data-vision-enabled]");
  if (!section) return;

  var form = document.getElementById("spool-form");
  if (!form) return;

  var tabs = Array.prototype.slice.call(document.querySelectorAll(".tab"));
  var panels = Array.prototype.slice.call(document.querySelectorAll(".tab-panel"));

  function show(name) {
    tabs.forEach(function (tab) {
      tab.classList.toggle("active", tab.getAttribute("data-panel") === name);
    });
    panels.forEach(function (panel) {
      panel.hidden = panel.getAttribute("data-panel") !== name;
    });
  }

  tabs.forEach(function (tab) {
    tab.addEventListener("click", function () {
      show(tab.getAttribute("data-panel"));
    });
  });

  function field(name) {
    return form.querySelector('[name="' + name + '"]');
  }

  function setField(name, value) {
    var input = field(name);
    if (!input || value === null || value === undefined) return;
    var text = String(value).trim();
    if (!text) return;

    if (input.type === "color") {
      // <input type=color> only accepts #rrggbb.
      if (/^#[0-9a-f]{6}$/i.test(text)) input.value = text;
      return;
    }
    if (input.type === "number") {
      var digits = text.replace(/[^0-9.]/g, "");
      if (digits) input.value = digits;
      return;
    }
    if (!input.value) input.value = text;
  }

  function applyCandidate(candidate) {
    setField("brand", candidate.brand);
    setField("material", candidate.material);
    setField("color_name", candidate.color_name);
    setField("color_hex", candidate.color_hex);
    setField("weight_total_g", candidate.weight_grams);
    if (candidate.name && !field("notes").value) {
      field("notes").value = candidate.name + " (" + candidate.source + ")";
    }
    show("manual");
    field("material").focus();
  }

  function summarise(candidate) {
    var bits = [candidate.brand, candidate.color_name, candidate.material];
    var title = bits.filter(Boolean).join(" ") || candidate.name || "(no details)";
    var meta = [];
    if (candidate.weight_grams) meta.push(candidate.weight_grams + " g");
    meta.push(candidate.source);
    return { title: title, meta: meta.join(" · ") };
  }

  function renderResults(container, candidates) {
    container.innerHTML = "";
    candidates.forEach(function (candidate) {
      var row = document.createElement("button");
      row.type = "button";
      row.className = "result";

      var summary = summarise(candidate);
      var title = document.createElement("span");
      title.className = "result-title";
      title.textContent = summary.title;

      var meta = document.createElement("span");
      meta.className = "result-meta";
      meta.textContent = summary.meta;

      row.appendChild(title);
      row.appendChild(meta);
      row.addEventListener("click", function () {
        applyCandidate(candidate);
      });
      container.appendChild(row);
    });
  }

  function setStatus(el, text) {
    if (el) el.textContent = text;
  }

  function handleResponse(response) {
    return response.json().then(function (json) {
      if (!response.ok) throw new Error(json.error || "lookup failed");
      return json;
    });
  }

  var barcodeBtn = document.getElementById("barcode-lookup");
  if (barcodeBtn) {
    barcodeBtn.addEventListener("click", function () {
      var input = document.getElementById("barcode-input");
      var statusEl = document.getElementById("barcode-status");
      var results = document.getElementById("barcode-results");
      var code = (input.value || "").trim();
      if (!code) return;

      // Keep whatever was scanned: the code is the useful part, the lookup is a
      // bonus. Only numeric UPC/EAN codes can be looked up at all.
      setField("barcode", code);
      results.innerHTML = "";

      if (!/^[0-9]{8,14}$/.test(code)) {
        setStatus(
          statusEl,
          "Saved to the spool. Only 8–14 digit UPC/EAN codes can be looked up."
        );
        return;
      }

      setStatus(statusEl, "Looking up…");

      fetch("/api/lookup/barcode/" + encodeURIComponent(code))
        .then(handleResponse)
        .then(function (json) {
          setStatus(statusEl, json.message || "");
          if (json.candidates && json.candidates.length) {
            renderResults(results, json.candidates);
          }
        })
        .catch(function (err) {
          setStatus(statusEl, err.message);
        });
    });
  }

  var photoBtn = document.getElementById("photo-lookup");
  if (photoBtn) {
    photoBtn.addEventListener("click", function () {
      var input = document.getElementById("photo-input");
      var statusEl = document.getElementById("photo-status");
      var results = document.getElementById("photo-results");

      if (!input.files || !input.files.length) {
        setStatus(statusEl, "Choose or take a photo first.");
        return;
      }

      var body = new FormData();
      body.append("photo", input.files[0]);

      setStatus(statusEl, "Reading the label…");
      results.innerHTML = "";
      photoBtn.disabled = true;

      fetch("/api/lookup/photo", { method: "POST", body: body })
        .then(handleResponse)
        .then(function (json) {
          setStatus(statusEl, json.message || "");
          if (json.candidates && json.candidates.length) {
            renderResults(results, json.candidates);
          }
        })
        .catch(function (err) {
          setStatus(statusEl, err.message);
        })
        .then(function () {
          photoBtn.disabled = false;
        });
    });
  }
})();
