// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

const $ = (id) => document.getElementById(id);
// A button's pressed or open state, as assistive technology and the stylesheet read it.
const press = (el, on) => el.setAttribute("aria-pressed", String(on));
const expand = (el, on) => el.setAttribute("aria-expanded", String(on));
// One choice per group, whose buttons are named `${group}-${choice}`.
const pressOne = (group, choices, chosen) => { for (const choice of choices) press($(`${group}-${choice}`), choice === chosen); };
const SLIDERS = ["exposure", "contrast", "highlights", "shadows", "whites", "blacks", "temperature", "tint", "saturation"];
const COLOR_SLIDERS = ["temperature", "tint", "saturation"];
const shortcut = (key) => (navigator.platform.startsWith("Mac") ? "⌘" : "Ctrl+") + key;
const LOOKS = ["neutral", "flat", "hard"];
const FILMS = ["color", "bw"];
const LIST = new Intl.ListFormat("en", { type: "conjunction" });
const DRAW_TOOLS = {
  crop: { name: "Crop", start: cropToAdjust, text: "Drag to set crop for DNG export" },
  area: { name: "Measured area", start: measuredArea, hint: "analysis", text: "Select image area only. Avoid film edges and sprocket holes" },
  base: { name: "Film base", start: baseToAdjust, hint: "base", text: "Select clear, unexposed film away from sprocket holes and edge markings" },
};

let current = null;   // { file, settings }, and what the scan was read as
let tool = null;      // null | "crop" | "area" | "base" | "show" | "size", which Center size opens while it changes
// The tools that take one finger's drag for themselves.
const toolDraws = () => !!DRAW_TOOLS[tool];
let draft = null;  // the editable rectangle in scan coordinates, separate from the saved settings
let refreshTimer = null;  // the preview's next refresh
let rememberTimer = null;  // the next write of the frame's settings to its sidecar
let opening = null;       // the frame being loaded
// The frame on screen, or the one on its way there.
const frameNow = () => opening ?? current?.file;
let frames = [];          // what the frame list shows
const selected = new Set();
let lastChecked = null;   // for shift-click
let batch = null;         // the running export's progress
let lastPath = null;
let unfinished = [];      // frames a save was cut short before, as the folder lists them
let folderPath = "";      // the open folder, to name what's saved in it from there
let fullShown = false;  // the preview on screen is the entire scan, which areas are drawn on
// The last preview of each kind, as { key, kind, url, clipped, job }, so returning from
// either comparison is immediate. `job` is what the engine was asked for.
const shots = { positive: null, negative: null, before: null };
let shownShot = null;  // the one on screen
let rendering = false;  // one preview at a time; changes meanwhile ask for one more
let renderAgain = false;

// In an app, the shell does what a page can't. The page sends it { action }: chooseFolder, busy
// with { busy }, reveal with { path }, export with { files }, ready once the frames are listed,
// for a shell that covers the page until then, and capabilities, which a shell
// may answer with what it does differently from the Mac app's:
//   export: it hands saved DNGs to other apps, where there's no file manager to show them in
//   rolls: chooseFolder opens its start screen, with the rolls it keeps, so the way there
//     stays in the bar
//   sharesSaves: when a save ends with no problems, the page asks for reveal itself, saying
//     unasked, and the shell shows where the DNGs can go. The toolbar can share them later
// A shell whose answer has changed says so with a shellchange event, and the page asks again.
// reveal and export say where their button is, as { from: [x, y, width, height] }, for a shell
// that shows its choices next to it.
const shell = window.webkit?.messageHandlers?.reversal;
// Nothing, where there's no shell to hear it.
const toShell = (action, more) => shell?.postMessage({ action, ...more });
let shellCan = {};
// A shell that doesn't answer returns nothing here, and one that does returns a promise.
const askShell = () => toShell("capabilities")?.then?.((can) => {
  shellCan = can ?? {};
  if (shellCan.export) $("reveal").textContent = "Share…";
  $("start-open").hidden = !shellCan.rolls;
  updateExportButton();
});
askShell();
addEventListener("shellchange", askShell);
// An iPhone's number pads have no minus key, so its value fields that take one get the full
// keyboard, where numbers and the minus are a tap away. An iPad's number pad has one.
if (/iPhone|iPad|iPod|Macintosh/.test(navigator.userAgent) && navigator.maxTouchPoints > 1 && Math.min(screen.width, screen.height) < 600) {
  for (const field of document.querySelectorAll("input.val")) {
    if (field.id === "area-percent-val") continue;
    field.inputMode = "text";
    // It's a number: no suggestions, capitals or corrections.
    field.autocapitalize = "off";
    field.spellcheck = false;
    field.setAttribute("autocorrect", "off");
  }
}
const placeOf = (button) => { const r = button.getBoundingClientRect(); return [r.x, r.y, r.width, r.height]; };
async function api(path, body, keepalive = false) {
  const res = await fetch(path, body ? { method: "POST", keepalive, headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) } : {});
  if (!res.ok) {
    let problem;
    try { problem = await res.json(); } catch {}
    const error = new Error(problem?.error || `HTTP ${res.status}`);
    error.reason = problem?.reason;
    error.file = problem?.file;
    error.copied = problem?.copied;
    error.status = res.status;
    error.retryAfter = Number(res.headers.get("Retry-After"));
    throw error;
  }
  return res;
}
// A request whose answer is JSON.
const ask = async (path, body, keepalive) => (await api(path, body, keepalive)).json();
const clamp = (v, low, high) => Math.min(high, Math.max(low, v));
// A count with its word: 1 frame, 2 frames.
const plural = (n, word) => `${n} ${word}${n === 1 ? "" : "s"}`;

const adj = () => current.settings.adjust;
const hints = () => current.settings.hints;
// The film type the frame converts as, or the one just chosen while it's measured for it.
const filmNow = () => current.pendingFilm ?? current.settings.estimate.film;

// ---------- Motion ----------
// Motion is brief and only shows what changed: a box that changes size eases there, and what
// appears or goes fades. The stylesheet animates what ends in one of its own states: a tool's bar,
// the image and the tools' drawings, the range warning over the side panel's histogram, dialogs,
// the frames column, and the room the image makes for a tool's bar. The script animates what
// depends on measuring, all through move(): the panels' edge, a row that comes or goes, a message's
// box, the floating histogram's box and the words that come and go in them. With reduced motion set, both change at
// once.
const stillMotion = matchMedia("(prefers-reduced-motion: reduce)");
const PHONE_WIDE = "not all and (min-width: 600px)";
const phoneLayout = matchMedia(PHONE_WIDE);
// A phone, and portrait: the frames list and the tools share one panel under the image, and the
// histogram floats over it.
const panelUnderImage = matchMedia(`${PHONE_WIDE}, (orientation: portrait)`);
const token = (name) => getComputedStyle(document.documentElement).getPropertyValue(name).trim();
// A time token in milliseconds, whether written in s or ms.
const cssTime = (name) => { const v = token(name); return (parseFloat(v) || 0) * (v.endsWith("ms") ? 1 : 1000); };
const cssPx = (name) => parseFloat(token(name)) || 0;
const motion = (name) => ({ duration: cssTime(name), easing: token("--ease") });

// One motion per element and channel, such as "size" or "fade": a new one ends the last where it
// stands, and only the newest cleans up, since an ended one can still report finishing in the frame
// a newer one starts. Flags mark the element for the stylesheet while it moves, a tag says what
// kind of motion runs, and `after` runs as it ends, told whether it finished or was cut short.
// Keyframes end where the element rests without them, so a motion ended early, finished at once
// or skipped for reduced motion lands in the same place.
const motions = new WeakMap();
function move(el, channel, keyframes, options, { flags = [], tag = "", after } = {}) {
  endMotion(el, channel);
  if (stillMotion.matches) { after?.(true); return; }
  const runs = motions.get(el) ?? new Map();
  motions.set(el, runs);
  for (const flag of flags) el.dataset[flag] = "";
  const animation = el.animate(keyframes, options);
  runs.set(channel, { animation, flags, tag, after });
  animation.onfinish = () => { if (runs.get(channel)?.animation === animation) endMotion(el, channel, true); };
}
// Ends an element's motion on one channel, or on all of them: where it stands, or as finished.
function endMotion(el, channel, finished = false) {
  const runs = motions.get(el);
  for (const [name, run] of [...(runs ?? [])]) {
    if (channel && name !== channel) continue;
    runs.delete(name);
    run.animation.cancel();
    for (const flag of run.flags) if (![...runs.values()].some((r) => r.flags.includes(flag))) delete el.dataset[flag];
    run.after?.(finished);
  }
}
const motionTag = (el, channel) => motions.get(el)?.get(channel)?.tag;
// Fades an element in or out from wherever it is now, or in from `from`. Going out, it hides at the
// end, then `then` runs; brought back meanwhile, it stays.
function fadeIn(el, from = el.hidden ? 0 : Number(getComputedStyle(el).opacity)) {
  el.hidden = false;
  el.style.opacity = "";
  if (from < 1) move(el, "fade", { opacity: [from, 1] }, motion("--fade"));
  else endMotion(el, "fade");
}
function fadeOut(el, then) {
  if (el.hidden || motionTag(el, "fade") === "out") return;
  const from = Number(getComputedStyle(el).opacity);
  move(el, "fade", { opacity: [from, 0] }, motion("--fade"), {
    tag: "out",
    after: (finished) => { if (finished) { el.hidden = true; then?.(); } },
  });
}

// A panel that changes height slides there rather than jumping. The edge it shares with the image
// eases to its new place and the panel's contents ride that edge, so the image resizes smoothly
// with it. What a panel shows changes at once: only the edge moves.
const gridRows = (grid = document.body) => getComputedStyle(grid).gridTemplateRows.split(" ").map(parseFloat);
// The panel rides the image's lower edge. The phone's mode bar covers what doesn't fit.
function pageRows(rows, stage) {
  return rows.map((h, i) => i === 1 ? `${stage}px` : i === 2 ? "minmax(0px, 1fr)" : `${h}px`).join(" ");
}
function slidePanels(change, grid = panelUnderImage.matches ? document.body : $("bar")) {
  // On a phone and in portrait the panels sit under the image in the page's grid. Elsewhere only
  // the crop bar, under the top bar's row, changes height; the frames column slides by itself.
  // From where the edge is now, mid-slide or not.
  const from = gridRows(grid);
  endMotion(grid, "size");
  change();
  const to = gridRows(grid);
  if (from.length !== to.length || to.some(Number.isNaN) || from.every((h, i) => Math.abs(h - to[i]) < 1)) return;
  // In the page only the image's row moves. The crop bar's two rows both move, and its contents
  // ride their bottom edge.
  const template = grid === document.body
    ? (end) => pageRows(to, (end ? to : from)[1])
    : (end) => (end ? to : from).map((h) => `${h}px`).join(" ");
  move(grid, "size", { gridTemplateRows: [template(false), template(true)] }, motion("--slide"), { flags: ["moving"] });
}

// A row that comes or goes eases its height, so what's under it slides there rather than jumps.
// `now` puts it in place at once.
function slideRow(row, show, now = false) {
  const going = motionTag(row, "size");
  if ((going ? going === "in" : !row.hidden) === show) return;
  const from = row.hidden ? 0 : row.getBoundingClientRect().height;
  endMotion(row, "size");
  row.hidden = false;
  const full = row.getBoundingClientRect().height;
  // Out of sight, in a panel that isn't shown, there's nothing to slide.
  if (now || !full) { row.hidden = !show; return; }
  const gap = parseFloat(getComputedStyle(row).marginTop) || 0;
  const part = (share) => ({ height: `${full * share}px`, marginTop: `${gap * share}px`, opacity: share });
  move(row, "size", [part(from / full), part(show ? 1 : 0)], motion("--slide"), {
    flags: ["moving"],
    tag: show ? "in" : "out",
    after: (finished) => { if (finished && !show) row.hidden = true; },
  });
}

// A double click, with a mouse or a finger. A touch screen sends none, so two short taps in one
// place count as one. `run` gets the event that completed it, for where it was.
const TAP_MS = 300, TAP_SLIP = 10, DOUBLE_TAP_APART = 24;
function onDouble(el, run) {
  el.addEventListener("dblclick", run);
  let down = null, last = null;
  const near = (e, to, px) => Math.hypot(e.clientX - to.x, e.clientY - to.y) < px;
  el.addEventListener("pointerdown", (e) => { down = e.pointerType === "mouse" ? null : { x: e.clientX, y: e.clientY, at: e.timeStamp }; });
  el.addEventListener("pointerup", (e) => {
    const tap = down && e.timeStamp - down.at < TAP_MS && near(e, down, TAP_SLIP) ? down : null;
    down = null;
    const second = tap && last && e.timeStamp - last.at < DOUBLE_CLICK_MS && near(e, last, DOUBLE_TAP_APART);
    last = second ? null : tap;
    if (second) run(e);
  });
}

// The page is an app's window, not a document, and keeps its size. A pinch on a trackpad comes as
// a wheel turn with Control held in some browsers and as a gesture in others.
addEventListener("wheel", (e) => { if (e.ctrlKey) e.preventDefault(); }, { passive: false });
for (const type of ["gesturestart", "gesturechange"]) addEventListener(type, (e) => e.preventDefault());

// ---------- Messages ----------
// Everything the app has to say floats at the foot of the image, one message at a time. A message
// that needs reading stays until dismissed or replaced; anything else fades once it has been read,
// later for longer words. A click or tap on it dismisses it, and anything longer than a line opens
// from Details.
const READ_MS = 3500, READ_MS_PER_CHAR = 40, READ_FREE_CHARS = 40, READ_MAX_MS = 8000;
// A click starts a dismissal that a second click, selecting a word, takes back.
const DOUBLE_CLICK_MS = 400;
let noteTimer = 0, dismissTimer = 0;
let noteSource = null;  // the control or operation the message belongs to
let noteProtected = false;  // a routine confirmation must not displace this message
// Retain at most one result or Retry per operation. If another message takes
// its place, bring it back on dismissal unless the operation already recovered.
const pendingNotes = new Map();
const noteKey = (source) => source?.saving ? settingsFailed : source;
function resolveNote(key) {
  pendingNotes.delete(key);
  if (noteKey(noteSource) === key) status();
}
let noteAction = null;  // what the message's own button does
// One reminder per frame while this roll is open, independent of Undo history.
const developNotices = new Set();
// An interrupted save can be resumed or canceled. Dismissing its offer
// hides it for this visit without changing the list kept in the folder.
let offer = null;
let offerShown = false;  // the message on screen is the offer
// An action has a label and a run function. Decisions add a separate Cancel button.
function status(text = "", options = {}) {
  const { stay = false, progress = false, reveal = false, action = null, retain = false } = options;
  let { source = null } = options;
  const stays = !!text && (stay || text.includes("\n"));
  if (text) {
    if (offer && !stays && !retain) return;
    if (noteProtected && !stays && !retain && !(action && noteSource === open)) return;
    if (retain) {
      pendingNotes.delete(noteKey(source));
      pendingNotes.set(noteKey(source), { text, options });
    }
  } else {
    pendingNotes.delete(noteKey(noteSource));
    const previous = Array.from(pendingNotes.values()).at(-1);
    if (previous) return status(previous.text, previous.options);
    if (offer) { if (!offerShown) showOffer(); return; }
  }
  // Give the version reminder its reading time before the persistent warning.
  // Both belong to this frame, even when a save or Retry interrupts them.
  if (!text && current && !$("view").hidden) {
    if (current.developNotice) {
      text = current.developNotice;
      current.developNotice = null;
      developNotices.add(current.file);
      source = developNotices;
    } else if (current.pendingBaseWarning && tool !== "base" && baseIsGuessed()) {
      return showBaseWarning();
    }
  }
  noteSource = source;
  offerShown = !!action?.offer;
  const [head, ...rest] = text.split("\n");
  clearTimeout(noteTimer);
  clearTimeout(dismissTimer);
  // A film warning can always be recalled from its icon.
  noteProtected = stays && source !== baseWarning;
  // No message hides the last one, which keeps its words while it fades.
  if (!text) { noteAction = null; hideNote(); return; }
  showNote(() => {
    // A message that stays needs reading, so it interrupts; a confirmation waits its turn.
    $("note").setAttribute("role", stays ? "alert" : "status");
    $("note-words").textContent = rest.length && !/[.!?…]$/.test(head) ? head + "." : head;
    $("note-more").textContent = rest.join("\n");
    showDetails(false);
    $("note-details").hidden = !rest.length;
    $("reveal").hidden = !reveal;
    noteAction = action?.run ?? null;
    $("note-cancel").hidden = !action?.cancel;
    $("note-cancel").title = action?.cancelTitle ?? "";
    $("note-cancel").onclick = action?.cancel ?? null;
    $("note-action").classList.toggle("strong", !!action?.cancel);
    $("note-action").hidden = !action;
    $("note-action").textContent = action?.label ?? "";
    $("note").toggleAttribute("data-bare", !reveal && !action);
  });
  if (!stays && !progress) fadeLater(Math.min(READ_MAX_MS, READ_MS + READ_MS_PER_CHAR * Math.max(0, head.length - READ_FREE_CHARS)));
}
// What failed needs reading, so it stays.
const couldNot = (what, e, source = null) => status(`Could not ${what}: ${e.message}`, { stay: true, source });
function retryNotice(head, details, source, run) {
  status(details ? `${head}\n${details}` : head, {
    stay: true, source, retain: true, action: { label: "Retry", run },
  });
}
// A message fades in, and one that follows it while it shows keeps the box: the words change at
// once and the box takes their height, then eases to their width. Growing, it uncovers the words
// in their final layout through a soft edge, which clears as it arrives.
function showNote(write) {
  const note = $("note");
  if (note.hidden || motionTag(note, "fade") === "out") {
    endMotion(note, "size");
    write();
    fadeIn(note);
    return;
  }
  const from = note.getBoundingClientRect().width;
  endMotion(note, "size");
  write();
  const to = note.getBoundingClientRect().width;
  if (Math.abs(from - to) < 1) return;
  const text = $("note-text"), line = $("note-line");
  if (to > from) {
    line.style.width = `${text.getBoundingClientRect().width}px`;
    const edge = token("--soft-edge");
    // The edge stays soft while the box grows, and sharpens as it settles.
    move(text, "edge", { "--edge": [edge, edge, "0px"], offset: [0, 0.7, 1] }, { ...motion("--slide"), easing: "linear" });
  }
  move(note, "size", { width: [`${from}px`, `${to}px`] }, motion("--slide"), {
    flags: ["moving"],
    after: () => { line.style.width = ""; endMotion(text, "edge"); },
  });
}
function hideNote() {
  endMotion($("note"), "size");
  fadeOut($("note"));
}
function fadeLater(ms) {
  noteTimer = setTimeout(() => {
    if ($("note").matches(":hover, :focus-within")) fadeLater(ms);
    else status();
  }, ms);
}
function showDetails(on) {
  $("note-more").hidden = !on;
  expand($("note-details"), on);
  // Reading the details keeps the message.
  if (on) clearTimeout(noteTimer);
}
$("note-details").addEventListener("click", () => showDetails($("note-more").hidden));
// Anywhere but its buttons and Details, where words are read and selected. A double-click that
// selects a word, or a drag that selects some, keeps it.
$("note").addEventListener("click", (e) => {
  clearTimeout(dismissTimer);
  if (e.detail > 1 || e.target.closest("button, #note-more")) return;
  dismissTimer = setTimeout(() => { if (getSelection().isCollapsed) dismissNote(); }, DOUBLE_CLICK_MS);
});
function dismissNote() {
  if (offerShown) withdrawOffer();
  else status();
}
// For the keyboard and screen readers, which can't click the box.
$("note-dismiss").addEventListener("click", dismissNote);
$("note-action").addEventListener("click", () => {
  const run = noteAction;
  if (!run) return;
  if (offerShown) { answerOffer(run); return; }
  status();
  run();
});


