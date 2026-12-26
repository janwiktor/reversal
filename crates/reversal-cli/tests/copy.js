// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

const check = (ok, message) => { if (!ok) throw new Error(message); };
const waitFor = async (ready) => {
  while (!ready()) await new Promise((resolve) => setTimeout(resolve, 10));
};
const copy = $("copy-adjust"), cancel = $("note-cancel"), confirm = $("note-action");
const words = () => $("note-words").textContent;
const saved = async () => (await ask("/api/load?file=b.dng")).settings.adjust;
const select = (...names) => {
  selected.clear();
  for (const name of names) selected.add(name);
  showSelection();
};
await waitFor(() => current && !opening);
await setFilm("color");
edit("Exposure", () => { adj().exposure = 25; adj().temperature = 12; });
select("a.dng", "b.dng", "c.dng");
copy.click();
check(words() === "Replace profile, tone and color on 2 selected frames? This can't be undone" &&
  !cancel.hidden && cancel.title === "Cancel copy" && confirm.textContent === "Copy",
  "Copy didn't explain which settings and how many recipients");
// Keep the question beside the buttons even when it needs several lines.
endMotion($("note"), "size", true);
for (const width of [320, 390, 440]) {
  $("messages").style.width = `${width - 24}px`;
  const text = $("note-words").getBoundingClientRect();
  const left = cancel.getBoundingClientRect(), right = confirm.getBoundingClientRect();
  check(text.right < left.left && text.top < left.bottom && text.bottom > left.top &&
    left.top === right.top && right.right <= $("note").getBoundingClientRect().right,
    "Copy question wrapped above its buttons at " + width + "px");
}
$("messages").style.width = "";
select("a.dng", "b.dng");
confirm.click();
check(!noteAction && (await saved()).exposure === 0, "A stale question copied to a changed selection");

// A decision must not lose the source frame's unresolved settings write.
await autosave();
settingsFailed(new Error("Offline"));
copy.click();
cancel.click();
check(noteSource?.saving === current && confirm.textContent === "Retry", "Cancel lost the settings Retry");
dismissNote();

// Cancel belongs to the decision on screen, even over an interrupted save.
unfinished = ["c.dng"];
offerRest();
copy.click();
cancel.click();
check(offerShown && confirm.textContent === "Resume" && cancel.title.includes("remaining saves") &&
  (await saved()).exposure === 0, "Cancel affected the interrupted save or copied adjustments");
dismissNote();
unfinished = [];

copy.click();
check(words().includes("1 selected frame?"), "Copy counted the source");
confirm.click();
confirm.click();
await waitFor(() => !copying);
check(words() === "Develop settings copied to 1 frame" && $("note").getAttribute("role") === "status" &&
  cancel.hidden && !noteAction, "Wrong copy confirmation");
$("undo").click();
check(adj().exposure === 0 && (await saved()).exposure === 25, "Undo after Copy didn't affect just the source");
await open("b.dng");
check($("undo").disabled && adj().temperature === 12, "Copy added a destination Undo step or skipped color");

await open("a.dng");
copy.click();
await setFilm("bw");
check(!noteSource?.copy, "Changing film type left the old decision active");
edit("Exposure", () => { adj().exposure = -10; });
select("b.dng", "c.dng");
copy.click();
check(words() === "Replace profile and tone on 2 selected frames? This can't be undone" &&
  !copy.title.includes("color") && !$("reset").title.includes("color"), "B&W promised color changes");
confirm.click();
await waitFor(() => !copying);
const result = await saved();
check(result.exposure === -10 && result.temperature === 12 && words() === "Develop settings copied to 2 frames",
  "B&W replaced color or lost the count");
$("reset").click();
check(adj().exposure === 0 && words() === "Develop settings reset", "Reset didn't confirm");
$("undo").click();
check(adj().exposure === -10, "Reset lost Undo");

// A write failure can leave some frames changed. Don't infer a target or
// a count from a transport failure or from punctuation in a file name.
const originalFetch = window.fetch;
for (const failure of [
  { file: "c.dng", copied: 1, error: "No space left on device" },
  { file: "b.dng", copied: 0, error: "Permission denied" },
  { error: "Connection lost" },
]) {
  window.fetch = (url, options) => url === "/api/adjust/copy"
    ? Promise.resolve(Response.json(failure, { status: 500 })) : originalFetch(url, options);
  copy.click();
  confirm.click();
  await waitFor(() => !copying);
  const target = failure.file ? " to " + failure.file : "";
  check($("note-line").textContent === "Could not copy Develop settings" + target + ". Details" && $("note").getAttribute("role") === "alert" &&
    !$("note-details").hidden && cancel.hidden && !noteAction, "Failure lost its target or actions");
  status("Develop settings reset");
  check($("note-line").textContent === "Could not copy Develop settings" + target + ". Details", "A confirmation displaced a copy failure");
  $("note-details").click();
  const progress = failure.copied === 1 ? "Develop settings copied to 1 frame\n" :
    failure.copied === 0 ? "No frames changed\n" : "";
  check($("note-more").textContent === progress + failure.error, "Incorrect partial result or diagnostic");
}
window.fetch = originalFetch;
