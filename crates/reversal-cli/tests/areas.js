// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

const check = (ok, message) => { if (!ok) throw new Error(message); };
const waitFor = async (ready) => {
  while (!ready()) await new Promise((resolve) => setTimeout(resolve, 10));
};
const key = (key, target = draftLayer) => target.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
// Synthetic pointers have no OS capture. Deliver their moves to the layer ourselves.
draftLayer.setPointerCapture = () => {};
const pointer = (type, x, y, target = draftLayer, pointerId = 1) => {
  const b = $("view").getBoundingClientRect();
  target.dispatchEvent(new PointerEvent(type, {
    pointerId, pointerType: "touch", bubbles: true, clientX: b.left + b.width * x, clientY: b.top + b.height * y,
  }));
};
const draw = (x, y, u, v) => {
  pointer("pointerdown", x, y);
  pointer("pointermove", u, v);
  pointer("pointerup", u, v);
};
const start = async (name) => {
  $(name + "-draw").click();
  await waitFor(() => !draftLayer.hidden && !rendering);
};
await waitFor(() => current && !opening);
check(!$("crop-tools").offsetWidth, "Wide window opened with Crop expanded");
$("crop-open").click();
// On touch screens the thumb stacks above the value field. While the drawer
// slides out, even that thumb must pass behind the top row.
const slide = $("bar").getAnimations()[0];
check(slide || stillMotion.matches, "Crop drawer did not animate");
if (slide) {
  slide.pause();
  slide.currentTime = 0;
  const range = $("straighten");
  range.style.zIndex = "1";
  const track = range.getBoundingClientRect();
  const top = document.elementFromPoint(track.left + track.width / 2, track.top + track.height / 2);
  check(!top.closest("#crop-tools"), "Straighten showed through the top bar");
  range.style.zIndex = "";
}
endMotion($("bar"), "size", true); // Offscreen WebKit can suspend animations.
const box = (id) => $(id).getBoundingClientRect();
check(box("crop-draw").right < box("rotate").left && box("rotate").right < box("flip").left &&
  box("flip").right < box("straighten").left, "Drawer tools out of order");
// The angle sits above the right end of the track, as near as in the side panel, and the track is
// level with the buttons.
const midY = (rect) => rect.top + rect.height / 2;
const panelSlider = () => ({ height: box("exposure-val").height, width: box("exposure-val").width, gap: midY(box("exposure")) - midY(box("exposure-val")) });
const checkStraighten = (rect, panel, where) => {
  const angle = rect("straighten-val"), slider = rect("straighten");
  check(angle.height === panel.height && angle.width < 60 && Math.abs(angle.right - slider.right) < 1,
    "Angle should be a small field at the track's right end " + where);
  check(Math.abs(midY(slider) - midY(angle) - panel.gap) < 1, "Angle is not as near the track as in the side panel " + where);
  for (const id of ["rotate", "flip"]) {
    check(Math.abs(midY(slider) - midY(rect(id))) < 1, "Straighten track is not level with " + id + " " + where);
  }
};
checkStraighten(box, panelSlider(), "in the drawer");

$("crop-frame").click();
const initial = settingsKey(current.settings);
await start("crop");
draw(0.01, 0.01, 0.9, 0.9);
check(tool === "crop" && !sameRect(draft, adj().crop), "Crop release should leave a draft");
key("Escape");
check(!tool && settingsKey(current.settings) === initial, "Escape applied the crop");
setAreaPercent(70, true);
await lastMeasure;
await start("area");
check(sameRect(draft, current.settings.estimate.area) && Math.abs(draft.x0 - 0.15) < 1e-6,
  "Custom ignored the chosen center size");
check(!sampleChanged(), "Opening the chosen center size blocked Save");
key("ArrowRight");
$("tool-cancel").click();
check(!hints().analysis && hints().area_percent === 70, "Cancel replaced the chosen center size");
await start("area");
$("tool-done").click();
await lastMeasure;
check(sameRect(hints().analysis, centerArea()), "Done did not accept the starting rectangle as custom");
undo();
undo();
const measurement = latestMeasure;
await start("area");
const centered = current.settings.estimate.area;
check(sameRect(draft, centered) && !$("draft-box").hidden && !$("tool-done").disabled,
  "Custom did not start with the centered rectangle");