// ---------- Files ----------
// Opening stops at the first migration. Keep the editor and Resume unavailable until
// the engine lists the folder again and says it's ready.
let migration = null;
let listRequest = 0;
$("list-retry").addEventListener("click", loadFiles);
async function loadFiles() {
  const request = ++listRequest;
  const error = $("list-error"), retry = $("list-retry");
  retry.disabled = true;
  const first = !folderPath;
  let data, underway;
  try {
    // A page reloaded during a save or a match has to know before a frame opens: an edit could
    // put back the settings a match is replacing.
    [data, underway] = await Promise.all([ask("/api/files"), first ? ask("/api/export/status") : null]);
    if (request !== listRequest) return;
  } catch (e) {
    if (request !== listRequest) return;
    // On a refresh keep the last list and the open image. The result of a
    // save or copy still has its own message, and Retry only reads the list.
    if (frames.length || current || opening) {
      $("roll-head").after(error);
      $("frames-toggle").setAttribute("aria-describedby", "list-problem");
    } else {
      $("message").hidden = true;
      $("stage").append(error);
    }
    $("list-words").textContent = $("list-problem").textContent = "Could not list files" + (e.reason === "Permission denied" ? ". Permission denied" : "");
    error.hidden = false;
    return;
  } finally {
    if (request === listRequest) retry.disabled = false;
  }
  if (first) migration = data.migration ?? null;
  if (underway?.running) {
    batch = underway;
    resumeRoll();
  }
  // Recover a newly interrupted save, but keep a dismissed offer dismissed.
  const recovering = !error.hidden && !unfinished.length;
  error.hidden = true;
  $("list-problem").textContent = "";
  $("frames-toggle").removeAttribute("aria-describedby");
  if (migration) {
    $("message").hidden = true;
    $("folder").textContent = data.folder.split("/").filter(Boolean).pop();
    updateSaveButton();
    if (underway?.running) followBatch();
    else showMigration();
    return;
  }
  folderPath = data.folder;
  unfinished = data.unfinished ?? [];
  // An offer has nothing left to save once the folder lists no such frames.
  if (!unfinished.length) withdrawOffer();
  $("folder").textContent = data.folder.split("/").filter(Boolean).pop() ?? data.folder;
  $("choose-folder").title = shell ? `${data.folder}\nOpen another folder…` : data.folder;
  frames = data.files;
  $("reset-roll").hidden = !frames.some((f) => f.matched);
  const names = new Set(frames.map((f) => f.name));
  for (const name of selected) if (!names.has(name)) selected.delete(name);
  const list = $("files");
  const scroll = list.scrollTop;
  forgetThumbsExcept(names);
  list.replaceChildren(...frames.map(frameRow));
  list.scrollTop = scroll;
  watchThumbs();
  if (!frames.length && !current && !opening) {
    $("message").textContent = "No raw files in this folder. Open a folder with NEF, CR2, CR3, ARW, RAF or DNG scans";
    $("message").hidden = false;
  }
  markCurrent(frameNow());
  updateSaveButton();
  // A folder opens on its first frame, including after a failed first read.
  if (first && !current && !opening && frames.length) open(frames[0].name);
  if (first || recovering) offerRest();
  if (underway?.running) followBatch();
}

function frameRow(f) {
  const li = document.createElement("li");
  const box = document.createElement("input");
  box.type = "checkbox";
  box.checked = selected.has(f.name);
  box.dataset.name = f.name;
  box.setAttribute("aria-label", `Select ${f.name}`);
  // The label is the checkbox's target, larger than the box on a touch screen. A click on it
  // reaches the box as a second click, so Shift is read from the first.
  const pick = document.createElement("label");
  pick.className = "pick";
  pick.append(box);
  let shiftOnLabel = false;
  pick.addEventListener("click", (e) => { if (e.target === pick) shiftOnLabel = e.shiftKey; });
  box.addEventListener("click", (e) => {
    checkFrame(f.name, box.checked, e.shiftKey || shiftOnLabel);
    shiftOnLabel = false;
  });
  const b = document.createElement("button");
  b.type = "button";
  b.dataset.name = f.name;
  const name = document.createElement("span"); name.className = "name"; name.textContent = f.name; name.title = f.name;
  const state = document.createElement("span");
  // Beside its name, which says what it is: the picture has no words of its own.
  const thumb = document.createElement("span");
  thumb.className = "thumb";
  const picture = document.createElement("img");
  picture.alt = "";
  picture.draggable = false;
  thumb.append(picture);
  // The name over the state, so the picture doesn't cost the name its width.
  const words = document.createElement("span");
  words.className = "words";
  words.append(name, state);
  b.append(thumb, words);
  showThumb(f.name, picture);
  // Where the list takes the tools' place, a tap shows the frame and a tap on the frame that's
  // shown goes on to its tools: the list stays for looking through a roll, and gives way to work
  // on one frame.
  b.addEventListener("click", () => {
    if (panelUnderImage.matches && f.name === frameNow()) {
      // The row goes out of sight with the list, and keyboard focus goes to what brings it back.
      const focused = document.activeElement === b;
      slidePanels(() => showFrames(false));
      if (focused) $("frames-toggle").focus();
    } else open(f.name);
  });
  li.append(pick, b);
  showFrameState(f, state);
  return li;
}

function showFrameState(f, state) {
  const saving = batch?.task === "save" && batch.active.includes(f.name);
  state.textContent = saving ? "saving" : f.edited ? "edited" : f.saved ? "saved" : "";
  state.className = `state${f.edited && !saving ? " edited" : ""}${f.manualSetup ? " manual" : ""}`;
  state.title = f.manualSetup ? "Film type, film base or measured area set by hand" : f.edited ? "Changes not saved to a DNG yet" : "";
}

function showFrameStates() {
  for (const b of document.querySelectorAll("#files button")) {
    const f = frames.find((x) => x.name === b.dataset.name);
    if (f) showFrameState(f, b.querySelector(".state"));
  }
}

// ---------- Thumbnails ----------
// Each frame's row shows a small picture of it: its positive once the frame has been open or
// saved, and until then the preview its camera stored in the scan, which shows the negative.
// The engine makes one from what it has at hand and never decodes a scan for it, so a frame
// whose scan stores no preview has none until it's opened.
//
// A frame's entry here holds the picture its row shows (`url`), whether to ask again (`stale`),
// and how often the engine was too busy to answer (`busy`).
const thumbs = new Map();
// Frames whose pictures are wanted, fetched one at a time: the engine answers one request after
// another, and the open frame's own shouldn't wait behind a list of these.
const thumbsWanted = [];
let thumbFetching = false;
// How often a frame is asked for again while the engine is busy with something that isn't a
// save, and how long between. A save's end asks again by itself.
const THUMB_TRIES = 3, THUMB_RETRY_MS = 1500;

const thumbOf = (name) => {
  if (!thumbs.has(name)) thumbs.set(name, { url: null, stale: true, busy: 0 });
  return thumbs.get(name);
};
// Each frame's row in the list as it's built now, by name.
let thumbRows = new Map();
const rowPicture = (name) => thumbRows.get(name)?.querySelector(".thumb img");
const rowInView = (name) => thumbRows.get(name)?.dataset.inView === "true";

// A row shows the picture its frame has, or an empty place for one.
function showThumb(name, picture) {
  const url = thumbs.get(name)?.url;
  if (!picture) return;
  picture.hidden = !url;
  if (url) picture.src = url;
  else picture.removeAttribute("src");
}

// Rows near what the list shows get their pictures; the rest of a long roll waits to be
// scrolled to.
const thumbsInView = new IntersectionObserver((rows) => {
  for (const row of rows) {
    row.target.dataset.inView = row.isIntersecting;
    if (row.isIntersecting) wantThumb(row.target.dataset.name);
  }
}, { root: $("files"), rootMargin: "200px 0px" });

function watchThumbs() {
  thumbsInView.disconnect();
  thumbRows = new Map();
  for (const b of document.querySelectorAll("#files button")) {
    thumbRows.set(b.dataset.name, b);
    thumbsInView.observe(b);
  }
}

function forgetThumbsExcept(names) {
  for (const [name, thumb] of thumbs) {
    if (names.has(name)) continue;
    if (thumb.url) URL.revokeObjectURL(thumb.url);
    thumbs.delete(name);
  }
}

function wantThumb(name) {
  if (!thumbOf(name).stale || thumbsWanted.includes(name)) return;
  thumbsWanted.push(name);
  fetchThumbs();
}

async function fetchThumbs() {
  if (thumbFetching) return;
  thumbFetching = true;
  try {
    while (thumbsWanted.length) {
      const name = thumbsWanted.shift();
      const thumb = thumbs.get(name);
      // A row scrolled past before its turn came isn't asked for: it's wanted again when
      // it's back in view, and the rows in view now don't wait behind it.
      if (!thumb?.stale || !rowInView(name)) continue;
      thumb.stale = false;
      let res;
      try {
        res = await fetch(`/api/thumb?file=${encodeURIComponent(name)}`);
      } catch {
        continue;  // the engine is gone, and other requests say so
      }
      if (thumbs.get(name) !== thumb) continue;  // the folder changed meanwhile
      if (res.status === 503) {
        // The engine is decoding a scan. Asked again when the save ends, or a little later.
        thumb.busy += 1;
        if (batch) continue;
        if (thumb.busy < THUMB_TRIES) setTimeout(() => refreshThumb(name), THUMB_RETRY_MS);
        else {
          // Given up for now, and asked again when the row next comes into view.
          thumb.busy = 0;
          thumb.stale = true;
        }
        continue;
      }
      thumb.busy = 0;
      const url = res.ok ? URL.createObjectURL(await res.blob()) : null;
      if (thumb.url) URL.revokeObjectURL(thumb.url);
      thumb.url = url;
      showThumb(name, rowPicture(name));
    }
  } finally {
    thumbFetching = false;
  }
}

// A frame looks different now: it was opened, changed or saved. Its row keeps the picture it
// has until the new one arrives.
function refreshThumb(name) {
  thumbOf(name).stale = true;
  if (rowInView(name)) wantThumb(name);
}
function refreshThumbs() {
  for (const f of frames) refreshThumb(f.name);
}

function checkFrame(name, on, range) {
  const names = frames.map((f) => f.name);
  const from = range && lastChecked ? names.indexOf(lastChecked) : -1;
  const at = names.indexOf(name);
  const span = from < 0 ? [name] : names.slice(Math.min(from, at), Math.max(from, at) + 1);
  for (const n of span) on ? selected.add(n) : selected.delete(n);
  lastChecked = name;
  showSelection();
}

// The checkboxes and what depends on them follow the selection.
function showSelection() {
  for (const box of document.querySelectorAll("#files input")) box.checked = selected.has(box.dataset.name);
  updateSaveButton();
}
// The selected frames, in the list's order.
const selectedNames = () => frames.map((f) => f.name).filter((name) => selected.has(name));

$("select-all-box").addEventListener("change", (e) => {
  selected.clear();
  if (e.target.checked) for (const f of frames) selected.add(f.name);
  showSelection();
});

// The open frame's place in the roll, or how many are selected.
let shownName = null;
// Where a shell hands DNGs to other apps, any saved frame can go at any time: the selected ones,
// or the open one. The button after a save only covers what that save wrote.
function exportable() {
  const wanted = selected.size ? frames.filter((f) => selected.has(f.name)) : frames.filter((f) => f.name === shownName);
  return wanted.filter((f) => f.saved).map((f) => f.name);
}
function updateExportButton() {
  $("export-dngs").hidden = !shellCan.export;
  $("export-dngs").disabled = !exportable().length;
}
$("export-dngs").addEventListener("click", (e) => {
  const files = exportable();
  if (files.length) toShell("export", { files, from: placeOf(e.currentTarget) });
});

function showCount() {
  updateExportButton();
  const at = frames.findIndex((f) => f.name === shownName), n = frames.length;
  $("frame-count").textContent = !n ? "" : selected.size ? `${selected.size} of ${n} selected` : at >= 0 ? `${at + 1} of ${n}` : plural(n, "frame");
}

// A batch's progress: the frame it's on, counting from 1, and the percent it has finished.
const frameInWork = ({ done = 0, failed = 0, total = 1 }) => Math.min(done + failed + 1, total);
const shareDone = ({ done = 0, failed = 0, total = 1 }) => 100 * (done + failed) / total;

// Leave room for the four toolbar icons even with a count of several hundred.
const compactSave = matchMedia("(max-width: 425px)");
const shortSave = matchMedia("(max-width: 359px)");
for (const size of [compactSave, shortSave]) size.addEventListener("change", updateSaveButton);

// A status poll can still show queued frames while the request to stop is in flight.
let stopRequest = null;
const canStopSave = () => batch?.task === "save" && batch.running && batch.total > 1 &&
  batch.queued > 0 && !batch.canceled && !stopRequest;

// The button fills as frames finish. Only frames still in the queue can be stopped.
function updateSaveButton() {
  updateUndo();
  const button = $("export"), label = $("export-label");
  toShell("busy", { busy: !!batch });
  showCount();
  const saving = batch?.task === "save";
  $("reset-roll").disabled = copying || !!batch || !!opening;
  $("copy-adjust").disabled = copying || !!batch || !current || !copyTargets().length;
  withdrawStaleCopy();
  button.classList.toggle("saving", saving);
  if (saving) {
    const { total } = batch;
    const stopping = stopRequest || batch.canceled;
    button.removeAttribute("title");
    // Keep keyboard focus while the button reports progress. Its handler
    // uses the same guard for mouse, touch and keyboard activation.
    const canStop = canStopSave();
    button.disabled = false;
    button.setAttribute("aria-disabled", String(!canStop));
    label.textContent = stopping ? "Stopping…" : total === 1 ? "Saving…"
      : !canStop ? "Finishing…" : `Stop ${frameInWork(batch)}/${total}`;
    button.style.setProperty("--done", `${shareDone(batch)}%`);
    // The button isn't announced as it changes, so progress is told separately.
    const told = stopping ? "Stopping…" : `Saving ${frameInWork(batch)} of ${total}`;
    if ($("save-progress").textContent !== told) $("save-progress").textContent = told;
    return;
  }
  button.removeAttribute("aria-disabled");
  button.title = shortcut("S");
  $("save-progress").textContent = "";
  label.textContent = selected.size ? `Save ${plural(selected.size, "DNG")}` : "Save DNG";
  if (compactSave.matches && selected.size) label.textContent = `Save ${selected.size}`;
  if (shortSave.matches && !selected.size) label.textContent = "Save";
  button.disabled = !!batch || (!selected.size && !current);
  const box = $("select-all-box");
  box.checked = frames.length > 0 && selected.size === frames.length;
  box.indeterminate = selected.size > 0 && selected.size < frames.length;
}

function markCurrent(name) {
  for (const b of document.querySelectorAll("#files button")) {
    b.setAttribute("aria-current", String(b.dataset.name === name));
    if (b.dataset.name === name) b.scrollIntoView({ block: "nearest" });
  }
  shownName = frames.some((f) => f.name === name) ? name : null;
  $("file-name").textContent = shownName ?? "Frames";
  $("file-name").title = shownName ?? "";
  showCount();
}

// ---------- Layout ----------
// The frames list opens and closes in every layout: a column beside the image in landscape, and
// in place of the tools under it in portrait, so the frame being chosen shows above the list.
// On a phone, the bar at the bottom picks which tools show, and closes the list. The column stays
// as it was left; turning the device to portrait with a frame open shows the tools instead.
let framesColumn = true;
const framesShown = () => document.body.dataset.frames === "open";
// On a touch screen the panel under the image, whichever it shows, can be put away, to leave its
// room to the image. Beside the image the side panel always shows, whatever this says.
const panelShown = () => document.body.dataset.panel === "shown";
const PANEL_IDS = ["roll", "dock", "crop-tools"];
function activePanel() {
  if (framesShown()) return $("roll");
  return phoneLayout.matches && document.body.dataset.mode === "crop" ? $("crop-tools") : $("dock");
}
function showFrames(on) {
  document.body.dataset.frames = on ? "open" : "closed";
  if (!panelUnderImage.matches) framesColumn = on;
  markPanels();
}
function showPanel(on) {
  // A value being typed in a panel that goes away is done: its keyboard would stay otherwise.
  if (!on && activePanel().contains(document.activeElement)) document.activeElement.blur();
  document.body.dataset.panel = on ? "shown" : "away";
  markPanels();
}
// What the frames button, the panel's handle and a phone's bar of tools say is shown. Under the
// image the list is in the panel, so it's shown only while the panel is, and the handle is the
// list's while the list is what the panel shows.
function markPanels() {
  const under = panelUnderImage.matches;
  expand($("frames-toggle"), framesShown() && (panelShown() || !under));
  expand($("panel-handle"), panelShown());
  $("panel-handle").setAttribute("aria-controls", activePanel().id);
  $("panel-handle").setAttribute("aria-label", under && framesShown() ? "Frames panel" : "Tools panel");
  pressModes();
}
// On a phone the list takes the tools' place, so no group of tools reads as shown, and none
// while the panel is put away.
function pressModes() {
  const toolsShown = panelShown() && !framesShown();
  for (const button of document.querySelectorAll("#modes button")) {
    press(button, toolsShown && button.dataset.mode === document.body.dataset.mode);
  }
}
// The page starts on the list, which the handle says from the start.
markPanels();

