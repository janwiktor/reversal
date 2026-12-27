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
check(migration.references.join() === "b.dng", "Original reference was lost");
$("roll-go").click();
await waitFor(() => current && !opening);
check(!migration && hints().base_rgb[0] < 0.1, "Did not refresh Roll");
await open("b.dng");
check(!hints().base_rgb && !hints().base && current.settings.roll, "Detect was lost");
check(!adj().straighten && adj().exposure === 17, "The reference angle replaced the current one");
