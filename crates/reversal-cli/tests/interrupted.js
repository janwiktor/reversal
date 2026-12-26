// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

const check = (ok, message) => { if (!ok) throw new Error(message); };
const waitFor = async (ready) => {
  while (!ready()) await new Promise((resolve) => setTimeout(resolve, 10));
};
const remaining = async () => (await ask("/api/files")).unfinished.join();
const left = () => $("note-words").textContent;
await waitFor(() => current && !opening);
check(offerShown && left() === "1 frame left to save", "Missing interrupted save on reopening");
check(!$("note-cancel").hidden && $("note-action").textContent === "Resume", "Missing choices");
$("messages").style.width = "296px";
const box = (id) => $(id).getBoundingClientRect();
check(box("note-text").right < box("note-cancel").left && box("note-cancel").top === box("note-action").top,
  "Resume and Cancel should sit beside the text on phones");
$("messages").style.width = "";

// An alert can interrupt the offer. Dismissing the alert brings the choices back.
status("Other problem", { stay: true });
check($("note-cancel").hidden, "Another message inherited Cancel");
$("note-dismiss").click();
check(offerShown, "Dismissal of an alert lost the offer");
$("note-words").click();
await waitFor(() => !offer);
check(await remaining() === "b.dng", "Tapping the message discarded the remaining frame");
await open("b.dng");
check(!offerShown, "Opening another frame restored a dismissed offer");

// Simulate reopening the folder. Cancel only clears the list when the engine accepts it.
await loadFiles();
offerRest();
const originalFetch = window.fetch;
window.fetch = (url, options) => url === "/api/export/forget"
  ? Promise.resolve(Response.json({ error: "Read only" }, { status: 500 }))
  : originalFetch(url, options);
$("note-cancel").click();
await waitFor(() => left().includes("Read only"));
window.fetch = originalFetch;
$("note-dismiss").click();
check(offerShown && await remaining() === "b.dng", "Failed Cancel lost the offer");
$("note-cancel").click();
$("note-action").click();
await waitFor(() => !offer);
check(!batch && !lastPath && await remaining() === "", "Cancel started a save or kept the list");

// An interruption can also leave details of a partial failure. Resume saves only
// the remaining frames, regardless of which ones are selected now.
selected.add("a.dng");
unfinished = ["b.dng"];
offerRest([{ file: "a.dng", message: "Failed" }], true);
check(left() === "1 frame left to save" && !$("reveal").hidden, "Immediate offer differs from reopening");
endMotion($("note"), "size", true);
$("messages").style.width = "296px";
check(box("note-cancel").top === box("note-action").top && $("note").scrollWidth <= $("note").clientWidth,
  "Extra actions split the decision or overflowed the phone");
$("messages").style.width = "";
$("note-details").click();
check($("note-more").textContent.includes("a.dng") && offerShown, "Lost failure details");
$("note-action").click();
$("note-cancel").click();
await waitFor(() => !batch && lastPath);
check(!offer && lastPath.endsWith("b-positive.dng"), "Resume saved the selection");