// A drag on the panel's handle sets how tall the panel is: from two rows up to all it has to
// show, as far as the image's area keeps its least height, and the image takes the rest. The
// height stays for whatever the panel shows next; a panel that has less to show is as short as
// before. The panel's top edge follows the finger all the way: lower than its least height the
// panel rides down past the page's foot, and let go there it slides away. From away, it comes up
// under the finger the same way. A tap puts it away or brings it back at the height it has by
// itself.
const PANEL_ANY = 1e5;  // px: taller than any panel, to measure all one has to show
const stageRow = () => gridRows()[1];
const panelHeight = () => activePanel().getBoundingClientRect().height;
let panelLimit = null;  // the height a drag set, in px, which the stylesheet reads as --panel-user
function limitPanel(height) {
  panelLimit = height;
  if (height == null) document.body.style.removeProperty("--panel-user");
  else document.body.style.setProperty("--panel-user", `${height}px`);
}
// What the panel has by itself, and all it can have: measured shown, with no height set and then
// with any, and put back before anything is drawn.
function measurePanel() {
  const body = document.body, state = body.dataset.panel, limit = panelLimit;
  body.dataset.panel = "shown";
  limitPanel(null);
  const natural = panelHeight(), room = stageRow() + natural - cssPx("--stage-least");
  limitPanel(PANEL_ANY);
  const full = Math.max(natural, Math.min(panelHeight(), room));
  limitPanel(limit);
  body.dataset.panel = state;
  return { natural, full };
}
// While its edge is lower than the panel is tall, the panel keeps its height, so all of it rides
// down under the page's foot: left to fit its row, a list would fold up between its head and foot.
function holdPanel(on) {
  for (const id of PANEL_IDS) $(id).style.minHeight = "";
  if (on) activePanel().style.minHeight = `${panelHeight()}px`;
}
// The panel's edge where the layout puts it, or `stage` px under the bar, over the held panel.
function placePanelEdge(stage) {
  document.body.style.gridTemplateRows = "";
  holdPanel(stage != null);
  if (stage != null) document.body.style.gridTemplateRows = pageRows(gridRows(), stage);
}
// Shows `height` of the panel: all of it laid out, down to its least height, and the rest of the
// way by moving the edge it shares with the image down over it.
function showPanelHeight(height, { least, full, grows, limit }) {
  placePanelEdge(null);
  const laidOut = Math.max(height, least);
  // Short of all it has, the panel is as tall as the drag. At all of it, a panel that can grow
  // is held there, and one that can't keeps a taller height set before.
  if (laidOut < full - 1) limitPanel(laidOut);
  else limitPanel(grows ? full : limit >= full ? limit : null);
  const actual = panelHeight();
  if (height < actual - 0.5) placePanelEdge(stageRow() + actual - height);
}
// Slides the panel away from where its edge is, and only then puts it away, so what it shows
// rides down with the edge. `limit` is the height it comes back to from a drag. Cut short, by a
// tool chosen or the handle taken hold of again, the panel stays.
function slidePanelAway(limit = panelLimit) {
  const body = document.body, from = body.style.gridTemplateRows || pageRows(gridRows(), stageRow());
  placePanelEdge(null);
  holdPanel(true);
  const to = pageRows(gridRows(), stageRow() + panelHeight());
  const after = (finished) => {
    placePanelEdge(null);
    limitPanel(limit);
    if (finished) showPanel(false);
  };
  // Dragged all the way down, it's there already.
  if (from === to) after(true);
  else move(body, "size", { gridTemplateRows: [from, to] }, motion("--slide"), { flags: ["moving"], tag: "away", after });
}
let panelDrag = null;  // { grip, pointer, y, from: the panel's height then, least, full, grows, limit: the one set then, height, moved }
let panelDragged = -Infinity;  // when a drag last ended, since a click can follow it
// What a drag takes hold of the panel by: its handle, and the bars that head what it shows, which
// stay at its top while the rest scrolls under them. The handle holds the finger from the start.
// A bar takes it only once it moves, so a tap on a bar's button or checkbox stays theirs: taken
// at once, the click would go to the bar. The bars move the panel only where the handle does, on
// a touch screen with the panel under the image; the stylesheet keeps a browser from scrolling
// the panel with a finger on them there.
const PANEL_BARS = ["roll-folder", "roll-head", "setup-head", "develop-head"];
const coarsePointer = matchMedia("(any-pointer: coarse)");
const panelGrips = () => panelUnderImage.matches && coarsePointer.matches;
function gripPanel(grip) {
  const handle = grip === $("panel-handle");
  grip.addEventListener("pointerdown", (e) => {
    if (e.button !== 0 || panelDrag || !panelGrips()) return;
    // A slide under way ends where it's going, but a panel caught on its way out is held where
    // it is, and goes on from there.
    const caught = motionTag(document.body, "size") === "away" ? stageRow() : null;
    endMotion(document.body, "size", caught == null);
    const from = !panelShown() ? 0 : caught == null ? panelHeight() : Math.max(0, panelHeight() - (caught - stageRow()));
    const { natural, full } = measurePanel();
    if (caught != null) placePanelEdge(caught);
    // Two rows, less than which isn't worth keeping, or all of a panel that has less.
    const least = Math.min(2 * cssPx("--hit"), natural);
    panelDrag = { grip, pointer: e.pointerId, y: e.clientY, from, least, full, grows: full > natural + 1, limit: panelLimit, height: from, moved: false };
    if (handle) grip.setPointerCapture(e.pointerId);
  });
  grip.addEventListener("pointermove", (e) => {
    if (panelDrag?.grip !== grip || panelDrag.pointer !== e.pointerId) return;
    if (!panelDrag.moved && Math.abs(e.clientY - panelDrag.y) < TAP_SLIP) return;
    if (!panelDrag.moved && !handle) grip.setPointerCapture(e.pointerId);
    panelDrag.moved = true;
    document.body.dataset.panelDrag = "";
    panelDrag.height = clamp(panelDrag.from + panelDrag.y - e.clientY, 0, panelDrag.full);
    if (!panelShown()) showPanel(true);
    showPanelHeight(panelDrag.height, panelDrag);
  });
  for (const end of ["pointerup", "pointercancel", "lostpointercapture"]) {
    grip.addEventListener(end, (e) => {
      if (panelDrag?.grip !== grip || panelDrag.pointer !== e.pointerId) return;
      // A bar taking the finger takes it from what it was on, which loses it: that's no end.
      if (e.type === "lostpointercapture" && e.target !== grip) return;
      const drag = panelDrag;
      panelDrag = null;
      delete document.body.dataset.panelDrag;
      if (!drag.moved) return;
      panelDragged = e.timeStamp;
      // Let go lower than the panel can be, it goes away, back to the height it had.
      if (drag.height < drag.least) slidePanelAway(drag.limit);
      else placePanelEdge(null);
    });
  }
  // A drag's end is no tap, whenever the click for it comes, and wherever: the finger comes up
  // over whatever the panel brought under it.
  grip.addEventListener("touchend", (e) => { if (afterPanelDrag(e) && e.cancelable) e.preventDefault(); });
}
const afterPanelDrag = (e) => e.timeStamp - panelDragged < TAP_MS;
for (const id of ["panel-handle", ...PANEL_BARS]) gripPanel($(id));
// A finger down again is another matter.
document.addEventListener("pointerdown", () => { panelDragged = -Infinity; }, true);
document.addEventListener("click", (e) => {
  if (!afterPanelDrag(e)) return;
  e.preventDefault();
  e.stopPropagation();
}, true);
$("panel-handle").addEventListener("click", () => {
  endMotion(document.body, "size", true);
  if (panelShown()) return slidePanelAway();
  slidePanels(() => {
    limitPanel(null);
    showPanel(true);
  });
});
// Under the image, the frame's name brings the list back from a panel that's put away.
$("frames-toggle").addEventListener("click", () => {
  // A panel on its way out is away.
  endMotion(document.body, "size", true);
  const bringBack = panelUnderImage.matches && !panelShown();
  slidePanels(() => {
    showFrames(bringBack || !framesShown());
    if (bringBack) showPanel(true);
  });
});
// A motion measured for one layout finishes at once when the layout changes, so what was going
// goes, and the histogram's rows follow.
for (const layout of [phoneLayout, panelUnderImage]) {
  layout.addEventListener("change", () => {
    for (const el of [document.body, $("bar"), $("hist"), $("note")]) endMotion(el, "", true);
    showHistRows(histRows.clip, histRows.stored, { now: true });
  });
}
phoneLayout.addEventListener("change", markPanels);
panelUnderImage.addEventListener("change", () => {
  showFrames(panelUnderImage.matches ? !shownName : framesColumn);
  // With no frame open, the list under the image is all there is to work with.
  if (panelUnderImage.matches && !shownName) showPanel(true);
});
$("crop-open").addEventListener("click", () => slidePanels(() => {
  expand($("crop-open"), $("crop-open").getAttribute("aria-expanded") !== "true");
}, $("bar")));
// Brings one group of tools into a phone's panel, whatever the panel showed.
function showMode(mode) {
  slidePanels(() => {
    document.body.dataset.mode = mode;
    showFrames(false);
    showPanel(true);
    // Each panel from its top: scrolled as the last one was, its heading would be out of view.
    activePanel().scrollTop = 0;
  });
}
for (const button of document.querySelectorAll("#modes button")) {
  button.addEventListener("click", () => showMode(button.dataset.mode));
}

// In portrait the histogram floats over the image, and tapping it folds it to an icon. In
// landscape it has its own place and this button isn't shown.
$("hist-fold").addEventListener("click", () => foldHist(!$("hist").hasAttribute("data-folded")));
// Opening, the box grows from the icon's corner in one motion that reveals a part at a time: left
// and down to the histogram, then down to the clipping numbers, then to the range warning when
// there is one. Folding runs the same way back. The parts keep their open size and the box's
// edges clip them. The icon fades in once the box has folded.
// A short step still gets this much of the motion, so it reads as a step of its own.
const MIN_STEP_PX = 40;
function foldHist(folded) {
  const hist = $("hist"), body = $("hist-body"), icon = $("hist-fold").querySelector("svg");
  const box = (r) => ({ width: r.width, height: r.height });
  const from = box(hist.getBoundingClientRect());
  showHistRows(histRows.clip, histRows.stored, { now: true });
  // The stops are measured open: before folding, or once opened.
  if (!folded) hist.toggleAttribute("data-folded", false);
  const { bodyWidth, stops } = histStops();
  if (folded) hist.toggleAttribute("data-folded", true);
  const end = box(hist.getBoundingClientRect());
  expand($("hist-fold"), !folded);
  // From where the box is now, through the stops still ahead of it.
  const path = folded
    ? [from, ...[...stops].reverse().filter((s) => s.height < from.height - 0.5), end]
    : [from, ...stops.filter((s, i) => s.height > from.height + 0.5 || (i === 0 && s.width > from.width + 0.5))];
  // Time goes to each step in proportion to how far it moves the edges.
  const steps = path.slice(1).map((s, i) => Math.max(MIN_STEP_PX, Math.hypot(s.width - path[i].width, s.height - path[i].height)));
  const total = steps.reduce((a, b) => a + b, 0);
  let traveled = 0;
  const keyframes = path.map((s, i) => {
    if (i > 0) traveled += steps[i - 1];
    return { width: `${s.width}px`, height: `${s.height}px`, offset: total ? traveled / total : i / (path.length - 1) };
  });
  body.style.width = `${bodyWidth}px`;
  move(hist, "size", keyframes, motion("--slide-long"), {
    flags: ["moving", "folding"],
    tag: "fold",
    after: (finished) => {
      body.style.width = "";
      if (finished && folded) fadeIn(icon, 0);
    },
  });
}
// The open box's size at each part's foot, measured on the open layout.
function histStops() {
  const body = $("hist-body"), pad = cssPx("--hist-pad");
  const bodyWidth = body.offsetWidth, width = bodyWidth + 2 * pad;
  const top = body.getBoundingClientRect().top;
  const parts = [$("histogram"), $("clip"), $("stored")].filter((el) => !el.hidden);
  const stops = parts.map((el) => ({ width, height: el.getBoundingClientRect().bottom - top + 2 * pad }));
  return { bodyWidth, stops: stops.filter((s, i) => i === 0 || s.height > stops[i - 1].height + 0.5) };
}
// The floating histogram shows its clipping numbers and range warning only when there's something
// to report, so they come and go as sliders move. Coming, the box extends first and then the words
// fade in; going, the words fade out first and then the box shrinks, held at its height meanwhile.
// The side panel's histogram always shows its numbers, and its warning fades in over the
// histogram, in the stylesheet. `now` sets the rows at once, ending what's underway.
const histRows = { clip: false, stored: false };
// The floating histogram steps aside while a tool works on the image, or while no image shows.
const STEPPED_ASIDE = 'body:not([data-tool=""]) #hist, body:has(#view[hidden]) #hist';
function showHistRows(clip, stored, { now = false } = {}) {
  Object.assign(histRows, { clip, stored });
  const hist = $("hist"), floating = panelUnderImage.matches;
  const rows = [[$("clip"), clip || !floating], [$("stored"), stored]];
  const shown = floating && !hist.hasAttribute("data-folded") && hist.getClientRects().length > 0 && !hist.matches(STEPPED_ASIDE);
  if (now || !shown || motionTag(hist, "size") === "fold") {
    hist.style.height = "";
    for (const [el, on] of rows) {
      endMotion(el, "fade");
      el.style.opacity = "";
      el.hidden = !on;
    }
    return;
  }
  // Words that are wanted again come back from where their fade-out reached.
  for (const [el, on] of rows) if (on && motionTag(el, "fade") === "out") fadeIn(el);
  const going = rows.filter(([el, on]) => !on && !el.hidden).map(([el]) => el);
  // Words still waiting unseen go at once; only shown ones fade.
  const dropped = going.filter((el) => el.style.opacity === "0");
  for (const el of dropped) { el.hidden = true; el.style.opacity = ""; }
  const fading = going.filter((el) => !el.hidden);
  if (fading.length) {
    // The box stops where it is and holds there while the words go.
    const height = hist.getBoundingClientRect().height;
    endMotion(hist, "size");
    hist.style.height = `${height}px`;
    for (const el of fading) fadeOut(el, () => showHistRows(histRows.clip, histRows.stored));
    return;
  }
  // Words wait unseen until the box has room for them, including any whose wait was cut short.
  const coming = rows.filter(([el, on]) => on && el.hidden).map(([el]) => el);
  const waiting = rows.filter(([el, on]) => on && !el.hidden && el.style.opacity === "0").map(([el]) => el);
  // Nothing new: a running grow or shrink carries on, and a box at rest stays.
  const resizing = motionTag(hist, "size") === "rows";
  if (!dropped.length && !coming.length && (resizing || (!waiting.length && !hist.style.height))) return;
  const from = hist.getBoundingClientRect().height;
  endMotion(hist, "size");
  hist.style.height = "";
  for (const el of coming) { el.style.opacity = "0"; el.hidden = false; }
  const appear = [...waiting, ...coming];
  const to = hist.getBoundingClientRect().height;
  if (Math.abs(from - to) < 0.5) { appear.forEach(fadeIn); return; }
  move(hist, "size", { height: [`${from}px`, `${to}px`] }, motion("--slide"), {
    flags: ["moving"],
    tag: "rows",
    after: (finished) => { if (finished) appear.forEach(fadeIn); },
  });
}

// ---------- Undo ----------
// Only a frame's edits travel in time. Keep its file, pending writes, selection and view live.
// A folder can hold hundreds of frames. Bound both the depth and the number of visited frames.
const histories = new Map();
const HISTORY_STEPS = 50, HISTORY_FRAMES = 64;
let sliderEdit = null, sliderEnd = null;
let savingFiles = null;

function snapshot() {
  const { settings, baseFound, filmDetected } = current;
  return structuredClone({ settings, baseFound, filmDetected });
}

// The engine reads coordinates and angles as f32 and may return object fields in a
// different order. Neither change should discard a frame's history.
function settingsKey(settings) {
  return JSON.stringify(settings, (_, v) => {
    if (typeof v === "number") return Math.fround(v);
    if (!v || typeof v !== "object" || Array.isArray(v)) return v;
    return Object.fromEntries(Object.keys(v).sort().map((key) => [key, v[key]]));
  });
}
function attachHistory() {
  const { file, settings } = current;
  const cached = histories.get(file);
  histories.delete(file);
  current.history = cached?.key === settingsKey(settings) ? cached : { past: [] };
  histories.set(file, current.history);
  if (histories.size > HISTORY_FRAMES) histories.delete(histories.keys().next().value);
}

function pushEdit(history, name, before) {
  history.past.push({ name, before });
  if (history.past.length > HISTORY_STEPS) history.past.shift();
}

// Edits made while a measurement is on its way have their own short history. When
// the result arrives, give those entries the same measured setup as the live frame.
function recordEdit(name, before) {
  if (settingsKey(before.settings) !== settingsKey(current.settings)) {
    pushEdit(pendingSetup ?? current.history, name, before);
  }
  updateUndo();
}
function edit(name, change) {
  if (!current) return;
  finishSlider();
  const before = snapshot();
  change();
  recordEdit(name, before);
  changed();
}

function finishSlider() {
  clearTimeout(sliderEnd);
  if (!sliderEdit) return;
  const { name, before } = sliderEdit;
  sliderEdit = null;
  recordEdit(name, before);
}

function undoLabel() {
  if (!current || opening || changingRoll(batch) ||
      (batch?.task === "save" && (!savingFiles || savingFiles.has(current.file)))) return null;
  if (toolDraws()) return "Cancel " + DRAW_TOOLS[tool].name.toLowerCase();
  const history = pendingSetup ?? current.history;
  const action = sliderEdit?.name ?? history.past.at(-1)?.name ?? pendingSetup?.name;
  return action ? "Undo " + action : null;
}
function updateUndo() {
  const label = undoLabel();
  const button = $("undo");
  button.disabled = !label;
  button.title = (label ?? "Undo") + ` (${shortcut("Z")})`;
  button.setAttribute("aria-label", label ?? "Undo");
}
function undo() {
  finishSlider();
  if (!undoLabel()) return;
  withdrawCopy();
  if (toolDraws()) { setTool(null); return; }
  const history = pendingSetup ?? current.history;
  if (!history.past.length) { cancelSetup(); return; }
  const { before } = history.past.pop();
  const wasGuess = baseIsGuessed();
  const live = current.settings;
  Object.assign(current, before);
  // A later adjustment can be undone while a film or angle change is pending.
  if (pendingSetup) {
    current.settings.hints = live.hints;
    current.settings.roll = live.roll;
    adj().straighten = live.adjust.straighten;
  }
  changed();
  if (wasGuess !== baseIsGuessed()) reportFrameBase();
  else if (noteSource === measure && !pendingSetup) status();
  else if (noteAction === showAreas && live.adjust.straighten !== adj().straighten) status();
}
$("undo").addEventListener("click", undo);

// ---------- Remembering settings ----------
// Each page numbers its writes so a final keepalive can overtake an earlier request.
const writer = Array.from(crypto.getRandomValues(new Uint32Array(2)));
let writeNumber = 0;
function writeSettings(frame, closing = false) {
  const job = {
    file: frame.file, settings: frame.settings, adjust_only: changingRoll(batch),
    writer, sequence: ++writeNumber,
  };
  // The page can't wait for measurement on its way out. Let the engine finish it.
  if (closing && pendingSetup) job.measure_as = filmNow();
  return ask("/api/settings", job, closing);
}

function saveOnExit() {
  if (!current || (!current.writing && !pendingSetup && JSON.stringify(current.settings) === current.remembered)) return;
  // A page restored from the back-forward cache must check its settings again.
  current.remembered = null;
  writeSettings(current, true).catch(() => {});
}

// Compare with disk only after any earlier write has finished. Returning a slider to its
// starting value while a POST is in flight can itself require a second POST.
async function rememberSettings(leaving = false) {
  if (leaving) finishSlider();
  clearTimeout(rememberTimer);
  const frame = current;
  while (frame && frame === current) {
    if (frame.writing) {
      await frame.writing;
      continue;
    }
    if (changingRoll(batch) && !leaving) return;
    if (pendingSetup) {
      if (!leaving) return; // settling the measurement schedules another autosave
      await measureSettled();
      continue;
    }
    const json = JSON.stringify(frame.settings);
    if (json === frame.remembered) return;
    try {
      frame.writing = writeSettings(frame);
      const sent = writeNumber;
      const state = await frame.writing;
      if (sent !== writeNumber) return;
      frame.remembered = json;
      if (json === JSON.stringify(frame.settings)) resolveNote(settingsFailed);
      const f = frames.find((x) => x.name === frame.file);
      if (f) { Object.assign(f, state); showFrameStates(); }
      refreshThumb(frame.file);
    } catch (e) {
      // A lost response doesn't say whether the write reached disk. Retry even a reset.
      frame.remembered = null;
      throw e;
    } finally {
      frame.writing = null;
    }
    if (!leaving) return;
  }
}

// Retry uses the live settings. A failed autosave during a blocked frame
// switch keeps that destination until the user dismisses it or chooses another.
function settingsFailed(error, next = null) {
  const frame = current, request = openRequest;
  const previous = pendingNotes.get(settingsFailed)?.options.source;
  if (!next && previous?.saving === frame) next = previous.next;
  const reason = error.reason || (error.status === 404 ? "Frame unavailable" : "");
  const head = "Could not save settings" + (reason ? `. ${reason}` : "");
  retryNotice(head, error.message !== reason && error.message, { saving: frame, next }, () => {
    if (frame !== current || request !== openRequest) return;
    if (next) open(next);
    else autosave();
  });
}

