// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

const check = (ok, message) => { if (!ok) throw new Error(message); };
const waitFor = async (ready, message) => {
  for (const start = Date.now(); Date.now() - start < 8000;) {
    if (ready()) return;
    await new Promise((resolve) => setTimeout(resolve, 10));
  }
  throw new Error(message + " " + $("note-words").textContent);
};
const words = () => $("note").hidden ? "" : $("note-words").textContent;
const originalFetch = window.fetch;
await waitFor(() => current && !opening, "Opening");

// A save waiting for the open frame's last edit to be written counts as under way: it starts once,
// and no match can start before it.
let finishWrite, saves = 0, cancels = 0;
const writing = new Promise((resolve) => { finishWrite = resolve; });
window.fetch = async (url, options) => {
  if (url === "/api/settings") await writing;
  if (url === "/api/export") saves++;
  if (url === "/api/export/cancel") cancels++;
  return originalFetch(url, options);
};
edit("Exposure", () => { adj().exposure = 15; });
$("export").click();
$("export").click();
$("base-roll").click();
check(!roll && words() === "Wait for the save to finish", "A match opened before the save");
// Only a match that has started can be lost, so nothing else stops the save.
roll = { step: "intro" };
finishWrite();
await waitFor(() => noteSource === batchSummary, "Saving");
roll = null;
window.fetch = originalFetch;
check(saves === 1 && !cancels && words().startsWith("Saved"), "The save was taken for a lost match");
