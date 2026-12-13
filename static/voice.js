// Voice queries: speak a question, hear the answer.
//
// SpeechRecognition and SpeechSynthesis are browser APIs, so this adds no load
// to the Pi. Browsers that lack them keep the text box as a fallback.
(function () {
  "use strict";

  var micBtn = document.getElementById("mic-btn");
  var textInput = document.getElementById("voice-input");
  var answerEl = document.getElementById("voice-answer");
  var speakBtn = document.getElementById("speak-toggle");
  if (!answerEl) return;

  var Recognition = window.SpeechRecognition || window.webkitSpeechRecognition;
  var lastAnswer = "";

  function say(text) {
    answerEl.textContent = text;
    answerEl.hidden = false;
  }

  function speak(text) {
    try {
      if (!window.speechSynthesis || !text) return;
      window.speechSynthesis.cancel();
      var utterance = new SpeechSynthesisUtterance(text);
      utterance.lang = document.documentElement.lang || "en";
      utterance.rate = 1.05;
      window.speechSynthesis.speak(utterance);
    } catch (err) {
      /* speech output is a nicety */
    }
  }

  function ask(text) {
    var query = (text || "").trim();
    if (!query) return;

    say("…");
    fetch("/api/query", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ text: query }),
    })
      .then(function (response) {
        return response.json().then(function (json) {
          if (!response.ok) throw new Error(json.error || "query failed");
          return json;
        });
      })
      .then(function (json) {
        lastAnswer = json.answer || "";
        say(lastAnswer);
        showSpools(json.spools);
        // The box is a search box too: when the sentence could not be turned
        // into a question, show what a plain search of the same words finds.
        if (json.intent === "unknown") searchFallback(query);
        if (json.intent === "move") {
          // A voice-triggered move changes the page contents.
          setTimeout(function () {
            window.location.reload();
          }, 1500);
        }
        if (speakBtn && speakBtn.checked) speak(lastAnswer);
      })
      .catch(function (err) {
        say(err.message);
      });
  }

  // ---------- results ----------
  //
  // An answer can name five spools faster than it can show them, so whatever
  // the query found is listed underneath with its colour swatch.

  function resultList() {
    var box = document.createElement("div");
    box.className = "answer-results";
    answerEl.appendChild(box);
    return box;
  }

  function spoolEntry(spool) {
    var link = document.createElement("a");
    link.className = "answer-result";
    link.href = "/spools/" + encodeURIComponent(spool.short_code);

    var swatch = document.createElement("span");
    swatch.className = "swatch";
    swatch.style.background = spool.color_hex || "#3a3f4b";
    link.appendChild(swatch);

    var title = document.createElement("span");
    title.className = "answer-result-title";
    title.textContent =
      [spool.brand, spool.color_name, spool.material]
        .filter(function (part) {
          return part && String(part).trim();
        })
        .join(" ") || spool.short_code;
    link.appendChild(title);

    var code = document.createElement("code");
    code.textContent = spool.short_code;
    link.appendChild(code);

    return link;
  }

  function showSpools(spools) {
    if (!spools || !spools.length) return false;
    var box = resultList();
    spools.forEach(function (spool) {
      box.appendChild(spoolEntry(spool));
    });
    return true;
  }

  function searchFallback(text) {
    fetch("/api/spools?q=" + encodeURIComponent(text))
      .then(function (response) {
        return response.json();
      })
      .then(function (spools) {
        if (!Array.isArray(spools) || !spools.length) return;
        var heading = document.createElement("div");
        heading.className = "answer-results-heading";
        heading.textContent = "Search results";
        var box = resultList();
        answerEl.insertBefore(heading, box);
        spools.forEach(function (spool) {
          box.appendChild(spoolEntry(spool));
        });
      })
      .catch(function () {
        /* the spoken answer is still there */
      });
  }

  if (textInput) {
    textInput.addEventListener("keydown", function (event) {
      if (event.key === "Enter") {
        event.preventDefault();
        ask(textInput.value);
        textInput.value = "";
      }
    });
  }

  if (!Recognition) {
    if (micBtn) {
      micBtn.disabled = true;
      micBtn.title = "This browser has no speech recognition; type instead";
    }
    return;
  }

  var recognition = new Recognition();
  recognition.lang = document.documentElement.lang || "en-GB";
  recognition.interimResults = false;
  recognition.maxAlternatives = 1;

  var listening = false;

  recognition.addEventListener("result", function (event) {
    var transcript = event.results[0][0].transcript;
    if (textInput) textInput.value = transcript;
    ask(transcript);
  });

  recognition.addEventListener("error", function (event) {
    listening = false;
    if (micBtn) micBtn.classList.remove("listening");
    if (event.error === "not-allowed" || event.error === "service-not-allowed") {
      say("Microphone access was blocked. Allow it in the browser, or type the question.");
    } else if (event.error === "no-speech") {
      say("I didn't hear anything.");
    }
  });

  recognition.addEventListener("end", function () {
    listening = false;
    if (micBtn) micBtn.classList.remove("listening");
  });

  if (micBtn) {
    micBtn.addEventListener("click", function () {
      if (listening) {
        recognition.stop();
        return;
      }
      try {
        recognition.start();
        listening = true;
        micBtn.classList.add("listening");
        say("Listening…");
      } catch (err) {
        say(err.message);
      }
    });
  }
})();
