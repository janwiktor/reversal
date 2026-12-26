// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

const check = (ok, message) => { if (!ok) throw new Error(message); };
const waitFor = async (ready) => {
  while (!ready()) await new Promise((resolve) => setTimeout(resolve, 10));
};
await waitFor(() => current && !opening);
const originalFetch = window.fetch;
const error = $("list-error"), retry = $("list-retry");
const words = () => $("list-words").textContent;
const listing = await ask("/api/files");
let calls = 0, release;
window.fetch = (url, options) => {
  if (url !== "/api/files") return originalFetch(url, options);
  calls++;
  return new Promise((resolve) => { release = resolve; });
};
const respond = async (data, status = 200) => {
  release(Response.json(data, { status }));
  await waitFor(() => !retry.disabled);
};

// Start again with no list. A refused request alone says nothing about folder access.
current = null;
folderPath = "";
frames = [];
$("files").replaceChildren();
$("view").hidden = true;
$("message").hidden = false;
loadFiles();
await respond({ error: "request refused" }, 403);
check(!error.hidden && $("message").hidden && error.parentNode === $("stage") &&
  words() === "Could not list files", "A request failure looked like an empty or restricted folder");
retry.click();
retry.click();
check(calls === 2 && retry.disabled, "Retry started overlapping requests");
await respond({ error: "OS error 13", reason: "Permission denied" }, 500);
check(words() === "Could not list files. Permission denied" && !error.hidden, "Lost known cause");
retry.click();
await respond({ ...listing, files: [] });
check(error.hidden && !$("message").hidden && $("message").textContent.startsWith("No raw files"),
  "An empty folder still showed Retry");

// A successful retry opens the first frame and recovers a pending save.
folderPath = "";
loadFiles();
await respond({ error: "Offline" }, 500);
retry.click();
await respond({ ...listing, unfinished: ["b.dng"] });
await waitFor(() => current && !opening);
check(error.hidden && !$("view").hidden && current.file === "a.dng" && offerShown,
  "Retry didn't complete normal startup");
$("note-dismiss").click();

// A later listing failure leaves the frame, selection and other messages alone.
const frame = current, shown = shownShot;
selected.add("b.dng");
showSelection();
status("Saved a-positive.dng");
loadFiles();
await respond({ error: "Offline" }, 500);
check($("frames-toggle").getAttribute("aria-describedby") === "list-problem", "Hidden Frames lost its warning");
check(!$("roll").contains($("list-problem")) && $("list-problem").textContent === words(),
  "Closing Frames hid the folder error announcement");
check(!error.hidden && error.parentNode === $("roll") && frames.length === 2 &&
  $("note-words").textContent === "Saved a-positive.dng", "Refresh lost the list or save result");
retry.click();
await respond({ ...listing, unfinished: ["b.dng"] });
check(!$("frames-toggle").hasAttribute("aria-describedby") && !$("list-problem").textContent, "Frames kept its warning after recovery");
check(error.hidden && current === frame && shownShot === shown && selected.has("b.dng") && !offerShown,
  "Refresh reopened the frame, lost selection or revived a dismissed offer");

// A newer list (e.g. after saving) wins over a late failure.
const earlier = loadFiles(), late = release;
loadFiles();
await respond(listing);
late(Response.json({ error: "Offline" }, { status: 500 }));
await earlier;
check(error.hidden && !retry.disabled, "A stale error replaced the recovered list");
window.fetch = originalFetch;
