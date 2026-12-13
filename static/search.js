// Live search on the spools page.
//
// The form still works without JavaScript: it submits a GET and the server
// renders the matches. With JavaScript, typing filters as you go, and
// backspacing the box empty restores the whole list instead of leaving the old
// matches on screen.
(function () {
  "use strict";

  var form = document.querySelector('form.search-bar[role="search"]');
  var input = form && form.querySelector('input[name="q"]');
  var body = document.getElementById("spool-rows");
  var table = document.getElementById("spool-table");
  var countEl = document.getElementById("spool-count");
  var emptyEl = document.getElementById("spool-empty");
  var summaryEl = document.getElementById("search-summary");
  var termEl = document.getElementById("search-term");
  if (!form || !input || !body || !table) return;

  var section = document.querySelector("section[data-retired]");
  var showRetired =
    section && section.getAttribute("data-retired") === "true";
  var listUrl = showRetired ? "/spools?retired=1" : "/spools";
  var timer = null;
  var pending = 0;

  function labelFor(spool) {
    return [spool.brand, spool.color_name, spool.material]
      .filter(function (part) {
        return part && String(part).trim();
      })
      .join(" ");
  }

  function weightFor(spool) {
    var remaining = spool.weight_remaining_g;
    var total = spool.weight_total_g;
    if (remaining != null && total != null) {
      return remaining + " / " + total + " g";
    }
    if (remaining != null) return remaining + " g";
    if (total != null) return total + " g";
    return "—";
  }

  function cell(text, className) {
    var td = document.createElement("td");
    if (className) td.className = className;
    td.textContent = text;
    return td;
  }

  function rowFor(spool) {
    var row = document.createElement("tr");

    var codeCell = document.createElement("td");
    var link = document.createElement("a");
    link.href = "/spools/" + encodeURIComponent(spool.short_code);
    var code = document.createElement("code");
    code.textContent = spool.short_code;
    link.appendChild(code);
    codeCell.appendChild(link);

    var nameCell = document.createElement("td");
    var swatch = document.createElement("span");
    swatch.className = "swatch";
    swatch.style.background = spool.color_hex || "#3a3f4b";
    nameCell.appendChild(swatch);
    nameCell.appendChild(document.createTextNode(" " + labelFor(spool)));
    if (spool.retired_at) {
      var retired = document.createElement("span");
      retired.className = "chip retired";
      retired.textContent = "retired";
      nameCell.appendChild(document.createTextNode(" "));
      nameCell.appendChild(retired);
    }

    var materialCell = document.createElement("td");
    var material = document.createElement("span");
    material.className = "chip";
    material.textContent = spool.material;
    materialCell.appendChild(material);

    var locationCell;
    if (spool.location_code) {
      locationCell = cell(
        (spool.location_name || "") + " (" + spool.location_code + ")"
      );
    } else {
      locationCell = document.createElement("td");
      var none = document.createElement("span");
      none.className = "muted";
      none.textContent = "unassigned";
      locationCell.appendChild(none);
    }

    row.appendChild(codeCell);
    row.appendChild(nameCell);
    row.appendChild(materialCell);
    row.appendChild(locationCell);
    row.appendChild(cell(weightFor(spool), "muted"));
    return row;
  }

  function render(spools) {
    while (body.firstChild) body.removeChild(body.firstChild);
    spools.forEach(function (spool) {
      body.appendChild(rowFor(spool));
    });

    var empty = spools.length === 0;
    table.hidden = empty;
    if (emptyEl) emptyEl.hidden = !empty;
    if (countEl) countEl.textContent = String(spools.length);
  }

  function summarise(query) {
    if (!summaryEl) return;
    summaryEl.hidden = !query;
    if (termEl) termEl.textContent = query;
  }

  function setUrl(query) {
    var url = query
      ? listUrl + (showRetired ? "&" : "?") + "q=" + encodeURIComponent(query)
      : listUrl;
    if (window.history && window.history.replaceState) {
      window.history.replaceState(null, "", url);
    }
  }

  function search(query) {
    var mine = ++pending;
    var url =
      "/api/spools?q=" +
      encodeURIComponent(query) +
      (showRetired ? "&retired=1" : "");

    fetch(url)
      .then(function (response) {
        return response.json();
      })
      .then(function (spools) {
        // A slower earlier request must not overwrite a newer answer.
        if (mine !== pending || !Array.isArray(spools)) return;
        summarise(query);
        render(spools);
      })
      .catch(function () {
        /* the form still submits if the fetch fails */
      });
  }

  input.addEventListener("input", function (event) {
    if (event.isComposing) return;

    var query = input.value.trim();
    clearTimeout(timer);

    if (!query) {
      // Backspacing out of the search brings the whole list back rather than
      // leaving matches for a term that is no longer in the box.
      if (location.search) {
        location.assign(listUrl);
      } else {
        summarise("");
      }
      return;
    }

    timer = setTimeout(function () {
      setUrl(query);
      search(query);
    }, 200);
  });

  // Search only applies to the list, so a scan into the search box should not
  // be captured as a query; the box keeps the browser's normal behaviour.
})();