draw(0.01, 0.2, 0.9, 0.2);
check(sameRect(draft, centered), "A line replaced the centered rectangle");
draw(0.01, 0.2, 0.9, 0.8);
check(tool === "area" && !$("tool-done").disabled && !$("draft-box").hidden, "Release lost the draft");
const first = draft;
pointer("pointerdown", 0.5, 0.5, $("draft-box"));
pointer("pointerup", 0.55, 0.55);
check(draft.x0 > first.x0 && draft.y0 > first.y0, "Drag inside did not move the sample");
const moved = draft;
pointer("pointerdown", 0.95, 0.85, document.querySelector(".draft-h.se"));
pointer("pointermove", 0.7, 0.6);
check(draft.x1 < moved.x1 && draft.y1 < moved.y1, "Corner did not resize");
pointer("pointercancel", 0.7, 0.6);
check(sameRect(draft, moved), "Interrupted resize changed the sample");
pointer("pointerdown", 0.5, 0.5, $("draft-box"));
pointer("pointermove", 0.48, 0.45);
pointer("pointerdown", 0.8, 0.5, draftLayer, 2);
check(pinch && !draftDrag && sameRect(draft, moved), "Pinch kept a one-finger edit");
pointer("pointerup", 0.8, 0.5, draftLayer, 2);
pointer("pointerup", 0.48, 0.45);
key("ArrowRight", document.querySelector(".draft-h.w"));
check(draft.x0 > moved.x0 && draft.x1 === moved.x1, "Focused edge did not move alone");
check(latestMeasure === measurement && settingsKey(current.settings) === initial, "Draft changed the conversion");
status("Using defaults", { stay: true, source: open });
await save([current.file]);
check(!batch && tool === "area", "Save bypassed confirmation");
check($("note-words").textContent === "Choose Done or Cancel before saving", "Missing sample decision");
const accepted = draft;
key("Enter");
await lastMeasure;
endMotion($("note"), "fade", true);
check($("note").hidden, "Accepting the area left a prompt or confirmation");
check(!tool && sameRect(accepted, hints().analysis), "Enter lost the adjustment");
check(sameRect(adj().crop, current.settings.estimate.area), "Measured crop did not follow confirmation");
await start("area");
check(sameRect(draft, accepted), "Custom did not reopen the sample");
key("ArrowLeft");
$("tool-cancel").click();
check(sameRect(hints().analysis, accepted), "Cancel changed the sample");
undo();
check(settingsKey(current.settings) === initial, "Adjusting the sample took more than one undo");

// Only a custom film base needs a reminder when the picture turns under it.
const straighten = async (angle) => {
  straightenMoved(angle);
  await measureStraightened();
  endMotion($("note"), "fade", true);
};
for (const customArea of [false, true]) {
  if (customArea) await setHint("analysis", accepted);
  dismissNote();
  await straighten(1);
  check($("note").hidden, "Straightening without a custom base left a confirmation");
  undo();
  if (customArea) undo();
}

// A slow measurement keeps progress until it ends. Undo cancels it immediately,
// and even a late reply cannot bring back the message.
const fetchMeasurement = window.fetch;
let reply;
window.fetch = (url, options) => url === "/api/estimate"
  ? new Promise((resolve) => { reply = () => resolve(Response.json({
      estimate: current.settings.estimate, baseFound: current.baseFound, filmDetected: current.filmDetected,
    })); })
  : fetchMeasurement(url, options);
for (const cancel of [false, true]) {
  straightenMoved(2);
  const pending = measureStraightened();
  check($("note").hidden, "Progress flashed on a quick measurement");
  await waitFor(() => !$("note").hidden && $("note-words").textContent === "Measuring…");
  if (cancel) undo();
  reply();
  await pending;
  endMotion($("note"), "fade", true);
  check($("note").hidden, "Stale progress after measuring");
  if (!cancel) undo();
}
window.fetch = fetchMeasurement;

// Supply a known patch and a failed detection independently of the tiny test scan.
const found = current.baseFound, originalBase = current.settings.estimate.base_area;
const patch = { x0: 0.8, x1: 0.83, y0: 0.1, y1: 0.9 };
current.baseFound = true;
current.settings.estimate.base_area = patch;
await start("base");
check(sameRect(draft, patch) && !$("draft-box").hidden && !$("tool-done").disabled,
  "Custom did not start with the detected film base");
