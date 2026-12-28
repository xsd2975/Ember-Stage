"""Build a 3D instrument faceplate for a separate interactive JUCE layer.
blender -b -t 6 --factory-startup -P panel.py [-- draft]
"""
import bpy as b, math as m, random, os, sys
from mathutils import Vector
from pathlib import Path
base=Path(__file__).resolve().parent
draft='draft' in sys.argv
random.seed(22)
b.ops.wm.read_factory_settings(use_empty=True)
S=b.context.scene
S.render.engine='CYCLES'
S.cycles.samples=12 if draft else 38
S.cycles.max_bounces=3
S.cycles.diffuse_bounces=2
S.cycles.glossy_bounces=2
S.cycles.use_denoising=True
S.cycles.use_adaptive_sampling=True
S.cycles.adaptive_threshold=.022
S.render.resolution_x=2400
S.render.resolution_y=1240
S.render.resolution_percentage=100
S.render.image_settings.file_format='PNG'
S.render.image_settings.color_mode='RGB'
S.render.image_settings.color_depth='8'
S.render.filepath=str(base / ('draft.png' if draft else 'panel.png'))
S.view_settings.view_transform='AgX'
S.view_settings.look='AgX - Medium High Contrast'
S.view_settings.exposure=-.2
S.world=b.data.worlds.new('Studio')
S.world.use_nodes=True
S.world.node_tree.nodes['Background'].inputs[0].default_value=(.27,.28,.32,1)
S.world.node_tree.nodes['Background'].inputs[1].default_value=.34
try:
 p=b.context.preferences.addons['cycles'].preferences
 p.compute_device_type='OPTIX'
 p.get_devices()
 for d in p.devices:d.use=d.type=='OPTIX'
 if any(d.use for d in p.devices):S.cycles.device='GPU'
except Exception as e:print(e)
def pos(x,y,z):return ((x-600)*.01,(310-y)*.01,z*.01)
def link(o):
 S.collection.objects.link(o)
 return o
def material(name,rgb,rough=.5,metal=0,grain=0,wood=False):
 a=b.data.materials.new(name)
 a.use_nodes=True
 a.diffuse_color=(*rgb,1)
 n=a.node_tree.nodes
 l=a.node_tree.links.new
 p=n.get('Principled BSDF')
 p.inputs['Base Color'].default_value=(*rgb,1)
 p.inputs['Roughness'].default_value=rough
 p.inputs['Metallic'].default_value=metal
 if grain or wood:
  tex=n.new('ShaderNodeTexCoord')
  no=n.new('ShaderNodeTexNoise')
  vc=n.new('ShaderNodeVectorMath');vc.operation='MULTIPLY'
  vc.inputs[1].default_value=(160,4,10) if wood else (100,100,100)
  l(tex.outputs['Object'],vc.inputs[0]);l(vc.outputs[0],no.inputs[0])
  no.inputs['Scale'].default_value=1.3
  no.inputs['Detail'].default_value=5
  no.inputs['Roughness'].default_value=.74
  no.inputs['Distortion'].default_value=.3 if wood else 0
  bp=n.new('ShaderNodeBump')
  bp.inputs['Strength'].default_value=.2
  bp.inputs['Distance'].default_value=.0038
  l(no.outputs['Fac'],bp.inputs['Height']);l(bp.outputs[0],p.inputs['Normal'])
  ramp=n.new('ShaderNodeValToRGB')
  for i,k in enumerate([1-grain,1+grain]):
   e=ramp.color_ramp.elements[i];e.position=.27+.45*i
   e.color=(*[x*k for x in rgb],1)
  l(no.outputs['Fac'],ramp.inputs[0]);l(ramp.outputs[0],p.inputs['Base Color'])
 return a
red=material('Carmine • powder coat',(.326,.003,.006),.455,.39,.45)
wood=material('Oxide • walnut end cheeks',(.111,.015,.007),.39,.13,.92,True)
dark=material('Black steel',(.016,.017,.02),.37,.42,.16)
charcoal=material('Inset • warm graphite',(.018,.018,.021),.43,.35,.39)
rubber=material('ABS • ribs',(.013,.013,.014),.31,.29,.17)
cap=material('Anodized • dial',(.020,.021,.022),.34,.64,.24)
glass=material('Black glass',(.001,.005,.008),.17,.68)
chrome=material('Satin nickel',(.42,.45,.49),.27,.8)
steel=material('Gunmetal',(.115,.122,.132),.29,.84)
black=material('Slot',(.0006,.0006,.0006),.67,.6)
ink=material('Warm white • silk',(1,.97,.89),.65)
tint=material('Warm gray • silk',(.49,.44,.39),.58)
led=material('LED • lens',(.054,.025,.011),.24,.36)
def mesh(name,vs,fs,mat,x,y,z):
 d=b.data.meshes.new(name)
 d.from_pydata(vs,[],fs)
 d.update()
 o=link(b.data.objects.new(name,d))
 o.location=pos(x,y,z)
 d.materials.append(mat)
 return o
