// Add-spool and edit-spool helpers: tab switching, then prefilling the form
// from a catalogue hit, a barcode lookup, or a photo recognition result.
//
// The two forms share field names, so one implementation serves both. Everything
// is scoped to the form's own `.spool-editor` container so the two never
// interfere.
(function () {
  "use strict";

  var form =
    document.getElementById("spool-form") || document.getElementById("edit-spool");
  if (!form) return;

  var editor = form.closest(".spool-editor") || document;
  var isEdit = form.id === "edit-spool";

  var tabs = Array.prototype.slice.call(editor.querySelectorAll(".tab"));
  var panels = Array.prototype.slice.call(editor.querySelectorAll(".tab-panel"));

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

  // The manual panel is rendered visible so the form still works without
  // JavaScript; collapse to the active tab as soon as we know JS is running.
  // Editing starts on the prefilled manual panel; adding starts on catalogue.
  if (tabs.length) {
    show(isEdit ? "manual" : tabs[0].getAttribute("data-panel"));
  }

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

  // ---------- catalogue ----------

  function setSelect(name, value) {
    var select = field(name);
    if (!select || select.tagName !== "SELECT" || !value) return;
    var text = String(value).trim();
    if (!text) return;

    var exists = Array.prototype.some.call(select.options, function (option) {
      return option.value.toLowerCase() === text.toLowerCase();
    });
    if (!exists) {
      var option = document.createElement("option");
      option.value = text;
      option.textContent = text;
      select.appendChild(option);
    }
    if (!select.value) select.value = text;
  }

  function applyCatalogHit(hit) {
    setField("brand", hit.manufacturer);
    setSelect("material", hit.material);
    setField("variant", hit.variant);
    // The provider's name repeats the material and brand; the server strips
    // them so "PLA+ Black" fills the colour field as "Black".
    setField("color_name", hit.color_name || hit.name);
    setField("weight_total_g", hit.weight_g);

    var color = document.getElementById("color-hex");
    if (color && hit.color_hex && /^#[0-9a-f]{6}$/i.test(hit.color_hex)) {
      color.value = hit.color_hex;
    }

    show("manual");
    field("material").focus();
  }

  function renderCatalog(container, hits) {
    container.innerHTML = "";
    hits.forEach(function (hit) {
      var row = document.createElement("button");
      row.type = "button";
      row.className = "result";

      var title = document.createElement("span");
      title.className = "result-title";
      if (hit.color_hex) {
        var swatch = document.createElement("span");
        swatch.className = "swatch";
        swatch.style.background = hit.color_hex;
        title.appendChild(swatch);
      }
      title.appendChild(
        document.createTextNode(
          [hit.manufacturer, hit.name || hit.material].filter(Boolean).join(" ")
        )
      );

      var meta = document.createElement("span");
      meta.className = "result-meta";
      var bits = [hit.material];
      if (hit.variant) bits.push(hit.variant);
      if (hit.weight_g) bits.push(hit.weight_g + " g");
      if (hit.diameter_mm) bits.push(hit.diameter_mm + " mm");
      bits.push(hit.source === "ofd" ? "Open Filament DB" : "SpoolmanDB");
      meta.textContent = bits.join(" · ");

      row.appendChild(title);
      row.appendChild(meta);
      row.addEventListener("click", function () {
        applyCatalogHit(hit);
      });
      container.appendChild(row);
    });
  }

  var catalogBtn = document.getElementById("catalog-search");
  var catalogInput = document.getElementById("catalog-input");
  if (catalogBtn && catalogInput) {
    var runCatalog = function () {
      var query = (catalogInput.value || "").trim();
      var statusEl = document.getElementById("catalog-status");
      var results = document.getElementById("catalog-results");
      results.innerHTML = "";
      if (!query) return;

      setStatus(statusEl, "Searching…");
      fetch("/api/catalog/search?q=" + encodeURIComponent(query) + "&limit=25")
        .then(handleResponse)
        .then(function (json) {
          if (!json.count) {
            setStatus(statusEl, "No matches. Add the spool manually below.");
            return;
          }
          setStatus(statusEl, json.count + " match(es) — pick one to fill the form.");
          renderCatalog(results, json.results);
        })
        .catch(function (err) {
          setStatus(statusEl, err.message);
        });
    };

    catalogBtn.addEventListener("click", runCatalog);
    catalogInput.addEventListener("keydown", function (event) {
      if (event.key === "Enter") {
        event.preventDefault();
        runCatalog();
      }
    });
  }

  // ---------- brands ----------

  var brandBtn = document.getElementById("add-brand");
  if (brandBtn) {
    brandBtn.addEventListener("click", function () {
      var input = document.getElementById("new-brand");
      var statusEl = document.getElementById("brand-status");
      var name = (input.value || "").trim();
      if (!name) return;

      fetch("/api/brands", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ name: name }),
      })
        .then(handleResponse)
        .then(function (json) {
          var list = document.getElementById("brand-options");
          if (list) {
            var exists = Array.prototype.some.call(list.options, function (option) {
              return option.value.toLowerCase() === name.toLowerCase();
            });
            if (!exists) {
              var option = document.createElement("option");
              option.value = name;
              list.appendChild(option);
            }
          }
          setField("brand", name);
          setStatus(
            statusEl,
            json.created ? "Added " + name : name + " was already listed"
          );
          input.value = "";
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
