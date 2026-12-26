// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

const check = (ok, message) => { if (!ok) throw new Error(message); };
const waitFor = async (ready) => {
  while (!ready()) await new Promise((resolve) => setTimeout(resolve, 10));
};
await waitFor(() => current && !opening);
const words = () => $("note-words").textContent;
const retry = $("note-action");
const originalFetch = window.fetch;
const failure = () => Response.json({ error: "Engine unavailable" }, { status: 503 });
let respond = failure, detailAttempts = 0, pausedAt;
window.fetch = (url, options) => {
  if (url === "/api/preview" && respond) return Promise.resolve(respond());
  if (url === "/api/detail") {
    detailAttempts++;
    if (detailAttempts === 1) {
      pausedAt = performance.now();
      return Promise.resolve(Response.json({ error: "Detail unavailable" },
        { status: 503, headers: { "Retry-After": "1" } }));
    }
    if (detailAttempts === 2) return Promise.resolve(new Response("broken JPEG"));
  }
  return originalFetch(url, options);
};

// Even a failed first preview offers recovery, with no guess at the cause.
await open("b.dng");
check($("view").hidden && $("message").textContent === "b.dng", "Still opening or showing another frame");
check($("note-line").textContent === "Could not update preview. Details" && $("note").getAttribute("role") === "alert",
  "A temporary failure was misidentified or faded");
$("note-details").click();
check(!$("note-more").hidden && $("note-more").textContent === "Engine unavailable", "Missing diagnostic");
status("Tone changed");
check(noteSource === refresh && retry.textContent === "Retry", "A confirmation displaced Retry");
status("Saved 1 of 2 DNGs\nb.dng: Storage full", { source: batchSummary, retain: true });
check($("note-line").textContent === "Saved 1 of 2 DNGs. Details" && !$("note-details").hidden, "Preview hid the save result");
dismissNote();
check(noteSource === refresh && retry.textContent === "Retry", "Save result lost the preview Retry");
adj().exposure = 1;
respond = null;
retry.click();
await waitFor(() => !rendering);
check(!$("view").hidden && shownShot.job.file === "b.dng" && shownShot.job.settings.adjust.exposure === 1,
  "Retry didn't render the open frame with the latest settings");

const previous = shownShot;
adj().exposure = 2;
respond = () => new Response("broken JPEG");
await refresh();
check(noteSource === refresh && shots.positive === previous && $("photo").src === previous.url,
  "An unreadable image replaced the working preview");
respond = () => Response.json({ reason: "Out of memory", error: "Allocation failed" }, { status: 500 });
retry.click();
await waitFor(() => !rendering);
check($("note-line").textContent === "Could not update preview. Out of memory. Details", "Lost the confirmed cause on a failed Retry");
status("Saved a-positive.dng", { source: batchSummary, retain: true });
respond = null;
await refresh();
check(words() === "Saved a-positive.dng", "Preview recovery erased a save result");
dismissNote();
check(!noteAction && shownShot !== previous, "Successful refresh left a stale error or cached the bad image");

// Let the old failure arrive only after another frame opens.
let release;
respond = () => new Promise((resolve) => { release = resolve; });
adj().exposure = 3;
const late = refresh();
await open("a.dng");
respond = null;
release(failure());
await late;
await waitFor(() => !rendering);
check(shownShot.job.file === "a.dng" && noteSource !== refresh, "Another frame inherited a preview error");

// A memory pause followed by an unreadable detail should recover without a gesture.
status();
const fitted = shownShot;
scanScale = Math.max(scanScale, 4 * devicePixelRatio * fitSize.width / $("photo").naturalWidth);
zoomTo(3, stageBox());
await waitFor(() => detailAttempts >= 2);
check(performance.now() - pausedAt >= 990, "Requested detail before the engine's pause ended");
await waitFor(() => detailNow());
check(detailAttempts === 3 && shownShot === fitted && !noteSource && !$("detail").hidden,
  "Detail didn't recover silently over the standard preview");

// A white preview clips highlights. Only the engine knows what the DNG keeps.
const white = document.createElement("canvas");
white.width = white.height = 8;
const ctx = white.getContext("2d");
ctx.fillStyle = "white";
ctx.fillRect(0, 0, white.width, white.height);
const highlights = new Image();
await loadImage(highlights, white.toDataURL());
const label = $("clip-label"), high = $("clip-high"), stored = $("stored");
histogram(highlights, 0);
check(label.title === "Clipping in the preview." && high.title === "Highlight clipping in the preview." &&
  stored.hidden, "Preview clipping made a claim about the full scan");
histogram(highlights, 0.0008);
check(!stored.hidden && stored.textContent === "0.08% of measured pixels beyond DNG range" &&
  stored.title === "Lower Exposure to preserve highlights.", "Missing measured DNG clipping");
histogram(highlights, CLIP_STORED / 2);
check(!high.title.includes("only") && stored.hidden, "Small DNG loss was described as preview only");