def box(x,y,z,w,h,d,mat,r=0,name=None,a=0):
 vs=[(i*w*.005,j*h*.005,k*d*.005) for k in (-1,1) for i,j in [(-1,-1),(1,-1),(1,1),(-1,1)]]
 fs=[(0,3,2,1),(4,5,6,7)]+[(i,(i+1)%4,(i+1)%4+4,i+4) for i in range(4)]
 o=mesh(name or mat.name,vs,fs,mat,x,y,z)
 if r:
  mod=o.modifiers.new('Rounded edge','BEVEL')
  mod.width=r*.01;mod.segments=5
  mod.harden_normals=True
  o.modifiers.new('Planar normals','WEIGHTED_NORMAL')
 o.rotation_euler.z=a
 return o
def lathe(x,y,z,prof,mat,count=128,ribs=0,name=None):
 verts=[];fs=[]
 for ring,(r,h,*amp) in enumerate(prof):
  for i in range(count):
   theta=m.tau*i/count
   rd=r+(amp[0] if amp else 0)*m.cos(theta*ribs)
   verts.append((.01*rd*m.cos(theta),.01*rd*m.sin(theta),.01*h))
   if ring:
    v=ring*count+i;u=ring*count+(i+1)%count
    fs.append((v-count,u-count,u,v))
 fs.append(tuple(reversed(range(count))))
 fs.append(tuple(range(len(verts)-count,len(verts))))
 o=mesh(name or mat.name,verts,fs,mat,x,y,z)
 for p in o.data.polygons:
  if len(p.vertices)==4:p.use_smooth=True
 return o
def disc(x,y,z,r,mat,h=.26):
 return lathe(x,y,z,[(r,0),(r,h*.62),(r*.95,h)],mat,64)
def line(x1,x2,y,z,thick=1.15,mat=ink):
 box((x1+x2)*.5,y,z,x2-x1,thick,.024,mat)
fonts={}
def label(s,x,y,z,size,mat=ink,font='arialbd',spacing=1,wscale=1):
 if font not in fonts:fonts[font]=b.data.fonts.load('C:/Windows/Fonts/'+font+'.ttf')
 d=b.data.curves.new(s,'FONT')
 d.font=fonts[font]
 d.body=s
 d.align_x='CENTER';d.align_y='CENTER'
 d.size=.01*size
 d.space_character=spacing
 d.resolution_u=6
 o=link(b.data.objects.new(s,d))
 o.scale.x=wscale
 o.location=pos(x,y,z)
 o.data.materials.append(mat)
 return o
def screw(x,y,z):
 disc(x,y,z,5.4,black)
 lathe(x,y,z,[(4.9,.12),(4.8,.7),(4.0,1.27),(2.7,1.5)],steel,52)
 a=random.uniform(0,2)
 for i in range(2):box(x,y,z+1.55,5.2,1.48,.16,black,a=a+i*m.pi/2)
def knob(x,y,text,mn,mx):
 label(text,x,90,.09,17,spacing=1.02)
 for k in range(-12,13):
  theta=k*m.pi/16
  major=k%3==0
  h=7 if major else 3.6
  r=38.5+h*.5
  box(x+r*m.sin(theta),y-r*m.cos(theta),.10,1.9 if major else 1.1,h,.02,ink,a=-theta)
 label(mn,x-34,202,.12,11.5,font='ARIALNB')
 label(mx,x+34,202,.12,11.5,font='ARIALNB')
 lathe(x,y,0,[(36.5,0),(36.5,.5),(35.8,1.5),(34.8,1.9),(32,2.0)],dark,name='Housing '+text)
 lathe(x,y,1,[(34.2,.1),(34.2,1.15),(33.8,1.8),(33.35,2),(32,2)],steel)
 lathe(x,y,1.5,[(33,0),(33,3),(32.8,4,.58),(31.1,17,.64),(30.6,19,.58),(29.7,21,.44),(28.3,22.5),(28.1,21),(27.7,20)],rubber,384,48,'Fluted grip '+text)
 lathe(x,y,20,[(27.95,0),(27.8,1.35),(27.1,2.7),(26.6,3.45),(25.6,4.15),(24,4.26),(19,4.52),(8,4.76)],cap,name='Cap '+text)
 lathe(x,y,21,[(28.35,.1),(28.15,1.6),(27.6,2.25),(26.6,2.27)],chrome)
# Foundation
box(600,310,-22,1210,630,22,black)
box(600,369,-6,1152,120,11,charcoal,2,'Performance strip')
for x in [357,641,997]:
 box(x,369,-.42,1,95,.1,steel)