async function autosave() {
  const frame = current, request = openRequest;
  try {
    await rememberSettings();
  } catch (e) {
    if (frame === current && request === openRequest) settingsFailed(e);
  }
}

function rememberSoon() {
  clearTimeout(rememberTimer);
  rememberTimer = setTimeout(autosave, 300);
}

// Shared by the native shells, frame switches and jobs. Measurement failure
// already rolled the edit back and explained why. Only a write can be retried.
async function flushSettings(next = null) {
  const request = openRequest;
  try {
    await rememberSettings(true);
    return true;
  } catch (e) {
    if (e === measurementFailed) return false;
    // Keep Retry in the editor even if a native prompt is canceled.
    if (request === openRequest) settingsFailed(e, next);
    throw e;
  }
}
// Native callers need the rejection to distinguish a failed write from a
// canceled measurement. Page actions stop on either, with the cause visible.
const settingsReady = (next) => flushSettings(next).catch(() => false);

let openRequest = 0;
async function open(name) {
  const request = ++openRequest;
  withdrawCopy();
  applyOpenCrop();
  if (!await settingsReady(name) || request !== openRequest) return;
  // A new drag may have started while waiting for the previous write.
  finishSlider();
  if (current) current.history.key = settingsKey(current.settings);
  clearTimeout(refreshTimer);
  clearTimeout(areaTimer);
  clearTimeout(straightenTimer);
  straightenUnmeasured = centerSizeUnmeasured = false;
  negativeKept = false;
  opening = name;
  current = null;  // no edits while nothing is open
  // Retire the previous frame's messages even if the next scan can't open.
  resolveNote(open);
  resolveNote(refresh);
  resolveNote(settingsFailed);
  syncBaseWarning();
  if ([developNotices, measure].includes(noteSource)) status();
  markCurrent(name);
  setTool(null);
  $("message").textContent = "Opening the raw file…";
  $("message").hidden = false;
  $("view").hidden = true;
  showDetail();
  setBusy(true);
  try {
    const data = await ask(`/api/load?file=${encodeURIComponent(name)}`);
    if (request !== openRequest) return;  // another frame was chosen meanwhile
    current = { file: name, settings: data.settings, auto: data.auto, defaultAreaPercent: data.defaultAreaPercent, baseFound: data.baseFound, filmDetected: data.filmDetected };
    current.settings.hints ??= {};
    current.remembered = JSON.stringify(current.settings);
    attachHistory();
    syncControls();
    if (data.invalidSettings) status(data.warning, { stay: true, source: open, retain: true });
    else if (data.warning && !developNotices.has(name)) current.developNotice = data.warning;
    reportFrameBase();
    await refresh();
    if (request !== openRequest) return;
    // Open, it has a positive to show in the list. Asked for after the image itself, which
    // the engine then answers first.
    refreshThumb(name);
  } catch (e) {
    if (request !== openRequest) return;
    if (e.reason || e.status >= 500) {
      // The folder can disappear between listing and opening an uncached frame.
      $("message").textContent = e.reason ? `Could not open ${name}` : name;
      retryNotice(e.reason || "Could not open frame", e.message, open, () => {
        if (request === openRequest) open(name);
      });
    } else $("message").textContent = `Could not open ${name}: ${e.message}`;
  } finally {
    if (request === openRequest) {
      opening = null;
      setBusy(false);
    }
  }
}

function setBusy(busy) {
  $("reset").disabled = busy || !current;
  const empty = !current && !opening;
  for (const part of ["view-tools", "crop-tools", "develop", "setup"]) $(part).inert = empty;
  updateSaveButton();
  if (busy && !batch) $("export").disabled = true;
}

// ---------- Controls ----------
function fmt(id, v) {
  if (id === "straighten") return `${v > 0 ? "+" : ""}${v.toFixed(1)}°`;
  if (id === "area-percent") return `${Math.round(v)}%`;
  return `${v > 0 ? "+" : ""}${Math.round(v)}`;
}

function showValue(id, v) {
  const range = $(id), box = $(`${id}-val`);
  range.value = v;
  paintSlider(range);
  if (document.activeElement !== box) box.value = fmt(id, Number(v));
}

// The filled part of a track runs from the center, or from the low end for a size.
function paintSlider(range) {
  const min = Number(range.min), max = Number(range.max);
  const at = (Number(range.value) - min) / (max - min);
  const origin = range.classList.contains("from-min") ? 0 : 0.5;
  range.style.setProperty("--from", Math.min(at, origin));
  range.style.setProperty("--to", Math.max(at, origin));
}

const baseWarning = $("base-warning");
function showBaseWarning() {
  current.pendingBaseWarning = false;
  status($("base-warning-text").textContent, { stay: true, source: baseWarning });
}
baseWarning.addEventListener("click", showBaseWarning);

function baseIsGuessed({ baseFound, settings } = current) {
  return !baseFound && !settings.hints.base && !settings.hints.base_rgb;
}
// Keep the warning with its frame until the message ahead of it clears.
function reportFrameBase() {
  current.pendingBaseWarning = tool !== "base" && baseIsGuessed();
  if (noteProtected || noteSource === batchSummary || noteSource === rollSummary || offer) return;
  if (current.pendingBaseWarning && !current.developNotice) showBaseWarning();
  else status();
}

function syncBaseWarning() {
  baseWarning.hidden = !current || tool === "base" || !baseIsGuessed();
  if (baseWarning.hidden) {
    if (current) current.pendingBaseWarning = false;
    $("base-auto").removeAttribute("aria-describedby");
    if (noteSource === baseWarning) status();
  } else $("base-auto").setAttribute("aria-describedby", "base-warning-text");
}

// Opening a tool or comparing previews isn't an edit.
function clearDevelopNoticeOnEdit() {
  if (!current.developNotice && noteSource !== developNotices) return;
  if (!current.pendingFilm && JSON.stringify(current.settings) === current.remembered) return;
  current.developNotice = null;
  if (noteSource === developNotices) status();
}

let syncedFrame = null;  // the frame the controls last showed
function syncControls() {
  clearDevelopNoticeOnEdit();
  const film = filmNow();
  // The panel under the image is as tall as what it shows, so its edge slides when the film type
  // changes that, to where everything else that changes with it leaves the panel.
  if (document.body.dataset.film !== film) slidePanels(() => showControls(film));
  else showControls(film);
}
function showControls(film) {
  const a = adj();
  withdrawStaleCopy();
  const what = developScope(film);
  $("copy-adjust").title = `Copy ${what} to the selected frames. Setup, crop and orientation stay unchanged.`;
  $("reset").title = `Reset ${what}`;
  // Black and white has only Tone to develop. On a phone, its Color panel gives way to Tone.
  document.body.dataset.film = film;
  if (film === "bw" && document.body.dataset.mode === "color") {
    document.body.dataset.mode = "tone";
    pressModes();
  }
  pressOne("film", FILMS, film);
  const chosen = !!hints().film;
  const reads = current.filmDetected === "bw" ? "black and white" : "color";
  // A label's dot says its choice departs from what's detected, in the color its area is drawn in.
  $("l-film").classList.toggle("changed", chosen);
  $("l-base").classList.toggle("changed", !!(hints().base || hints().base_rgb));
  $("l-area").classList.toggle("changed", !!hints().analysis || hints().area_percent != null);
  $("crop-label").classList.toggle("changed", !!a.crop);
  $("film-seg").title = chosen
    ? `Chosen for this frame. The scan reads as ${reads}; choose that to go back to detecting.`
    : "Detected from the scan. Choose the other type to convert this frame as that instead.";
  for (const id of [...SLIDERS, "straighten"]) showValue(id, a[id]);
  pressOne("look", LOOKS, a.look);
  const percent = hints().area_percent ?? current.defaultAreaPercent;
  showValue("area-percent", percent);
  press($("flip"), a.flip_h);
  // One choice per group: the tool being used, otherwise what the frame uses now.
  const cropMode = tool === "crop" || isCustomCrop(a.crop) ? "draw" : a.crop ? "frame" : "full";
  pressOne("crop", ["full", "frame", "draw"], cropMode);
  const customArea = tool === "area" || !!hints().analysis;
  pressOne("area", ["auto", "draw"], customArea ? "draw" : "auto");
  // Another frame shows its own at once; a choice made on this one slides the row in or out.
  slideRow($("area-percent-row"), !customArea, syncedFrame !== current.file);
  syncedFrame = current.file;
  showLegend();
  const customBase = tool === "base" || !!hints().base;
  $("base-matched").hidden = !current.settings.roll;
  pressOne("base", ["auto", "draw", "matched"], customBase ? "draw" : hints().base_rgb ? "matched" : "auto");
  syncBaseWarning();
  press($("show-areas"), tool === "show");
  press($("negative"), negativeNow());
}

const sameRect = (a, b) => b && ["x0", "y0", "x1", "y1"].every((k) => Math.abs(a[k] - b[k]) < 1e-4);

function changed(delay = 0) {
  if (!current) return;
  syncControls();
  updateUndo();
  rememberSoon();
  clearTimeout(refreshTimer);
  refreshTimer = setTimeout(refresh, delay);
}

for (const id of SLIDERS) {
  const range = $(id);
  const name = range.labels[0].textContent;
  const held = holdable(range, finishSlider);
  range.title = "Double-click to reset";
  range.addEventListener("input", () => {
    if (!current) return;
    if (sliderEdit?.name !== name) finishSlider();
    sliderEdit ??= { name, before: snapshot() };
    adj()[id] = Number(range.value);
    clearTimeout(sliderEnd);
    if (!held()) sliderEnd = setTimeout(finishSlider, SETTLE_PAUSE_MS);
    changed();
  });
  range.addEventListener("blur", finishSlider);
  // A double-click on the track first moves the thumb to the click. Undo the
  // whole reset back to where it was before either click.
  let firstClick = null;
  range.addEventListener("mousedown", (e) => {
    if (e.detail !== 1 || !current) return;
    finishSlider();
    const history = pendingSetup ?? current.history;
    firstClick = { history, previous: history.past.at(-1), value: adj()[id] };
  });
  onDouble(range, (e) => {
    if (!current) return;
    finishSlider();
    const history = pendingSetup ?? current.history;
    if (e.type === "dblclick" && firstClick?.history === history) {
      const start = history.past.indexOf(firstClick.previous) + 1;
      if (history.past.slice(start).every((step) => step.name === name)) {
        history.past.length = start;
        adj()[id] = firstClick.value;
      }
    }
    firstClick = null;
    edit(name, () => { adj()[id] = 0; });
  });
}

// A new angle closes the areas, which no longer fit, but not the crop frame, since straightening and
// cropping go together. It measures again once it settles: on letting
// go of the slider, or after a short pause for arrow keys and typed values. Never while it's held.
const SETTLE_PAUSE_MS = 300;
// Whether a pointer holds a slider, with `release` run when it lets go.
function holdable(range, release) {
  let pointer = null;
  range.addEventListener("pointerdown", (e) => {
    if (e.button === 0 && pointer === null) pointer = e.pointerId;
  });
  const end = (e) => {
    if (pointer === null || (e.pointerId != null && e.pointerId !== pointer)) return;
    pointer = null;
    release();
  };
  for (const type of ["pointerup", "pointercancel", "blur"]) window.addEventListener(type, end);
  // A slider says so itself when a drag commits its value, should the pointer's end go unheard.
  range.addEventListener("change", end);
  range.addEventListener("lostpointercapture", end);
  return () => pointer !== null;
}
let straightenTimer = null, straightenUnmeasured = false;
$("straighten").title = "Double-click to reset";
$("straighten").addEventListener("input", (e) => straightenMoved(Number(e.target.value)));
onDouble($("straighten"), () => straightenMoved(0));
function straightenMoved(angle) {
  if (!current) return;
  if (rollBusy()) { syncControls(); return; }
  beginSetup("Straighten");
  adj().straighten = angle;
  if (tool && tool !== "crop") setTool(null);
  straightenUnmeasured = true;
  clearTimeout(straightenTimer);
  if (!straightenHeld()) straightenTimer = setTimeout(measureStraightened, SETTLE_PAUSE_MS);
  changed();
}
async function measureStraightened() {
  if (!straightenUnmeasured || !current) return;
  return measure();
}
// Saved settings must hold what was measured for their angle, so saving and leaving wait for it.
const measurementFailed = new Error("Could not measure the new settings");
async function measureSettled() {
  if (centerSizeUnmeasured) measureCenterSize();
  else if (straightenUnmeasured) measureStraightened();
  if ((await lastMeasure) === false) throw measurementFailed;
}
const straightenHeld = holdable($("straighten"), measureStraightened);

for (const look of LOOKS) {
  $(`look-${look}`).addEventListener("click", () => edit("Profile", () => { adj().look = look; }));
}

// While Center size changes, the entire scan shows with the area it would measure, dashed, and
// nothing is measured. It measures once the size settles, as Straighten does: on letting go of
// the slider, or after a short pause for arrow keys and typed values. Then the picture comes back.
let areaTimer = null, centerSizeUnmeasured = false;
const centerArea = () => {
  const margin = (1 - (hints().area_percent ?? current.defaultAreaPercent) / 100) / 2;
  return { x0: margin, y0: margin, x1: 1 - margin, y1: 1 - margin };
};
// `settled` is a size set in one step, as a reset is: it's measured at once, with nothing to show
// meanwhile.
function setAreaPercent(percent, settled = false) {
  if (!current) return;
  if (rollBusy()) { syncControls(); return; }
  if (!settled) applyOpenCrop();
  beginSetup("Center size");
  // The default is no choice at all, however it was reached.
  hints().area_percent = percent === current.defaultAreaPercent ? null : percent;
  centerSizeUnmeasured = true;
  syncControls();
  if (settled) { measureCenterSize(); return; }
  // Show areas already draws the area. Any other tool gives way, a crop frame applied first.
  if (tool !== "show" && tool !== "size") {
    setTool("size");
  } else if (fullShown) drawOverlay();
  clearTimeout(areaTimer);
  if (!centerSizeHeld()) areaTimer = setTimeout(measureCenterSize, SETTLE_PAUSE_MS);
}
async function measureCenterSize() {
  clearTimeout(areaTimer);
  if (!centerSizeUnmeasured || !current) return;
  centerSizeUnmeasured = false;
  // The picture comes back at once, and its colors follow when they're measured.
  if (tool === "size") setTool(null);
  return setHint("analysis", null);
}
const centerSizeHeld = holdable($("area-percent"), measureCenterSize);
$("area-percent").title = "Double-click to reset";
$("area-percent").addEventListener("input", (e) => setAreaPercent(Number(e.target.value)));
onDouble($("area-percent"), () => setAreaPercent(null, true));

// A value box drives its slider, so a typed number goes the same way as a drag.
for (const id of [...SLIDERS, "straighten", "area-percent"]) {
  const range = $(id), box = $(`${id}-val`);
  // The label's whole line edits the value: on a touch screen the box alone is a small target.
  range.closest(".slider").querySelector("label").addEventListener("click", (e) => {
    e.preventDefault();
    if (!box.disabled) box.focus();
  });
  const set = (v) => {
    const clamped = clamp(v, Number(range.min), Number(range.max));
    if (clamped === Number(range.value)) return;
    range.value = clamped;
    range.dispatchEvent(new Event("input"));
  };
  const typed = () => parseFloat(box.value.replace("−", "-").replace(/[^\d.+-]/g, ""));
  const restore = () => { box.value = fmt(id, Number(range.value)); };
  // The first click takes the whole value: without this, letting go of the mouse drops the
  // selection in WebKit and typing lands beside the old number.
  box.addEventListener("mousedown", (e) => {
    if (document.activeElement !== box) { e.preventDefault(); box.focus(); }
  });
  box.addEventListener("focus", () => box.select());
  box.addEventListener("blur", () => {
    const v = typed();
    if (!Number.isNaN(v)) set(v);
    finishSlider();
    restore();
  });
  box.addEventListener("keydown", (e) => {
    e.stopPropagation();
    if (e.key === "Enter") box.blur();
    else if (e.key === "Escape") { restore(); box.blur(); }
    else if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      e.preventDefault();
      const step = Number(range.step) * (e.shiftKey ? 10 : 1);
      set(Number(range.value) + (e.key === "ArrowUp" ? step : -step));
      restore();
      box.select();
    }
  });
}
document.querySelectorAll("input[type=range]").forEach(paintSlider);

// Mirror the image as it is shown now: with an odd quarter turn the stored
// "mirror, then rotate" order needs the opposite rotation.
$("flip").addEventListener("click", () => edit("Mirror", () => {
  const a = adj();
  a.flip_h = !a.flip_h;
  a.rotate = (4 - a.rotate) % 4;
}));
$("rotate").addEventListener("click", () => edit("Rotate", () => { adj().rotate = (adj().rotate + 1) % 4; }));

// Choosing anything else cancels an unfinished drawing. Show areas stays open to show the result.
// Only another crop choice cancels the crop frame: other tools apply it first.
function cancelDrawing() {
  if (tool && tool !== "show") setTool(null);
}
function finishDrawing() {
  applyOpenCrop();
  cancelDrawing();
}
$("crop-full").addEventListener("click", () => { if (current) { cancelDrawing(); setCrop(null); } });
$("crop-frame").addEventListener("click", () => { if (current) { cancelDrawing(); setCrop({ ...current.settings.estimate.area }); } });
for (const name of Object.keys(DRAW_TOOLS)) {
  $(`${name}-draw`).addEventListener("click", () => {
    if (!current || tool === name) return;
    applyOpenCrop();
    setTool(name);
  });
}
function showAreas() {
  if (!current) return;
  applyOpenCrop();
  setTool("show");
  // A message can ask for this from any panel. On a phone, go on to Setup, where the areas are
  // adjusted, unless this came from its own button there.
  if (phoneLayout.matches && !$("show-areas").offsetWidth) showMode("setup");
}
$("show-areas").addEventListener("click", () => {
  if (tool === "show") setTool(null);
  else showAreas();
});
$("area-auto").addEventListener("click", () => {
  finishDrawing();
  if (current && hints().analysis) setHint("analysis", null);
});
$("base-auto").addEventListener("click", () => {
  finishDrawing();
  if (current && (hints().base || hints().base_rgb)) setHint("base", null);
  else if (current && baseIsGuessed()) showBaseWarning();
});
$("base-matched").addEventListener("click", () => {
  finishDrawing();
  if (current?.settings.roll && (hints().base || !hints().base_rgb)) setHint("base", null, current.settings.roll.rgb);
});
$("base-roll").addEventListener("click", () => openRollFlow("intro"));
$("reset-roll").addEventListener("click", () => openRollFlow("reset"));
for (const film of FILMS) $(`film-${film}`).addEventListener("click", () => setFilm(film));
$("tool-cancel").addEventListener("click", () => setTool(null));
$("tool-done").addEventListener("click", finishTool);
document.addEventListener("keydown", (e) => {
  if ($("roll-flow").open || $("about").open) return;
  if ((e.metaKey || e.ctrlKey) && !e.shiftKey && !e.altKey && !e.isComposing &&
      e.key.toLowerCase() === "z" && !e.target.matches("input[type=text], textarea, [contenteditable]")) {
    e.preventDefault();
    if (!e.repeat) undo();
    return;
  }
  if (e.key === "Escape") {
    // One step back: out of a tool first, and only then away from a message.
    if (tool) setTool(null);
    else dismissNote();
    return;
  }
  // ⌘S or Ctrl+S saves, and never stops a save already running.
  if ((e.metaKey || e.ctrlKey) && e.key === "s") {
    e.preventDefault();
    if (batch?.task !== "save" && !$("export").disabled) $("export").click();
    return;
  }
  if (toolDraws()) {
    // A button reached with the keyboard keeps its own Enter.
    if (e.key === "Enter" && !e.target.matches("button:not(.draft-h):focus-visible")) {
      e.preventDefault();
      finishTool();
      return;
    }
    const step = NUDGE[e.key];
    if (step && !e.target.matches("input[type=range], input[type=text]")) {
      e.preventDefault();
      if (draft) nudgeDraft(step, e.shiftKey ? 10 : 1, e.target.dataset?.edge);
      return;
    }
  }
  if (e.key.toLowerCase() === "n" && !e.metaKey && !e.ctrlKey && !e.altKey && !e.target.matches("input[type=text]")) {
    if (!e.repeat) pressNegative();
    return;
  }
  // Up and down walk the frames, unless a slider or text box has the keys.
  if ((e.key === "ArrowUp" || e.key === "ArrowDown") && !e.target.matches("input[type=range], input[type=text]")) {
    e.preventDefault();
    // A frame whose settings could not be opened still has a place in the list.
    const at = frames.findIndex((f) => f.name === shownName);
    const next = frames[e.key === "ArrowUp" ? Math.max(at - 1, 0) : Math.min(at + 1, frames.length - 1)];
    if (next && next.name !== frameNow()) open(next.name);
  }
});
// A Mac sends no keyup for a letter let go while Command is held, so Command's own counts.
document.addEventListener("keyup", (e) => { if (e.key.toLowerCase() === "n" || e.key === "Meta") releaseNegative(); });
// In the app, a right-click shouldn't offer a web page's Reload.
if (shell) document.addEventListener("contextmenu", (e) => { if (!e.target.matches("input[type=text]") && !e.target.closest("#note, #about")) e.preventDefault(); });

