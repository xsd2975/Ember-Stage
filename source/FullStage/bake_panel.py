"""Bake Stage dials and raised/pressed switches. Never save the input .blend.

From Ember, after plugin_skin.py:
  blender -b 'FullStage/Nord Stage 4 88.blend' --python-exit-code 1 -P FullStage/bake_panel.py
  python FullStage/pack_skin.py

Arrange parts in one spaced orthographic grid, with a gutter for the shadow
catcher. No per-object camera fitting: the images use the same scale and
optical centres as control-map.json. One Blender unit is 100 mm.
"""
import json
from pathlib import Path
import bpy

root = Path(__file__).resolve().parent
output = root / 'control_passes'
output.mkdir(exist_ok=True)
controls = json.loads((root / 'control-map.json').read_text(encoding='utf8'))['controls']
scene = bpy.context.scene
scene.camera = scene.objects['01 • Elevation']
pitch, cols, rows = 208, 16, 9
units = 13.62 / 6400
scene.render.resolution_x = cols * pitch
scene.render.resolution_y = rows * pitch
scene.render.resolution_percentage = 100
scene.camera.data.ortho_scale = cols * pitch * units
scene.render.film_transparent = True
scene.render.image_settings.file_format = 'PNG'
scene.render.image_settings.color_mode = 'RGBA'
scene.render.image_settings.color_depth = '8'
scene.render.use_persistent_data = True
scene.cycles.use_denoising = True
scene.cycles.device = 'CPU'
try:
    prefs = bpy.context.preferences.addons['cycles'].preferences
    prefs.compute_device_type = 'OPTIX'
    prefs.get_devices()
    for dev in prefs.devices:
        dev.use = dev.type == 'OPTIX'
    if any(dev.use for dev in prefs.devices):
        scene.cycles.device = 'GPU'
except Exception as exc:
    print(exc)

for o in scene.objects:
    if o.type not in ('LIGHT', 'CAMERA', 'EMPTY'):
        o.hide_render = True
buttons = []
dials = []
# The five unmarked endless encoders receive the same index as the other
# small knobs to make incremental turns visible. Align every line to noon.
index_model = scene.objects['Encoder']
for slot, c in enumerate(controls[97:]):
    if c['kind'] not in ('dial', 'button'):
        continue
    obj = scene.objects[c['name']]
    obj.location.x = (slot % cols + .5 - cols / 2) * pitch * units
    obj.location.y = (rows / 2 - .5 - slot // cols) * pitch * units
    if c['kind'] == 'button':
        obj.hide_render = False
        buttons.append(obj)
        continue
    obj.rotation_euler.z = 0.
    if len(obj.children) == 1:
        for child in index_model.children:
            if child.name.startswith(('Indicator', 'Skirt stripe')):
                part = child.copy()
                scene.collection.objects.link(part)
                part.parent = obj
    assert len(obj.children) == 3, obj.name
    for child in obj.children:
        child.hide_render = False
        dials.append(child)
assert len(dials) == 31 * 3 and len(buttons) == 97

bpy.ops.mesh.primitive_plane_add(size=20, location=(0, 0, .9983))
plane = bpy.context.object
matte = bpy.data.materials.new('Panel receiver')
matte.use_nodes = True
shader = matte.node_tree.nodes.get('Principled BSDF')
shader.inputs['Base Color'].default_value = (.09, .10, .12, 1)
shader.inputs['Roughness'].default_value = 1
shader.inputs['Specular IOR Level'].default_value = 0
plane.data.materials.append(matte)
for state in ('up', 'down'):
    if state == 'down':
        for child in dials:
            child.hide_render = True
        for button in buttons:
            # 2.5 mm travel. Slight projected recession into the bezel
            # keeps the press readable from directly above.
            button.location.z -= .025
            button.location.y -= 1.5 * units
            button.scale.x *= .94
            button.scale.y *= .94
    for shadow in (False, True):
        for part in dials + buttons:
            part.visible_camera = not shadow
        plane.visible_camera = shadow
        plane.is_shadow_catcher = shadow
        scene.cycles.samples = 72 if shadow else 40
        kind = 'shadow' if shadow else 'face'
        scene.render.filepath = str(output / f'panel_{state}_{kind}.png')
        bpy.ops.render.render(write_still=True)