check(!sampleChanged(), "Opening the detected patch blocked Save");
key("ArrowLeft");
check(draft.x0 < patch.x0 && !hints().base, "The detected patch was not adjustable");
key("Escape");
check(!hints().base && sameRect(current.settings.estimate.base_area, patch), "Escape changed detection");
hints().base_rgb = [0.2, 0.3, 0.4];
await start("base");
check(!shownBase() && sameRect(draft, patch), "A roll value hid the local starting patch or showed a false outline");
key("Escape");
hints().base_rgb = null;
current.baseFound = false;
await start("base");
check(!draft && $("tool-done").disabled, "A guessed film base became a sample");
current.baseFound = found;
current.settings.estimate.base_area = originalBase;
setDraftView({ x0: 0, x1: 0.15, y0: 0.2, y1: 0.8 });
const step = 6 / box("view").width;
pointer("pointerdown", -2 * step, 0.5, document.querySelector(".draft-h.w"));
pointer("pointerup", -step, 0.5);
check(Math.abs(draft.x0 - step) < step / 4, "Handle lagged behind a finger outside the scan");
draw(0.1, 0.2, 0.1, 0.8);
check(Math.abs(draft.x1 - draft.x0 - 0.005) < 1e-6 && !hints().base, "Thin sample widened or applied on release");
const edge = (side) => document.querySelector(".draft-h." + side).getBoundingClientRect();
check(edge("w").right <= edge("e").left, "Thin sample handles overlap");
const strip = draft;
$("rotate").click();
$("flip").click();
check(sameRect(draft, strip), "Orientation changed scan coordinates");
$("tool-done").click();
await lastMeasure;
check(!tool && sameRect(hints().base, strip), "Done lost the film base");
endMotion($("note"), "fade", true);
check($("note").hidden, "Custom film base left a confirmation");
await start("base");
check(sameRect(draft, strip), "Custom did not reopen the film base");
key("ArrowUp");
undo();
check(!tool && sameRect(hints().base, strip), "Undo should cancel the draft first");
$("show-areas").click();
await waitFor(() => $("overlay").querySelectorAll("rect.base, rect.area, rect.crop").length === 3);
const stroke = (name) => getComputedStyle($("overlay").querySelector("rect." + name));
for (const name of ["crop", "area", "base"]) check(stroke(name).strokeDasharray !== "none", name + " is solid");
check(stroke("area").strokeDashoffset !== stroke("crop").strokeDashoffset, "Coincident outlines hide each other");

// Leave space for the last word but not the dot, as on a narrow phone.
const legend = $("tool-text");
const cropDot = legend.querySelector(".dot.crop");
legend.style.width = "max-content";
const firstLine = cropDot.getBoundingClientRect();
legend.style.width = `${firstLine.left - box("tool-text").left}px`;
const labelRange = document.createRange();
labelRange.selectNodeContents(cropDot.previousSibling);
const lastLine = Array.from(labelRange.getClientRects()).at(-1);
const wrappedDot = cropDot.getBoundingClientRect();
check(wrappedDot.top > firstLine.top && wrappedDot.top >= lastLine.top && wrappedDot.bottom <= lastLine.bottom,
  "The crop dot wrapped without its label");
legend.style.width = "";

// An unchanged angle needs no check. A drag gives one reminder on release.
dismissNote();
await straighten(adj().straighten);
check($("note").hidden, "Same angle asked to check the film base");
await start("crop");
key("ArrowRight");
const cropDraft = draft;
const range = $("straighten");
pointer("pointerdown", 0.5, 0.5, range);
straightenMoved(1);
straightenMoved(2);
check(!noteAction, "Reminder appeared during a drag");
pointer("pointerup", 0.5, 0.5, range);
await lastMeasure;
check(tool === "crop" && $("note").getAttribute("role") === "status" &&
  $("note-words").textContent === "Check film base after straightening" &&
  !$("note-action").hidden && $("note-action").textContent === "Show areas", "Missing film base reminder");
$("note-action").click();
check(tool === "show" && sameRect(adj().crop, cropDraft) && !noteAction, "Show areas lost the open crop");
await straighten(3);
$("base-draw").click();
check(!noteAction && tool === "base", "Reminder could replace a new sample draft");
key("Escape");
await straighten(4);
undo();
check(!noteAction, "Undo left a stale reminder");

// A late Detect result can seed the editor, but must never replace a new drawing.
const fetchScan = window.fetch;
window.fetch = (url, options) => url === "/api/estimate"
  ? Promise.resolve(Response.json({ estimate: { ...current.settings.estimate, base_area: patch },
      baseFound: true, filmDetected: current.filmDetected }))
  : fetchScan(url, options);
