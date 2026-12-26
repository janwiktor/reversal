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
  $("roll-go").focus();
  $("roll-go").click();
  await waitFor(() => roll?.step === "review" && !$("roll-go").disabled, "Review missing");
};
const apply = async (count) => {
  $("roll-go").click();
  await waitFor(() => !roll && noteSource === rollSummary, "Not applied");
  check(words() === `Film base matched across ${count} frames`, "Missing match result");
};
const words = () => $("note").hidden ? "" : $("note-words").textContent;
const pressed = (id) => $(id).getAttribute("aria-pressed") === "true";
const left = { x0: 0, x1: 0.3, y0: 0, y1: 1 };
const right = { ...left, x0: 0.7, x1: 1 };
await waitFor(() => current && !opening, "Opening");
check($("base-matched").hidden, "Roll visible before matching");
await setHint("base", left);
adj().exposure = 15;
await open("b.dng");
await setHint("base", right);
await open("c.dng");
await setHint("base", left);
await review();

// Frames with custom samples get the match too, and one of them can be the only reference.
check(document.activeElement === $("roll-title"), "The review lost focus");
const boxes = [...$("roll-table").querySelectorAll("input")];
check(boxes.length === 3 && boxes.every((box) => box.checked), "Custom samples missing");
for (const box of boxes) box.click();
check($("roll-go").disabled, "Applied without a reference");
boxes[1].click();
await waitFor(() => !$("roll-go").disabled, "One reference should suffice");
check($("roll-result").textContent === "Based on 1 frame" && $("roll-go").textContent === "Apply to 3 frames",
  "References changed the recipients");
const more = $("roll-table").querySelector("button");
check(!more.hidden && more.textContent.includes("+"), "Missing signed channel difference");
more.click();
check(!more.nextElementSibling.hidden && !boxes[0].checked, "Explanation changed the vote");
const matched = roll.readings[1].base_rgb;
await apply(3);
status("Could not save settings", { stay: true });
dismissNote();
check(words() === "Film base matched across 3 frames", "Another message lost the match result");
dismissNote();
await open("a.dng");
check(pressed("base-matched") && !shownBase() && !hints().base, "Custom took precedence over the match");
// Dividing out the exposure gain and multiplying it back can round a channel by one f32 step.
check(matched.every((v, i) => Math.abs(hints().base_rgb[i] - v) <= v * 2 ** -23),
  "Roll did not use the selected reference");
check(adj().exposure === 15, "Match lost adjustments");
$("base-draw").click();
check(sameRect(draft, left), "Custom rectangle lost");
$("tool-cancel").click();
check(pressed("base-matched"), "Cancel changed the source");
$("base-auto").click();
await lastMeasure;
await open("a.dng");
check(pressed("base-auto") && !$("base-matched").hidden, "Detect discarded Roll");
check(!$("base-warning").hidden, "Detect hid the missing film base");
// Even on a frame with clear film, returning to Roll detects nothing.
const originalFetch = window.fetch;
window.fetch = async (url, options) => {
  const response = await originalFetch(url, options);
  return url === "/api/estimate" ? Response.json({ ...await response.json(), baseFound: true }) : response;
};
$("base-matched").click();
await lastMeasure;
window.fetch = originalFetch;
check(pressed("base-matched") && $("base-warning").hidden, "Could not return to Roll");
check(words() !== "Film base detected", "Roll was reported as a detection");
undo();
check(pressed("base-auto"), "Undo failed to restore Detect");
$("base-matched").click();
await lastMeasure;

// The match never votes in a new one. The sample under it does.
await review();
check(roll.readings.every((r) => r.source === "picked") && roll.readings[0].base_rgb[0] > matched[0],
  "A previous match voted again");
$("roll-cancel").click();

// Straightening asks to check a custom sample only while it's in use. Under Roll the matched
// value stays.
const straighten = async (angle) => { straightenMoved(angle); await measureStraightened(); };
const asked = () => noteAction === showAreas && words() === "Check film base after straightening";
const shared = settingsKey(current.settings.estimate.base_rgb);
await straighten(2);
check(pressed("base-matched") && settingsKey(current.settings.estimate.base_rgb) === shared, "Straightening changed the matched film base");
check(!asked(), "Asked to check a sample that isn't in use");
await setHint("base", left);
await straighten(3);
check(!$("base-matched").hidden && asked(), "Custom on a matched frame lost its reminder");
dismissNote();
$("base-matched").click();
await lastMeasure;

// A sample drawn on a matched frame is kept under Roll, but not one that couldn't be measured.
await setHint("base", left);
$("base-matched").click();
await lastMeasure;
$("base-draw").click();
check(sameRect(draft, left), "Roll forgot the sample drawn since matching");
$("tool-cancel").click();
window.fetch = (url, options) => url === "/api/estimate"
  ? Promise.resolve(Response.json({ error: "Out of memory" }, { status: 500 })) : originalFetch(url, options);
await setHint("base", right);
window.fetch = originalFetch;
check(pressed("base-matched") && sameRect(current.settings.roll.custom, left), "A failed measurement replaced the sample");

// Even if no frame has clear film, the review allows an explicit estimate.
const estimated = frames.map((f) => ({
  file: f.name, source: "unsure", base_rgb: [0.2, 0.3, 0.4],
  picture: [0.3, 0.3, 0.4], capture: { shutter_s: 0.25, iso: 100, f_number: 8 },
}));
roll = { step: "review", readings: estimated, ticked: new Set(estimated.map((r) => r.file)) };
showRollDialog();
await voteRoll();
check(!$("roll-go").disabled && $("roll-go").textContent === "Apply estimate to 3 frames" &&
  !$("roll-warning").hidden, "The estimate was unavailable or unexplained");

// Differences go as soon as only estimates are checked, before the engine answers.
estimated[0] = { ...estimated[0], source: "detected", base_rgb: [0.4, 0.3, 0.4] };
await voteRoll();
const flagged = () => $("roll-table").querySelectorAll("button:not([hidden])").length;
check(flagged(), "Missing differences");
window.fetch = () => new Promise(() => {});
roll.ticked.delete(estimated[0].file);
voteRoll();
check(!flagged() && $("roll-go").textContent === "Apply estimate to 3 frames", "Differences outlived their match");
window.fetch = originalFetch;
$("roll-cancel").click();
