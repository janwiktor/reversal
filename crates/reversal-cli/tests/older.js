// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

const check = (ok, message) => { if (!ok) throw new Error(message); };
const waitFor = async (ready) => {
  while (!ready()) await new Promise((resolve) => setTimeout(resolve, 10));
};
const reminder = "Develop settings come from an older version of Reversal. Check your adjustments.";
const showing = () => !$("note").hidden && $("note-words").textContent === reminder &&
  $("note").getAttribute("role") === "status";
const warning = () => !$("note").hidden && noteSource === baseWarning &&
  $("note-words").textContent === $("base-warning-text").textContent &&
  $("note").getAttribute("role") === "alert";
const saved = (name) => ask("/api/load?file=" + name);
await waitFor(() => current && !opening);
check(showing() && adj().exposure === 10 && !$("base-warning").hidden,
  "Missing reminder, adjustment or film base icon");
setTool("crop");
setTool(null);
check(showing(), "Just opening a tool cleared the reminder");
await waitFor(() => !showing());
check(warning(), "The version reminder faded without showing the missing film base warning");
dismissNote();
endMotion($("note"), "fade", true); // Offscreen WebKit can suspend animations.
check($("note").hidden && !baseWarning.hidden, "Dismissal repeated the warning or lost the icon");
check((await saved("a.dng")).warning === reminder, "Looking at a frame rewrote the settings");
await open("a.dng");
check(warning(), "Revisiting the frame should repeat only the film base warning");

// Batch export can encounter old adjustments on a frame the user hasn't seen.
await save(["b.dng"]);
await waitFor(() => !batch && lastPath);
$("note-details").click();
check(!$("note-more").hidden && $("note-more").textContent === "b.dng: " + reminder,
  "Saving without opening lost the warning in Details");

// An interrupted save takes priority. The first actual edit dismisses the
// reminder immediately, and Undo after saving must not resurrect it.
unfinished = ["b.dng"];
offerRest();
await open("b.dng");
check(offerShown && !showing(), "Reminder displaced Resume");
$("note-dismiss").click();
check(showing(), "Dismissing Resume lost the frame's reminder");
$("exposure").value = 25;
$("exposure").dispatchEvent(new Event("input", { bubbles: true }));
endMotion($("note"), "fade", true);
check(warning(), "Editing should clear only the version reminder");
await autosave();
check(!(await saved("b.dng")).warning, "A Develop edit kept the older model");
undo();
await autosave();
check(adj().exposure === 10 && !showing() && !(await saved("b.dng")).warning,
  "Undo restored the old version or reminder");

// A preview arriving after a batch error must not consume the result.
current.developNotice = reminder;
current.pendingBaseWarning = true;
status("Saved 1 of 2 DNGs\nA frame failed");
await refresh();
check($("note-line").textContent === "Saved 1 of 2 DNGs. Details", "A reminder hid the save issue");
dismissNote();
check(showing(), "Dismissal lost the delayed reminder");
dismissNote();
check(warning(), "Dismissing the delayed reminder lost the film base warning");
dismissNote();

// If the last edit is still rendering, open queues this frame's preview.
// The reminder appears when that preview arrives.
const revisit = async () => {
  developNotices.delete("a.dng");
  await open("a.dng");
  await waitFor(() => !rendering);
  check(showing(), "Missing reminder on a new visit");
};

// Recalling the warning early consumes it. It must not repeat after dismissal.
await revisit();
baseWarning.click();
check(warning(), "The warning icon did not interrupt the reminder");
dismissNote();
check(!noteSource, "The manually recalled warning appeared twice");

// Opening the sample editor consumes the warning, even if the reminder is still up.
await revisit();
setTool("base");
dismissNote();
setTool(null);
check(!noteSource && !baseWarning.hidden, "Cancel should restore just the warning icon");

// A Setup change alone also updates the model.
await open("a.dng");
await setHint("analysis", { x0: 0.1, y0: 0.1, x1: 0.9, y1: 0.9 });
await autosave();
check(!(await saved("a.dng")).warning, "A Setup edit kept the older model");
