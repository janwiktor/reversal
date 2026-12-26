// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

const check = (ok, message) => { if (!ok) throw new Error(message); };
const waitFor = async (ready) => {
  while (!ready()) await new Promise((resolve) => setTimeout(resolve, 10));
};
await waitFor(() => current && !opening);
check(phoneLayout.matches, "The page did not take the phone layout");
const modeButton = (mode) => document.querySelector(`#modes [data-mode="${mode}"]`);

// The reminder's Show areas goes on to Setup, where the areas are adjusted, whatever the panel
// showed.
await setHint("base", { x0: 0.1, y0: 0.1, x1: 0.2, y1: 0.3 });
const areasInSetup = () => tool === "show" && $("show-areas").offsetWidth > 0 &&
  modeButton("setup").getAttribute("aria-pressed") === "true";
for (const [from, leave] of [
  ["Crop", () => modeButton("crop").click()],
  ["the frames list", () => showFrames(true)],
  ["a panel put away", () => showPanel(false)],
]) {
  leave();
  straightenMoved(adj().straighten + 1);
  await measureStraightened();
  check(noteAction === showAreas, "No film base reminder over " + from);
  $("note-action").click();
  check(areasInSetup(), "Show areas did not go from " + from + " to Setup");
}

// Setup's own button leaves its panel where it was scrolled to.
$("show-areas").click();
check(!tool, "Show areas did not close");
endMotion(document.body, "size", true);
$("dock").style.maxHeight = "100px";
$("dock").scrollTop = 20;
const scrolled = $("dock").scrollTop;
$("show-areas").click();
check(scrolled > 0 && areasInSetup() && $("dock").scrollTop === scrolled, "Show areas moved the Setup panel");
