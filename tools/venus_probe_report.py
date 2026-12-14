"""Read a hachimi.log with the Venus probe lines and print what a career spent on the
Grandmasters animation flow.

The probe (src/il2cpp/hook/umamusume/SingleModeVenusProbe.rs) prints one line per door hit
with a millisecond stamp, the current view and the super skip bitmask. This script pairs
the start and end doors of each sequence into a wall time, lists the super skip state
changes, and prints the armed doors and dumped signatures from the startup lines.

    python tools/venus_probe_report.py run log/hachimi.log
    python tools/venus_probe_report.py --diff "run log/old.log" "run log/new.log"
    python tools/venus_probe_report.py --self-test
"""

from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

DOOR = re.compile(
    r"Venus probe: (?P<door>.+?) n=(?P<n>\d+) t=(?P<t>\d+) ms view=(?P<view>-?\d+) "
    r"skip=(?P<skip>[01]+) v=(?P<value>[-0-9.eE]+)\s*$"
)
SKIP = re.compile(
    r"Venus probe: super skip slot (?P<slot>\d+) = (?P<value>true|false) at (?P<t>\d+) ms "
    r"view (?P<view>-?\d+) mask=(?P<mask>[01]+)\s*$"
)
ARMED = re.compile(r"Venus probe: door (?P<door>.+?) armed on (?P<owner>.+?)(?: \((?P<kind>generic|static)\))?\s*$")
CLASS = re.compile(r"Venus probe: class (?P<name>.+?)\s*$")
SIGNATURE = re.compile(r"Venus probe:\s{3}(?P<signature>\S.*)$")
MISSING_CLASS = re.compile(r"Venus probe: class (?P<name>.+?) not found")
HOOKS = re.compile(r"Hooking finished: (?P<hooks>\d+) hooks armed in one pass, (?P<seconds>[\d.]+) s")

# start door -> end door, and the gap above which the end belongs to another sequence.
PAIRS: list[tuple[str, str, int]] = [
    (
        "PartsSingleModeScenarioVenusGetSpiritFlashPlayer::PlayGetSpiritFromFragment",
        "PartsSingleModeScenarioVenusGetSpiritFlashPlayer::PlayOut",
        30_000,
    ),
    (
        "PartsSingleModeScenarioVenusGetSpiritFlashPlayer::PlayGetSpiritFromTree",
        "PartsSingleModeScenarioVenusGetSpiritFlashPlayer::PlayOut",
        30_000,
    ),
    (
        "PartsSingleModeScenarioVenusSpiritFragmentList::PlayGetFlagment",
        "PartsSingleModeScenarioVenusSpiritFragmentList::PlayOut",
        30_000,
    ),
    (
        "PartsSingleModeScenarioVenusSpiritFragmentList::PlayGetFlagmentAsync",
        "PartsSingleModeScenarioVenusSpiritFragmentList::PlayOut",
        30_000,
    ),
    (
        "SingleModeScenarioVenusSpiritCutin::OnPlayCutin",
        "SingleModeScenarioVenusSpiritCutin::OnEndCutin",
        30_000,
    ),
    (
        "TrainingCuttVenusController::PlayTrainingCutt",
        "TrainingCuttVenusController::PlayOutGetSpirit",
        60_000,
    ),
    (
        "PartsSingleModeScenarioVenusUseVenusSpiritPerformance::PlayUseItemPerformance",
        "PartsSingleModeScenarioVenusUseVenusSpiritPerformance::PlayModelAnimationAndParamUp",
        60_000,
    ),
    (
        "PartsSingleModeScenarioVenusSpiritFragmentList::PlayGetFlagment",
        "PartsSingleModeScenarioVenusSpiritFragmentList::PlayOut(bool)",
        30_000,
    ),
    (
        "PartsSingleModeScenarioVenusSpiritFragmentList::PlayGetSpiritEffect",
        "PartsSingleModeScenarioVenusSpiritFragmentList::PlayOut(bool)",
        30_000,
    ),
    (
        "PartsSingleModeScenarioVenusUseVenusSpiritPerformance::PlayUseItemPerformance",
        "PartsSingleModeScenarioVenusUseVenusSpiritPerformance::StartMessageSequence",
        60_000,
    ),
    (
        "PartsSingleModeScenarioVenusUseVenusSpiritPerformance::StartMessageSequence",
        "DialogSingleModeScenarioVenusSpiritTree::CallbackPlayUseItemPerformance",
        60_000,
    ),
    (
        "DialogSingleModeScenarioVenusSpiritTree::CallbackPlayUseItemPerformance",
        "DialogSingleModeScenarioVenusSpiritTree::OnCloseDialog",
        60_000,
    ),
    (
        "PartsSingleModeScenarioVenusUseVenusSpiritPerformance::PlayOutWipeAnimation",
        "PartsSingleModeScenarioVenusUseVenusSpiritPerformance::Release",
        30_000,
    ),
    (
        "SingleModeScenarioVenusSpiritCutin::ShowSpiritUseTriggerFlash",
        "SingleModeScenarioVenusSpiritCutin::OnEndCutin",
        30_000,
    ),
]


