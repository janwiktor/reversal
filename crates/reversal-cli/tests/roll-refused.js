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
const measure = () => {
  $("base-roll").click();
  $("roll-go").click();
};
const originalFetch = window.fetch;
await waitFor(() => current && !opening, "Opening");

// b.dng's settings can't be accessed: it couldn't get the match, so no frame is offered one.
measure();
await waitFor(() => !roll && words(), "Reached the review without a frame");
check(words() === "Could not read all frames. No changes made." && $("note-more").textContent.startsWith("b.dng: Could not access saved settings"),
  "Missing reason");
dismissNote();

// Settings changed elsewhere stop a match. The page shows them, and leaves them alone.
for (const name of ["a.dng", "c.dng"]) selected.add(name);
measure();
await waitFor(() => roll?.step === "review" && !$("roll-go").disabled, "Review missing");
window.fetch = async (url, options) => {
  if (url === "/api/export/status" || url === "/api/roll/apply") {
    if (url === "/api/roll/apply") {
      const { file, settings } = structuredClone(current);
      settings.adjust.exposure = 31;
      await originalFetch("/api/settings", { ...options, body: JSON.stringify({ file, settings }) });
    }
    return Response.json({ task: "roll", id: roll.id, total: 2, done: 2, failed: 0, active: [], canceled: false, running: false,
      issues: [{ file: "", message: "a.dng: settings changed during matching. No changes made" }] });
  }
  return originalFetch(url, options);
};
$("roll-go").click();
await waitFor(() => !roll && words().startsWith("Could not finish applying the film base"), "Missing conflict");
window.fetch = originalFetch;
await autosave();
const stored = (await ask("/api/load?file=a.dng")).settings.adjust.exposure;
check(adj().exposure === 31 && stored === 31, "The page put back older settings");