for x in [34,1166]:
 for y in [319,417]:screw(x,y,-.45)
box(600,154,-9,1152,308,18,red,5,'Folded aluminium deck')
box(600,307,-7,1152,6,8,dark,1.3)
box(600,309,-8,1152,1.5,3,black)
for x in [11,1189]:
 box(x,310,-3,25,624,27,wood,4)
 for y in [21,603]:screw(x,y,10.52)
for x in [42,1158]:
 for y in [24,284]:screw(x,y,0)
# Printed legend divisions
label('ember',145,37.5,.15,42,font='seguibl',spacing=1.005,wscale=.97)
label('stage',246,39,.15,40,font='GOTHIC',spacing=.97)
for j in range(3):
 box(70+6*j,39,.18,3.55,20+6*(j%2),.05,ink,a=-.27)
line(65,300,65,.15,1.4)
line(65,300,244,.15,1.4)
label('MASTER',117,264,.15,13.5,spacing=1.18)
label('DYNAMICS',251,264,.15,13.5,spacing=1.18)
line(703,1121,65,.15,1.4)
line(703,1121,244,.15,1.4)
label('S O U N D',746,41,.14,22)
line(800,969,41,.15,1.25)
label('STAGE  SERIES    /    01',1051,41,.14,14,font='ARIALNB',spacing=1.16)
for x,k in [(750,'DAMPER'),(858,'TONE'),(966,'AMBIENCE'),(1074,'MECHANICS')]:
 label(k,x,264,.15,13,spacing=1.11)
for x,t,mn,mx in [(117,'VOLUME','0','10'),(251,'TOUCH','SOFT','HARD'),(750,'RELEASE','MIN','MAX'),(858,'TIMBRE','DARK','BRIGHT'),(966,'SPACE','DRY','WET'),(1074,'KEY UP','0','10')]:
 knob(x,157,t,mn,mx)
# Central library enclosure
box(497,152,-2,344,270,7,dark,3.4)
box(497,152,1.05,341,267,2.8,charcoal,1.35)
for x in [339,655]:
 for y in [33,271]:screw(x,y,2.5)
label('SOUND  LIBRARY',497,49,2.56,16,spacing=1.16)
line(356,406,49,2.59,1,tint);line(588,638,49,2.59,1,tint)
box(497,139,3.2,312,120,4.1,black,2)
box(497,139,5.15,309,117,2.6,steel,1.25)
box(497,139,6.4,305,113,2.2,black,1)
box(497,139,7.2,300,107,1.2,glass,.5)
box(497,235,3.5,108,42,5.5,black,2.7)
box(497,235,7,102,36,12,dark,5.2)
box(497,235,12.8,94,29,2.8,cap,1.3)
label('LOAD',497,235,14.23,15.6,spacing=1.2)
label('SUSTAIN',607,257,2.58,12.4,spacing=1.04)
disc(607,235,2.55,9.4,black,.8);disc(607,235,3.4,7.7,steel,1);disc(607,235,4.4,6.2,led,1.55)
for i in range(7):
 box(392+(i-3)*7.4,235,2.56,4.3,[6,15,22,14,29,19,8][i],.08,tint)
cam=b.data.cameras.new('Editor 2x')
cam.type='ORTHO';cam.ortho_scale=12
camera=link(b.data.objects.new(cam.name,cam));camera.location=(0,0,18);S.camera=camera
def area(name,x,y,z,w,h,pwr,color,target=(0,1,0)):
 dat=b.data.lights.new(name,'AREA');dat.shape='RECTANGLE';dat.energy=pwr
 dat.size=w;dat.size_y=h;dat.color=color
 o=link(b.data.objects.new(name,dat));o.location=(x,y,z)
 o.rotation_euler=(Vector(target)-o.location).to_track_quat('-Z','Y').to_euler()
area('Upper silk',-4,5.3,7.2,8,2.2,1020,(1,.963,.902))
area('Right sweep',6,3,5,5,3.5,435,(.87,.93,1))
area('Edge',0,-5,2,14,.6,210,(.78,.85,1))
area('Full',0,0,10,12,8,140,(1,.94,.9))
area('Knurl kicker',-4,4.8,2,6,.34,145,(1,.9,.81))
area('Grazing strip',5,-1,1.4,5,.25,66,(.86,.91,1))
if not draft:
 b.context.view_layer.update()
 for o in list(S.objects):
  if o.type=='FONT':
   me=b.data.meshes.new_from_object(o.evaluated_get(b.context.evaluated_depsgraph_get()))
   r=link(b.data.objects.new(o.name+' • print',me));r.matrix_world=o.matrix_world.copy()
   b.data.objects.remove(o,do_unlink=True)
 b.ops.wm.save_as_mainfile(filepath=str(base/'EmberPanel.blend'),compress=True)
b.ops.render.render(write_still=True)
