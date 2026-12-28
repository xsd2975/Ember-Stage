"""Render independent rotary frames from two existing scenes, keeping lighting fixed.

From Ember:
  blender -b -t 6 --factory-startup --python-exit-code 1 -P FullStage/bake_dials.py
  python FullStage/pack_dials.py
Add -- dial or -- dock to bake just one scene. The project files are read only.
"""
import sys
import math
import bpy
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from dial_scales import ROOT, OUT, CONTROLS, PANEL, DOCK, ANGLES, LAYOUTS


def setup(name):
    stage = name == 'dial'
    file = ROOT / 'Nord Stage 4 88.blend' if stage else ROOT.parent / 'EmberPanel.blend'
    bpy.ops.wm.open_mainfile(filepath=str(file))
    scene = bpy.context.scene
    if stage:
        scene.camera = scene.objects['01 • Elevation']
    for obj in scene.objects:
        if obj.type not in ('LIGHT', 'CAMERA', 'EMPTY'):
            obj.hide_render = True
    cols, pitch, _, _ = LAYOUTS[name]
    rows = math.ceil(len(ANGLES[name]) / cols)
    unit = 13.62 / 6400 if stage else .005
    scene.camera.data.ortho_scale = cols * pitch * unit
    scene.render.resolution_x = cols * pitch
    scene.render.resolution_y = rows * pitch
    scene.render.resolution_percentage = 100
    scene.render.film_transparent = True
    scene.render.image_settings.file_format = 'PNG'
    scene.render.image_settings.color_mode = 'RGBA'
    scene.render.image_settings.color_depth = '8'
    scene.render.use_persistent_data = True
    scene.cycles.use_denoising = True
    scene.cycles.samples = 32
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
    pivots = []
    for i, item in enumerate(PANEL if stage else DOCK):
        pivot = panel_part(scene, item) if stage else dock_part(scene, item)
        pivot.location.x = (i % cols + .5 - cols / 2) * pitch * unit
        pivot.location.y = (rows / 2 - .5 - i // cols) * pitch * unit
        for child in pivot.children:
            child.hide_render = False
            # No neighbouring control should cast a moving shadow onto this cap.
            child.visible_shadow = False
        pivots.append(pivot)
    return scene, pivots


def panel_part(scene, id):
    obj = scene.objects[CONTROLS[id]['name']]
    if len(obj.children) == 1:
        for child in scene.objects['Encoder'].children:
            if child.name.startswith(('Indicator', 'Skirt stripe')):
                clone = child.copy()
                scene.collection.objects.link(clone)
                clone.parent = obj
    assert len(obj.children) == 3, obj.name
    return obj


def dock_part(scene, label):
    housing = scene.objects['Housing ' + label]
    meshes = [o for o in scene.objects if o.type == 'MESH' and o.location.z > 0
              and not o.parent and (o.location.xy - housing.location.xy).length < .00001]
    assert len(meshes) == 4, label
    pivot = bpy.data.objects.new('Axis ' + label, None)
    scene.collection.objects.link(pivot)
    pivot.location = housing.location
    for part in [housing, *meshes]:
        part.parent = pivot
        part.location -= pivot.location
    # The original dock uses a drawn line. Add a real silk index over the cap.
    bpy.ops.mesh.primitive_cube_add(size=1.)
    mark = bpy.context.object
    mark.name = 'Index ' + label
    mark.dimensions = (.032, .158, .002)
    mark.parent = pivot
    mark.location = (0., .177, .2495)
    mark.rotation_euler.x = -.028
    mark.data.materials.append(bpy.data.materials['Warm white • silk'])
    return pivot


def render(name):
    scene, pivots = setup(name)
    frames = ANGLES[name]
    for n in range(max(map(len, frames))):
        for pivot, angles in zip(pivots, frames):
            if n == len(angles):
                for child in pivot.children:
                    child.hide_render = True
            elif n < len(angles):
                pivot.rotation_euler.z = -math.radians(angles[n])
        scene.render.filepath = str(OUT / f'{name}_angle_{n:02d}.png')
        bpy.ops.render.render(write_still=True)


OUT.mkdir(exist_ok=True)
for name in ANGLES:
    if '--' not in sys.argv or name in sys.argv[sys.argv.index('--') + 1:]:
        render(name)