$("reset").addEventListener("click", () => {
  if (!current) return;
  // Black and white keeps its hidden color settings, for if it's switched back to color.
  const bw = filmNow() === "bw";
  edit("Reset", () => {
    for (const id of SLIDERS) if (!(bw && COLOR_SLIDERS.includes(id))) adj()[id] = 0;
    adj().look = "neutral";
  });
  status("Develop settings reset");
});

// ---------- Copying adjustments ----------
// The open frame's tone and color go to the selected frames: a roll's frames often want the same
// profile and balance. What belongs to each frame stays with it: its crop, straightening and
// turns, and its setup, for which Match film base is the tool. It replaces what those frames had
// and can't be taken back, so it asks first.
let copying = false;
const developScope = (film) => film === "bw" ? "profile and tone" : "profile, tone and color";
function copyTargets() {
  return selectedNames().filter((name) => name !== current?.file);
}
// What the question on screen asks about: the open frame, whether it has color to give, and
// the frames it would go to. Once any of them changes, the question is no longer the one that
// Copy would answer, so it's put away: it replaces what frames had, with no way back.
const copyAbout = () => JSON.stringify([current?.file, current && filmNow() !== "bw", copyTargets()]);
function withdrawCopy() {
  if (noteSource?.copy) status();
}
function withdrawStaleCopy() {
  if (noteSource?.copy && (batch || noteSource.copy !== copyAbout())) withdrawCopy();
}
$("copy-adjust").addEventListener("click", () => {
  const files = copyTargets();
  if (!current || batch || opening || copying || !files.length) return;
  const film = filmNow();
  const about = copyAbout();
  const run = () => {
    // Answered after the frame, its film or the selection changed, it does nothing.
    if (copying || batch || opening || about !== copyAbout()) return;
    // The adjustments as they are now: a slider moved since the question counts.
    copyAdjustments(structuredClone(adj()), film !== "bw", files);
  };
  status(`Replace ${developScope(film)} on ${plural(files.length, "selected frame")}? This can't be undone`, {
    stay: true, source: { copy: about },
    action: { label: "Copy", run, cancel: withdrawCopy, cancelTitle: "Cancel copy" },
  });
});

async function copyAdjustments(adjust, color, files) {
  copying = true;
  resolveNote(copyAdjustments);
  updateSaveButton();
  try {
    const { copied } = await ask("/api/adjust/copy", { adjust, color, files });
    status(`Develop settings copied to ${plural(copied, "frame")}`);
  } catch (e) {
    const target = e.file ? ` to ${e.file.replace(/[\r\n]/g, " ")}` : "";
    const head = `Could not copy Develop settings${target}`;
    const result = e.copied === 0 ? "No frames changed" : e.copied ? `Develop settings copied to ${plural(e.copied, "frame")}` : "";
    status([head, result, e.message].filter(Boolean).join("\n"), {
      stay: true, source: copyAdjustments, retain: true,
    });
  } finally {
    // Also when it failed: the frames before the one it failed at have changed.
    await loadFiles();
    for (const name of files) refreshThumb(name);
    copying = false;
    updateSaveButton();
  }
}

$("export").addEventListener("click", async () => {
  if (batch) {
    if (!canStopSave()) return;
    const request = api("/api/export/cancel", {});
    stopRequest = request;
    updateSaveButton();
    try {
      await request;
    } catch (e) {
      if (stopRequest !== request) return;
      stopRequest = null;
      updateSaveButton();
      couldNot("stop saving", e);
    }
    return;
  }
  applyOpenCrop();
  const files = selected.size ? selectedNames() : current ? [current.file] : [];
  if (files.length) save(files);
});

let startingSave = false;  // until the last edit is written and the engine has the save
async function save(files) {
  if (batch || startingSave) return;
  // A sample changes the conversion. Give the user a chance to confirm it before
  // writing this frame with the previous measurement.
  if (sampleChanged() && files.includes(current.file)) {
    status("Choose Done or Cancel before saving", { stay: true, source: sampleChanged });
    return;
  }
  startingSave = true;
  try {
    // A frame switch can share this write. Save the original selection either way.
    if (!await settingsReady() || batch) return;
    batch = await ask("/api/export", { files });
    resolveNote(batchSummary);
    savingFiles = new Set(files);
    // A save lists its own frames, in place of what an earlier one left.
    unfinished = [];
    withdrawOffer();
    updateSaveButton();
    followBatch();
  } catch (e) {
    couldNot("save", e);
  } finally {
    startingSave = false;
  }
}

// Use the same remaining list immediately after an interruption and on reopening.
function offerRest(issues = []) {
  if (!unfinished.length) return false;
  pendingNotes.delete(batchSummary);  // the offer carries this save’s result
  offer = { issues };
  showOffer();
  return true;
}
function showOffer() {
  const left = `${plural(unfinished.length, "frame")} left to save`;
  status([left, ...issueLines(offer.issues)].join("\n"), {
    stay: true,
    action: {
      label: "Resume", offer: true, run: () => save(unfinished),
      cancel: () => answerOffer(cancelRemaining), cancelTitle: "Cancel the remaining saves and keep saved DNGs",
    },
  });
}
function withdrawOffer() {
  if (!offer) return;
  offer = null;
  if (offerShown) status();
}

// Only one answer can be in flight. A failed request leaves the offer
// available again when the user dismisses the error.
async function answerOffer(run) {
  if (!offerShown || !offer || offer.pending || batch) return;
  const answering = offer;
  answering.pending = true;
  try {
    await run();
  } finally {
    answering.pending = false;
  }
}
async function cancelRemaining() {
  try {
    await api("/api/export/forget", {});
    unfinished = [];
    withdrawOffer();
  } catch (e) {
    couldNot("cancel remaining saves", e);
  }
}

// ---------- Matching the film base across a roll ----------
// Three steps, because this reaches past the frame on screen: say what will happen, read every
// frame without changing anything, then let the user choose which readings count.
let roll = null;  // { step, files, readings, ticked, vote }
const ROLL_TASKS = { reading: "roll-read", applying: "roll", resetting: "roll-reset" };
const changingRoll = (job) => job?.task === "roll" || job?.task === "roll-reset";
const SOURCE = { picked: "Custom", detected: "Detected", unsure: "Estimated" };

function rollFrames() {
  return selected.size ? selectedNames() : frames.map((f) => f.name);
}

// App shells already have a way back to the roll library or folder picker. In a
// browser the server serves just one folder, so leave a way to open it again.
function showMigration(problem = "") {
  if (migration.kind === "filmBase") {
    roll = { step: "update", files: migration.files, problem };
    showRollDialog();
  }
}

function showMatchUpdate() {
  const count = roll.files.length;
  const repeat = migration.references;
  const reason = migration.reason === "incomplete"
    ? "The saved match settings are incomplete or don’t match the frames in this folder."
    : migration.reason === "incompatible" && !repeat
      ? "This film base match was saved by a newer version of Reversal."
      : "This roll was matched with an older version of Reversal.";
  const measure = count < 2 ? "Only one matched frame remains. Measuring again needs at least two."
    : repeat ? `Measure again using the same ${plural(repeat.length, "reference frame")}, or reset matching.`
      : "Measure again and review the reference frames, or reset matching.";
  $("roll-title").textContent = "Update film base match?";
  $("roll-body").innerHTML = `<p>${reason} ${measure}</p>
    <p>Reset returns each frame to its own detected or custom film base. Crop and Develop settings will stay unchanged.</p>
    <p>${count >= 2 ? "Applying a new match or resetting" : "Resetting"} can’t be undone.</p>`;
  if (roll.problem) {
    const error = document.createElement("p");
    error.className = "warn";
    error.setAttribute("role", "alert");
    error.textContent = roll.problem;
    $("roll-body").append(error);
  }
  $("roll-update-reset").hidden = false;
  rollButtons("Cancel", count >= 2 ? "Measure Again" : null);
}

function openRollFlow(step) {
  if (batch || startingSave) { status("Wait for the save to finish"); return; }
  finishDrawing();
  roll = { step, files: rollFrames() };
  showRollDialog();
}
// Shows the roll flow's current step, opening its dialog if it's closed.
function showRollDialog() {
  showRollFlow();
  if (!$("roll-flow").open) $("roll-flow").showModal();
}

function closeRollFlow() {
  roll = null;
  if ($("roll-flow").open) $("roll-flow").close();
}
function rollFailed(e) {
  const action = roll?.step === "resetting" ? "reset film base matching" : roll?.step === "applying" ? "apply film base" : "measure film base";
  if (migration) return showMigration(`Could not ${action}. ${e.message}`);
  closeRollFlow();
  status(`Could not ${action}\n${e.message}`, { stay: true, source: rollSummary, retain: true });
}

function rollButtons(cancel, go, enabled = true) {
  $("roll-cancel").textContent = cancel;
  $("roll-cancel").disabled = false;
  $("roll-go").hidden = !go;
  $("roll-go").textContent = go ?? "";
  $("roll-go").disabled = !enabled;
}

function showRollFlow() {
  const body = $("roll-body");
  $("roll-title").textContent = roll.step === "reset" || roll.step === "resetting" ? "Reset film base matching" : "Match film base";
  $("roll-update-reset").hidden = true;
  if (roll.step === "update") {
    showMatchUpdate();
  } else if (roll.step === "reset") {
    body.innerHTML = `<p>This will reset film base matching for the entire roll. Each frame will use its own detected or custom film base.</p>
      <p>Measured areas and Develop settings will stay unchanged.</p>`;
    rollButtons("Cancel", "Reset");
  } else if (roll.step === "intro") {
    const count = roll.files.length;
    if (count < 2) {
      body.innerHTML = frames.length < 2 ? "<p>Open a roll with at least two frames.</p>"
        : "<p>Select at least two frames. Clear the selection to use the entire roll.</p>";
      rollButtons("Close", null);
      return;
    }
    const frameWord = plural(count, "frame");
    const scope = count < frames.length ? `the ${count} selected frames` : `all ${frameWord}`;
    body.innerHTML = `<p>Reversal will measure the film base on <b>${scope}</b>. You can choose which readings to use for the match in the following step.</p>
      <p>Measured areas and Develop settings will stay unchanged.</p>`;
    rollButtons("Cancel", `Measure ${frameWord}`);
  } else if (roll.step === "review") {
    showRollReview();
  } else {
    body.innerHTML = `<p id="roll-progress" role="status"></p><div class="progress"><div></div></div>`;
    showRollProgress();
    rollButtons("Stop", null);
  }
  // Each step takes away the control that had focus. Keep the keyboard and VoiceOver in the dialog.
  if ($("roll-flow").open) $("roll-title").focus();
}

function showRollProgress() {
  const progress = $("roll-progress");
  if (!progress || !batch) return;
  const verb = { reading: "Measuring film base", applying: "Applying film base", resetting: "Resetting film base" };
  const words = `${verb[roll.step]}… ${frameInWork(batch)}/${batch.total}`;
  if (progress.textContent !== words) progress.textContent = words;
  progress.nextElementSibling.firstElementChild.style.width = `${shareDone(batch)}%`;
}

function showRollReview() {
  const targets = new Set(roll.readings.map((r) => r.file));
  const removed = frames.filter((f) => f.matched && !targets.has(f.name)).length;
  if (migration) $("roll-title").textContent = "Review film base match";
  const intro = migration
    ? "The previous reference selection is unavailable. Choose which frames to use as references. Frames using Detect or Custom will keep that choice. Applying the match can’t be undone."
    : `Select frames to use as references. All ${plural(targets.size, "frame")} will use the matched film base.`;
  $("roll-body").innerHTML = `<p>${intro}</p>
    ${removed ? `<p class="warn">This will remove the previous match from ${plural(removed, "frame")} outside the selection.</p>` : ""}
    <p class="warn" id="roll-warning" hidden></p>
    <div id="roll-table"></div><div id="roll-result" role="status"></div>`;
  const table = $("roll-table");
  for (const r of roll.readings) {
    const row = document.createElement("div");
    row.className = "roll-row";
    row.innerHTML = `<label><input type="checkbox"><span class="name"></span></label><span class="note"></span>
      <button type="button" class="note warn" hidden></button><p hidden></p>`;
    const box = row.querySelector("input");
    box.checked = roll.ticked.has(r.file);
    box.addEventListener("change", () => {
      box.checked ? roll.ticked.add(r.file) : roll.ticked.delete(r.file);
      voteRoll();
    });
    row.querySelector(".name").textContent = r.file;
    const source = row.querySelector(".note");
    source.textContent = SOURCE[r.source];
    source.classList.toggle("warn", r.source === "unsure");
    const more = row.querySelector("button"), detail = row.querySelector("p");
    more.addEventListener("click", () => {
      detail.hidden = !detail.hidden;
      expand(more, !detail.hidden);
    });
    table.append(row);
  }
}

// A channel difference compares readings at the same exposure. Keep the
// explanation separate from the checkbox so tapping it never changes the vote.
function showRollDifference(row, difference) {
  const source = row.querySelector(".note"), more = row.querySelector("button"), detail = row.querySelector("p");
  source.hidden = !!difference;
  more.hidden = !difference;
  detail.hidden = true;
  expand(more, false);
  if (!difference) return;
  const [channel, delta] = difference;
  const color = ["Red", "Green", "Blue"][channel];
  const percent = Math.round(Math.abs(delta) * 100);
  more.textContent = `${source.textContent} · ${color} ${delta > 0 ? "+" : "−"}${percent}%`;
  detail.textContent = `The ${color.toLowerCase()} reading is ${percent}% ${delta > 0 ? "above" : "below"} the roll film base. Check that this frame belongs to the same roll.`;
}

const rollVote = (review) => ({ readings: review.readings, voters: review.readings.map((r) => review.ticked.has(r.file)) });

async function voteRoll() {
  const review = roll;
  const vote = rollVote(review);
  review.vote = vote;
  const count = review.ticked.size;
  const clear = review.readings.filter((r) => r.source !== "unsure");
  const estimate = count && !clear.some((r) => review.ticked.has(r.file));
  const warning = $("roll-warning");
  warning.hidden = !estimate;
  warning.textContent = clear.length ? "Only estimated readings selected. Include a detected or custom film base for a more reliable match."
    : "No film base detected on any frame. Reversal will estimate it from the selected frames.";
  const apply = `${estimate ? "Apply estimate" : "Apply"} to ${plural(review.readings.length, "frame")}`;
  // Applying waits for the answer: a late one must not touch a match under way.
  rollButtons("Cancel", apply, false);
  $("roll-result").textContent = count ? `Based on ${plural(count, "frame")}` : "Select at least one frame.";
  const rows = [...$("roll-table").children];
  // With only estimates checked, what strayed from the last match says nothing.
  if (!count || estimate) rows.forEach((row) => showRollDifference(row, null));
  if (!count) return;
  try {
    const { differences } = await ask("/api/roll/vote", vote);
    if (roll?.vote !== vote) return;
    rows.forEach((row, i) => showRollDifference(row, differences[i]));
    rollButtons("Cancel", apply);
  } catch (e) {
    if (roll?.vote === vote) rollFailed(e);
  }
}

let rollTasks = 0;
async function startRollTask(step, url, body) {
  roll.step = step;
  roll.id = `${writer.join("-")}-${++rollTasks}`;
  showRollFlow();
  resolveNote(rollSummary);
  if (!await settingsReady() || roll.stopping) return migration ? showMigration() : closeRollFlow();
  // The engine may be replacing settings from here on, so they stay locked until it answers.
  batch = { task: ROLL_TASKS[step], running: true, active: [] };
  updateSaveButton();
  try {
    batch = await ask(url, { ...body, id: roll.id, migrating: !!migration });
  } catch (e) {
    if (e.status) {
      batch = null;
      updateSaveButton();
      if (!roll.stopping) return rollFailed(e);
      if (migration) return showMigration();
      closeRollFlow();
      status(rollSummary({ canceled: true }), { source: rollSummary, retain: true });
      return;
    }
    // Without an answer it may have started all the same. Asking for its progress tells.
  }
  followBatch();
}

function retryRoll(again) {
  const progress = $("roll-progress");
  if (progress) progress.textContent = "Could not get matching progress. Retrying…";
  setTimeout(again, 1000);
}

// A page reloaded during a roll task picks up where it was.
function resumeRoll() {
  const step = Object.keys(ROLL_TASKS).find((step) => ROLL_TASKS[step] === batch?.task);
  if (roll || !step) return;
  roll = { step, id: batch.id };
  showRollDialog();
}

// The engine doesn't have this task as its latest: the request got lost, the engine restarted, or
// another page started something since. Nothing will tell how it ended, so read the frame again.
async function rollInterrupted() {
  let now;
  try {
    // From here on, a request still on its way starts nothing.
    now = await ask("/api/export/cancel", { later: true, id: roll.id });
  } catch (e) {
    return retryRoll(rollInterrupted);
  }
  if (now.id === roll.id) return followBatch();
  batch = now.running ? now : null;
  if (migration) {
    closeRollFlow();
    await loadFiles();
    if (migration && !batch) showMigration("The update was interrupted. Check the roll and try again.");
    return;
  }
  if (roll.step === "reading") {
    rollFailed(new Error("Measuring was interrupted"));
  } else {
    const words = roll.step === "resetting"
      ? "Could not confirm the film base reset\nReset was interrupted, so some frames may still be matched. Reset again to be sure"
      : "Could not confirm the film base match\nMatching was interrupted, so some frames may not be matched. Match the roll again to be sure";
    await reopenAfterRoll();
    closeRollFlow();
    await loadFiles();
    status(words, { stay: true, source: rollSummary, retain: true });
  }
  updateSaveButton();
  // Once the frame is unlocked, a task may have started that has its own loop.
  if (now.running) followBatch();
}

