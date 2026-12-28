"""Open the existing .blend in background mode. Never save changes to the model."""
import bpy
import json
from pathlib import Path

scene = bpy.context.scene
scene.camera = bpy.data.objects['01 • Elevation']
# Take the real object names from the model. Blender adds .001 suffixes and
# most FX dials have panel-specific names rather than the default Encoder.
controls = json.loads(Path(__file__).with_name('control-map.json').read_text(encoding='utf8'))['controls']
dials = {c['name'] for c in controls if c['kind'] == 'dial'}
buttons = {c['name'] for c in controls if c['kind'] == 'button'}
assert len(dials) == 31 and len(buttons) == 97
faders = [o for o in scene.objects if o.name.startswith('Fader ')]
for o in scene.objects:
    if o.type != 'MESH':
        continue
    if o.name.startswith(('Fader ', 'Drawbar ')) and not o.name.startswith('Drawbar light'):
        o.hide_render = True
    if (o.parent and o.parent.name in dials) or o.name in buttons:
        o.hide_render = True
    if o.active_material and o.active_material.name.startswith('On •'):
        o.active_material = bpy.data.materials['LED • grey']
    if any(abs(o.location.x-f.location.x)<0.001 and abs(o.location.y-f.location.y)<0.001
           and abs(o.location.z-f.location.z-0.05)<0.001 for f in faders):
        o.hide_render = True
scene.render.resolution_x,scene.render.resolution_y = 6400,1940
scene.cycles.samples = 10
try:
    p = bpy.context.preferences.addons['cycles'].preferences
    p.compute_device_type = 'OPTIX'
    p.get_devices()
    for d in p.devices:
        d.use = d.type == 'OPTIX'
    if any(d.use for d in p.devices):
        scene.cycles.device='GPU'
except Exception as e:
    print(e)
scene.render.filepath = str(Path(__file__).with_name('Skin_Base.png'))
bpy.ops.render.render(write_still=True)
