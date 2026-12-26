"use strict";
const $ = (id) => document.getElementById(id);
const paths = {
  library: "M4 4v16 M8 4v16 M12 4v16 M16 5l5 14",
  history: "M3 12a9 9 0 1 0 2.6-6.4L3 8m0-5v5h5m4-1v5l3 2",
  moon: "M21 13A9 9 0 0 1 11 3a9 9 0 1 0 10 10Z",
  sun: "M12 7a5 5 0 1 0 .01 0M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1 1m12 12 1 1M5 19l1-1M18 6l1-1",
  book: "M12 6Q8 3 2 5v14q6-2 10 1 4-3 10-1V5q-6-2-10 1v14",
  down: "m6 9 6 6 6-6",
  up: "M12 20V4m-7 7 7-7 7 7",
  arrow: "M5 18 18 5M6 5h12v12",
  shuffle:
    "M3 6h3q3 0 6 6t6 6h3m-3-3 3 3-3 3M3 18h3q2 0 3-2m6-8q1-2 3-2h3m-3-3 3 3-3 3",
  lock: "M5 10h14v11H5zM8 10V7a4 4 0 0 1 8 0v3m-4 5v2",
  globe: "M12 2a10 10 0 1 0 .01 0M2 12h20M12 2q-9 10 0 20 9-10 0-20",
  x: "M6 6l12 12M6 18 18 6",
  back: "M21 12H3m7-7-7 7 7 7",
  copy: "M9 9h12v12H9zM15 6V3H3v12h3",
  edit: "M3 21l5-1L21 7l-4-4L4 16zM14 6l4 4",
  code: "m7 7-5 5 5 5m10-10 5 5-5 5m-4-14-3 18",
  layers: "m12 3 10 5-10 5L2 8zM2 12l10 5 10-5M2 16l10 5 10-5",
  flask: "M9 3h6m-5 0v7L4 20q0 1 1 1h14q1 0 1-1l-6-10V3M8 15h8",
  file: "M5 3h9l5 5v13H5zM14 3v5h5M9 12h6m-6 4h4",
  stop: "M6 6h12v12H6z",
};
function icon(name) {
  const node = document.createElement("i");
  node.setAttribute("aria-hidden", "true");
  // Only developer-defined path data enters this template.
  node.innerHTML =
    '<svg viewBox="0 0 24 24" stroke="currentColor" fill="none" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="' +
    paths[name] +
    '"/></svg>';
  return node;
}
document
  .querySelectorAll("[data-icon]")
  .forEach((n) => n.replaceWith(icon(n.dataset.icon)));
function theme(dark) {
  document.documentElement.classList.toggle("dark", dark);
  $("theme").replaceChildren(icon(dark ? "sun" : "moon"));
  $("theme").setAttribute("aria-pressed", String(dark));
  drawLandscape();
}
theme(matchMedia("(prefers-color-scheme: dark)").matches);
$("theme").onclick = () =>
  theme(!document.documentElement.classList.contains("dark"));

let scope = null;
let library,
  stream,
  current = "";
const recent = [];
const dialog = document.querySelector("dialog");
$("close").onclick = () => dialog.close();

function element(tag, text) {
  const node = document.createElement(tag);
  node.textContent = text;
  return node;
}
function item(symbol, text, action) {
  const node = element("button", "");
  node.className = "item";
  node.append(icon(symbol), element("span", text), icon("arrow"));
  node.onclick = () => {
    dialog.close();
    action();
  };
  return node;
}
function panel(title, description) {
  $("panelTitle").textContent = title;
  $("panel").replaceChildren(element("p", description));
  dialog.showModal();
}
$("history").onclick = () => {
  panel(
    "Question history",
    recent.length
      ? "Select a question to ask it again. This list clears on reload."
      : "Your questions will appear here until you reload this tab.",
  );
  recent.forEach(({ q, id }) =>
    $("panel").append(
      item(
        "history",
        id === null ? q : library.titles[id] + ".txt · " + q,
        () => {
          selectScope(id);
          ask(q);
        },
      ),
    ),
  );
  if (recent.length) {
    const clear = element("button", "Clear history");
    clear.onclick = () => {
      recent.length = 0;
      dialog.close();
    };
    $("panel").append(clear);
  }
};
$("scope").onclick = $("library").onclick = () => {
  if (!library)
    return panel(
      "Library unavailable",
      "Check that the engine is running and reload this page.",
    );
  if (library.source !== "local")
    return panel(
      "Wikipedia",
      "This server sends search terms to Wikipedia. Restart without --sources wikipedia to use local documents.",
    );
  panel(
    "Local library",
    library.titles.length
      ? "Search the entire library or limit your next question to one file."
      : "No text files loaded. Add UTF-8 .txt files to the corpus and restart the server.",
  );
  if (library.titles.length)
    $("panel").append(item("library", "All files", () => selectScope(null)));
  for (const [id, title] of library.titles.entries()) {
    $("panel").append(item("file", title + ".txt", () => selectScope(id)));
  }
};

function stop() {
  stream?.close();
  stream = null;
  $("submit").replaceChildren(icon("up"));
  $("submit").setAttribute("aria-label", "Ask question");
  $("input").readOnly = false;
}
function edit(q) {
  stop();
  $("notice").textContent = "";
  $("input").value = q;
  $("input").placeholder = "Ask a question…";
  $("result").hidden = true;
  $("intro").hidden = false;
  $("examples").hidden = !suggestions.length;
  $("input").focus();
}
$("reset").onclick = () => edit("");
$("edit").onclick = () => edit(current);
$("copy").onclick = async () => {
  try {
    await navigator.clipboard.writeText($("answer").textContent);
    $("copy").replaceChildren(icon("copy"), "Copied");
  } catch {
    $("notice").textContent =
      "Clipboard unavailable. Select the answer text to copy it.";
  }
};

