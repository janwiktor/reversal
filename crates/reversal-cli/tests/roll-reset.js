// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

const check = (ok, message) => { if (!ok) throw new Error(message); };
const waitFor = async (ready, message) => {
  for (const start = Date.now(); Date.now() - start < 8000;) {
    if (ready()) return;
    await new Promise((resolve) => setTimeout(resolve, 10));
  }
  throw new Error(message + " " + $("note-words").textContent);
};
const review = async () => {
  $("base-roll").click();
  $("roll-go").click();
  await waitFor(() => roll?.step === "review" && !$("roll-go").disabled, "Review missing");
};
const apply = async (count) => {
  $("roll-go").click();
  await waitFor(() => !roll && noteSource === rollSummary, "Not applied");
  check(frames.filter((f) => f.matched).length === count, "Wrong match count");
};
const words = () => $("note").hidden ? "" : $("note-words").textContent;
const pressed = (id) => $(id).getAttribute("aria-pressed") === "true";
const left = { x0: 0, x1: 0.3, y0: 0, y1: 1 };
const right = { ...left, x0: 0.7, x1: 1 };
await waitFor(() => current && !opening, "Opening");
await setHint("base", left);
adj().exposure = 15;
await open("b.dng");
await setHint("base", right);
await open("c.dng");
await setHint("base", left);
await review();
await apply(3);
await open("a.dng");
check(pressed("base-matched") && !$("reset-roll").hidden, "Reset unavailable on a matched roll");

// A new match replaces the last one, also on frames outside its selection.
selected.add("a.dng");
selected.add("b.dng");
await review();
check($("roll-body").textContent.includes("1 frame outside"), "Replacement scope missing");
await apply(2);
await open("c.dng");
check($("base-matched").hidden && sameRect(hints().base, left), "Old match survived outside new selection");
selected.clear();
selected.add("c.dng");
$("reset-roll").click();
check(roll.step === "reset" && $("roll-body").textContent.includes("entire roll"), "No reset confirmation");
$("roll-cancel").click();
check(!roll && frames.filter((f) => f.matched).length === 2, "Cancel reset the match");
$("reset-roll").click();
await apply(0);
await open("b.dng");
check($("reset-roll").hidden && $("base-matched").hidden && sameRect(hints().base, right), "Reset missed a frame");
await open("a.dng");
check(sameRect(hints().base, left) && adj().exposure === 15, "Reset lost edits");

// Under Roll the matched value stays when the picture turns, and Reset doesn't bring that up.
const straighten = async (angle) => { straightenMoved(angle); await measureStraightened(); };
const asked = () => noteAction === showAreas && words() === "Check film base after straightening";
selected.clear();
await review();
await apply(3);
dismissNote();
await straighten(4);
$("reset-roll").click();
await apply(0);
check(words() === "Film base matching reset" && sameRect(hints().base, left), "Reset lost the sample");
dismissNote();
check(!noteAction && !pendingNotes.size && !current.pendingBaseWarning, "Reset kept a reminder from under Roll");
await straighten(0);
check(asked(), "The sample lost its reminder after Reset");
dismissNote();

// A frame that goes back to a guessed film base says so once the result is read.
$("base-auto").click();
await lastMeasure;
await open("a.dng");
selected.clear();
await review();
check(roll.readings[0].source === "unsure" && !roll.ticked.has("a.dng"), "An estimate counted as a reference");
await apply(3);
check($("base-warning").hidden, "A matched frame still warned about its own film base");
$("reset-roll").click();
await apply(0);
check(words() === "Film base matching reset", "Missing reset result");
dismissNote();
check(words() === "No film base detected. Using estimated values", "Reset hid the missing film base");
dismissNote();

// The answer to Reset gets lost, and then progress does. Old settings stay locked until the page
// knows how it ended.
await review();
await apply(3);
dismissNote();
const originalFetch = window.fetch;
let lost = 0, unlocked = false;
window.fetch = async (url, options) => {
  if ((url !== "/api/roll/reset" && url !== "/api/export/status") || lost === 2) return originalFetch(url, options);
  unlocked ||= !roll || !$("roll-flow").open || !changingRoll(batch) || !!undoLabel();
  if (++lost === 1) await originalFetch(url, options);
  throw new TypeError("Load failed");
};
$("reset-roll").click();
$("roll-go").click();
await waitFor(() => !roll && noteSource === rollSummary, "Resetting");
window.fetch = originalFetch;
check(lost === 2 && !unlocked, "An unknown outcome unlocked the frame");
check(words() === "Film base matching reset" && $("base-matched").hidden && $("reset-roll").hidden, "Lost the result");
edit("Exposure", () => { adj().exposure = 25; });
await autosave();
await loadFiles();
check(!frames.some((f) => f.matched), "An edit brought the match back");
dismissNote();

// If the engine restarts, nothing tells how Reset ended.
roll = { step: "resetting", id: "before the restart" };
batch = { task: "roll-reset", running: true, active: [] };
showRollDialog();
followBatch();
await waitFor(() => !roll && noteSource === rollSummary, "The dialog stayed open");
check(words() === "Could not confirm the film base reset.", "Missing warning");
