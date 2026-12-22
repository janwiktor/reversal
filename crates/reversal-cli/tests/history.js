// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

// Run through WebKit against two synthetic DNGs. Delay only the response to the page,
// so the first edit is already on disk when Undo returns to the original exposure.
const check = (ok, message) => { if (!ok) throw new Error(message); };
const tick = () => new Promise((resolve) => setTimeout(resolve, 10));
const exposure = document.getElementById("exposure");
const input = (value) => {
  exposure.value = value;
  exposure.dispatchEvent(new Event("input", { bubbles: true }));
};
const pressUndo = () => exposure.dispatchEvent(new KeyboardEvent("keydown", {
  key: "z", metaKey: true, bubbles: true, cancelable: true,
}));
while (!current || opening) await tick();
const originalFetch = window.fetch;
const writes = [];
let release, written;
const blocked = new Promise((resolve) => { release = resolve; });
const started = new Promise((resolve) => { written = resolve; });
window.fetch = async (path, options) => {
  const response = await originalFetch(path, options);
  if (path === "/api/settings") {
    writes.push(JSON.parse(options.body).settings.adjust.exposure);
    if (writes.length === 1) {
      written();
      await blocked;
    }
  }
  return response;
};

exposure.dispatchEvent(new PointerEvent("pointerdown", { pointerId: 7 }));
for (let i = 1; i <= 25; ++i) input(i);
await started; // a pause in a drag may autosave, but never splits the undo step
exposure.dispatchEvent(new PointerEvent("pointerup", { pointerId: 7, bubbles: true }));
pressUndo();
check(exposure.value === "0", "One undo must restore the whole drag");
const saving = save([current.file]);
await tick();
release();
await saving;
while (batch || !lastPath) await tick();
check(writes.join() === "25,0", "Save did not wait for the undo write");

document.getElementById("rotate").click();
await open("b.dng");
check(document.getElementById("undo").disabled, "Another frame inherited undo");
await open("a.dng");
check(adj().rotate === 1, "Rotation did not persist");
document.getElementById("undo").click();
check(adj().rotate === 0, "Reopening the same frame lost undo");
await rememberSettings(true);

// A measurement completing halfway through a drag must leave one adjustment
// above the film change, with the right estimate on either side of that change.
const beforeFilm = settingsKey(current.settings);
const film = filmNow() === "bw" ? "color" : "bw";
setFilm(film);
exposure.dispatchEvent(new PointerEvent("pointerdown", { pointerId: 8 }));
input(5);
await lastMeasure;
input(10);
exposure.dispatchEvent(new PointerEvent("pointerup", { pointerId: 8, bubbles: true }));
pressUndo();
check(filmNow() === film && exposure.value === "0", "Measurement split the drag");
pressUndo();
check(settingsKey(current.settings) === beforeFilm, "Undo lost the previous measurement");
await rememberSettings(true);

// Both the key order of drawn rectangles and the precision of their coordinates
// can change when a frame comes back from the engine.
const rect = { x0: 1 / 7, y0: 0.2, x1: 0.8, y1: 0.9 };
$("crop-draw").click();
cropDraft = { ...rect };
$("tool-done").click();
$("crop-full").click();
await setHint("analysis", rect);
await open("b.dng");
await open("a.dng");
check(sameRect(rect, hints().analysis), "Drawn area did not persist");
pressUndo();
check(!hints().analysis && !adj().crop, "Lost measured area history");
pressUndo();
check(sameRect(rect, adj().crop), "Lost custom crop history");
pressUndo();
check(settingsKey(current.settings) === beforeFilm, "Lost original crop");

const angle = $("straighten-val");
angle.value = "1.5";
angle.dispatchEvent(new Event("blur"));
await setFilm(film);
check(!straightenUnmeasured && filmNow() === film, "Film left a stale Straighten timer");
pressUndo();
check(adj().straighten === 1.5 && filmNow() !== film, "Film undo lost the new angle");
pressUndo();
check(settingsKey(current.settings) === beforeFilm, "Angle undo lost the old setup");

input(40);
finishSlider();
exposure.dispatchEvent(new MouseEvent("mousedown", { detail: 1 }));
input(62);
finishSlider();
exposure.dispatchEvent(new MouseEvent("mousedown", { detail: 2 }));
exposure.dispatchEvent(new MouseEvent("dblclick", { detail: 2 }));
check(exposure.value === "0", "Double-click did not reset");
pressUndo();
check(exposure.value === "40", "Undo kept the track click before reset");
pressUndo();
check(exposure.value === "0", "Reset took two undos");
await rememberSettings(true);

// Let the final keepalive overtake an earlier write while a measurement is
// outstanding. No response handler can be relied on once the page goes away.
await open("b.dng");
let closing, earlier, resume;
const gate = new Promise((resolve) => { resume = resolve; });
window.fetch = (path, options) => {
  if (path === "/api/settings") {
    if (options.keepalive) return closing = originalFetch(path, options);
    if (!earlier) return earlier = gate.then(() => originalFetch(path, options));
  }
  return originalFetch(path, options);
};
input(25);
const oldWrite = rememberSettings().catch(() => {});
input(40);
const leavingFilm = filmNow() === "bw" ? "color" : "bw";
setFilm(leavingFilm);
window.dispatchEvent(new Event("pagehide"));
check(closing && (await closing).ok, "Leaving waited for a response");
resume();
await oldWrite;
check((await earlier).status === 409, "An old write overtook the final edit");
const saved = await ask("/api/load?file=b.dng");
check(saved.settings.adjust.exposure === 40, "Leaving lost the final adjustment");
check(saved.settings.estimate.film === leavingFilm, "Leaving saved a stale measurement");
window.fetch = originalFetch;
await open("a.dng");