function finish(a) {
  stop();
  const missing = a.status === "not_found";
  const label = missing
    ? "No match"
    : a.status === "low_confidence"
      ? "Weak evidence"
      : "Answer";
  $("meta").textContent = label + " · " + a.timings.total_ms + " ms";
  $("answer").textContent = missing
    ? "I couldn’t find supporting evidence. Try different keywords or check the available sources."
    : a.text;
  $("actions").hidden = false;
  $("copy").hidden = missing;
  $("copy").replaceChildren(icon("copy"), "Copy answer");
  for (const c of a.citations) {
    const details = document.createElement("details");
    details.append(
      element(
        "summary",
        "Source [" +
          c.passage_ref +
          "]  ·  " +
          c.title +
          (library.source === "local" ? ".txt" : ""),
      ),
      element("p", c.quote),
    );
    if (c.url.startsWith("https://en.wikipedia.org/wiki/")) {
      const link = element("a", "Open on Wikipedia ↗");
      link.href = c.url;
      link.target = "_blank";
      link.rel = "noopener noreferrer";
      details.append(link);
    }
    $("citations").append(details);
  }
  const idx = recent.findIndex(
    (entry) => entry.q === current && entry.id === scope,
  );
  if (idx >= 0) recent.splice(idx, 1);
  recent.unshift({ q: current, id: scope });
  recent.length = Math.min(recent.length, 30);
}

function ask(q) {
  if (!q.trim() || !library) return;
  stop();
  current = q.trim();
  $("input").value = "";
  $("input").placeholder = "Ask another question…";
  $("input").readOnly = true;
  $("submit").replaceChildren(icon("stop"));
  $("submit").setAttribute("aria-label", "Stop");
  $("intro").hidden = $("examples").hidden = $("actions").hidden = true;
  $("result").hidden = false;
  $("notice").textContent = $("answer").textContent = "";
  $("question").textContent = current;
  $("citations").replaceChildren();
  $("meta").textContent = "Searching…";
  window.scrollTo(0, 0);
  stream = new EventSource(
    "/v1/ask/stream?" +
      new URLSearchParams(
        scope === null
          ? { question: current }
          : { question: current, document: scope },
      ),
  );
  stream.addEventListener("token", (e) => {
    $("answer").textContent += JSON.parse(e.data);
  });
  stream.addEventListener("final", (e) => finish(JSON.parse(e.data)));
  stream.onerror = () => {
    edit(current);
    $("notice").textContent =
      "Couldn’t reach the source. Check the engine and try again.";
  };
}
$("ask").onsubmit = (e) => {
  e.preventDefault();
  if (stream) edit(current);
  else ask($("input").value);
};
$("input").onkeydown = (e) => {
  if (e.key === "Enter" && !e.shiftKey && !e.isComposing) {
    e.preventDefault();
    if (!stream) $("ask").requestSubmit();
  }
};

let suggestions = [];
function selectScope(id) {
  const draft = $("input").value;
  scope = id;
  updateSource();
  edit(draft);
}
function showSuggestions() {
  $("examples").hidden = !suggestions.length;
  $("shuffle").hidden = suggestions.length <= 3;
  $("suggestions").replaceChildren(
    ...suggestions
      .slice(0, 3)
      .map(([symbol, q]) => item(symbol, q, () => ask(q))),
  );
}
$("shuffle").onclick = () => {
  suggestions.push(...suggestions.splice(0, 3));
  showSuggestions();
};
async function connect() {
  const response = await fetch("/v1/library");
  if (!response.ok) throw Error();
  library = await response.json();
  updateSource();
  $("submit").disabled = false;
}
function updateSource() {
  const remote = library.source !== "local";
  const n = library.titles.length;
  $("source").textContent = remote
    ? library.source === "wikipedia"
      ? "Wikipedia"
      : "Remote sources"
    : scope !== null
      ? library.titles[scope] + ".txt"
      : "Local library · " + n + (n === 1 ? " file" : " files");
  $("privacy").textContent = remote
    ? "Search terms are sent to the selected sources"
    : "Local mode · Your questions stay on this device";
  if (remote) {
    $("privacy").previousElementSibling.replaceWith(icon("globe"));
    $("intro").querySelector("h1").textContent =
      library.source === "wikipedia" ? "Ask Wikipedia" : "Ask remote sources";
    $("tagline").textContent = "Find answers with citations from the selected sources.";
    suggestions = [
      "What is photosynthesis?",
      "Who wrote Pride and Prejudice?",
      "What is the capital of Australia?",
    ].map((q) => ["globe", q]);
  } else {
    const titles = scope === null ? library.titles : [library.titles[scope]];
    suggestions = [
      [
        "virtualthreads",
        "layers",
        "Which Java version made virtual threads final?",
      ],
      ["junit", "code", "How do I write a test in JUnit 5?"],
      ["pit", "flask", "What is the mutation score in mutation testing?"],
      [
        "maven",
        "file",
        "What file describes a Maven project and its dependencies?",
      ],
      ["spotbugs", "code", "What does Checkstyle check?"],
      ["spotbugs", "layers", "What is the successor of FindBugs?"],
    ]
      .filter(([title]) => titles.includes(title))
      .map(([, symbol, q]) => [symbol, q]);
    if (!suggestions.length)
      suggestions = titles.map((t) => ["file", "What is " + t + "?"]);
    if (!n)
      $("notice").textContent =
        "No documents loaded. Add .txt files and restart the engine.";
  }
  showSuggestions();
}
connect().catch(() => {
  $("source").textContent = "Unavailable";
  $("privacy").textContent = "Offline";
  $("notice").textContent =
    "Couldn’t connect to the engine. Restart it and reload.";
});
