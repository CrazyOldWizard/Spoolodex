// Label picker: tick the labels that go on the sheet.
//
// The form submits one `code` per ticked box, so the count has to stay honest
// and the bulk buttons have to know which column they drive. Shift+click
// extends the last tick through the whole run, in that column only.
(function () {
  "use strict";

  var form = document.getElementById("label-picker");
  if (!form) return;

  var boxes = form.querySelectorAll('input[name="code"]');
  var countEl = document.getElementById("label-count");
  // The box the next shift+click measures from.
  var anchor = null;

  function refresh() {
    if (!countEl) return;
    var checked = 0;
    for (var i = 0; i < boxes.length; i++) {
      if (boxes[i].checked) checked++;
    }
    countEl.textContent = checked
      ? checked + (checked === 1 ? " label selected" : " labels selected")
      : "nothing selected yet";
  }

  function indexOf(box) {
    for (var i = 0; i < boxes.length; i++) {
      if (boxes[i] === box) return i;
    }
    return -1;
  }

  // Apply one state to every box of `role` between two positions. The other
  // column is left alone, since a label and an info label are different paper.
  function selectRange(from, to, role, checked) {
    var start = Math.min(from, to);
    var end = Math.max(from, to);
    for (var i = start; i <= end; i++) {
      if (boxes[i].getAttribute("data-role") === role) {
        boxes[i].checked = checked;
      }
    }
  }

  function selectMode(mode) {
    for (var i = 0; i < boxes.length; i++) {
      var box = boxes[i];
      if (mode === "unassigned") {
        var row = box.closest("tr");
        var unassigned = row && row.getAttribute("data-unassigned") === "true";
        box.checked = unassigned && box.getAttribute("data-role") === "label";
      } else {
        box.checked =
          mode !== "none" && box.getAttribute("data-role") === mode;
      }
    }
  }

  form.addEventListener("change", refresh);

  form.addEventListener("click", function (event) {
    var button = event.target.closest("[data-select]");
    if (button) {
      selectMode(button.getAttribute("data-select"));
      // A bulk change starts a fresh run for the next shift+click.
      anchor = null;
      refresh();
      return;
    }

    var box = event.target;
    if (!box || box.name !== "code") return;

    var index = indexOf(box);
    if (index === -1) return;

    if (event.shiftKey && anchor) {
      selectRange(
        indexOf(anchor),
        index,
        box.getAttribute("data-role"),
        box.checked
      );
    }
    anchor = box;
    refresh();
  });

  refresh();
})();
