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

// A touch target can extend beyond the text without making the message taller.
$("note").style.setProperty("--hit", "44px");
status("Saved 0 of 12 DNGs");
const plainHeight = box("note").height;
status("Could not save the DNG.\nFailed");
check($("note-line").textContent === "Could not save the DNG. Details", "Repeated the final period");
check(box("note").height === plainHeight, "Details added padding to a message without actions");
$("note").style.removeProperty("--hit");
$("messages").style.width = "296px";
status("Could not save " + "LongName".repeat(12) + ".dng\nFailed");
endMotion($("note"), "size", true);
check($("note").scrollWidth <= $("note").clientWidth, "A long filename overflowed the message");

// Give the filename room to finish on the first line, leaving Details on its own.
$("messages").style.width = "";
status("Saved Frame-04-positive.dng\nWarning");
endMotion($("note"), "size", true);
$("messages").style.width = Math.ceil(box("note-words").width + 30) + "px";
const link = document.createRange();
link.selectNodeContents($("note-details"));
check(box("note-words").bottom <= box("note-details").top &&
  Math.abs(link.getBoundingClientRect().left - box("note-text").left) < 1,
  "Details should wrap independently and start flush with the message");
$("messages").style.width = "";
dismissNote();

// An interruption can also leave details of a partial failure. Resume saves only
// the remaining frames, regardless of which ones are selected now.
selected.add("a.dng");
unfinished = ["b.dng"];
status("Saved 1 of 2 DNGs", { reveal: true });
check(!$("reveal").hidden, "Missing access to the saved DNG");
offerRest();
check($("reveal").hidden && $("note-details").hidden, "Offer kept a previous save action");
offerRest([{ file: "a.dng", message: "Failed" }]);
check($("note-line").textContent === "1 frame left to save. Details" && $("reveal").hidden, "Issue restored the save action");
endMotion($("note"), "size", true);
const details = $("note-details");
check(getComputedStyle(details).textDecorationLine === "underline" && details.getAttribute("aria-expanded") === "false",
  "Details should start as a collapsed, underlined link");
for (const width of [320, 390, 440]) {
  $("messages").style.width = `${width - 24}px`;
  check(box("note-details").right < box("note-cancel").left && box("note-cancel").top === box("note-action").top &&
    $("note").scrollWidth <= $("note").clientWidth, "Details crowded the decision at " + width + "px");
}
$("messages").style.width = "";
details.click();
check(!$("note-more").hidden && $("note-more").textContent.includes("a.dng") &&
  details.getAttribute("aria-expanded") === "true" && offerShown, "Lost failure details");
details.click();
check($("note-more").hidden && details.getAttribute("aria-expanded") === "false" && offerShown,
  "Collapsing Details dismissed the offer");
$("note-action").click();
$("note-cancel").click();
await waitFor(() => !batch && lastPath);
check(!offer && lastPath.endsWith("b-positive.dng"), "Resume saved the selection");