class Log:
    def __init__(self) -> None:
        self.doors: list[tuple[str, int, int, int, int, float]] = []
        self.skips: list[tuple[int, bool, int, int, str]] = []
        self.armed: list[tuple[str, str, str]] = []
        self.classes: list[str] = []
        self.signatures: list[str] = []
        self.missing: list[str] = []
        self.hooks: tuple[int, float] | None = None


def parse(text: str) -> Log:
    log = Log()

    for line in text.splitlines():
        if "Venus probe:" not in line and "Hooking finished:" not in line:
            continue

        if match := HOOKS.search(line):
            log.hooks = (int(match.group("hooks")), float(match.group("seconds")))
            continue

        if "Venus probe:" not in line:
            continue

        if match := DOOR.search(line):
            log.doors.append(
                (
                    match.group("door"),
                    int(match.group("n")),
                    int(match.group("t")),
                    int(match.group("view")),
                    int(match.group("skip"), 2),
                    float(match.group("value")),
                )
            )
        elif match := SKIP.search(line):
            log.skips.append(
                (
                    int(match.group("slot")),
                    match.group("value") == "true",
                    int(match.group("t")),
                    int(match.group("view")),
                    match.group("mask"),
                )
            )
        elif match := ARMED.search(line):
            log.armed.append((match.group("door"), match.group("owner"), match.group("kind") or "plain"))
        elif match := MISSING_CLASS.search(line):
            log.missing.append(match.group("name"))
        elif match := CLASS.search(line):
            log.classes.append(match.group("name"))
        elif match := SIGNATURE.search(line):
            log.signatures.append(match.group("signature"))

    return log


def pair_durations(
    log: Log, start: str, end: str, max_gap: int
) -> list[float]:
    """Walls between each start hit and the first end hit inside the gap."""
    ends = [entry[2] for entry in log.doors if entry[0] == end]
    walls: list[float] = []

    for door, _n, started, _view, _skip, _value in log.doors:
        if door != start:
            continue

        for ended in ends:
            if started <= ended <= started + max_gap:
                walls.append(float(ended - started))
                break

    return walls


def state_at(log: Log, at_ms: int) -> int:
    mask = 0
    for _slot, value, t, _view, bits in log.skips:
        if t > at_ms:
            break
        mask = int(bits, 2) if value else mask
    return mask


def report(log: Log) -> str:
    out: list[str] = []

    if log.hooks:
        hooks, seconds = log.hooks
        out.append(f"startup: {hooks} hooks armed in one pass at {seconds} s")

    if log.classes or log.missing:
        out.append(f"classes: {len(log.classes)} dumped, missing {log.missing or 'none'}")
        out.append(f"signatures: {len(log.signatures)} lines")

    if log.armed:
        out.append(f"doors armed: {len(log.armed)}")
        for door, owner, kind in log.armed:
            out.append(f"  {door}  <- {owner} ({kind})")

    out.append("")
    counts: dict[str, list[tuple[int, int, int, float]]] = {}
    for door, _n, t, view, skip, value in log.doors:
        counts.setdefault(door, []).append((t, view, skip, value))

    if not counts:
        out.append("no door hits: the session never reached a Venus sequence")
        return "\n".join(out)

    out.append("door hits:")
    for door in sorted(counts, key=lambda name: -len(counts[name])):
        hits = counts[door]
        first, last = hits[0][0], hits[-1][0]
        views = sorted({hit[1] for hit in hits})
        out.append(f"  {len(hits):4d}  {door}")
        out.append(f"        first {first} ms, last {last} ms, views {views}")

    out.append("")
    out.append("sequence walls:")
    for start, end, max_gap in PAIRS:
        walls = pair_durations(log, start, end, max_gap)
        if not walls:
            out.append(f"  {start} -> {end}: no pair")
            continue
        mean = sum(walls) / len(walls)
        out.append(
            f"  n={len(walls)} mean={mean:.1f} ms max={max(walls):.1f} ms  {start} -> {end}"
        )

    out.append("")
    if log.skips:
        out.append("super skip changes:")
        for slot, value, t, view, mask in log.skips:
            out.append(f"  slot {slot} = {value} at {t} ms, view {view}, mask {mask}")
    else:
        out.append("super skip changes: none, the members were never read or written")

    fragment_doors = [door for door in counts if "VenusSpirit" in door or "VenusUse" in door]
    if fragment_doors and log.skips:
        out.append("")
        out.append("super skip mask at Venus door hits:")
        for door in sorted(fragment_doors):
            masks = sorted({hit[2] for hit in counts[door]})
            out.append(f"  {door}: masks {masks}")

    return "\n".join(out)


