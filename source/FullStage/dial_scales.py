"""Shared bake/pack dimensions. Angles increase clockwise from twelve o'clock."""
from pathlib import Path
import json

ROOT = Path(__file__).resolve().parent
OUT = ROOT / 'control_passes'
CONTROLS = json.loads((ROOT / 'control-map.json').read_text(encoding='utf8'))['controls']
PANEL = [i for i, c in enumerate(CONTROLS) if c['kind'] == 'dial']
DOCK = ['VOLUME', 'TOUCH', 'RELEASE', 'TIMBRE', 'SPACE', 'KEY UP']
ENCODERS = (127, 141, 170, 171, 172)
SWEEP = set(range(-135, 136, 10)) | {0}
assert len(PANEL) == 31
# 6x6 Stage and 3x2 software knobs in each Blender exposure.
LAYOUTS = {'dial': (6, 110, 80, 32), 'dock': (3, 200, 160, 20)}


def scale(id):
    if id in ENCODERS:
        return list(range(0, 360, 15))
    if id == 97:  # master, unmarked
        return sorted(SWEEP)
    if id == 194:  # Arp Range in quarter-octave increments and continuous Gate Env
        return sorted(SWEEP | {-112 + 57 * i / 4 for i in range(13)})
    # Original silk positions in stage4.py, dial()
    divisions = 4 if id == 182 else 7 if id == 209 else 6 if 210 <= id <= 212 else 10
    return sorted(SWEEP | {-129 + 258 * i / divisions for i in range(divisions + 1)})


# Dock ticks are 13.5 degrees apart. Compact has 11.25 degree spacing.
DOCK_SCALE = sorted(SWEEP | {13.5 * i for i in range(-10, 11)}
                    | {11.25 * i for i in range(-12, 13)})
ANGLES = {'dial': [scale(i) for i in PANEL], 'dock': [DOCK_SCALE] * len(DOCK)}
