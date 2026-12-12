// Colour swatches: clicking one sets the hidden/visible colour input beside it.
// Shared by the add form and the spool edit form, so it finds the input within
// its own group rather than by id.
(function () {
  "use strict";

  Array.prototype.forEach.call(
    document.querySelectorAll(".swatches"),
    function (group) {
      var input = group.querySelector('input[type="color"]');
      if (!input) return;

      Array.prototype.forEach.call(
        group.querySelectorAll(".swatch-btn"),
        function (button) {
          button.addEventListener("click", function () {
            input.value = button.getAttribute("data-color");
          });
        }
      );
    }
  );
})();
