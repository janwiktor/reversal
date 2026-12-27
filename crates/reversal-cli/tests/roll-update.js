// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

const check = (ok, message) => { if (!ok) throw new Error(message); };
const waitFor = async (ready) => {
  for (const start = Date.now(); Date.now() - start < 8000;) {
    if (ready()) return;
    await new Promise((resolve) => setTimeout(resolve, 10));
  }
  throw new Error($("roll-body").textContent + " " + $("note-words").textContent);
};
await waitFor(() => roll?.step === "update");
check(!current && !opening && $("roll-flow").open, "A frame opened before updating");
check(!offerShown && !$("roll-update-reset").hidden, "Offered to resume before updating");
$("roll-cancel").click();
check(!roll && !$("open-roll").hidden && !current, "Cancel opened the roll");
$("open-roll").click();
await waitFor(() => roll?.step === "update");
const measure = async () => {
  $("roll-go").click();
  await waitFor(() => roll?.step === "review" && !$("roll-go").disabled);
};
await measure();
check(roll.readings.length === 2 && roll.ticked.has("a.dng") && !roll.ticked.has("b.dng"), "Wrong default references");
$("roll-cancel").click();
check(roll?.step === "update" && !current, "Cancel skipped the question");
await measure();
$("roll-go").click();
await waitFor(() => current && !opening);
if (noteSource === rollSummary) dismissNote();
check(offerShown && !migration && !roll, "Update lost the interrupted save");
check(adj().exposure === 17 && adj().crop && hints().base_rgb[0] < 0.1, "Stale base or lost settings");
check(!(await ask("/api/files")).migration, "Asked twice");
await open("b.dng");
check(!hints().base_rgb && !hints().base && current.settings.roll.rgb[0] < 0.1, "Detect was lost");