$("roll-update-reset").addEventListener("click", () => {
  if (roll?.step === "update") startRollTask("resetting", "/api/roll/reset", {});
});
$("roll-go").addEventListener("click", () => {
  if (roll?.step === "reset") {
    startRollTask("resetting", "/api/roll/reset", {});
  } else if (roll?.step === "intro" || roll?.step === "update") {
    startRollTask("reading", "/api/roll", { files: roll.files });
  } else if (roll?.step === "review") {
    startRollTask("applying", "/api/roll/apply", roll.vote);
  }
});
function cancelRollFlow() {
  if (ROLL_TASKS[roll?.step]) {
    roll.stopping = true;
    $("roll-cancel").disabled = true;
    $("roll-cancel").textContent = "Stopping…";
    if (batch) stopRollTask();
  } else if (roll?.step === "update") {
    if (shell) toShell("chooseFolder");
    else {
      closeRollFlow();
      $("open-roll").hidden = false;
      $("open-roll").focus();
    }
  } else if (migration) {
    showMigration();
  } else {
    closeRollFlow();
  }
}
$("open-roll").addEventListener("click", () => {
  $("open-roll").hidden = true;
  loadFiles();
});
function stopRollTask() {
  // Keep the list of frames an earlier save didn't reach.
  api("/api/export/cancel", { later: true, id: roll.id }).catch(() => {});
}
$("roll-cancel").addEventListener("click", cancelRollFlow);
// Escape means the same as the button beside the action.
$("roll-flow").addEventListener("cancel", (e) => { e.preventDefault(); cancelRollFlow(); });

async function rollReadingsDone(finished) {
  const readings = finished.canceled || finished.failed || roll?.stopping ? null : await ask(`/api/roll/readings?id=${roll?.id ?? ""}`);
  if (!readings || roll?.stopping) {
    if (roll?.stopping) finished.canceled = true;
    if (migration) return showMigration(finished.canceled ? "" : rollSummary(finished));
    closeRollFlow();
    status(rollSummary(finished), { source: rollSummary, retain: true });
    return;
  }
  // Frames in list order, whichever finished first; a frame with no clear film gets no say,
  // unless none has any.
  const order = migration?.files ?? frames.map((f) => f.name);
  readings.sort((a, b) => order.indexOf(a.file) - order.indexOf(b.file));
  if (migration?.references) {
    roll.readings = readings;
    roll.ticked = new Set(migration.references);
    return startRollTask("applying", "/api/roll/apply", rollVote(roll));
  }
  const clear = readings.filter((r) => r.source !== "unsure");
  roll ??= {};
  Object.assign(roll, { step: "review", readings, ticked: new Set((clear.length ? clear : readings).map((r) => r.file)) });
  showRollDialog();
  voteRoll();
}

async function followBatch() {
  const saving = batch?.task === "save" ? batch.active : [];
  let now;
  try {
    now = await ask("/api/export/status");
  } catch (e) {
    // Keep settings locked until the match has actually been written.
    if (roll || changingRoll(batch)) return retryRoll(followBatch);
    batch = null;
    stopRequest = null;
    updateSaveButton();
    couldNot("get save progress", e);
    return;
  }
  if (ROLL_TASKS[roll?.step] && now.id !== roll.id) return rollInterrupted();
  batch = now;
  resumeRoll();
  if (batch.running) {
    if (roll) {
      showRollProgress();
      // Stop can come before the task does, or get lost on its way.
      if (roll.stopping && !batch.canceled) stopRollTask();
    } else {
      updateSaveButton();
    }
    showFrameStates();
    // A frame the save is done with shows its DNG's picture.
    if (batch.task === "save") for (const name of saving) if (!batch.active.includes(name)) refreshThumb(name);
    setTimeout(followBatch, 150);
    return;
  }
  const finished = batch;
  batch = null;
  stopRequest = null;
  // Retire Stop before a tap during the folder refresh could start another save.
  if (finished.task === "save") updateSaveButton();
  // A save or a roll's base changes how frames look, and frames asked for meanwhile waited.
  refreshThumbs();
  // A sharper part put off for the save can come now.
  wantDetail();
  if (finished.task === "roll-read") {
    updateSaveButton();
    rollReadingsDone(finished).catch(rollFailed);
    return;
  }
  if (changingRoll(finished)) {
    if (migration) {
      updateSaveButton();
      if (finished.canceled) return showMigration();
      const summary = rollSummary(finished, migration.files.length);
      if (finished.failed || finished.issues.some((i) => !i.file)) return showMigration(summary);
      closeRollFlow();
      await loadFiles();
      if (!migration) status(summary, { source: rollSummary, retain: true });
      return;
    }
    // Keep the dialog up until the open frame has the new measurements. Undo or a
    // delayed autosave of its previous setup would overwrite the roll's result.
    await reopenAfterRoll();
    // The list still shows the earlier match if it can't be read again.
    const targets = roll?.readings?.length;
    closeRollFlow();
    await loadFiles();
    status(rollSummary(finished, targets ?? frames.filter((f) => f.matched).length), { source: rollSummary, retain: true });
    // Without the match, this frame can be back to a guessed base. Say so after the result.
    if (current && !opening) reportFrameBase();
    return;
  }
  await loadFiles();
  // Where DNGs leave through the shell, the frames stay selected: Share… is the next step.
  if (finished.done === finished.total && !shellCan.export) selected.clear();
  showSelection();
  lastPath = finished.last_path;
  // Keep the offer focused on what to do with the remaining frames.
  if (finished.canceled && offerRest(finished.issues)) return;
  const reveal = !!(shell && lastPath);
  // Confirmations fade on every device. Issues stay visible with their details.
  status(batchSummary(finished), { reveal, source: batchSummary, retain: true });
  if (reveal && shellCan.sharesSaves && !finished.canceled && !finished.issues.length) toShell("reveal", { path: lastPath, from: placeOf($("export")), unasked: true });
}

// The open frame's settings may have changed on disk: read them back. The dialog allowed no edits
// meanwhile, so what the page still holds is older. A frame being opened may have read them too soon.
async function reopenAfterRoll() {
  const file = frameNow();
  if (!file) return;
  if (current) current.remembered = JSON.stringify(current.settings);  // nothing here to save
  await open(file);
}

function rollSummary({ task, failed, issues, canceled }, matched) {
  if (canceled) return "Stopped. No changes made";
  const reset = task === "roll-reset";
  // Writing is the last step, and its error names no frame of its own. What else is left
  // here is something to know about a frame that did change.
  const stuck = issues.some((i) => !i.file);
  const head = failed ? "Could not read all frames. No changes made"
    : stuck ? reset ? "Could not finish resetting film base matching" : "Could not finish applying the film base"
    : reset ? "Film base matching reset" : `Film base matched across ${plural(matched, "frame")}`;
  return [head, ...issueLines(issues)].join("\n");
}

// A file in the open folder goes by its path from there: the folder is named on screen, and an
// app's own folder has a path that tells nobody anything.
function inFolder(path) {
  return folderPath && path.startsWith(`${folderPath}/`) ? path.slice(folderPath.length + 1) : path;
}

// What went wrong, a line for each frame, or for the whole task where no frame is named.
const issueLines = (issues) => issues.map((i) => (i.file ? `${i.file}: ${i.message}` : i.message));

function batchSummary({ done, total, issues, last_path }) {
  const saved = last_path && inFolder(last_path);
  // Where DNGs leave through the shell, the folder they're kept in is no news: the name will do.
  const name = saved && shellCan.export ? saved.slice(saved.lastIndexOf("/") + 1) : saved;
  const where = saved && !shellCan.export ? ` to ${saved.slice(0, saved.lastIndexOf("/"))}` : "";
  const head = total === 1 && done === 0 ? "Could not save the DNG" : total === 1 && done === 1 ? `Saved ${name}` : `Saved ${done === total ? done : `${done} of ${total}`} DNGs${where}`;
  return [head, ...issueLines(issues)].join("\n");
}

$("reveal").addEventListener("click", (e) => { if (lastPath) toShell("reveal", { path: lastPath, from: placeOf(e.currentTarget) }); });

// Measuring a roll reads every frame's settings, so they wait until it's done.
function rollBusy() {
  if (!changingRoll(batch)) return false;
  status("Wait for film base matching to finish");
  return true;
}

async function setHint(key, rect, rgb = null) {
  if (!current) return;
  if (rollBusy()) return;
  beginSetup(key === "base" ? "Film base" : "Measured area");
  hints()[key] = rect;
  if (key === "base") {
    hints().base_rgb = rgb;
    if (rect && current.settings.roll) current.settings.roll.custom = rect;
  }
  return measure(key);
}

// The detected type is no choice at all, so choosing it again goes back to detecting.
// A choice shows at once and holds while it's measured, so a second click compares with it.
async function setFilm(film) {
  if (!current || filmNow() === film) return;
  if (rollBusy()) return;
  // Leaving a typed angle or center size for a film button commits that edit
  // first, so Undo can return to the measured frame with its old film type.
  if (pendingSetup && !current.pendingFilm) {
    const frame = current;
    const settled = measureSettled(), id = latestMeasure;
    try { await settled; } catch { return; }
    if (frame !== current || id !== latestMeasure || filmNow() === film) return;
  }
  beginSetup("Film type");
  hints().film = film === current.filmDetected ? null : film;
  current.pendingFilm = film;
  syncControls();
  return measure("film");
}

// While measuring, the new hints and the old estimate don't belong together. Keep the
// last good setup for a failed or canceled request, without rolling back other adjustments.
let pendingSetup = null;
function beginSetup(name) {
  if (noteAction === showAreas || noteSource === measure) status();
  finishSlider();
  pendingSetup ??= { name, before: snapshot(), past: [] };
  ++latestMeasure;
  updateUndo();
}

function finishSetup(accepted) {
  const { name, before, past } = pendingSetup;
  pendingSetup = null;
  const history = current.history;
  const old = before.settings;
  const settings = current.settings;
  if (!accepted) {
    settings.hints = old.hints;
    settings.roll = old.roll;
    adj().straighten = old.adjust.straighten;
  } else if (settingsKey(old.hints) !== settingsKey(settings.hints) || old.adjust.straighten !== adj().straighten) {
    pushEdit(history, name, before);
  }
  if (!past.length && !sliderEdit) return;
  // A concurrent slider move, rotation or crop keeps its own place after this setup.
  // A drag in progress stays one step even if the measurement finishes halfway through.
  for (const entry of sliderEdit ? [...past, sliderEdit] : past) {
    const state = entry.before;
    const a = state.settings.adjust;
    if (a.crop && sameRect(a.crop, old.estimate.area)) a.crop = { ...settings.estimate.area };
    a.straighten = adj().straighten;
    state.settings.hints = structuredClone(settings.hints);
    state.settings.roll = structuredClone(settings.roll);
    state.settings.estimate = settings.estimate;
    state.baseFound = current.baseFound;
    state.filmDetected = current.filmDetected;
  }
  history.past = history.past.concat(past).slice(-HISTORY_STEPS);
}

function cancelSetup() {
  if (noteSource === measure) status();
  ++latestMeasure;
  clearTimeout(areaTimer);
  clearTimeout(straightenTimer);
  straightenUnmeasured = centerSizeUnmeasured = false;
  current.pendingFilm = null;
  finishSetup(false);
  if (tool === "size") setTool(null);
  changed();
}

// Measures the frame as it's set now. A later call replaces an earlier one still on its way.
let latestMeasure = 0, lastMeasure = null;
function measure(changedHint = null) {
  clearDevelopNoticeOnEdit();
  // Every measurement includes the current angle and center size.
  clearTimeout(straightenTimer);
  clearTimeout(areaTimer);
  straightenUnmeasured = centerSizeUnmeasured = false;
  if (tool === "size") setTool(null);
  lastMeasure = measureNow(changedHint);
  return lastMeasure;
}
// True once the frame holds the result, or a newer call has taken over.
async function measureNow(changedHint) {
  const file = current.file, id = ++latestMeasure;
  const areaBefore = current.settings.estimate.area;
  // Most measurements finish too quickly to need progress. A slow one
  // keeps its message until it settles, unless a warning needs the space.
  const progress = setTimeout(() => {
    if (id !== latestMeasure || (!$("note").hidden && $("note").getAttribute("role") === "alert")) return;
    status("Measuring…", { progress: true, source: measure });
  }, 200);
  try {
    // Measuring again keeps the film type, so moving an area can't switch the conversion.
    const film = filmNow();
    const { estimate, baseFound, filmDetected } = await ask("/api/estimate", { file, hints: hints(), straighten: adj().straighten, film });
    if (current?.file !== file || id !== latestMeasure) return true;
    // Detect may still be running when Custom opens. Follow its result until the user edits.
    const followBase = tool === "base" && !draftDrag && !sampleChanged();
    current.settings.estimate = estimate;
    current.baseFound = baseFound;
    current.filmDetected = filmDetected;
    current.pendingFilm = null;
    // A crop on the measured area follows it, checked now because the crop may have changed meanwhile.
    if (adj().crop && sameRect(adj().crop, areaBefore)) adj().crop = { ...estimate.area };
    if (tool === "crop" && sameRect(draft, areaBefore)) draft = { ...estimate.area };
    // Warn on an explicit return to Detect or when another edit loses clear film.
    const warnBase = baseIsGuessed() && (changedHint === "base" || !baseIsGuessed(pendingSetup.before));
    // Straightening turns the picture under a fixed sample. A thin strip can miss the film.
    const previous = pendingSetup.before.settings;
    const checkBase = hints().base && sameRect(hints().base, previous.hints.base) &&
      Math.fround(adj().straighten) !== Math.fround(previous.adjust.straighten);
    finishSetup(true);
    if (followBase) draft = baseToAdjust();
    if (warnBase && tool !== "base") reportFrameBase();
    else if (checkBase && !onAreas()) {
      status("Check film base after straightening", {
        action: { label: $("show-areas").textContent, run: showAreas },
      });
    } else if (changedHint === "base" && !hints().base && !hints().base_rgb && baseFound && tool !== "base") {
      status("Film base detected", { source: measure });
    } else if (changedHint === "film") {
      status(film === "bw" ? "Processed as black and white" : "Processed as color", { source: measure });
    } else if (noteSource === measure) status();
  } catch (e) {
    if (current?.file !== file || id !== latestMeasure) return true;
    cancelSetup();
    couldNot("measure", e, measure);
    return false;
  } finally {
    clearTimeout(progress);
  }
  changed(0);
  return true;
}

// ---------- The original negative ----------
// The scan itself, in place of its positive, framed the same way. Over the picture it's a look
// to compare with, so it shows while its button or N is held. Where areas are shown or drawn on
// the entire scan, it's what they're judged on, so there it's a choice that stays, and comes back
// with the next area tool on any frame.
const AREA_TOOLS = ["show", "area", "base"];
const onAreas = () => AREA_TOOLS.includes(tool);
let negativeOnAreas = false;  // the choice where areas show
let negativeKeyed = false;    // N is held
let negativeKept = false;     // turned on from the keyboard, where a button can't be held; until the frame changes
const negativeNow = () => (onAreas() ? negativeOnAreas : negativeHeld() || negativeKeyed || negativeKept);
function showNegative() {
  if (!current) return;
  if (negativeNow()) stopCompare();
  syncControls();
  clearTimeout(refreshTimer);
  refresh();
}
function pressNegative() {
  if (onAreas()) negativeOnAreas = !negativeOnAreas;
  else [negativeKeyed, negativeKept] = [true, false];
  showNegative();
}
function releaseNegative() {
  if (!negativeKeyed) return;
  negativeKeyed = false;
  showNegative();
}
const negativeHeld = holdable($("negative"), showNegative);
$("negative").addEventListener("pointerdown", (e) => { if (e.button === 0) showNegative(); });
$("negative").addEventListener("click", (e) => {
  // A pointer's click ends a hold, which has shown and hidden the negative already: all it
  // has left to do is let go of one the keyboard kept.
  if (onAreas()) negativeOnAreas = !negativeOnAreas;
  else if (e.detail === 0) negativeKept = !negativeKept;
  else if (negativeKept) negativeKept = false;
  else return;
  showNegative();
});
addEventListener("blur", releaseNegative);

// Hold the picture still past a tap to see the positive before Develop. Leave
// drawing, panning, a second finger and the negative button their own gestures.
let compareHold = null;
// A mouse hold can still count toward a native double-click. Start fresh
// when the system starts a new click sequence.
let comparedByMouse = false;
$("stage").addEventListener("mousedown", (e) => { if (e.detail === 1) comparedByMouse = false; });
function stopCompare() {
  if (!compareHold) return;
  const { timer, active } = compareHold;
  clearTimeout(timer);
  compareHold = null;
  if (active) refresh();
}
addEventListener("pointerdown", stopCompare, true);
$("view").addEventListener("pointerdown", (e) => {
  if (!current || opening || tool || negativeNow() || e.button !== 0 || e.ctrlKey || !e.isPrimary || spaceHeld || touches.size > 1) return;
  const timer = setTimeout(() => {
    compareHold.active = true;
    if (e.pointerType === "mouse") comparedByMouse = true;
    refresh();
  }, TAP_MS + 20);
  compareHold = { pointer: e.pointerId, x: e.clientX, y: e.clientY, timer, active: false };
});
addEventListener("pointermove", (e) => {
  if (compareHold?.pointer !== e.pointerId) return;
  if (Math.hypot(e.clientX - compareHold.x, e.clientY - compareHold.y) <= TAP_SLIP) return;
  // Start the drag here, without jumping by the distance the finger slipped.
  if (fingerPan?.pointer === e.pointerId) {
    fingerPan.x = e.clientX;
    fingerPan.y = e.clientY;
  }
  stopCompare();
}, true);
for (const type of ["pointerup", "pointercancel", "lostpointercapture"]) {
  addEventListener(type, (e) => { if (compareHold?.pointer === e.pointerId) stopCompare(); }, true);
}
for (const type of ["blur", "visibilitychange", "pagehide", "contextmenu"]) addEventListener(type, stopCompare);
for (const type of ["wheel", "gesturestart"]) $("stage").addEventListener(type, stopCompare);

// ---------- Tools and overlay ----------
const draftLayer = $("draft-layer");
// Region tools show the whole scan (straightened, mirrored, rotated) with the areas drawn on it.
function setTool(t) {
  stopCompare();
  // A tool opens on the entire scan, which is what it works on. From another tool, the view
  // stays where it was moved to.
  if (t && (!tool || t === "size")) zoomOut();
  tool = t;
  if (noteSource === sampleChanged || (noteAction === showAreas && (!current || onAreas()))) status();
  document.body.dataset.tool = t ?? "";
  document.body.toggleAttribute("data-draws", toolDraws());
  draftDrag = null;
  draft = DRAW_TOOLS[t]?.start() ?? null;
  draftLayer.hidden = true;
  draftLayer.style.cursor = "";
  if (toolDraws()) draftLayer.setAttribute("aria-label", DRAW_TOOLS[t].name);
  $("overlay").toggleAttribute("hidden", !t || !!draft);
  $("overlay").innerHTML = "";
  // Center size shows its area with no bar: the slider being moved says what it is.
  $("toolbar").hidden = !t || t === "size";
  // A closing bar keeps its words while it fades.
  if (t && t !== "size") {
    $("tool-text").textContent = DRAW_TOOLS[t]?.text ?? "";
    $("tool-cancel").hidden = t === "show";
    $("tool-done").disabled = toolDraws() && !draft;
    $("tool-done").title = toolDraws() ? "Enter" : "Esc";
    $("tool-done").setAttribute("aria-keyshortcuts", toolDraws() ? "Enter" : "Escape");
  }
  // The bar's words, the legend among them, are in place before the image makes room for them.
  if (t && fullShown) drawOverlay();
  else showLegend();
  placeStage();
  if (current) changed(0);
}

