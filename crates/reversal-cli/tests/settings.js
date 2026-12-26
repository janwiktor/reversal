// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

const check = (ok, message) => { if (!ok) throw new Error(message); };
const waitFor = async (ready) => {
  while (!ready()) await new Promise((resolve) => setTimeout(resolve, 10));
};
const words = () => $("note-words").textContent;
await waitFor(() => current && !opening);

// The settings warning takes priority over the sample scan's missing film base.
check(words() === "Could not read saved settings on this frame. Using defaults" &&
  $("note").getAttribute("role") === "alert" && !$("setup-note") &&
  !$("base-warning").hidden, "Missing or duplicated settings warning");
check(settingsKey(current.settings) === settingsKey(current.auto), "Invalid settings leaked into defaults");
status("Tone changed");
check(words().includes("Using defaults"), "Confirmation hid the warning");
$("note-dismiss").click();
$("exposure").value = 25;
$("exposure").dispatchEvent(new Event("input", { bubbles: true }));
await autosave();

// The second frame has a settings path that cannot be read as a file.
await open("b.dng");
const retry = $("note-action");
check(!current && $("setup").inert && $("export").disabled && !$("note-details").hidden &&
  retry.textContent === "Retry" && $("note-line").textContent === "Could not access saved settings. Details",
  "An access error allowed editing defaults or hid Retry");
$("note-details").click();
check($("note-more").textContent.length > 0, "Missing access diagnostic");
retry.click();
await waitFor(() => !opening && noteAction);
check(!current && retry.textContent === "Retry", "A second failure lost Retry");

// After access returns, Retry must load the actual saved choices. Simulate
// a transient read error on the first frame, then let its real request through.
const originalFetch = window.fetch;
window.fetch = (url, options) => url === "/api/load?file=a.dng"
  ? Promise.resolve(Response.json({ reason: "Could not access saved settings", error: "Offline" }, { status: 500 }))
  : originalFetch(url, options);
await open("a.dng");
window.fetch = originalFetch;
check(!current && $("note-more").textContent === "Offline", "Previous frame kept its Retry");
retry.click();
await waitFor(() => current && !opening);
check(current.file === "a.dng" && adj().exposure === 25 && !noteAction && !$("setup").inert,
  "Retry did not reload the original frame and saved edits");