await setHint("base", null);
check($("note-words").textContent === "Film base detected", "Detect did not confirm a usable sample");
undo();
check(noteSource !== measure, "Undo left the Detect confirmation over a custom sample");
for (const editFirst of [false, true]) {
  const detecting = setHint("base", null);
  $("base-draw").click();
  check(!draft, "Detect reused the old manual patch");
  if (editFirst) draw(0.1, 0.1, 0.3, 0.8);
  const expected = editFirst ? draft : patch;
  await detecting;
  check($("base-warning").hidden, "A detected patch showed a warning");
  check(sameRect(draft, expected), "Detect lost the starting patch or replaced a drawing");
  key("Escape");
  undo();
}
// An explicit sample drawn at the new angle supersedes the pending check.
straightenMoved(5);
const turning = measureStraightened();
await setHint("base", { x0: 0.1, y0: 0.1, x1: 0.2, y1: 0.3 });
await turning;
check(!noteAction, "Asked to check a sample drawn after straightening");
undo();
window.fetch = fetchScan;

// Exercise the touch layout in the desktop web view, including real hit testing.
const enableTouch = (sheet) => {
  for (const rule of sheet.cssRules) {
    if (rule.media?.mediaText === "(any-pointer: coarse)") rule.media.mediaText = "all";
  }
};
enableTouch(document.styleSheets[0]);
checkStraighten(box, panelSlider(), "in the touch drawer");
$("stage").style.transition = "none";
await start("base");
fit();
const hit = (x, y) => document.elementFromPoint(x, y);
const track = box("straighten"), angleY = midY(box("straighten-val"));
check(hit(track.right - 10, angleY) === $("straighten-val"), "The angle field is covered");
hit(track.left + track.width / 2, angleY).click();
check(document.activeElement === $("straighten-val"), "The line above the track should edit the angle");
$("straighten-val").blur();
setDraftView({ x0: 0, x1: 0.005, y0: 0.1, y1: 0.9 });
const vertical = box("draft-box");
check(edge("nw").left >= box("stage").left - 1, "Stage clipped a corner at the scan edge");
check(hit(vertical.left + 12, vertical.top + vertical.height / 4) === $("draft-box"),
  "A finger on the vertical strip would resize it instead of moving it");
check(hit(vertical.left + 12, vertical.top + vertical.height / 2)?.dataset.edge === "e",
  "The edge marker lost its resize target");
setDraftView({ x0: 0.1, x1: 0.9, y0: 0, y1: 0.005 });
const horizontal = box("draft-box");
check(edge("nw").top >= box("toolbar").bottom - 1, "Tool bar covered a corner");
check(hit(horizontal.left + horizontal.width / 4, horizontal.top + 12) === $("draft-box"),
  "A finger on the horizontal strip would resize it instead of moving it");

// Compare the phone's angle field with a standard slider, including at the end of the track.
const phone = document.createElement("iframe");
phone.height = 800;
phone.style.border = "0";
document.body.append(phone);
const page = phone.contentDocument;
const link = document.querySelector('link[rel="stylesheet"]').cloneNode();
await new Promise((resolve, reject) => {
  link.onload = resolve;
  link.onerror = reject;
  page.head.append(link);
});
enableTouch(link.sheet);
page.body.dataset.mode = "crop";
page.body.dataset.frames = "closed";
page.body.append($("crop-tools").cloneNode(true));
const panel = panelSlider();
const rect = (id) => page.getElementById(id).getBoundingClientRect();
page.getElementById("straighten").value = 10;
for (const width of [320, 393, 430]) {
  phone.width = width;
  check(phone.clientWidth === width, "Phone viewport did not resize");
  checkStraighten(rect, panel, "at " + width + "px");
  const angle = rect("straighten-val"), slider = rect("straighten");
  check(angle.width === panel.width && angle.right <= width, "Straighten should show a standard value field at " + width + "px");
  check(page.elementFromPoint(slider.left + slider.width / 2, midY(angle)).closest("label")?.htmlFor === "straighten",
    "The line above the track should edit the angle at " + width + "px");
  // At +10° the thumb's touch area reaches the number. Each must still answer where it shows.
  const thumbX = slider.right - slider.height / 2;
  check(page.elementFromPoint(angle.left + angle.width / 2, midY(angle)) === page.getElementById("straighten-val"),
    "The thumb took a tap on the angle at " + width + "px");
  for (const y of [-7, 0, 9]) {
    check(page.elementFromPoint(thumbX, midY(slider) + y) === page.getElementById("straighten"),
      "The angle field covered the thumb at " + width + "px");
  }
}
phone.remove();

