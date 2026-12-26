// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

const check = (ok, message) => { if (!ok) throw new Error(message); };
const waitFor = async (ready, message) => {
  for (const start = Date.now(); Date.now() - start < 8000;) {
    if (await ready()) return;
    await new Promise((resolve) => setTimeout(resolve, 10));
  }
  throw new Error(message + " " + $("note-words").textContent);
};
const words = () => $("note").hidden ? "" : $("note-words").textContent;
const matched = () => !!hints().base_rgb;
const originalFetch = window.fetch;
await waitFor(() => current && !opening, "Opening");

// A match that couldn't start says why in Details, and comes back after another message.
window.fetch = (url, options) => url === "/api/roll"
  ? Promise.resolve(Response.json({ error: "file not found: c.dng" }, { status: 404 })) : originalFetch(url, options);
$("base-roll").click();
$("roll-go").click();
await waitFor(() => !roll, "Failing to start");
const failed = () => words() === "Could not measure film base." && $("note-more").textContent === "file not found: c.dng";
check(failed() && !batch, "Missing reason");
status("Could not save settings", { stay: true });
dismissNote();
check(failed(), "Another message lost the failure");
dismissNote();

// Stop is asked for again until the engine has heard it.
let stops = 0;
const job = { task: "roll-read", total: 3, done: 0, failed: 0, active: ["a.dng"], issues: [], canceled: false, running: true };
window.fetch = (url, options) => {
  if (url === "/api/export/cancel") return ++stops === 1 ? Promise.reject(new TypeError("Load failed")) : Promise.resolve(Response.json({}));
  if (url === "/api/export/status") return Promise.resolve(Response.json({ ...job, id: roll.id, canceled: stops > 1, running: stops < 2 }));
  return url === "/api/roll" ? Promise.resolve(Response.json(job)) : originalFetch(url, options);
};
$("base-roll").click();
$("roll-go").click();
await waitFor(() => batch, "Starting");
$("roll-cancel").click();
await waitFor(() => !roll, "A lost Stop was forgotten");
window.fetch = originalFetch;
check(stops === 2 && words() === "Stopped. No changes made", "Stop was not confirmed");
dismissNote();

// Apply waits for the engine to weigh what's checked, and an earlier answer is ignored.
const review = async () => {
  $("base-roll").click();
  $("roll-go").click();
  await waitFor(() => roll?.step === "review" && !$("roll-go").disabled, "Review missing");
};
await review();
const votes = [];
window.fetch = (url, options) => url === "/api/roll/vote"
  ? new Promise((resolve, reject) => votes.push({ reject, answer: async () => resolve(await originalFetch(url, options)) })) : originalFetch(url, options);
for (let i = 0; i < 3; i++) voteRoll();
check($("roll-go").disabled, "Apply didn't wait");
votes[0].reject(new TypeError("Load failed"));
await votes[1].answer();
await new Promise((resolve) => setTimeout(resolve, 50));
check(roll && $("roll-go").disabled, "An earlier answer counted");
votes[2].answer();
await waitFor(() => !$("roll-go").disabled, "The answer didn't count");

// The answer to Apply gets lost, and then progress does. Old settings stay locked until the page
// knows how the match ended.
let lost = 0, unlocked = false;
window.fetch = async (url, options) => {
  if (url !== "/api/roll/apply" && url !== "/api/export/status") return originalFetch(url, options);
  unlocked ||= !roll || !$("roll-flow").open || !changingRoll(batch) || !!undoLabel();
  if (lost === 2) return originalFetch(url, options);
  if (++lost === 1) await originalFetch(url, options);
  throw new TypeError("Load failed");
};
$("roll-go").click();
await waitFor(() => !roll && noteSource === rollSummary, "Applying");
window.fetch = originalFetch;
check(lost === 2 && !unlocked, "An unknown outcome unlocked the frame");
check(words() === "Film base matched across 3 frames" && matched(), "The open frame kept the settings from before the match");
edit("Exposure", () => { adj().exposure = 15; });
await autosave();
await open("b.dng");
check(matched(), "The match missed a frame");
await open("a.dng");
check(matched() && adj().exposure === 15, "An edit undid the match");
dismissNote();

// While progress can't be read, the frame stays locked.
roll = null;
batch = { task: "roll", running: true };
window.fetch = (url, options) => url === "/api/export/status" ? Promise.reject(new TypeError("Load failed")) : originalFetch(url, options);
await followBatch();
check(changingRoll(batch) && !undoLabel(), "Losing progress unlocked the frame");
window.fetch = originalFetch;
await waitFor(() => !batch && !roll && !opening && current, "Progress was not picked up again");
await waitFor(words, "Missing result");
dismissNote();