// Scan (normalized, straightened) <-> displayed full view: mirror first, then quarter turns.
function scanToView([x, y], a) {
  if (a.flip_h) x = 1 - x;
  switch (a.rotate % 4) {
    case 1: return [1 - y, x];
    case 2: return [1 - x, 1 - y];
    case 3: return [y, 1 - x];
    default: return [x, y];
  }
}
function viewToScan([u, v], a) {
  let x, y;
  switch (a.rotate % 4) {
    case 1: [x, y] = [v, 1 - u]; break;
    case 2: [x, y] = [1 - u, 1 - v]; break;
    case 3: [x, y] = [1 - v, u]; break;
    default: [x, y] = [u, v];
  }
  return [a.flip_h ? 1 - x : x, y];
}
function rectFromPoints(p, q) {
  return { x0: Math.min(p[0], q[0]), y0: Math.min(p[1], q[1]), x1: Math.max(p[0], q[0]), y1: Math.max(p[1], q[1]) };
}
const rectInView = (r, a) => rectFromPoints(scanToView([r.x0, r.y0], a), scanToView([r.x1, r.y1], a));
const rectInScan = (v, a) => rectFromPoints(viewToScan([v.x0, v.y0], a), viewToScan([v.x1, v.y1], a));
// A rectangle already in view coordinates, as overlay markup.
const rectMarkup = (v, cls) => `<rect class="${cls}" x="${v.x0}" y="${v.y0}" width="${v.x1 - v.x0}" height="${v.y1 - v.y0}"/>`;
const svgRect = (r, cls) => rectMarkup(rectInView(r, adj()), cls);
// What the analysis ignores as film holder, while Show areas is on. A custom area is measured as drawn.
const holderKey = () => [...current.settings.estimate.base_rgb, adj().straighten].join();
const holderKnown = () => current.holder?.key === holderKey();
// Use the chosen size even while the engine is still measuring it.
function measuredArea() {
  return hints().analysis ?? centerArea();
}
function localBaseArea() {
  if (hints().base) return hints().base;
  // Until Detect replaces a manual sample, the estimate still holds the old rectangle.
  if (!current.baseFound || pendingSetup?.before.settings.hints.base) return null;
  return current.settings.estimate.base_area;
}
// A roll value has no local outline. Custom can still start from this frame's own detection.
const shownBase = () => hints().base_rgb && !hints().base ? null : localBaseArea();
function baseToAdjust() {
  return hints().base ?? current.settings.roll?.custom ?? localBaseArea();
}
function holderAreas() {
  return tool === "show" && !hints().analysis && holderKnown() ? current.holder.areas : [];
}
// Show areas names what it draws, each followed by a dot in its color, as the Setup labels are.
// The dots pace the list, so it needs no commas.
function showLegend() {
  if (tool !== "show") return;
  // Until the holder is known, keep it named so the text doesn't change under the reader.
  const holder = !hints().analysis && !(holderKnown() && !current.holder.areas.length);
  const items = new Map([...(shownBase() ? [["film base", "base"]] : []), ["measured area", "area"]]);
  if (adj().crop) items.set("final crop", "crop");
  if (holder) items.set("detected film holder", "holder");
  const list = LIST.formatToParts([...items.keys()]).map((p) => {
    if (p.type !== "element") return p.value.replace(/,\s*/g, " ");
    const item = document.createElement("span");
    item.className = "legend-item";
    const dot = document.createElement("span");
    dot.className = `dot ${items.get(p.value)}`;
    item.append(p.value, dot);
    return item;
  });
  $("tool-text").replaceChildren("Showing the ", ...list, holder ? " auto-ignored in measurement" : "");
}
function holderShape() {
  const areas = holderAreas();
  if (!areas.length) return "";
  const a = adj();
  const d = areas.map((r) => {
    const v = rectInView(r, a);
    return `M${v.x0} ${v.y0}H${v.x1}V${v.y1}H${v.x0}Z`;
  }).join("");
  // Hatched, because a holder can show in any color, and a tint would read as one of the others.
  return `<pattern id="holder-hatch" width="0.016" height="0.016" patternUnits="userSpaceOnUse" patternTransform="rotate(45)"><rect class="hatch" width="0.006" height="0.016"/></pattern><path class="holder" d="${d}"/>`;
}
async function loadHolder() {
  const file = current.file, key = holderKey();
  if (current.holder?.key === key) return;
  const { base_rgb } = current.settings.estimate;
  try {
    const { areas } = await ask("/api/holder", { file, base_rgb, straighten: adj().straighten });
    if (current?.file === file) current.holder = { key, areas };
  } catch (e) {
    if (current?.file === file) couldNot("find the film holder", e);
  }
}
function drawOverlay() {
  if (!current || !tool) return;
  if (toolDraws()) {
    drawDraft();
    if (draftLayer.hidden) {
      draftLayer.hidden = false;
      draftLayer.focus({ preventScroll: true });
    }
  }
  if (draft) return;
  if (tool === "size") { $("overlay").innerHTML = svgRect(centerArea(), "area"); return; }
  const base = shownBase();
  $("overlay").innerHTML = holderShape() + (adj().crop ? svgRect(adj().crop, "crop") : "") +
    svgRect(measuredArea(), "area") + (base ? svgRect(base, "base") : "");
  showLegend();
}

// ---------- Editable rectangles ----------
// The least an area spans of the view, each way. A drag along a narrow film edge is a line, so a
// film base gets this width around it; one that's short both ways is a click, and draws nothing.
// A measured area thin either way is a slip: colors can't be measured on a line.
const AREA_MIN = 0.005;
function drawnArea(p, q) {
  const r = rectFromPoints(p, q);
  const thin = (low, high) => high - low < AREA_MIN;
  if (tool === "base" ? thin(r.x0, r.x1) && thin(r.y0, r.y1) : thin(r.x0, r.x1) || thin(r.y0, r.y1)) return null;
  const widened = (low, high) => {
    if (!thin(low, high)) return [low, high];
    const from = clamp((low + high - AREA_MIN) / 2, 0, 1 - AREA_MIN);
    return [from, from + AREA_MIN];
  };
  [r.x0, r.x1] = widened(r.x0, r.x1);
  [r.y0, r.y1] = widened(r.y0, r.y1);
  return r;
}
// A grab can start outside the scan. Preserve that offset for the whole drag.
// Only a newly drawn rectangle needs its two endpoints clipped here.
const eventPoint = (ev, kind) => {
  const b = $("view").getBoundingClientRect();
  const x = (ev.clientX - b.left) / b.width, y = (ev.clientY - b.top) / b.height;
  return kind === "draw" ? [clamp(x, 0, 1), clamp(y, 0, 1)] : [x, y];
};
// The draft stays in scan coordinates so it follows a rotate or mirror. Drags work in the displayed
// view, where 0–1 spans the entire scan as shown.
const FULL_SCAN = { x0: 0, y0: 0, x1: 1, y1: 1 };
const CROP_MIN_PX = 40;      // so the frame's handles stay usable
const CROP_DRAW_MIN_PX = 4;  // a shorter drag is a click, which leaves the frame alone
const NUDGE = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
let draftDrag = null;  // { pointer, kind: "move" | "draw" | an edge, start: view point, from: view rect }

const isCustomCrop = (c) => c && !sameRect(c, current.settings.estimate.area);
// A custom crop stays with the frame when another crop replaces it, so Custom can bring it back.
function setCrop(crop) {
  edit("Crop", () => {
    if (adj().crop && sameRect(adj().crop, crop)) return;
    if (isCustomCrop(adj().crop)) current.settings.custom_crop = adj().crop;
    adj().crop = crop;
  });
}
function cropToAdjust() {
  const crop = adj().crop;
  return isCustomCrop(crop) ? crop : current.settings.custom_crop ?? crop ?? FULL_SCAN;
}
// Use the precision of the settings file so even a one-pixel nudge at high zoom counts.
function sampleChanged() {
  const sample = DRAW_TOOLS[tool];
  return sample?.hint && draft && settingsKey(draft) !== settingsKey(sample.start());
}
function finishTool() {
  if (!toolDraws()) { setTool(null); return; }
  if (!draft || draftDrag) return;
  if (tool === "crop") {
    setCrop(sameRect(draft, FULL_SCAN) ? null : draft);
    setTool(null);
    return;
  }
  // Done can turn an untouched automatic rectangle into a custom sample.
  const key = DRAW_TOOLS[tool].hint, rect = draft;
  if (settingsKey(rect) === settingsKey(hints()[key])) { setTool(null); return; }
  if (rollBusy()) return;
  setTool(null);
  setHint(key, rect);
}
function applyOpenCrop() {
  if (tool !== "crop" || !current) return;
  cancelDraftDrag();
  finishTool();
}
function draftView() {
  return draft && rectInView(draft, adj());
}
function setDraftView(v) {
  draft = v && rectInScan(v, adj());
  drawDraft();
}
const fillsScan = (v) => v.x1 - v.x0 > 0.999 && v.y1 - v.y0 > 0.999;
function drawDraft() {
  $("tool-done").disabled = !draft;
  $("draft-box").hidden = !draft;
  $("overlay").toggleAttribute("hidden", !!draft);
  if (!draft) return;
  const v = draftView();
  for (const el of [$("draft-box"), $("draft-hole")]) {
    el.style.left = `${v.x0 * 100}%`;
    el.style.top = `${v.y0 * 100}%`;
    el.style.width = `${(v.x1 - v.x0) * 100}%`;
    el.style.height = `${(v.y1 - v.y0) * 100}%`;
  }
  $("draft-box").classList.toggle("fills", fillsScan(v));
}
function draftMinSize() {
  if (tool !== "crop") return [AREA_MIN, AREA_MIN];
  const b = $("view").getBoundingClientRect();
  return [Math.min(1, CROP_MIN_PX / b.width), Math.min(1, CROP_MIN_PX / b.height)];
}
function movedRect(v, dx, dy) {
  const w = v.x1 - v.x0, h = v.y1 - v.y0;
  const x0 = clamp(v.x0 + dx, 0, 1 - w), y0 = clamp(v.y0 + dy, 0, 1 - h);
  return { x0, y0, x1: x0 + w, y1: y0 + h };
}
// `edge` names the sides that move: "n", "e", "s", "w", or a corner like "nw".
function resizedRect(v, edge, dx, dy, keepShape) {
  const [minW, minH] = draftMinSize();
  const r = { ...v };
  if (edge.includes("w")) r.x0 = clamp(v.x0 + dx, 0, v.x1 - minW);
  if (edge.includes("e")) r.x1 = clamp(v.x1 + dx, v.x0 + minW, 1);
  if (edge.includes("n")) r.y0 = clamp(v.y0 + dy, 0, v.y1 - minH);
  if (edge.includes("s")) r.y1 = clamp(v.y1 + dy, v.y0 + minH, 1);
  if (!keepShape || edge.length < 2) return r;
  // Grow the short side to match, then shrink both if that would leave the scan.
  const ratio = (v.x1 - v.x0) / (v.y1 - v.y0);
  let w = r.x1 - r.x0, h = r.y1 - r.y0;
  if (w / h > ratio) h = w / ratio; else w = h * ratio;
  const fit = Math.min(1, (edge.includes("w") ? v.x1 : 1 - v.x0) / w, (edge.includes("n") ? v.y1 : 1 - v.y0) / h);
  w *= fit; h *= fit;
  if (edge.includes("w")) r.x0 = v.x1 - w; else r.x1 = v.x0 + w;
  if (edge.includes("n")) r.y0 = v.y1 - h; else r.y1 = v.y0 + h;
  return r;
}
function drawnCrop(p, q) {
  const [minW, minH] = draftMinSize();
  const r = rectFromPoints(p, q);
  if (r.x1 - r.x0 < minW) { r.x1 = Math.min(1, r.x0 + minW); r.x0 = r.x1 - minW; }
  if (r.y1 - r.y0 < minH) { r.y1 = Math.min(1, r.y0 + minH); r.y0 = r.y1 - minH; }
  return r;
}
// Arrows move the frame, or the edge or corner that has focus.
function nudgeDraft([dx, dy], px, edge) {
  const b = $("view").getBoundingClientRect();
  if (!b.width) return;
  const v = draftView(), x = dx * px / b.width, y = dy * px / b.height;
  setDraftView(edge ? resizedRect(v, edge, x, y, false) : movedRect(v, x, y));
}
draftLayer.addEventListener("pointerdown", (ev) => {
  if (!toolDraws() || ev.button !== 0 || draftDrag || touches.size > 1) return;
  ev.preventDefault();
  const from = draftView();
  const edge = ev.target.closest("[data-edge]")?.dataset.edge;
  // A frame filling the scan has nowhere to move, so dragging inside it draws a new one.
  const kind = edge ?? (ev.target.closest("#draft-box") && !fillsScan(from) ? "move" : "draw");
  draftDrag = { pointer: ev.pointerId, kind, start: eventPoint(ev, kind), from };
  draftLayer.style.cursor = getComputedStyle(ev.target).cursor;
  draftLayer.setPointerCapture(ev.pointerId);
  draftLayer.focus({ preventScroll: true });
});
function dragDraft(ev) {
  if (draftDrag?.pointer !== ev.pointerId) return;
  const { kind, start, from } = draftDrag;
  const p = eventPoint(ev, kind), dx = p[0] - start[0], dy = p[1] - start[1];
  if (kind === "move") setDraftView(movedRect(from, dx, dy));
  else if (kind !== "draw") setDraftView(resizedRect(from, kind, dx, dy, ev.shiftKey));
  else if (tool !== "crop") setDraftView(drawnArea(start, p) ?? from);
  else {
    const b = $("view").getBoundingClientRect();
    const distance = Math.max(Math.abs(dx) * b.width, Math.abs(dy) * b.height);
    setDraftView(distance >= CROP_DRAW_MIN_PX ? drawnCrop(start, p) : from);
  }
}
draftLayer.addEventListener("pointermove", dragDraft);
draftLayer.addEventListener("pointerup", (ev) => {
  if (draftDrag?.pointer !== ev.pointerId) return;
  dragDraft(ev);
  draftDrag = null;
  draftLayer.style.cursor = "";
});
for (const type of ["pointercancel", "lostpointercapture"]) {
  draftLayer.addEventListener(type, (ev) => {
    if (draftDrag?.pointer === ev.pointerId) cancelDraftDrag();
  });
}

// ---------- Preview, fit and histogram ----------
const previewKind = () => negativeNow() ? "negative" : compareHold?.active ? "before" : "positive";
function previewSettings(kind) {
  if (kind === "positive") return current.settings;
  // Only framing carries over to the original. The positive before Develop
  // also keeps the current Setup, including any film type override.
  const { crop, straighten, rotate, flip_h } = adj();
  const adjust = { ...current.auto.adjust, crop, straighten, rotate, flip_h };
  return { ...(kind === "negative" ? current.auto : current.settings), adjust };
}

// A bad image mustn't replace the last usable one or end up in either cache.
// img.decode() can stay pending for as long as the page is hidden.
function loadImage(img, url) {
  return new Promise((resolve, reject) => {
    img.onload = () => resolve();
    img.onerror = () => reject(new Error("Could not read the preview image"));
    img.src = url;
  });
}

async function previewURL(res) {
  const url = URL.createObjectURL(await res.blob());
  try {
    await loadImage(new Image(), url);
    return url;
  } catch (e) {
    URL.revokeObjectURL(url);
    throw e;
  }
}

async function refresh() {
  if (!current) return;
  if (rendering) { renderAgain = true; return; }
  rendering = true;
  const frame = current, file = frame.file, full = !!tool, kind = previewKind();
  const wanted = () => frame === current && kind === previewKind() && full === !!tool;
  let pending;
  try {
    const settings = previewSettings(kind);
    const key = JSON.stringify([file, full, settings]);
    const last = shots[kind];
    let shot = last;
    if (last?.key !== key) {
      const job = { file, settings: structuredClone(settings), full, negative: kind === "negative" };
      const res = await api("/api/preview", job);
      const clipped = Number(res.headers.get("X-Clipped") || 0);
      pending = await previewURL(res);
      // Releasing a hold before its first render finishes mustn't flash that view.
      if (!wanted()) return;
      shot = { key, kind, url: pending, clipped, job };
      scanScale = Number(res.headers.get("X-Scale")) || scanScale;
    }
    const img = $("photo");
    if (img.src !== shot.url) await loadImage(img, shot.url);
    if (!wanted()) return;
    shots[kind] = shot;
    pending = null;
    if (last && last !== shot) URL.revokeObjectURL(last.url);
    fullShown = full;
    shownShot = shot;
    // Areas drawn on the entire scan don't fit a picture that isn't it.
    if (!full) {
      $("overlay").innerHTML = "";
      draftLayer.hidden = true;
    }
    // The sharper part made for this picture shows with it. One made for another doesn't.
    showDetail();
    $("view").hidden = false;
    $("message").hidden = true;
    resolveNote(refresh);
    if ((frame.developNotice || frame.pendingBaseWarning) && !noteProtected && !noteSource) status();
    fit();
    if (tool === "show") {
      await loadHolder();
      if (!wanted()) return;
    }
    // A preview requested before a tool opened isn't the entire scan. Another follows it.
    if (full) drawOverlay();
    // Both comparisons leave the edited picture's histogram in place.
    if (kind === "positive") histogram(img, shot.clipped);
  } catch (e) {
    if (!wanted() || renderAgain) return;
    if ($("view").hidden) $("message").textContent = file;
    const head = "Could not update preview" + (e.reason === "Out of memory" ? ". Out of memory" : "");
    retryNotice(head, e.message, refresh, () => {
      if (frame === current) refresh();
    });
  } finally {
    if (pending) URL.revokeObjectURL(pending);
    rendering = false;
    if (renderAgain) { renderAgain = false; refresh(); }
  }
}

// The stage's padding is the room around the image, which the stylesheet sets: a margin, room for
// the draft's handles, and room above for an open tool's bar, which this measures. The image
// eases into what's left, so the bar never covers it. Messages pass over the image and take none.
let barRoom = "";
function placeStage() {
  const room = tool && tool !== "size" ? `${$("floats").offsetTop + $("toolbar").offsetHeight}px` : "0px";
  if (room !== barRoom) $("stage").style.setProperty("--bar-room", barRoom = room);
}
new ResizeObserver(placeStage).observe($("toolbar"));
// While the padding eases, the stage's content box changes, so this follows it every frame.
function fit() {
  const img = $("photo");
  if (!img.naturalWidth) return;
  const box = stageBox();
  const scale = Math.max(0, Math.min(box.width / img.naturalWidth, box.height / img.naturalHeight));
  fitSize = { width: Math.max(1, img.naturalWidth * scale), height: Math.max(1, img.naturalHeight * scale) };
  // The zoom stays while the image keeps its size, from frame to frame too, for checking a roll
  // at one place. Another size is another framing, which starts in full view.
  const size = `${img.naturalWidth}×${img.naturalHeight}`;
  if (size !== zoomedSize) {
    zoomedSize = size;
    Object.assign(zoom, ZOOM_OUT);
  }
  placeView(box);
}
new ResizeObserver(fit).observe($("stage"));

