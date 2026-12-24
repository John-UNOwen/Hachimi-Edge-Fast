# v0.34.4-fork.1

The upstream base moved from v0.33.1 to v0.34.4, so this build carries everything upstream added in
between plus the fork's own work since fork.4. Two new switches, several upstream fixes, and the log
file changed shape. Nothing new does anything until you switch it on.

## Two config changes

**Show live slider** (`live_slider`, off). Upstream's playback slider, drawn over the Live scene and
skipped in photo mode.

**Free camera settings moved.** With upstream's free camera rework they sit at the top level of the
config instead of under `windows`. A config file written by an older build is read as defaults there,
so re-pick a saved free camera setup once.

## Upstream fixes now in the DLL

- The crash after the race results screen on Global is fixed.
- Seeking a replay near the end no longer softlocks. A seek is clamped to the finish time minus half a
  second.
- A soft reset clears the race caches, so the Race Stat HUD no longer keeps showing the race you left.
- `homescreen_bgseason` leaves the home screen alone while a home event is running. That override
  colliding with a special home screen is what used to break it.
- Clearing a custom window title restores the game's own title on Global (`Umamusume`) and Taiwan
  (`賽馬娘Pretty Derby`) instead of `umamusume`.
- The Config Editor stops discarding edits you have not saved. Saving a keybind, resetting the race
  HUD's draggable row, or an outside change to the config file now merges only the fields that actually
  changed outside, instead of overwriting your draft.
- Dependency security bumps, `serde_json` to 1.0.157 among them.

## The log file was rewritten upstream

The same logger now serves Windows and Android, and it writes each line straight to `hachimi.log` with
no buffering, so the lines a crash cut off are on disk. It also limits itself:

- 10 MiB of ordinary lines per session, plus 1 MiB held back for errors. Past that only errors are
  written, and the file closes when the reserve runs out.
- Rate limits: 2000 lines at once then 30 a second for info and debug, 100 then 15 a second for
  warnings and for errors. A single line is cut at 4 KiB.
- Shedding is reported. You will see `rate-limited N log line(s)` and, at the cap,
  `session log write limit reached (10 MiB); suppressing non-error logs`. If you are sending a log to
  explain a stuck screen, look for those two lines first.
- A non-error line no longer names the module that wrote it. Error lines still do.
- Two startup lines, the native sqlite hook successes, are debug level now, so they only appear with
  `debug_mode`.

## New from this fork since fork.4

**Export career** is a button in the menu. One press writes the run as the game itself holds it: the
character with card, grade, fan count and motivation, the five parameters and their caps, the aptitude
grades, skill points, acquired skills with levels, skill hints with their levels and discounts, and the
skill screen's rows with their prices when that screen was last open. The file lands as
`career_<charaId>_<epoch>.json` in the game root, and the mod tells you the name or says why it refused.
No pointer is remembered from a screen: the career state is stamped each time the game reads it, the
career is re-derived by calling the game's own getter, and obscured numbers are decoded through the class
that owns them.

**Scrolling screenshot** got the input rewritten. The wheel leads now: the pointer is parked over the aim
point with a real input move, so the widget the game raycasts for its scroll handler is the one under the
cursor, and the notches go in after that. If no probe point moves, the same ladder retries as a real
drag. A step counts only when the next frame can be placed under the last one, so a dialog closing behind
a stray press is rejected rather than eating a row. The drag ends when the list comes to rest, and every
step is logged.

**A stalled cut-in or live screen has exits.** The Inspiration lever escalates rung by rung, and on a park
it clicks the live's own Skip and the stalled cut's put-away door. Each action writes its own line.

**More to report with `debug_mode`.** New probe and census lines cover the career skill buy screen, the
cut scale and the helper skip, and the Venus flow.

## Install

Close the game, replace `cri_mana_vpx.dll` in the game root, keep the copy you had. The menu key
(`Insert` by default) opens the menu, the Config Editor's Performance tab carries the switches. All of
it is client side presentation: no server call, purchase path, race simulation or save format is
touched.
