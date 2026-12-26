// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

const check = (ok, message) => { if (!ok) throw new Error(message); };
const waitFor = async (ready) => {
  while (!ready()) await new Promise((resolve) => setTimeout(resolve, 10));
};
await waitFor(() => current && !opening);
const editExposure = (value) => {
  $("exposure").value = value;
  $("exposure").dispatchEvent(new Event("input", { bubbles: true }));
};
const exposureOnDisk = async () => (await ask("/api/load?file=a.dng")).settings.adjust.exposure;
const words = () => $("note-words").textContent;
const retry = $("note-action");
const originalFetch = window.fetch;
let failure = { error: "Unexpected write failure" }, attempts = 0;
window.fetch = (url, options) => {
  if (url === "/api/settings") {
    attempts++;
    if (failure) return Promise.resolve(Response.json(failure, { status: 500 }));
  }
  return originalFetch(url, options);
};

// A normal autosave failure keeps the diagnostic out of the headline.
editExposure(10);
await waitFor(() => retry.textContent === "Retry");
check($("note-line").textContent === "Could not save settings. Details" && $("note").getAttribute("role") === "alert",
  "Unknown failure supplied a reason or faded");
$("note-details").click();
check(!$("note-more").hidden && $("note-more").textContent === failure.error, "Lost diagnostic");
status("Tone changed");
check(retry.textContent === "Retry" && attempts === 1, "Confirmation displaced Retry or auto-retried");
failure = null;
editExposure(15);
retry.click();
retry.click();
await waitFor(() => !current.writing);
check(attempts === 2 && await exposureOnDisk() === 15 && current.file === "a.dng",
  "Retry didn't save the latest edit exactly once");

// A blocked switch retries the write before opening the intended frame, even
// if another autosave failed while the user was still adjusting this one.
failure = { reason: "Storage full", error: "No space left on device (os error 28)" };
editExposure(20);
await open("b.dng");
check(current.file === "a.dng" && $("note-line").textContent === "Could not save settings. Storage full. Details",
  "Failed write didn't block the switch or explain why");
check($("note-more").textContent === failure.error, "Known error lost technical details");
await save(["a.dng"]);
check(!batch && $("note-line").textContent === "Could not save settings. Storage full. Details" && retry.textContent === "Retry",
  "Save replaced the settings Retry with an export error");
editExposure(25);
await autosave();
failure = null;
retry.click();
await waitFor(() => current?.file === "b.dng" && !opening);
check(await exposureOnDisk() === 25, "Retry opened another frame without saving the latest edit");

await open("a.dng");
failure = { reason: "Permission denied", error: "Permission denied" };
editExposure(30);
await open("b.dng");
check($("note-details").hidden && words() === "Could not save settings. Permission denied",
  "Repeated the same reason in Details");
$("note-dismiss").click();
editExposure(35);
await autosave();
failure = null;
retry.click();
await waitFor(() => !current?.writing);
check(current?.file === "a.dng" && !opening && await exposureOnDisk() === 35,
  "Dismissal kept the old navigation target");

// Resolving the problem and editing again should clear Retry without switching frames.
failure = { error: "Temporary failure" };
editExposure(40);
await open("b.dng");
failure = null;
editExposure(45);
await autosave();
check(!noteAction && current.file === "a.dng" && await exposureOnDisk() === 45,
  "Successful autosave left a stale Retry or switched frames");

// A failure before writing rolled back the angle. Retrying a write here
// would silently accept that rollback and leave the frame.
window.fetch = (url, options) => url === "/api/estimate"
  ? Promise.resolve(Response.json({ error: "Measurement failed" }, { status: 500 }))
  : originalFetch(url, options);
straightenMoved(1);
check(!await flushSettings() && adj().straighten === 0, "A rolled-back measurement allowed leaving");
straightenMoved(2);
await open("b.dng");
check(current.file === "a.dng" && !noteAction && adj().straighten === 0 && words().includes("Measurement failed"),
  "A measurement error offered to save the previous setup");
window.fetch = originalFetch;

// Save captures its frames on click. Navigation can share the same write
// without withdrawing the export once the edits have reached disk.
let releaseWrite, exported;
window.fetch = (url, options) => {
  if (url === "/api/settings") return new Promise((resolve) => {
    releaseWrite = () => resolve(originalFetch(url, options));
  });
  if (url === "/api/export") exported = JSON.parse(options.body).files;
  return originalFetch(url, options);
};
editExposure(50);
const saving = save(["a.dng"]);
await waitFor(() => releaseWrite);
const switching = open("b.dng");
releaseWrite();
await Promise.all([saving, switching]);
window.fetch = originalFetch;
check(exported?.join() === "a.dng", "Switching frames dropped the export or changed its target");
await waitFor(() => !batch && lastPath);
check(current.file === "b.dng" && lastPath?.endsWith("a-positive.dng") && await exposureOnDisk() === 50,
  "Switching frames dropped the save or changed its target");

// A native prompt can be canceled, or the app can be in the background.
// A failed write must still leave a usable Retry on the page.
window.fetch = (url, options) => url === "/api/settings"
  ? Promise.resolve(Response.json({ error: "Offline" }, { status: 500 }))
  : originalFetch(url, options);
editExposure(55);
const rejected = await flushSettings().then(() => false, () => true);
window.fetch = originalFetch;
check(rejected && retry.textContent === "Retry" && noteSource?.saving === current,
  "A failed native write left no Retry in the editor");
retry.click();
await waitFor(() => !current.writing);
check((await ask("/api/load?file=b.dng")).settings.adjust.exposure === 55 && !pendingNotes.has(settingsFailed),
  "Retry after a native write failure did not save the edit");
