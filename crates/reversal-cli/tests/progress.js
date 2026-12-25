// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

const check = (ok, message) => { if (!ok) throw new Error(message); };
while (!current || opening) await new Promise((resolve) => setTimeout(resolve, 10));

const button = $("export");
const expect = (label, enabled = false) => {
  check($("export-label").textContent === label && button.getAttribute("aria-disabled") === String(!enabled), "Expected " + label);
  check(!button.hasAttribute("title"), "Saving left a tooltip");
};
const progress = (changes) => {
  batch = { task: "save", running: true, active: ["a.dng"], total: 12, done: 1, failed: 1, queued: 9, ...changes };
  updateSaveButton();
};
let requests = 0, respond;
const originalFetch = window.fetch;
window.fetch = (url, options) => {
  if (url === "/api/export/cancel") {
    requests++;
    return new Promise((resolve) => { respond = resolve; });
  }
  if (url === "/api/export/status") return Promise.resolve(Response.json({
    ...batch, running: false, canceled: true, queued: 0, active: [], issues: [], done: 2,
  }));
  return originalFetch(url, options);
};

button.focus();
progress({ total: 1, queued: 1, done: 0, failed: 0, active: [] });
expect("Saving…");
check(document.activeElement === button, "Saving lost keyboard focus");
button.click();
progress({ queued: 0, done: 9, active: ["a.dng", "b.dng"] });
expect("Finishing…");
check($("save-progress").textContent === "Saving 11 of 12", "Lost spoken progress");
button.click();
progress();
expect("Stop 3/12", true);
for (const modifier of ["metaKey", "ctrlKey"]) {
  document.body.dispatchEvent(new KeyboardEvent("keydown", { key: "s", bubbles: true, [modifier]: true }));
}
check(!requests, "A disabled button or Save shortcut tried to stop saving");

// A stale poll must not enable Stop again. A failed request should allow a retry.
button.click();
expect("Stopping…");
progress();
button.click();
check(requests === 1, "Duplicate stop request");
respond(Response.json({ error: "Offline" }, { status: 500 }));
while (button.getAttribute("aria-disabled") === "true") await new Promise((resolve) => setTimeout(resolve, 10));
expect("Stop 3/12", true);
button.click();
respond(Response.json({}));
progress({ canceled: true, queued: 0 });
expect("Stopping…");
await followBatch();
check($("note-words").textContent === "Saved 2 of 12 DNGs", "Stop didn't report just the saved count");
check(!button.disabled && !button.hasAttribute("aria-disabled") && button.title === shortcut("S") && !$("save-progress").textContent,
  "Save didn't return to idle");
progress();
expect("Stop 3/12", true);
window.fetch = originalFetch;
