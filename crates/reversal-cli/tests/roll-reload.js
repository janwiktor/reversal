// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

const check = (ok, message) => { if (!ok) throw new Error(message); };
const waitFor = async (ready, message) => {
  for (const start = Date.now(); Date.now() - start < 8000;) {
    if (await ready()) return;
    await new Promise((resolve) => setTimeout(resolve, 10));
  }
  throw new Error(message + " " + $("note-words").textContent);
};
const engine = async (url, body) => {
  const response = await pageFetch(url, body && { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) });
  check(response.ok, `${url} was refused`);
  return response.json();
};
const idle = async () => !(await engine("/api/export/status")).running;
const matched = async () => !!(await engine("/api/load?file=a.dng")).settings.hints.base_rgb;

// Not knowing whether a roll is being changed, the page opens nothing and offers Retry.
await waitFor(() => !$("list-error").hidden, "Missing Retry");
check(!current && !opening && !frames.length, "A frame opened with the work underway unknown");

// The match is over before the page has what it read of the frame meanwhile.
let applying = true, release, loads = 0, polls = 0;
const held = new Promise((resolve) => { release = resolve; });
window.fetch = async (url, options) => {
  if (url === "/api/export/status") {
    // The page has to lock settings from the first answer on.
    if (++polls === 2) throw new TypeError("Load failed");
    return Response.json({ task: "roll", total: 3, done: 1, failed: 0, active: ["b.dng"], issues: [], canceled: false, running: applying });
  }
  const response = await pageFetch(url, options);
  if (url.startsWith("/api/load") && ++loads === 1) await held;
  return response;
};
$("list-retry").click();
await waitFor(() => opening && loads, "No frame opened");
check(polls < 3 && roll?.step === "applying", "The match wasn't picked up at once");
check($("list-error").hidden && $("roll-flow").open && changingRoll(batch) && !undoLabel(), "The frame isn't locked");
await engine("/api/roll", { files: ["a.dng", "b.dng", "c.dng"] });
await waitFor(idle, "Reading");
const readings = await engine("/api/roll/readings");
await engine("/api/roll/apply", { readings, voters: readings.map(() => true) });
await waitFor(idle, "Applying");
applying = false;
await waitFor(() => !batch, "The match didn't end");
release();
await waitFor(() => !roll && !opening && current, "The frame didn't open again");
window.fetch = pageFetch;
check(loads === 2 && hints().base_rgb, "The page kept the settings it had read");
edit("Exposure", () => { adj().exposure = 15; });
await autosave();
check(await matched(), "An edit undid the match");
