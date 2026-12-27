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
check($("roll-go").hidden, "Only one frame remains");
$("roll-update-reset").click();
await waitFor(() => current && !opening);
check(!current.settings.roll && !hints().base_rgb && hints().base, "The original sample was lost");
check(adj().exposure === 17 && adj().crop, "Reset changed Crop or Develop");

// Inaccessible settings outside the update stay local to their frame.
await open("c.dng");
check(!current && $("export").disabled && $("note-action").textContent === "Retry", "Opened inaccessible settings");
await open("b.dng");
check(current?.file === "b.dng" && !migration && !roll, "Another frame stayed locked");
