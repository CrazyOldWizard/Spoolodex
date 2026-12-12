// Label picker: tick the labels that go on the sheet.
//
// The form submits one `code` per ticked box, so the count has to stay honest
// and the bulk buttons have to know which column they drive.
(function () {
  "use strict";

  var form = document.getElementById("label-picker");
  if (!form) return;

  var boxes = form.querySelectorAll('input[name="code"]');
  var countEl = document.getElementById("label-count");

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

  form.addEventListener("change", refresh);

  form.addEventListener("click", function (event) {
    var button = event.target.closest("[data-select]");
    if (!button) return;

    var mode = button.getAttribute("data-select");
    for (var i = 0; i < boxes.length; i++) {
      boxes[i].checked =
        mode !== "none" && boxes[i].getAttribute("data-role") === mode;
    }
    refresh();
  });

  refresh();
})();
