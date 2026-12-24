// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

const check = (ok, message) => { if (!ok) throw new Error(message); };
const waitFor = async (ready) => {
  while (!ready()) await new Promise((resolve) => setTimeout(resolve, 10));
};
const key = (key, target = draftLayer) => target.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
// Synthetic pointers have no OS capture. Deliver their moves to the layer ourselves.
draftLayer.setPointerCapture = () => {};
const pointer = (type, x, y, target = draftLayer) => {
  const b = $("view").getBoundingClientRect();
  target.dispatchEvent(new PointerEvent(type, {
    pointerId: 1, bubbles: true, clientX: b.left + b.width * x, clientY: b.top + b.height * y,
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
check(box("straighten-val").top < box("straighten").top, "Angle should be above track");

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
key("ArrowRight", document.querySelector(".draft-h.w"));
check(draft.x0 > moved.x0 && draft.x1 === moved.x1, "Focused edge did not move alone");
check(latestMeasure === measurement && settingsKey(current.settings) === initial, "Draft changed the conversion");
await save([current.file]);
check(!batch && tool === "area", "Save bypassed confirmation");
const accepted = draft;
key("Enter");
await lastMeasure;
check(!tool && sameRect(accepted, hints().analysis), "Enter lost the adjustment");
check(sameRect(adj().crop, current.settings.estimate.area), "Measured crop did not follow confirmation");
await start("area");
check(sameRect(draft, accepted), "Custom did not reopen the sample");
key("ArrowLeft");
$("tool-cancel").click();
check(sameRect(hints().analysis, accepted), "Cancel changed the sample");
undo();
check(settingsKey(current.settings) === initial, "Adjusting the sample took more than one undo");

// Supply a known patch and a failed detection independently of the tiny test scan.
const found = current.baseFound, originalBase = current.settings.estimate.base_area;
const patch = { x0: 0.8, x1: 0.83, y0: 0.1, y1: 0.9 };
current.baseFound = true;
current.settings.estimate.base_area = patch;
await start("base");
check(sameRect(draft, patch) && !$("draft-box").hidden && !$("tool-done").disabled,
  "Custom did not start with the detected film base");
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
