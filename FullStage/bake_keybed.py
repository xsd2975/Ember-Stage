"""Render key travel against the actual neighbours. No writes to the source blend.

From Ember:
  blender -b "FullStage/Nord Stage 4 88.blend" --python-exit-code 1 -P FullStage/bake_keybed.py
  python FullStage/pack_keybed.py
A quick check of the left octave is available by adding -- preview.
"""
from pathlib import Path
from math import asin
import sys
import bpy

output = Path(__file__).resolve().parent / 'control_passes'
output.mkdir(exist_ok=True)
scene = bpy.context.scene
scene.camera = bpy.data.objects['01 • Elevation']
scene.render.resolution_x, scene.render.resolution_y = 6400, 1940
scene.render.resolution_percentage = 100
scene.render.use_border = True
scene.render.use_crop_to_border = True
scene.render.border_min_y = 140.25 / 1940
scene.render.border_max_y = 980.25 / 1940
preview = 'preview' in sys.argv
scene.render.border_min_x = 256.25 / 6400
scene.render.border_max_x = (1536.25 if preview else 6144.25) / 6400
scene.render.use_persistent_data = True
scene.cycles.samples = 12 if preview else 40
scene.cycles.use_denoising = True
scene.cycles.device = 'CPU'
try:
    prefs = bpy.context.preferences.addons['cycles'].preferences
    prefs.compute_device_type = 'OPTIX'
    prefs.get_devices()
    for d in prefs.devices:
        d.use = d.type == 'OPTIX'
    if any(d.use for d in prefs.devices):
        scene.cycles.device = 'GPU'
except Exception as e:
    print(e)

notes = {int(o['MIDI']): o for o in scene.objects if 'MIDI' in o}
assert sorted(notes) == list(range(21, 109))
# One Blender unit is 100 mm. Rotate about the existing rear hinges.
# A small projected travel compensates for the strictly top-down camera,
# which would otherwise hide the entire key dip behind the key itself.
for take in ('white0', 'white1', 'black', 'rest'):
    natural = 0
    for n in range(21, 109):
        key = notes[n]
        sharp = n % 12 in (1, 3, 6, 8, 10)
        group = 'black' if sharp else f'white{natural % 2}'
        if not sharp:
            natural += 1
        travel = (8.5 if sharp else 10.) if take == group else 0.
        key.rotation_euler.x = asin(travel / (99 if sharp else 162.8))
        key.scale.y = 1. - .26 * travel / (99 if sharp else 162.8)
    scene.render.filepath = str(output / ('keys_' + take + '.png'))
    bpy.ops.render.render(write_still=True)