// The small test scan has no clear film. The warning must be visible without
// scrolling a phone-height Setup panel, or opening Setup when it's tucked away.
key("Escape");
$("dock").style.maxHeight = "248px";
const warned = () => !$("base-warning").hidden && box("base-warning").height > 0 &&
  box("base-warning").top >= box("dock").top && box("base-warning").bottom <= box("dock").bottom;
const warnedOverImage = () => !$("note").hidden &&
  $("note-words").textContent === "No film base detected. Using estimated values";
await open("b.dng");
check(!current.baseFound && warned() && warnedOverImage(), "No visible warning on opening a scan without clear film");
const icon = box("base-warning");
const measuredTop = box("l-area").top;
check(icon.right <= box("base-auto").left && icon.left >= box("base-label").right &&
  hit(icon.right - 42, icon.top + 1) === $("base-warning"), "Warning target too small or overlaps Detect");
$("note-dismiss").click();
endMotion($("note"), "fade", true);
check(warned() && !warnedOverImage(), "Dismissing the warning should leave its icon");
$("base-warning").click();
check(warnedOverImage() && $("note").getAttribute("role") === "alert", "Icon did not restore the warning");
hints().base_rgb = [0.2, 0.3, 0.4];
syncControls();
endMotion($("note"), "fade", true);
check($("base-warning").hidden && !warnedOverImage(), "A roll base left a warning about detection");
check(box("l-area").top === measuredTop, "Warning shifted the controls");
hints().base_rgb = null;
syncControls();
$("base-warning").click();
await start("base");
endMotion($("note"), "fade", true);
check($("base-warning").hidden && !warnedOverImage(), "The warning covered the sample editor");
key("Escape");
check(warned(), "Cancel did not restore the warning icon");
await start("base");
draw(0.1, 0.1, 0.2, 0.8);
$("tool-done").click();
await lastMeasure;
check(hints().base && $("base-warning").hidden, "Custom left a warning about detection");
$("base-auto").click();
await lastMeasure;
check(!hints().base && warned() && warnedOverImage(), "Detect reported success on a guessed film base");
undo();
endMotion($("note"), "fade", true);
check(hints().base && $("base-warning").hidden && !warnedOverImage(), "Undo left a stale warning");
$("setup").style.display = "none";
await open("a.dng");
await open("b.dng");
endMotion($("note"), "fade", true);
check(!warnedOverImage(), "Opening a saved custom base warned about detection");
$("base-auto").click();
await lastMeasure;
await open("a.dng");
await open("b.dng");
check(warnedOverImage(), "A hidden Setup panel swallowed the warning");

// A save result or an interrupted save can outlast the frame it started on.
for (const message of ["Saved a-positive.dng", "Saved 1 of 2 DNGs\nb.dng: Storage full"]) {
  await open("a.dng");
  status(message, { source: batchSummary, retain: true });
  await open("b.dng");
  await waitFor(() => !rendering);
  check(noteSource === batchSummary, "The film base warning displaced a save result");
  dismissNote();
  check(warnedOverImage(), "A save result swallowed the next frame's warning");
  dismissNote();
}
unfinished = ["a.dng"];
offerRest();
await open("b.dng");
await waitFor(() => !rendering);
check(offerShown, "Opening a frame displaced Resume");
dismissNote();
check(warnedOverImage(), "Resume swallowed the frame's warning");
dismissNote();
await setHint("base", patch);
offerRest();
await setHint("base", null);
check(offerShown, "Detect displaced Resume");
dismissNote();
check(warnedOverImage(), "Resume swallowed the warning after Detect");
offerRest();
await setHint("base", patch);
undo();
check(offerShown && current.pendingBaseWarning, "Undo lost the deferred warning");
await setHint("base", patch);
dismissNote();
check(!current.pendingBaseWarning && !warnedOverImage(), "A custom sample left a deferred warning");

// Only the latest frame can still have a warning when the save clears.
offerRest();
await open("a.dng");
await setHint("base", null);
await open("b.dng");
dismissNote();
check(!warnedOverImage(), "A queued warning followed us to a frame with a custom base");

await setHint("base", null);
check(warnedOverImage(), "Missing warning before switching frames");
await open("missing.dng");
endMotion($("note"), "fade", true);
check(!current && $("base-warning").hidden && !warnedOverImage(),
  "A failed open left the previous frame's film base warning");
