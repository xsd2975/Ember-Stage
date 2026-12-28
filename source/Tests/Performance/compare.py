"""Run the same MIDI on each preset, then vary track and render thread counts."""
import argparse
import csv
import io
import os
from pathlib import Path
import random
import statistics
import subprocess


HERE = Path(__file__).resolve().parent
PRESETS = {
    "grand": ("white", 1),
    "ep": ("Bryn Bliska Sound Bank/Sauced EP BB.ns4p", 1),
    "organ": ("Filipe Martins Sound Bank/Driv Organ FLP.ns4p", 8),
    "synth": ("Mr Klynik Signature Sound Bank/Synth Wav80.ns4p", 100),
    "worship": ("Mr Klynik Signature Sound Bank/Klynik LaWorship.ns4p", 37),
    "arp": ("Bryn Bliska Sound Bank/Arp City BB.ns4p", 127),
    "stress": ("stress", 127),
}
SECTIONS = ["idle", "single", "chords", "pedal", "tail"]


def measure(exe, name, tracks, threads):
    program, mask = PRESETS[name]
    run = subprocess.run(
        [exe, "--play-bench", program, str(tracks)], cwd=HERE, stdout=subprocess.PIPE,
        env=dict(os.environ, EMBER_RENDER_THREADS=str(threads)), timeout=120,
    )
    data = run.stdout.decode("utf-8", errors="replace")
    if run.returncode or "section,tracks" not in data:
        raise RuntimeError(f"{program}, {tracks} tracks, {threads} threads failed\n{data}")
    rows = list(csv.DictReader(io.StringIO(data[data.index("section,tracks"):])))
    if ([r["section"] for r in rows] != SECTIONS or
            any(int(r["mask"]) != mask or int(r["tracks"]) != tracks for r in rows)):
        raise RuntimeError(f"Unexpected preset or incomplete timeline for {program}\n{data}")
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", type=Path, default=HERE.parents[2] / "Smoke.exe")
    parser.add_argument("--rounds", type=int, default=3)
    parser.add_argument("--output", type=Path, required=True, help="new CSV for per-run measurements")
    args = parser.parse_args()
    if args.rounds < 1:
        parser.error("need at least one round")
    exe = args.exe.resolve(strict=True)
    # Reuse the default single-track runs in both comparisons.
    cases = [(name, 1, 7) for name in PRESETS]
    cases += [("grand", n, 7) for n in (2, 4)]
    cases += [(name, n, limit) for name in ("worship", "arp")
              for n in (1, 2, 4) for limit in (1, 2, 7) if (n, limit) != (1, 7)]
    rng = random.Random(71)
    hashes = {}
    results = {case: [] for case in cases}
    with args.output.open("x", encoding="utf-8", newline="") as out:
        writer = None
        for trial in range(1, args.rounds + 1):
            rng.shuffle(cases)
            for case in cases:
                name, tracks, limit = case
                rows = measure(exe, *case)
                digest = tuple(r["hash"] for r in rows)
                if hashes.setdefault(name, digest) != digest:
                    raise RuntimeError(f"PCM mismatch for {case} on round {trial}")
                if writer is None:
                    writer = csv.DictWriter(out, ["round", "preset", "limit", *rows[0]])
                    writer.writeheader()
                for row in rows:
                    writer.writerow(dict(row, round=trial, preset=name, limit=limit))
                out.flush()
                results[case].append(rows)
                print(trial, name, tracks, limit, "pedal P95", rows[3]["p95"], flush=True)
    print("preset,tracks,limit,idle50,single50,chords50,pedal50,tail50,pedal95,pedal99,total_overruns")
    for case, runs in results.items():
        def median(index, metric):
            return round(statistics.median(float(r[index][metric]) for r in runs), 2)
        print(*case, *(median(i, "p50") for i in range(len(SECTIONS))),
              median(3, "p95"), median(3, "p99"),
              sum(int(section["overruns"]) for r in runs for section in r), sep=",")


if __name__ == "__main__":
    main()