// Apply gets lost on its way, also while Stop is asked for. The page can't tell that from a match
// that ended before the engine restarted: it says so, shows what's on disk, and unlocks only once
// the request can't start a match any more.
for (const stop of [false, true]) {
  await review();
  let late, stops = 0;
  window.fetch = (url, options) => {
    if (url === "/api/export/cancel" && ++stops === 1) return Promise.reject(new TypeError("Load failed"));
    if (url !== "/api/roll/apply") return originalFetch(url, options);
    late = () => originalFetch(url, options);
    if (stop) $("roll-cancel").click();
    return Promise.reject(new TypeError("Load failed"));
  };
  const shown = current;
  $("roll-go").click();
  await waitFor(() => !roll && noteSource === rollSummary, "The dialog stayed open");
  window.fetch = originalFetch;
  check(!batch && words() === "Could not confirm the film base match." && !$("export").disabled, "Missing warning");
  check(current !== shown, "The page kept the settings from before the match");
  check(stops > 1 && (await late()).status === 409, "A late request started a match");
  dismissNote();
}

// Another measurement can start while the list is still being read again. Only one loop follows it.
await review();
let listed, answers = [];
window.fetch = async (url, options) => {
  if (url === "/api/roll/apply") throw new TypeError("Load failed");
  if (url === "/api/files") await new Promise((resolve) => { listed = resolve; });
  if (url === "/api/export/status" && listed) await new Promise((resolve) => answers.push(resolve));
  return originalFetch(url, options);
};
$("roll-go").click();
await waitFor(() => !roll && listed, "Reading the list again");
$("base-roll").click();
$("roll-go").click();
await waitFor(() => answers.length, "Measuring again");
listed();
await waitFor(() => noteSource === rollSummary, "Missing warning");
await new Promise((resolve) => setTimeout(resolve, 50));
window.fetch = originalFetch;
check(answers.length === 1, "Two loops followed one measurement");
answers[0]();
await waitFor(() => roll?.step === "review", "The measurement was lost");
$("roll-cancel").click();
dismissNote();

// If Apply arrives after all, just before the page gives up on it, the page follows it to its end.
await review();
let polls = 0, closed = false;
window.fetch = async (url, options) => {
  if (url !== "/api/export/status") return originalFetch(url, options);
  if (!polls++) return Response.json({ ...job, task: "", id: "", running: false });
  closed ||= !$("roll-flow").open;
  return originalFetch(url, options);
};
$("roll-go").click();
await waitFor(() => !roll && noteSource === rollSummary, "Following");
window.fetch = originalFetch;
check(polls > 1 && !closed && (words() === "Stopped. No changes made" || words().includes("3 frames")), "Lost track of a match under way");
dismissNote();

// A match the engine refuses says so, unless that's what Stop asked for.
for (const [stop, result] of [[false, "Could not apply film base."], [true, "Stopped. No changes made"]]) {
  await review();
  window.fetch = (url, options) => {
    if (url !== "/api/roll/apply") return originalFetch(url, options);
    if (stop) $("roll-cancel").click();
    return Promise.resolve(Response.json({ error: "this request arrived too late" }, { status: 409 }));
  };
  $("roll-go").click();
  await waitFor(() => !roll && noteSource === rollSummary, "Refusing Apply");
  window.fetch = originalFetch;
  check(!batch && words() === result, "Missing result");
  dismissNote();
}

// Stop also works while the open frame's last edit is still being written.
let release, rollRequests = 0;
const held = new Promise((resolve) => { release = resolve; });
window.fetch = async (url, options) => {
  if (url === "/api/settings") await held;
  if (url === "/api/roll") rollRequests++;
  return originalFetch(url, options);
};
edit("Exposure", () => { adj().exposure = 20; });
$("base-roll").click();
$("roll-go").click();
$("roll-cancel").click();
check($("roll-cancel").disabled && $("roll-cancel").textContent === "Stopping…", "Stop gave no response");
release();
await waitFor(() => !roll, "Stopping");
window.fetch = originalFetch;
check(!batch && !rollRequests, "Measured after Stop");
$("base-roll").click();
check(!$("roll-cancel").disabled, "Stop left the next match without Cancel");
$("roll-cancel").click();