def diff(old: Log, new: Log) -> str:
    """Compare two runs, door by door and pair by pair, old first."""
    out = ["run comparison (old -> new):"]

    def counts(log: Log) -> dict[str, int]:
        totals: dict[str, int] = {}
        for door, _n, _t, _view, _skip, _value in log.doors:
            totals[door] = totals.get(door, 0) + 1
        return totals

    old_counts = counts(old)
    new_counts = counts(new)
    out.append("door hits:")
    for door in sorted(set(old_counts) | set(new_counts)):
        before = old_counts.get(door, 0)
        after = new_counts.get(door, 0)
        if before != after:
            out.append(f"  {before:4d} -> {after:4d}  {door}")
    if old_counts == new_counts:
        out.append("  no door count changed")

    def walls_text(log: Log, start: str, end: str, gap: int) -> str:
        walls = pair_durations(log, start, end, gap)
        if not walls:
            return "no pair"
        return (
            f"n={len(walls)} total={sum(walls) / 1000:.1f} s "
            f"mean={sum(walls) / len(walls):.1f} ms"
        )

    out.append("sequence walls:")
    for start, end, gap in PAIRS:
        out.append(
            f"  {walls_text(old, start, end, gap)} -> {walls_text(new, start, end, gap)}"
            f"  {start} -> {end}"
        )

    return "\n".join(out)


def self_test() -> None:
    text = """
2026-12-12T01:19:20.8103274Z [INFO] hachimi::il2cpp::hook: Hooking finished: 450 hooks armed in one pass, 0.172 s
2026-12-12T01:20:00.0000000Z [INFO] probe: Venus probe: class Gallop.PartsSingleModeScenarioVenusSpiritFragmentList
2026-12-12T01:20:00.0000001Z [INFO] probe: Venus probe:   Gallop.PartsSingleModeScenarioVenusSpiritFragmentList::PlayOut() -> System.Void
2026-12-12T01:20:00.0000002Z [INFO] probe: Venus probe: class TrainingCuttVenusController not found
2026-12-12T01:20:00.0000003Z [INFO] probe: Venus probe: door PlayOut armed on PartsSingleModeScenarioVenusSpiritFragmentList
2026-12-12T01:21:00.0000000Z [INFO] probe: Venus probe: super skip slot 6 = true at 1000 ms view 1101 mask=000100000000
2026-12-12T01:21:01.0000000Z [INFO] probe: Venus probe: PartsSingleModeScenarioVenusGetSpiritFlashPlayer::PlayGetSpiritFromFragment n=0 t=1100 ms view=1101 skip=000100000000 v=0
2026-12-12T01:21:01.1000000Z [INFO] probe: Venus probe: PartsSingleModeScenarioVenusGetSpiritFlashPlayer::PlayOut n=0 t=1350 ms view=1101 skip=000100000000 v=0
2026-12-12T01:21:02.0000000Z [INFO] probe: Venus probe: PartsSingleModeScenarioVenusGetSpiritFlashPlayer::PlayGetSpiritFromFragment n=1 t=2000 ms view=1101 skip=000100000000 v=0
2026-12-12T01:21:02.1000000Z [INFO] probe: Venus probe: PartsSingleModeScenarioVenusGetSpiritFlashPlayer::PlayOut n=1 t=2125 ms view=1101 skip=000100000000 v=0
"""
    log = parse(text)
    assert log.hooks == (450, 0.172), log.hooks
    assert log.missing == ["TrainingCuttVenusController"], log.missing
    assert len(log.signatures) == 1, log.signatures
    assert len(log.armed) == 1, log.armed
    assert len(log.skips) == 1, log.skips
    assert state_at(log, 0) == 0
    assert state_at(log, 1500) == int("000100000000", 2)

    walls = pair_durations(
        log,
        "PartsSingleModeScenarioVenusGetSpiritFlashPlayer::PlayGetSpiritFromFragment",
        "PartsSingleModeScenarioVenusGetSpiritFlashPlayer::PlayOut",
        30_000,
    )
    assert walls == [250.0, 125.0], walls

    rendered = report(log)
    assert "sequence walls" in rendered
    assert "n=2 mean=187.5 ms" in rendered, rendered

    comparison = diff(log, log)
    assert "run comparison (old -> new):" in comparison
    assert "no door count changed" in comparison

    print("self-test passed")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("log", nargs="?", help="path to hachimi.log")
    parser.add_argument("--diff", metavar="OLD_LOG", help="compare this run against an older log")
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()

    if args.self_test:
        self_test()
        return 0

    if not args.log:
        parser.print_help()
        return 2

    path = Path(args.log)
    if not path.is_file():
        print(f"no log at {path}", file=sys.stderr)
        return 2

    new = parse(path.read_text(encoding="utf-8", errors="replace"))
    print(report(new))

    if args.diff:
        old_path = Path(args.diff)
        if not old_path.is_file():
            print(f"no log at {old_path}", file=sys.stderr)
            return 2
        old = parse(old_path.read_text(encoding="utf-8", errors="replace"))
        print()
        print(diff(old, new))

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
