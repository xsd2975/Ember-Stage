"""Bake one isolated RGBA control and Cycles shadow per part, never save a blend."""
import json
import sys
from pathlib import Path
import bpy

ROOT = Path(__file__).resolve().parent
OUT = ROOT / "control_passes"
OUT.mkdir(exist_ok=True)
CONTROLS = json.loads((ROOT / 'control-map.json').read_text(encoding='utf8'))['controls']
PREVIEW = 'preview' in sys.argv
SIZE = 320

def setup(file, camera, pixels_per_unit, z):
    bpy.ops.wm.open_mainfile(filepath=str(file))
    s = bpy.context.scene
    if camera:
        s.camera = bpy.data.objects[camera]
    s.camera.data.ortho_scale = SIZE / pixels_per_unit
    for o in s.objects:
        if o.type not in ('LIGHT', 'CAMERA', 'EMPTY'):
            o.hide_render = True
    s.render.resolution_x = s.render.resolution_y = SIZE
    s.render.resolution_percentage = 100
    s.render.film_transparent = True
    s.render.image_settings.file_format = 'PNG'
    s.render.image_settings.color_mode = 'RGBA'
    s.render.image_settings.color_depth = '8'
    s.render.use_persistent_data = True
    s.cycles.use_adaptive_sampling = False
    s.cycles.use_denoising = True
    s.cycles.device = 'CPU'
    prefs = bpy.context.preferences.addons['cycles'].preferences
    try:
        prefs.compute_device_type = 'OPTIX'
        prefs.get_devices()
        for dev in prefs.devices:
            dev.use = dev.type == 'OPTIX'
        if any(d.use for d in prefs.devices):
            s.cycles.device = 'GPU'
    except Exception as error:
        print(error)
    bpy.ops.mesh.primitive_plane_add(size=40, location=(0,0,z))
    plane = bpy.context.object
    plane.name = 'Neutral panel'
    matte = bpy.data.materials.new('Diffuse receiver')
    matte.use_nodes = True
    shader = matte.node_tree.nodes.get('Principled BSDF')
    shader.inputs['Base Color'].default_value = (.09,.10,.12,1)
    shader.inputs['Roughness'].default_value = 1
    shader.inputs['Specular IOR Level'].default_value = 0
    plane.data.materials.append(matte)
    return s, plane

def bake(scene, plane, index, parts):
    pivot = parts[0].matrix_world.translation
    scene.camera.location.xy = pivot.xy
    print('Control',index,[o.name for o in parts],flush=True)
    for shadow in (True, False):
        for o in parts:
            o.hide_render = False
            o.visible_camera = not shadow
        plane.visible_camera = shadow
        plane.is_shadow_catcher = shadow
        scene.cycles.samples = 32 if PREVIEW else (112 if shadow else 48)
        name = 'shadow' if shadow else 'control'
        scene.render.filepath = str(OUT / f'{name}_{index:02}.png')
        bpy.ops.render.render(write_still=True)
    for o in parts:
        o.hide_render = True

def stack(scene, anchor):
    return [o for o in scene.objects if o.type=='MESH' and o != anchor and
            (o.location.xy-anchor.location.xy).length < .00001]

stage, surface = setup(ROOT / 'Nord Stage 4 88.blend','01 • Elevation',6400/13.62,.9983)
for i,ref in enumerate([*range(88,97),103,105,118,120,160,162,164]):
    if PREVIEW and i not in (0,2,9):
        continue
    obj = bpy.data.objects[CONTROLS[ref]['name']]
    parts = [obj]
    if i>=9:
        parts.extend(o for o in stack(stage,obj) if abs(o.location.z - obj.location.z - .05)<.00001)
        assert len(parts)==2
    bake(stage,surface,i,parts)

panel, surface = setup(ROOT.parent / 'EmberPanel.blend',None,200,-.0001)
for i,label in enumerate(('VOLUME','TOUCH','RELEASE','TIMBRE','SPACE','KEY UP')):
    if PREVIEW and i:
        break
    obj = bpy.data.objects['Housing '+label]
    parts = [obj] + [o for o in stack(panel,obj) if o.location.z>0]
    assert len(parts)==5, [o.name for o in parts]
    bake(panel,surface,16+i,parts)