// ---------- Zoom ----------
// The image fits the room between the panels, and zooms from there up to twice the scan's own
// pixels: a pinch or Control and the wheel zoom around where they point, and a double click or
// tap goes to 100%, one scan pixel to one of the screen's, and back. Zoomed in, two fingers on a
// touch screen or trackpad move the image, or a drag with Space held, so one finger or the mouse
// stays free for a tool that draws. With no such tool open, one finger moves the image too. The
// stage clips the image, and its bars and messages stay over it.
// Zooming is only a way of looking: it changes no setting, so nothing is measured or saved for it.
const ZOOM_OUT = { z: 1, x: 0, y: 0 };
// How far the image is zoomed from its fit, and how far its center is from the room's, in px.
const zoom = { ...ZOOM_OUT };
let fitSize = { width: 1, height: 1 };
let zoomedSize = "";  // the size of the image the zoom was set on
let scanScale = 4;    // scan pixels to one of the preview's, each way
const ZOOM_SNAP = 1.03;      // closer to the fit than this is the fit
const ZOOM_WHEEL = 0.01;     // zoom per wheel step, as an exponent
const ZOOM_MIN_GAIN = 1.15;  // a 100% view this close to the fit isn't worth a double click

// The room the image fits: the stage inside its padding, and where its center is on the page.
function stageBox() {
  const stage = $("stage"), s = getComputedStyle(stage), r = stage.getBoundingClientRect();
  const left = parseFloat(s.paddingLeft), top = parseFloat(s.paddingTop);
  const width = stage.clientWidth - left - parseFloat(s.paddingRight);
  const height = stage.clientHeight - top - parseFloat(s.paddingBottom);
  return { width, height, x: r.left + left + width / 2, y: r.top + top + height / 2 };
}
// The zoom that shows one scan pixel on one of the screen's, and the most there is.
const zoomFull = () => $("photo").naturalWidth * scanScale / devicePixelRatio / fitSize.width;
const zoomMax = () => Math.max(1, 2 * zoomFull());
// Sizes and moves the image for the zoom, kept within what there is to see: the image never
// leaves room beside it that it could fill.
function placeView(box = stageBox()) {
  const view = $("view");
  zoom.z = clamp(zoom.z, 1, zoomMax());
  const width = fitSize.width * zoom.z, height = fitSize.height * zoom.z;
  const reach = (size, room) => Math.max(0, (size - room) / 2);
  zoom.x = clamp(zoom.x, -reach(width, box.width), reach(width, box.width));
  zoom.y = clamp(zoom.y, -reach(height, box.height), reach(height, box.height));
  view.style.width = `${width}px`;
  view.style.height = `${height}px`;
  view.style.transform = `translate(${zoom.x}px, ${zoom.y}px)`;
  if (zoom.z > 1) wantDetail();
}
// Zooms to `z`, keeping the point of the image at `at` on the page where it is.
function zoomTo(z, at, eased = false) {
  const box = stageBox(), view = $("view");
  z = clamp(z, 1, zoomMax());
  if (z < ZOOM_SNAP) z = 1;
  const place = () => ({ width: view.style.width, height: view.style.height, transform: view.style.transform });
  const from = place(), ratio = z / zoom.z, x = at.x - box.x, y = at.y - box.y;
  Object.assign(zoom, { z, x: x - (x - zoom.x) * ratio, y: y - (y - zoom.y) * ratio });
  placeView(box);
  const to = place();
  if (eased) move(view, "zoom", { width: [from.width, to.width], height: [from.height, to.height], transform: [from.transform, to.transform] }, motion("--slide"), { after: wantDetail });
  else endMotion(view, "zoom");
}
// Moves the zoomed image's center to `x` and `y` px from the room's, as far as it goes.
function panView(x, y) {
  Object.assign(zoom, { x, y });
  endMotion($("view"), "zoom");
  placeView();
}
function zoomOut() {
  endMotion($("view"), "zoom");
  if (zoom.z === 1) return;
  Object.assign(zoom, ZOOM_OUT);
  placeView();
}
onDouble($("stage"), (e) => {
  if (!current || !e.target.closest("#view")) return;
  if (e.type === "dblclick" && comparedByMouse) return;
  const full = zoomFull();
  zoomTo(zoom.z > 1 ? 1 : full > ZOOM_MIN_GAIN ? full : zoomMax(), { x: e.clientX, y: e.clientY }, true);
});
// A pinch or an interrupted drag restores the previous draft.
function cancelDraftDrag() {
  if (!draftDrag) return;
  setDraftView(draftDrag.from);
  draftDrag = null;
  draftLayer.style.cursor = "";
}

// Two fingers on the stage pinch and move the image, wherever on it they land: the stage hears
// of them before the tool under them does, and ends what one finger had begun there. A tool
// starts nothing with a second finger.
const touches = new Map();  // the fingers on the stage, by pointer
let pinch = null;           // the zoom when two fingers came down, where between them, and how far apart
let fingerPan = null;       // one finger moving the zoomed image, as { pointer, x, y, from }, like panDrag
const fingers = () => {
  const [a, b] = [...touches.values()];
  return { at: { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 }, apart: Math.hypot(a.x - b.x, a.y - b.y) };
};
function touchesChanged() {
  if (touches.size === 2) {
    cancelDraftDrag();
    pinch = { ...zoom, ...fingers() };
  } else {
    pinch = null;
    if (zoom.z < ZOOM_SNAP) zoomOut();
  }
  // The one finger down, or the one left of a pinch, moves the zoomed image from where it is now,
  // unless it came down on a bar or a message.
  const [pointer, only] = touches.size === 1 ? [...touches][0] : [];
  fingerPan = only?.onImage && zoom.z > 1 && !toolDraws() ? { pointer, x: only.x, y: only.y, from: { x: zoom.x, y: zoom.y } } : null;
}
$("stage").addEventListener("pointerdown", (e) => {
  if (e.pointerType !== "touch") return;
  touches.set(e.pointerId, { x: e.clientX, y: e.clientY, onImage: !e.target.closest(".float") });
  touchesChanged();
}, true);
$("stage").addEventListener("pointermove", (e) => {
  const touch = touches.get(e.pointerId);
  if (!touch) return;
  Object.assign(touch, { x: e.clientX, y: e.clientY });
  if (fingerPan?.pointer === e.pointerId && current) {
    // A little movement during a hold mustn't pan or delay the sharp detail.
    if (compareHold?.pointer === e.pointerId) return;
    panView(fingerPan.from.x + e.clientX - fingerPan.x, fingerPan.from.y + e.clientY - fingerPan.y);
    return;
  }
  if (!pinch || !current) return;
  const now = fingers(), box = stageBox();
  const z = clamp(pinch.z * now.apart / Math.max(1, pinch.apart), 1, zoomMax()), ratio = z / pinch.z;
  // The point between the fingers stays between them as they move and spread.
  Object.assign(zoom, { z, x: now.at.x - box.x - (pinch.at.x - box.x - pinch.x) * ratio, y: now.at.y - box.y - (pinch.at.y - box.y - pinch.y) * ratio });
  endMotion($("view"), "zoom");
  placeView(box);
}, true);
for (const end of ["pointerup", "pointercancel"]) {
  // On the window: a finger that began on the stage can come up anywhere.
  addEventListener(end, (e) => { if (touches.delete(e.pointerId)) touchesChanged(); }, true);
}
// Fingers the page stops hearing of, as when the app goes to the background, are no longer down.
for (const type of ["blur", "visibilitychange"]) {
  addEventListener(type, () => {
    cancelDraftDrag();
    if (!touches.size) return;
    touches.clear();
    touchesChanged();
  });
}
// A trackpad's pinch comes as a wheel turn with Control held in some browsers and as a gesture in
// others, and its two-finger move as a plain wheel turn.
$("stage").addEventListener("wheel", (e) => {
  if (!current || $("view").hidden || e.target.closest(".float")) return;
  const lines = e.deltaMode === 1 ? 16 : 1;
  if (e.ctrlKey) {
    e.preventDefault();
    zoomTo(zoom.z * Math.exp(-e.deltaY * lines * ZOOM_WHEEL), { x: e.clientX, y: e.clientY });
  } else if (zoom.z > 1) {
    e.preventDefault();
    panView(zoom.x - e.deltaX * lines, zoom.y - e.deltaY * lines);
  }
}, { passive: false });
let gestureFrom = 0;  // the zoom a trackpad's pinch gesture began at; fingers on a screen are followed themselves
$("stage").addEventListener("gesturestart", () => { gestureFrom = touches.size ? 0 : zoom.z; });
$("stage").addEventListener("gesturechange", (e) => { if (gestureFrom && !touches.size && current) zoomTo(gestureFrom * e.scale, { x: e.clientX, y: e.clientY }); });
$("stage").addEventListener("gestureend", () => { gestureFrom = 0; });

// Space held with the pointer over the image turns a drag into a move of it, before any tool
// hears of the drag. Elsewhere Space keeps its own meaning, as on a button: over a bar or a
// message on the image too, and in a dialog.
let overStage = false, spaceHeld = false;
let panDrag = null;  // { pointer, x, y, from: where the image was }
$("stage").addEventListener("pointerenter", () => { overStage = true; });
$("stage").addEventListener("pointerleave", () => { overStage = false; });
function showPan() {
  if (panDrag) document.body.dataset.pan = "drag";
  else if (spaceHeld) document.body.dataset.pan = "";
  else delete document.body.dataset.pan;
}
document.addEventListener("keydown", (e) => {
  if (e.code !== "Space" || e.target.matches?.("input[type=text]") || document.querySelector("dialog[open], .float:hover")) return;
  if (!(overStage || spaceHeld)) return;
  e.preventDefault();
  spaceHeld = true;
  showPan();
}, true);
function releaseSpace() {
  spaceHeld = false;
  showPan();
}
document.addEventListener("keyup", (e) => { if (e.code === "Space") releaseSpace(); }, true);
addEventListener("blur", releaseSpace);
$("stage").addEventListener("pointerdown", (e) => {
  if (!spaceHeld || e.button !== 0 || e.pointerType === "touch" || panDrag) return;
  e.preventDefault();
  e.stopPropagation();
  panDrag = { pointer: e.pointerId, x: e.clientX, y: e.clientY, from: { x: zoom.x, y: zoom.y } };
  $("stage").setPointerCapture(e.pointerId);
  showPan();
}, true);
$("stage").addEventListener("pointermove", (e) => {
  if (panDrag?.pointer !== e.pointerId) return;
  panView(panDrag.from.x + e.clientX - panDrag.x, panDrag.from.y + e.clientY - panDrag.y);
});
for (const end of ["pointerup", "pointercancel", "lostpointercapture"]) {
  $("stage").addEventListener(end, (e) => {
    if (panDrag?.pointer !== e.pointerId) return;
    panDrag = null;
    showPan();
  });
}

// The preview has a quarter of the scan's pixels each way, which is all a fitted image shows and
// is quick to render while a slider moves. Zoomed past those pixels, the part in view comes from
// the full scan and lies over the preview, which shows meanwhile. It's asked for once the view
// and the settings have rested a moment, so a slider or a pinch never waits for it, and with some
// room around it, so a short move needs no new one.
const DETAIL_PAUSE_MS = 200;
const DETAIL_GAIN = 1.2;      // screen pixels to one of the preview's, from which the scan shows more
const DETAIL_MARGIN = 0.15;   // room around the part in view, as a share of it
const DETAIL_MAX_SIDE = 3200;
// The last sharper part of each kind, as { key, part, gain, url }: the preview it was made for,
// the part it covers and the gain it's sharp to. Each comparison keeps its own.
const details = { positive: null, negative: null, before: null };
let detailTimer = 0, detailLoading = false, detailAgain = false;
let detailResumeAt = 0;
// The sharper part made for the preview on screen, if there is one.
const detailNow = () => {
  const has = shownShot && !$("view").hidden && details[shownShot.kind];
  return has && has.key === shownShot.key ? has : null;
};
function wantDetail() {
  clearTimeout(detailTimer);
  detailTimer = setTimeout(loadDetail, Math.max(DETAIL_PAUSE_MS, detailResumeAt - performance.now()));
}
// Lays the sharper part made for the preview on screen over it, or hides the one that isn't.
function showDetail() {
  const detail = $("detail"), has = detailNow();
  detail.hidden = !has;
  if (!has) return;
  for (const [side, v] of [["left", has.part.x0], ["top", has.part.y0], ["width", has.part.x1 - has.part.x0], ["height", has.part.y1 - has.part.y0]]) detail.style[side] = `${v * 100}%`;
  if (detail.src !== has.url) detail.src = has.url;
}
async function loadDetail(retrying = false) {
  if (detailLoading) { detailAgain = true; return; }
  const shot = shownShot, view = $("view").getBoundingClientRect(), stage = $("stage").getBoundingClientRect();
  const gain = view.width * devicePixelRatio / $("photo").naturalWidth;
  // Only a zoomed image gets one: a fitted one is what sliders work on, and they mustn't wait for
  // the full scan. A running save has the engine, and the memory a full scan takes.
  if (!current || !shot || $("view").hidden || zoom.z === 1 || gain < DETAIL_GAIN || batch || motionTag($("view"), "zoom") != null) return;
  const seen = {
    x0: clamp((stage.left - view.left) / view.width, 0, 1), y0: clamp((stage.top - view.top) / view.height, 0, 1),
    x1: clamp((stage.right - view.left) / view.width, 0, 1), y1: clamp((stage.bottom - view.top) / view.height, 0, 1),
  };
  if (seen.x1 <= seen.x0 || seen.y1 <= seen.y0) return;
  const has = detailNow();
  const covered = has && has.part.x0 <= seen.x0 && has.part.y0 <= seen.y0 && has.part.x1 >= seen.x1 && has.part.y1 >= seen.y1;
  // Sharp enough for this zoom, or as sharp as the scan gets.
  if (covered && has.gain >= Math.min(gain, scanScale) / DETAIL_GAIN) return;
  const roomX = (seen.x1 - seen.x0) * DETAIL_MARGIN, roomY = (seen.y1 - seen.y0) * DETAIL_MARGIN;
  const part = { x0: Math.max(0, seen.x0 - roomX), y0: Math.max(0, seen.y0 - roomY), x1: Math.min(1, seen.x1 + roomX), y1: Math.min(1, seen.y1 + roomY) };
  const side = Math.max((part.x1 - part.x0) * view.width, (part.y1 - part.y0) * view.height) * devicePixelRatio;
  const pixels = Math.min(DETAIL_MAX_SIDE, Math.ceil(side));
  detailLoading = true;
  try {
    const res = await api("/api/detail", { ...shot.job, part, pixels });
    const url = await previewURL(res);
    if (shot !== shownShot || $("view").hidden) { URL.revokeObjectURL(url); return; }
    const kind = shot.kind, last = details[kind];
    details[kind] = { key: shot.key, part, gain: gain * pixels / side, url };
    showDetail();
    if (last) URL.revokeObjectURL(last.url);
  } catch (e) {
    // Leave the preview in place. Respect the engine's pause after a memory
    // warning, or try a transient failure once more while the view is still.
    if (e.retryAfter > 0) {
      detailResumeAt = performance.now() + e.retryAfter * 1000;
      wantDetail();
    } else if (!retrying && shot === shownShot && (!e.status || e.status >= 500)) {
      clearTimeout(detailTimer);
      detailTimer = setTimeout(() => loadDetail(true), 1000);
    }
  } finally {
    detailLoading = false;
    if (detailAgain) { detailAgain = false; wantDetail(); }
  }
}

const histCanvas = document.createElement("canvas");
// The share of the preview's pixels at one end that's worth a warning, and the share of the DNG's
// that's worth a line of its own.
const CLIP_SHOWN = 0.005, CLIP_STORED = 0.0005;
function histogram(img, storedClipped) {
  const w = Math.min(400, img.naturalWidth), h = Math.round(img.naturalHeight * w / img.naturalWidth);
  histCanvas.width = w; histCanvas.height = h;
  const ctx = histCanvas.getContext("2d", { willReadFrequently: true });
  ctx.drawImage(img, 0, 0, w, h);
  const px = ctx.getImageData(0, 0, w, h).data;
  const bins = [new Uint32Array(256), new Uint32Array(256), new Uint32Array(256)];
  let low = 0, high = 0;
  for (let i = 0; i < px.length; i += 4) {
    const r = px[i], g = px[i + 1], b = px[i + 2];
    bins[0][r]++; bins[1][g]++; bins[2][b]++;
    if (r <= 1 && g <= 1 && b <= 1) low++;
    if (r >= 254 || g >= 254 || b >= 254) high++;
  }
  const n = px.length / 4;
  const c = $("histogram"), g = c.getContext("2d");
  g.clearRect(0, 0, c.width, c.height);
  // Scale to the 99.5th percentile bin so a spike at 0 or 255 doesn't flatten the rest.
  const all = bins.flatMap((b) => Array.from(b.slice(1, 255))).sort((a, b) => a - b);
  const peak = Math.max(1, all[Math.floor(all.length * 0.995)]);
  g.globalCompositeOperation = "lighter";
  const colors = ["rgba(230,70,70,.85)", "rgba(70,200,90,.85)", "rgba(80,130,240,.85)"];
  bins.forEach((bin, k) => {
    g.fillStyle = colors[k];
    g.beginPath();
    g.moveTo(0, c.height);
    for (let x = 0; x < 256; x++) g.lineTo(x * c.width / 255, c.height - Math.min(1, bin[x] / peak) * c.height);
    g.lineTo(c.width, c.height);
    g.fill();
  });
  g.globalCompositeOperation = "source-over";
  const pct = (v) => `${(100 * v / n).toFixed(v / n < 0.01 ? 2 : 1)}%`;
  $("clip-low").querySelector(".clip-pct").textContent = pct(low);
  $("clip-high").querySelector(".clip-pct").textContent = pct(high);
  const lowOver = low / n > CLIP_SHOWN, highOver = high / n > CLIP_SHOWN, storedOver = storedClipped >= CLIP_STORED;
  $("clip-low").classList.toggle("over", lowOver);
  $("clip-high").classList.toggle("over", highOver);
  // The preview covers the view. DNG clipping is measured inside the crop
  // or measured area, so zero there says nothing about the rest of the view.
  $("stored").textContent = `${(storedClipped * 100).toFixed(2)}% of measured pixels beyond DNG range`;
  showHistRows(lowOver || highOver, storedOver);
}

ask("/api/version").then(({ version, commit }) => {
  const label = commit ? `${version} · ${commit}` : version;
  $("about-open").textContent = label;
  $("about-title").textContent = `Reversal ${label}`;
}).catch(() => {});
$("about-open").addEventListener("click", () => { $("about").showModal(); showNotices(); });
// Fills an element with a text the server serves, the first time it's opened.
function fillOnce(el, url) {
  if (!el.textContent) api(url).then((r) => r.text()).then((t) => { el.textContent = t; }).catch(() => {});
}
// An app carries the notices of what's built into it, and this is where they can be read.
// Each is fetched when it's opened.
let noticesShown = false;
async function showNotices() {
  if (noticesShown) return;
  noticesShown = true;
  try {
    const { notices } = await ask("/api/notices");
    $("about-notices").replaceChildren(...notices.map((name) => {
      const notice = document.createElement("details"), title = document.createElement("summary"), text = document.createElement("pre");
      title.textContent = name.replace(/\.txt$/, "");
      notice.append(title, text);
      notice.addEventListener("toggle", () => {
        fillOnce(text, `/api/notice?name=${encodeURIComponent(name)}`);
      });
      return notice;
    }));
  } catch {
    noticesShown = false;
  }
}
$("about-close").addEventListener("click", () => $("about").close());
$("about-details").addEventListener("toggle", () => fillOnce($("about-license"), "/api/license"));

$("choose-folder").disabled = !shell;
updateSaveButton();
setBusy(false);
showHistRows(false, false, { now: true });
for (const id of ["choose-folder", "start-open"]) $(id).addEventListener("click", () => toShell("chooseFolder"));

loadFiles().finally(() => toShell("ready"));
addEventListener("pagehide", saveOnExit);
