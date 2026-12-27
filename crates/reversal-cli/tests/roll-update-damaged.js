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
$("roll-go").click();
await waitFor(() => roll?.step === "update" && roll.problem);
check(roll.problem.includes("b.dng") && !current, "Missing unreadable scan");
check((await ask("/api/files")).migration.files.length === 2, "Failed measurement changed the match");
$("roll-update-reset").click();
await waitFor(() => current && !opening);
check(!current.settings.roll && !hints().base_rgb && hints().base, "The original sample was lost");
check(adj().exposure === 17 && adj().crop, "Reset changed Crop or Develop");
check(!migration && !$("export").disabled, "Still locked after Reset");
await open("c.dng");
check(current.file === "c.dng", "Could not open another healthy frame");
