// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

const check = (ok, message) => { if (!ok) throw new Error(message); };
const waitFor = async (ready) => {
  while (!ready()) await new Promise((resolve) => setTimeout(resolve, 10));
};
const shown = (kind) => waitFor(() => shownShot?.kind === kind && !rendering);
const pixels = () => {
  const image = $("photo"), canvas = document.createElement("canvas");
  canvas.width = image.naturalWidth;
  canvas.height = image.naturalHeight;
  const ctx = canvas.getContext("2d");
  ctx.drawImage(image, 0, 0);
  return ctx.getImageData(0, 0, canvas.width, canvas.height).data;
};
const pointer = (id, type, more = {}) => $(id).dispatchEvent(new PointerEvent(type, {
  pointerType: "touch", isPrimary: true, pointerId: 1, clientX: 100, clientY: 100, bubbles: true, ...more,
}));

await waitFor(() => current && !opening);
const crop = { x0: 0.1, y0: 0.2, x1: 0.85, y1: 0.9 };
setCrop(crop);
$("rotate").click();
$("flip").click();
straightenMoved(1.5);
await rememberSettings(true);
pointer("negative", "pointerdown");
await shown("negative");
const original = shownShot;
const originalPixels = pixels();
pointer("negative", "pointerup");
await shown("positive");

await setHint("analysis", { x0: 0.3, y0: 0.2, x1: 0.8, y1: 0.7 });
await setHint("base", { x0: 0.2, y0: 0.3, x1: 0.6, y1: 0.5 });
$("look-hard").click();
$("exposure").value = 40;
$("exposure").dispatchEvent(new Event("input"));
await rememberSettings(true);
pointer("negative", "pointerdown");
await shown("negative");
check(shownShot.key === original.key, "Setup or Develop changed the original negative");
pointer("negative", "pointerup");
await shown("positive");
const edited = shownShot;
const state = JSON.stringify(current.settings);
const steps = current.history.past.length;
pointer("photo", "pointerdown");
await shown("before");
const before = shownShot.job.settings;
check(!shownShot.job.negative, "Comparison showed the negative");
check(settingsKey(before.estimate) === settingsKey(current.settings.estimate), "Comparison lost Setup");
const framing = { crop, straighten: 1.5, rotate: 3, flip_h: true };
for (const settings of [original.job.settings, before]) {
  const expected = { ...current.auto.adjust, ...framing };
  check(settingsKey(settings.adjust) === settingsKey(expected), "Comparison lost framing or kept Develop");
}
pointer("photo", "pointerup");
await shown("positive");
check(shownShot.key === edited.key, "Release lost the edited preview");
check(JSON.stringify(current.settings) === state && current.history.past.length === steps, "Comparison edited the frame");

pointer("photo", "pointerdown");
pointer("photo", "pointermove", { clientX: 140 });
check(!compareHold, "Dragging started a comparison");
pointer("photo", "pointerup", { clientX: 140 });
pointer("photo", "pointerdown");
pointer("photo", "pointerdown", { isPrimary: false, pointerId: 2, clientX: 160 });
check(!compareHold, "A pinch started a comparison");
pointer("photo", "pointercancel", { pointerId: 2 });
pointer("photo", "pointercancel");

// Even the tiny synthetic scan needs room to pan for this test. Both previews
// are cached, but each still has to load its own detail from the engine.
const savedScale = scanScale;
scanScale = Math.max(scanScale, 4 * devicePixelRatio * fitSize.width / $("photo").naturalWidth);
zoomTo(3, stageBox());
await waitFor(() => detailNow());
const start = { ...zoom };
pointer("photo", "pointerdown");
pointer("photo", "pointermove", { clientY: 103 });
await shown("before");
const requested = detailTimer;
for (const dy of [4, -4, 3]) {
  pointer("photo", "pointermove", { clientY: 100 + dy });
  check(zoom.y === start.y && detailTimer === requested, "Finger wobble panned or delayed detail");
}
await waitFor(() => detailNow());
pointer("photo", "pointermove", { clientY: 114 });
check(!compareHold && zoom.y === start.y, "Starting a pan jumped the image");
pointer("photo", "pointermove", { clientY: 119 });
check(zoom.y === start.y + 5, "Dragging out of a comparison did not pan");
pointer("photo", "pointerup", { clientY: 119 });
await shown("positive");
check(detailNow() === details.positive, "Release lost the edited detail");
zoomOut();

const mouse = { pointerType: "mouse" };
pointer("photo", "pointerdown", { ...mouse, ctrlKey: true });
check(!compareHold, "Control-click started a comparison");
pointer("photo", "pointerdown", mouse);
$("photo").dispatchEvent(new MouseEvent("contextmenu", { bubbles: true }));
check(!compareHold, "Context menu kept a comparison active");
pointer("photo", "pointerdown", mouse);
await shown("before");
pointer("photo", "pointerup", mouse);
await shown("positive");
const click = (type, detail) => $("photo").dispatchEvent(new MouseEvent(type, { bubbles: true, detail }));
click("mousedown", 2);
click("dblclick", 2);
check(zoom.z === 1, "A hold counted toward a double-click");
click("mousedown", 1);
click("mousedown", 2);
click("dblclick", 2);
check(zoom.z > 1, "A fresh double-click did not zoom");
zoomOut();
scanScale = savedScale;

// The film choice belongs to the positive, including the view before Develop.
const film = filmNow() === "color" ? "bw" : "color";
await setFilm(film);
pointer("negative", "pointerdown");
await shown("negative");
const after = pixels();
check(after.length === originalPixels.length && after.every((v, i) => v === originalPixels[i]), "Film type changed the negative pixels");
check(shownShot.key === original.key, "Film type changed the negative detail request");
pointer("negative", "pointerup");
await shown("positive");
check(shownShot.job.settings.estimate.film === film, "Positive lost the chosen film type");
pointer("photo", "pointerdown");
await shown("before");
check(shownShot.job.settings.estimate.film === film, "Comparison lost the chosen film type");
pointer("photo", "pointerup");
await shown("positive");
undo();
await rememberSettings(true);
