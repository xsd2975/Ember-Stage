"""Pack four Cycles renders from bake_keybed.py into the JUCE keyboard atlas."""
from pathlib import Path
import json
import numpy as np
from PIL import Image

root = Path(__file__).resolve().parent
keys = json.loads((root / 'control-map.json').read_text(encoding='utf8'))['controls'][:88]
assert [k['MIDI'] for k in keys] == list(range(21, 109))
passes = {}
for take in ('white0', 'white1', 'black', 'rest'):
    with Image.open(root / 'control_passes' / f'keys_{take}.png') as source:
        assert source.size == (5888, 840), 'Re-render the full keyboard without -- preview'
        passes[take] = np.asarray(source.convert('RGB'))


def sharp(n):
    return 21 <= n <= 108 and n % 12 in (1, 3, 6, 8, 10)


# Use the same projection as pack_skin.py, including the rear white-key
# cutouts from stage4.py. Limit each sprite to its footprint at rest so
# overlapping chords never replace a neighbouring key with its rest pose.
scale = 6400 / 1362
atlas = Image.new('RGBA', (64 * 11, 400 * 8))
natural = 0
for i, key in enumerate(keys):
    n = key['MIDI']
    cx = round(key['top_px'][0])
    take = 'black' if sharp(n) else f'white{natural % 2}'
    natural += not sharp(n)
    region = np.s_[980 - 960:1780 - 960, cx - 64 - 256:cx + 64 - 256]
    down = passes[take][region].astype(np.float32)
    rest = passes['rest'][region].astype(np.float32)
    (left, bottom, _), (right, top, _) = key['bounds_mm']
    y, x = np.ogrid[980.5:1780:1, cx - 63.5:cx + 64:1]
    l, r = 3200 + left * scale, 3200 + right * scale
    end = 970 - bottom * scale
    depth = np.clip((y - 1012) / (end - 1012), 0, 1)
    # At 1200 px, key travel is just 2-3 px. Grade the reflected light
    # and contact shadows to keep it legible even at this viewing scale.
    if sharp(n):
        margin = np.minimum(x - l, r - x)
        glint = np.clip((down[:, :, 1] - 32) / 22, 0, 1)
        glint *= np.clip((margin - 7) / 5, 0, 1)
        down += (glint * (14 + 17 * depth))[:, :, None]
    else:
        cut = (y < 970 - top * scale + 105.85 * scale) * (7.22 * scale)
        margin = np.minimum(x - l - cut * sharp(n - 1), r - x - cut * sharp(n + 1))
        shadow = np.clip(rest - down - 2, 0, 15)
        down -= shadow * .65
        down *= (1 - .06 - .12 * depth - .18 * np.exp(-margin.clip(0) / 7))[:, :, None]
    mask = (y >= 1012) & (y < np.ceil(end)) & (margin >= 0)
    rgba = np.dstack((down.clip(0, 255).astype('uint8'), mask.astype('uint8') * 255))
    tile = Image.fromarray(rgba).resize((64, 400), Image.Resampling.LANCZOS)
    x0, y0, x1, y1 = tile.getbbox()
    assert 0 < x0 < x1 < 64 and 0 < y0 < y1 < 400
    assert tile.getpixel((32, 160))[3] == 255
    atlas.paste(tile, (64 * (i % 11), 400 * (i // 11)))
assert natural == 52
atlas.save(root.parent / 'keybed.png', optimize=True)
