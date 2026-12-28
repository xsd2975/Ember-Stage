import bpy as b, math as m, random, os, sys
from mathutils import Vector
from pathlib import Path
base=Path(__file__).resolve().parent
draft='draft' in sys.argv
random.seed(22)
b.ops.wm.read_factory_settings(use_empty=True)
S=b.context.scene
S.render.engine='CYCLES'
S.cycles.samples=5 if draft else 16
S.cycles.max_bounces=3
S.cycles.diffuse_bounces=2
S.cycles.glossy_bounces=2
S.cycles.use_denoising=True
S.cycles.use_adaptive_sampling=True
S.cycles.adaptive_threshold=.022
S.render.resolution_x=2400
S.render.resolution_y=1000
S.render.resolution_percentage=100
S.render.image_settings.file_format='PNG'
S.render.image_settings.color_mode='RGB'
S.render.image_settings.color_depth='8'
S.unit_settings.system='METRIC';S.unit_settings.scale_length=.1;S.unit_settings.length_unit='MILLIMETERS'
S.view_settings.view_transform='AgX'
S.view_settings.look='AgX - Medium High Contrast'
S.view_settings.exposure=-.52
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
def pos(x,y,z):return ((x-641)*.01,(171-y)*.01,z*.01)
def link(o):
 col.objects.link(o)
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
  vc.inputs[1].default_value=(160,4,10) if wood else (182,182,182)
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
red=material('Carmine • powder coat',(.244,.004,.009),.42,.36,.29)
wood=material('Oxide • walnut end cheeks',(.181,.004,.008),.39,.12,.47,True)
dark=material('Black steel',(.016,.017,.02),.37,.42,.16)
charcoal=material('Inset • warm graphite',(.018,.018,.021),.43,.35,.39)
rubber=material('ABS • ribs',(.009,.009,.010),.40,.34,.17)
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
  mod.width=r*.01;mod.segments=3
  mod.harden_normals=True
  o.modifiers.new('Planar normals','WEIGHTED_NORMAL')
 o.rotation_euler.z=a
 return o
def lathe(x,y,z,prof,mat,count=56,ribs=0,name=None):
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


from mathutils import Quaternion,Matrix
def group(n):
 global col,off
 col=b.data.collections.new(n)
 S.collection.children.link(col)
 off=0
def bevel(o,r):
 d=o.modifiers.new('Radius','BEVEL');d.width=r*.01;d.segments=4;d.harden_normals=True;d.limit_method='ANGLE'
 o.modifiers.new('Weighted normals','WEIGHTED_NORMAL')
 return o
def profile(x,y,z,w,points,mat,name,r=.4):
 # Profile in the depth/height plane. Extrude across the keyboard.
 vs=[(.01*i*w/2,-.01*a,.01*b) for i in (-1,1) for a,b in points];n=len(points)
 fs=[tuple(range(n)),tuple(reversed(range(n,2*n)))]+[(j,n+j,n+(j+1)%n,(j+1)%n) for j in range(n)]
 o=mesh(name,vs,fs,mat,x,y,z)
 if r:bevel(o,r)
 return o
def arc(cx,cy,r,t1,t2,n=9):
 return [(cx+r*m.cos(m.radians(t1+(t2-t1)*i/n)),cy+r*m.sin(m.radians(t1+(t2-t1)*i/n))) for i in range(n+1)]
def flat(x,y,z,w,h,d,mat,r=.1,name=None):
 pt=[(w/2-r,h/2-r,0),(-w/2+r,h/2-r,90),(-w/2+r,-h/2+r,180),(w/2-r,-h/2+r,270)]
 curve=sum((arc(i,j,r,t,t+90,5) for i,j,t in pt),[])
 n=len(curve);vs=[(.01*a,.01*b,.01*c) for c in [0,d] for a,b in curve]
 fs=[tuple(reversed(range(n))),tuple(range(n,n*2))]+[(i,(i+1)%n,n+(i+1)%n,n+i) for i in range(n)]
 return mesh(name or mat.name,vs,fs,mat,x,y,z)
def stroke(pts,z,mat=ink,w=.32,root=None,name='Ink'):
 c=b.data.curves.new(name,'CURVE');c.dimensions='3D';c.bevel_depth=w*.005;c.bevel_resolution=2;c.use_fill_caps=True
 s=c.splines.new('POLY');s.points.add(len(pts)-1)
 for p,(x,y) in zip(s.points,pts):p.co=(*pos(x,y,z),1)
 o=link(b.data.objects.new(name,c));o.data.materials.append(mat)
 if root:o.parent=root
 return o
def matlight(name,rgb,power):
 mat=material(name,rgb,.22,.15)
 bs=mat.node_tree.nodes.get('Principled BSDF')
 bs.inputs['Emission Color'].default_value=(*rgb,1)
 bs.inputs['Emission Strength'].default_value=power
 return mat
blue=material('Section • steel blue',(.046,.062,.088),.57,.15,.19)
pale=material('Section • mist',(.49,.58,.73),.55,.12,.095)
white=material('Keys • ivory resin',(.87,.85,.82),.29,.02)
ebony=material('Keys • satin ebony',(.007,.006,.006),.42,.37,.08)
edge=material('Dove • fader',(.34,.32,.30),.36,.22,.08)
gray=material('Shift • pearl',(.54,.52,.51),.41,.05,.13)
redbtn=material('Record • oxide',(.43,.035,.019),.41,.06,.11)
bright=matlight('On • red',(1,.017,.001),1.9)
green=matlight('On • green',(.39,.93,.001),1.65)
amber=matlight('On • amber',(1,.36,.005),2.25)
oled=matlight('OLED • white',(.30,.66,1),1.13)
inactive=material('LED • grey',(.058,.05,.044),.4,.21)
gold=material('Pitch stick • maple',(.5,.195,.044),.45,.04,.8,True)
# The default build bakes lettering to meshes. Use -- live-text for editable typography.
fonts={}
def printlabel(s,x,y,z,ht,mat=ink,face='ARIALNB',sx=1,spacing=1,rot=0,align='CENTER'):
 if face not in fonts:fonts[face]=b.data.fonts.load('C:/Windows/Fonts/'+face+'.ttf')
 d=b.data.curves.new(s,'FONT');d.font=fonts[face];d.body=s;d.align_x=align;d.align_y='CENTER';d.resolution_u=3
 d.size=.01*ht*1.88;d.space_character=spacing
 o=link(b.data.objects.new(s,d));o.scale.x=sx*.88;o.location=pos(x,y,z);o.rotation_euler.z=rot;d.materials.append(mat)
 return o
def screw(x,y,z,r=2.75):
 disc(x,y,z,r,black,.12)
 lathe(x,y,z,[(r*.92,.05),(r*.9,.46),(r*.6,.75)],dark,22)
 a=random.random()*3
 for i in range(2):box(x,y,z+.75,1.1*r,.24*r,.05,black,a=a+i*m.pi/2)
group('01   Chassis · 1282 × 349 × 121 mm')
box(641,170,36.7,1249,340,53.4,charcoal,1.8,'Anodized bed')
box(641,337,33,1248,6,44,dark,1.3,'Front apron')
box(641,254,56,1249,171,5,black,1,'Keybed felt')
box(641,81,67,1246,156,21,dark,2,'Keyframe')
# rounded top shell
shell=[(0,63),(179.8,63),(179.8,94)]+arc(174,94,5.8,0,90)[1:]+arc(12,87.8,12,90,180)
profile(641,0,0,1248,shell,red,'Upper steel cover',.38)
# top side projection, wood returns by keybed
shape=[(0,16)]+arc(8,16,8,180,270)[1:]+arc(331,16,8,270,360)+[(339,75)]+arc(331,75,8,0,90)[1:]+[(190,83),(178,89),(173,95),(166,98),(141,100.2)]+arc(12,88.2,12,90,180)
for i,x in enumerate([8.5,1273.5]):
 profile(x,0,0,17,shape,wood,'End cheek '+str(i+1),1.35)
 box(23.8 if not i else 1258.2,257,68,13.6,166,28,red,1,'Key frame return')
 for y in [48,159,294]:
  o=lathe(x+(-8.45 if not i else 8.45),y,46,[(2.7,-.3),(2.3,.03)],steel,18)
  o.rotation_euler.y=(-1 if not i else 1)*m.pi/2
for x in [263,1019]:
 for y in [44,293]:
  lathe(x,y,0,[(8,0),(9,.5),(10,9.6),(10,10.3)],rubber,42)
for x in [47,213,385,552,730,897,1070,1235]:
 for y in [20,320]:
  o=disc(x,y,10,2.85,steel);o.rotation_euler.x=m.pi
# keybed, 88 independent weighted keys with pivots at the rear
group('02   Hammer Action · A0—C8')
left=31.3;kw=(1282-2*left)/52
isSharp={1,3,6,8,10}
def midiname(n):return ['C','C#','D','D#','E','F','F#','G','G#','A','A#','B'][n%12]+str(n//12-1)
idx=0
for n in range(21,109):
 name='%03d   '%n+midiname(n)
 if n%12 in isSharp:
  x=left+idx*kw
  # key ramps narrow to the top
  v=[(i*w*.005,-d*.01,z*.01) for z,w,d1,d2 in [(0,14.75,0,105),(2,14.6,0,105),(12.55,11.1,0,98.8)] for i,d in [(-1,d1),(-1,d2),(1,d2),(1,d1)]]
  f=[(3,2,1,0),(8,9,10,11)]+[(j+i,j+(i+1)%4,j+4+(i+1)%4,j+i+4) for j in [0,4] for i in range(4)]
  o=bevel(mesh(name,v,f,ebony,x,176,76.85),.92)
 else:
  x=left+kw*(idx+.5);idx+=1
  l=-kw/2+.47; r=-l
  ll=l+(7.22 if (n-1)%12 in isSharp and n>21 else 0)
  rr=r-(7.22 if (n+1)%12 in isSharp and n<108 else 0)
  a=[(l,162.8),(r,162.8),(r,105.85)]
  if rr!=r:a.append((rr,105.85))
  a.extend([(rr,0),(ll,0)])
  if l!=ll:a.extend([(ll,105.85),(l,105.85)])
  nv=len(a);v=[(.01*i,-.01*j,.01*z) for z in [-18.8,0] for i,j in a]
  f=[tuple(reversed(range(nv))),tuple(range(nv,nv*2))]+[(i,(i+1)%nv,nv+(i+1)%nv,nv+i) for i in range(nv)]
  o=bevel(mesh(name,v,f,white,x,176,77),.52)
 o['MIDI']=n;o['Key']=midiname(n)
# Faceplate grid measured against manufacturer's high-res HA88 photo
K=.1984;H=99.8
def X(x):return 120.8+K*(x+off)
def Y(y):return 11.55+K*y
def txt(s,x,y,h=13.4,mat=ink,sx=1,face='ARIALNB',z=.21,spacing=1,rot=0,align='CENTER'):
 return printlabel(s,X(x),Y(y),H+z,h*K,mat,face,sx,spacing,rot,align)
def plate(x,y,w,h,mat=blue,r=5,z=.026,name=None):
 if mat==blue and .109<=z<=.121:z=.136 # opaque silk patch across the section rule
 return flat(X(x),Y(y),H+z,w*K,h*K,.012,mat,r*K,name)
def path(p,mat=pale,w=2.5,z=.147):
 stroke([(X(x),Y(y)) for x,y in p],H+z,mat,w*K/2)
def ring(x,y,w,h,r=12,mat=pale,th=2.8):
 q=[]
 for i,j,t in [(w/2-r,h/2-r,0),(-w/2+r,h/2-r,90),(-w/2+r,-h/2+r,180),(w/2-r,-h/2+r,270)]:
  q.extend(arc(x+i,y+j,r,t,t+90,6))
 # Compress only the thickness of the silkscreen stroke, not its width.
 # This keeps the rule entirely under the header knockout and lettering.
 rule=stroke([(X(u),Y(v)) for u,v in q+[q[0]]],0,mat,th*K/2)
 rule.location.z=.01*(H+.102)
 rule.scale.z=.095
def title(s,x,y,size=15,mat=ink):
 txt(s,x,y,size,mat,1.32,'arialbd',spacing=1.05)
def ledp(x,y,c=None):
 disc(X(x),Y(y),H+.14,1.46,black,.21)
 return lathe(X(x),Y(y),H+.26,[(1.19,0),(1.19,.37),(.94,.56),(.51,.66)],c or inactive,16,name='LED')
def ledbar(x,y,n,on,c,step):
 plate(x,y+(n-1)*step/2,21,(n-1)*step+19,black,2,.12)
 for i in range(n):
  mat=c if n-i<=on else inactive
  box(X(x),Y(y+step*i),H+.29,2.95,step*K*.56,.53,mat,.18,'LED '+str(n-i))
def parentparts(name,x,y,z,parts):
 a=link(b.data.objects.new(name,None));a.location=pos(x,y,z);a.empty_display_size=.012;a.empty_display_type='CIRCLE'
 for o in parts:
  o.parent=a;o.location-=a.location
 return a
def btn(x,y,c=None,vert=False,tag='Button'):
 w,h=(42,81) if vert else (81,42)
 xx,yy=X(x),Y(y)
 plate(x,y,w+1,h+1,black,1.3,.18,name='Switch frame')
 box(xx,yy,H+.34,(w-5)*K,(h-5)*K,.69,c or dark,.33,'Rim')
 cap=flat(xx,yy,H+.35,(w-22 if not vert else w-12)*K,(h-12 if not vert else h-22)*K,3.15,c or ebony,2.78,tag)
 bevel(cap,.43)
 return cap
def dial(x,y,angle=0,marks='',markink=ink,r=6.15,name='Encoder'):
 xx,yy=X(x),Y(y)
 disc(xx,yy,H+.1,r+.45,black,.2)
 parts=[lathe(xx,yy,H+.27,[(r,.0),(r,1,.22),(r-.22,12.4,.22),(r-.46,13.11,.11),(r-.99,13.64),(r-2,13.76)],rubber,84,14,'Fluted barrel')]
 if angle is not None:
  parts+=[box(xx,yy-r*.62,H+14,r*.2,r*.76,.21,ink,.08,'Indicator')]
  parts+=[box(xx,yy-r+.29,H+9.39,r*.19,.3,8.99,ink,.09,'Skirt stripe')]
 a=parentparts(name,xx,yy,H+.25,parts)
 a.rotation_euler.z=-m.radians(angle or 0)
 if marks:
  nums={'0':'0 1 2 3 4 5 6 7 8 9 10','eq':'-15 -10 -5 0 5 10 15','hz':'200 250 400 600 1K 2K 4K 8K','env':'-10 -5 0 5 10'}.get(marks,marks).split()
  for i,l in enumerate(nums):
   t=m.radians(-129+258*i/(len(nums)-1))
   radius=50 if marks=='hz' else 46 if r>6.8 else 43
   txt(l,x+radius*m.sin(t),y-radius*m.cos(t),10.3,markink,1.05,'arialbd')
 return a
def select(x,y,k=0):
 plate(x,y,36,74,black,1,.13)
 plate(x,y,33,71,inactive,1,.16)
 for i in range(6):
  j=i//3;u=x-8+16*j;v=y+24*(1-i%3)
  vs=[(.01*K*dx*(1-j*2),.01*K*dy,0) for dx,dy in [(-6,0),(4,-7),(4,7)]]
  mesh('Selector',vs,[(0,1,2)],bright if i==k else steel,X(u),Y(v),H+.28)
def section(x,y,w,h,lab,topw):
 plate(x+w/2,y+27+h/2,w,h,blue,14)
 plate(x+w/2,y+54,w,28,pale,3,.06)
 plate(x+topw/2,y+27,topw,55,pale,9,.055)
 title(lab,x+16+len(lab)*9.72,y+22,20,black)
 txt('SECTION',x+42,y+43,13,black,1.13)
def layer(x,y,ch,on,tag,c,lit=True):
 plate(x,234,16,244,black,1,.14)
 box(X(x),Y(233),H+.43,1.32,47,.65,steel,.12)
 ledbar(x+51,131,12,on,green,17.9)
 box(X(x),Y(y),H+5.45,11.55,8.7,10,edge,1.05,'Fader '+ch)
 box(X(x),Y(y),H+10.45,10.75,.57,.08,ink,.03)
 title(ch,x-14,376,15);txt('AUX KB',x+26,376,14,pale);ledp(x+65,376)
 plate(x+21,401,88,20,pale,1,.09);ledp(x-6,401,c if lit else None);txt('ON/OFF ▼',x+34,401,11.7,black)
 btn(x+21,440,gray,tag=ch+' · on/off')
 ledp(x-11,477 if tag=='PAN ▼' else 481,bright if (tag=='SUSTPED' and c!=green) or tag=='PSTICK/RNG' else None);txt(tag,x+35,477 if tag=='PAN ▼' else 481,13)
def octaves(x):
 txt('< OCTAVE SHIFT >',x,636)
 btn(x-40,670);btn(x+40,670);txt('< KB ZONE >',x,701,12.5,pale)
 for i in range(4):ledp(x-37+i*25,723,green if i>=2 else None)
def field(x,y,s,c=None,h=13):
 ledp(x,y,c);txt(s,x+11,y,h,align='LEFT')


group('03   Master · Pitch stick · Mod wheel · Rotary')
for x,s in [(661,'MONITOR\nIN'),(739,'HEADPHONES'),(819,'OUT 1'),(902,'OUT 2'),(989,'OUT 3'),(1070,'OUT 4'),(1151,'CONTROL\nPEDAL'),(1237,'ORGAN\nSWELL'),(1319,'SUSTAIN\nPEDAL'),(1412,'TRIPLE\nPEDAL'),(1891,'MIDI IN'),(1997,'MIDI OUT'),(2095,'ROTOR PEDAL'),(2179,'USB'),(2262,'FOOT SWITCH'),(3237,'AC IN'),(3483,'POWER ON/OFF')]:
 for i,t in enumerate(s.splitlines()):txt(t,x,29+13*i,11)
pitch=plate(128,202,151,61,black,1,.14);pitch.rotation_euler.z=.266
# Across the pitch stick, a concave carved thumb rest.
shape=[(-12,.1),(12,.1),(12,21)]+[(t,16.45+4*(t/12)**2) for t in range(11,-13,-1)]
o=profile(X(128),Y(202),H,9.72,shape,gold,'Wood pitch stick',.9);o.rotation_euler.z=m.pi*.5+.266
wheel=plate(300,375,34,251,black,16,.14);wheel.rotation_euler.z=.249
o=lathe(X(300),Y(375),H-15,[(27,-2.15),(28.6,-1.6),(29,-.35),(29.1,.35),(28.6,1.6),(27,2.15)],chrome,106,name='Modulation wheel')
o.rotation_euler=(0,m.pi*.5,.249)
txt('MASTER LEVEL',534,93,15);path(arc(534,151,37,-178,39,28),ink,9)
dial(534,151,128,r=6.85,name='Master level')
ring(534,495,138,494);plate(534,260,138,24,pale,3,.088)
title('ROTARY',534,253,10,black);title('SPEAKER',534,265,10,black)
txt('ON',565,284);ledp(585,284,bright);dial(534,338,-90,'0');txt('DRIVE',534,386)
for yy,lab,low in [(454,'ORGAN','CLOSE MIC ▼'),(571,'STOP MODE','ANGLE'),(679,'SLOW   FAST','MORPH')]:
 if yy==679:ledp(488,640,green);txt('SLOW',516,640,11.5);txt('FAST',568,640,12)
 else:field(495,yy-39,lab)
 btn(534,yy,gray if yy==454 else None);txt(low,548 if yy==454 else 540,yy+39,12.5)
ledp(499,718);ledp(498,494);ledp(543,640)
group('04   Organ · B3 · Percussion · Physical drawbars')
section(604,54,1012,662,'ORGAN',424)
txt('FX FOCUS',792,74,13,black);ledp(792,90);txt('ON',867,73,13,black);ledp(867,90,bright);btn(921,82);txt('SOLO ▼',992,82,13,black)
layer(636,191,'A',12,'SUSTPED',green);layer(741,236,'B',6,'PSTICK',green)
field(683,535,'PRESET');btn(709,574);txt('SYNC ▼',709,606)
octaves(709)
for x,w,s in [(937,172,'ORGAN MODEL'),(1143,240,'VIB / CHORUS'),(1428,331,'B3 PERCUSSION')]:
 ring(x,231,w,192)
 plate(x,135,80 if x==937 else 168 if x==1428 else 137,22,blue,2,.11)
 if x==937:title('ORGAN',934,129,11.2);title('MODEL',934,142,11.2)
 else:title(s,x,135,12.2)
select(934,211)
for j,t in enumerate(['FARF','VOX','B3']):txt(t,896,185+26*j)
for j,t in enumerate(['PIPE1','PIPE2','B3','BASS']):txt(t,976,[185,211,230,242][j],12)
btn(934,280);btn(1098,202);btn(1144,291,gray);ledp(1090,299,bright);txt('ON',1089,281)
plate(1190,202,74,36,inactive,1,.2)
for j in range(3):
 for k in range(2):txt('▲' if not k else '▼',1165+j*25,195+k*14,9,bright if j==2 and not k else steel,z=.32)
txt('C2   V3   C3',1190,174);txt('V2   C1   V1',1190,231)
for i,(s,t) in enumerate([('VOLUME','SOFT'),('DECAY','FAST'),('HARMONIC','THIRD')]):
 x=1330+96*i;txt(s,x,154);field(x-32,173,t,bright if i else None);btn(x,212)
field(1298,252,'POLY ▼');btn(1523,291,gray);ledp(1469,299,bright);txt('ON',1469,281)
barY=[624,523,649,557,523,575,623,549,574]
for i,(s,t,l) in enumerate(zip('BASS16 STR16 FLUTE8 OBOE8 TRMP8 STR8 FLUTE4 STR4 2.2/3'.split(),["16'","8'","4'","4'","II","III","IV","","~ – ^"],["16′","5 1/3′","8′","4′","2 2/3′","2′","1 3/5′","1 1/3′","1′"])):
 x=847+i*87.3
 txt(s,x+34,351,12.7);txt(t,x+34,364,12.7)
 plate(x,578,16,229,black,1,.12)
 box(X(x),Y(578),H+.45,1.54,44,.8,dark,.2)
 plate(x+35,481,51,214,pale,1,.08)
 plate(x+43,480,29,204,dark,1,.12)
 n=[8,4,8,6,3,5,8,5,5][i]
 for j in range(8):
  y=392+j*25.5
  txt(str(j+1),x+19,y,16,black)
  box(X(x+43),Y(y),H+.35,4.1,3.15,.5,bright if j<n else inactive,.16,'Drawbar light')
 txt(l,x,730,14,ink,1,'arialbd')
 shape=[(-12.8,.3),(12.8,.3),(12.8,5),(9.8,6.6),(8.4,10.8),(-1,10.8),(-4.5,14.65),(-12.8,14.65)]
 o=profile(X(x),Y(barY[i]),H+.23,12.8,shape,ebony if i in [0,1,4,6,7] else white,'Drawbar '+l,.84)
 o['Footage']=l
group('05   Piano · Dynamics · Model select')
off=1624
section(5,53,433,664,'PIANO',434)
txt('FX FOCUS',195,73,13,black);ledp(195,89);txt('ON',271,73,13,black);ledp(271,89,bright);btn(326,81);txt('SOLO ▼',398,81,13,black)
layer(39,183,'A',8,'SUSTPED',green);layer(144,246,'B',5,'PSTICK',green)
for x,y,s in [(278,135,'ACOUSTICS'),(384,135,'UNISON'),(278,290,'KB TOUCH'),(384,290,'DYN COMP')]:
 txt(s,x,y);btn(x,y+85)
field(240,155,'SOFT REL');field(240,181,'STRING RES',bright);field(240,261,'PED NOISE ▼',bright)
for y in [156,311]:
 for j in range(2):ledp(384,y+j*25);txt(str(2-j),367,y+j*25)
 txt('3',400,y+12)
ledp(278,311,bright);ledp(278,336);txt('MED',252,311);txt('HEAVY',245,336);txt('LIGHT',309,323)
ring(331,575,182,312);plate(331,420,135,17,blue,1,.12);title('PIANO SELECT',331,420,12)
select(331,473)
for i,s in enumerate(['ELECTRIC','UPRIGHT','GRAND']):txt(s,281,448+26*i)
for i,s in enumerate(['CLAV','DIGITAL','MISC']):txt(s,378,448+26*i)
btn(331,540);txt('INFO',331,571)
dial(331,663,None,name='Piano model');txt('MODEL   LIST',331,710)
btn(50,565,None,True);txt('TIMBRE',135,518)
for i,s in enumerate(['BRIGHT','MID','SOFT']):txt(s,101,539+25*i);ledp(135,539+25*i)
txt('DYNO1',170,552);txt('DYNO2',170,578);octaves(110)
group('06   Program · Morph · OLED')
off=1624
plate(604,113,265,113,blue,6);plate(604,64,264,16,pale,4,.07);title('MORPH ASSIGN',605,64,11.7,black)
for x,s in [(524,'WHEEL'),(604,'A.T.'),(685,'CTRLPED')]:btn(x,128);field(x-31,89,s,green if x==524 else None)
txt('CLEAR MORPH',604,160)
for x,s,t in [(810,'SPLIT','ON/SET ▼'),(924,'MST CLK','TAP/SET ▼'),(1038,'TRANSP','ON/SET ▼')]:
 plate(x,64,91,16,pale,5,.08);title(s,x,64,11,black);btn(x,140 if x==810 else 128)
 if x==810:
  for j in [-36,0,36]:ledp(x+j,88,amber if j==0 else None)
  txt(t,x,109)
 else:field(x-34,88,t)
txt('SET KEY',810,173);field(892,168,'PEDAL TAP');txt('PANIC',1038,159)
field(494,204,'STORE');btn(527,244,redbtn);txt('STORE AS…',527,276);txt('PAGE NAME',527,289,12,pale)
txt('MIDI',611,218);ledp(611,237);txt('EXTERN',611,264);ledp(611,283)
plate(787,248,268,102,pale,5,.08);plate(787,199,171,19,red,7,.11);title('PRESET LIBRARY',787,198,12)
for x,s in [(706,'ORGAN'),(787,'PIANO'),(868,'SYNTH')]:
 btn(x,258);ledp(x-32,218);txt(s,x+8,218,13,black)
txt('— SINGLE LAYER —',787,289,13,black)
def display(x,y,w,h,name):
 box(X(x),Y(y),H+.14,w*K,h*K,.6,black,.22,name)
 box(X(x),Y(y),H+.45,w*K-.68,h*K-.68,.28,glass,.12,'OLED glass')
def LCD(s,x,y,h,sx=.96,mat=oled,align='LEFT'):
 txt(s,x,y,h,mat,sx,'consola',.68,align=align)
display(787,396,298,155,'Program · OLED')
LCD('A:11',649,345,26);LCD('Ember Stage',649,374,24,.92);plate(787,395,274,1.7,oled,.1,.66)
for j,s in enumerate(['≡ 1:02 B3 Soulful','≡ White Grand      XL','≡ 2:35 Vista Pad Wh']):
 LCD(s,650,410+j*21,16.6,.91)
for i in range(4):plate(675+75*i,498,3,21,blue,1,.11)
dial(542,360,None,name='Program');txt('PROGRAM   LIST',542,405);txt('< PAGE/CAT >',542,432)
btn(502,468);btn(583,468);txt('<      BANK      >',542,499)
field(485,526,'LIVE MODE');btn(524,565,gray);field(491,605,'NUM PAD')
plate(524,681,100,110,blue,5);field(491,638,'LAYER');txt('SCENE II',530,652);btn(524,684);field(491,723,'PEDAL')
plate(787,631,366,210,blue,6);plate(787,535,366,19,pale,5,.07);title('PROGRAM',787,535,12,black)
for i,s in enumerate('SYSTEM SOUND ORGANIZE AUX-KB OUTPUT PEDAL MIDI EXTERN'.split()):
 x=656+(i%4)*87;y=599+(i//4)*92
 field(x,y-40,str(i+1),bright if i==0 else None);btn(x,y,tag='Program '+str(i+1));txt(s,x,y+31,13,pale)
ring(1039,431,101,308)
for y,s,t in [(222,'PROG VIEW','PRESET NAME'),(333,'SOLO','UNDO'),(443,'EDIT','LAYER INIT'),(538,'MON/COPY','PASTE ▼')]:
 btn(1039,y);txt(s,1039,y-34);txt(t,1039,y+32)
ledp(1011,293);ledp(1003,401);txt('SECTION',1042,396)
def shift(x,whitebutton):
 plate(x,672,67,130,pale,5);txt('SHIFT',x,620,13,black);btn(x,671,gray if whitebutton else None,True);txt('EXIT',x,722,13,black)
shift(1046,True)


group('07   Synth · Layers · Oscillators · Filter')
off=1624
section(1109,51,1291,665,'SYNTH',536)
txt('FX FOCUS',1407,70,13,black);ledp(1407,88,amber);txt('ON',1484,72,13,black);ledp(1484,88,bright);btn(1540,80);txt('SOLO ▼',1611,80,13,black)
for i,(j,s) in enumerate(zip([192,304,203],['SUSTPED','PSTICK/RNG','PAN ▼'])):
 layer(1145+105.4*i,j,'ABC'[i],[12,3,8][i],s,amber)
plate(1165,524,81,20,red,1,.09);field(1134,524,'KB HOLD');field(1241,524,'ARP RUN')
btn(1167,562);btn(1273,562,redbtn)
field(1134,602,'EXCLUDE ▼');field(1241,602,'KB SYNC ▼')
octaves(1220)
display(1663,201,316,155,'Oscillator · OLED');plate(1663,143,298,24,oled,1,.64)
LCD('OSC WAVEFORM',1663,144,18,.98,black,'CENTER')
LCD('Super Saw',1514,174,22);LCD('DETUNE: 3.4',1516,200,13)
for j,t in enumerate(['ANALOG','SUPER','1 (5)']):
 x=1545+j*109
 LCD(t,x,245,13,.98,oled,'CENTER')
 plate(x,264,64,15,oled,1,.64);LCD(['TYPE','CAT','WAVE'][j],x,264,13,.94,black,'CENTER')
 path([(x,296),(x,313),(x+32*(j-1),354),(x+32*(j-1),372)])
 x+=32*(j-1)
 disc(X(x),Y(419),H+.18,7.41,pale)
 dial(x,419,None,name='Oscillator '+t);txt('INFO' if j==0 else 'LIST',x,462)
for i in range(5):path([(1722+i*8,231-i*8),(1722+i*8,208-i*8),(1763+i*8,230-i*8)],oled,2.1,1.45)
off=3282
for x,w,s in [(-191,260,'LFO'),(90,304,'OSCILLATORS'),(432,352,'FILTER'),(678,111,'AMP')]:
 plate(x,611,w,250 if s!='AMP' else 126,pale,11,.08) if s!='AMP' else plate(x,548,w,123,pale,11,.08)
 ww=len(s)*10.1+20
 plate(x,486,ww,19,blue,6,.12);title(s,x,486,11.7)
for x,s,t in [(-262,'WAVEFORM','GROUP ▼'),(27,'PITCH/SMP','ENV TO PITCH ▼'),(174,'ENVELOPE','VELOCITY ▼'),(315,'TYPE','GROUP ▼'),(436,'ENVELOPE','VELOCITY ▼'),(678,'ENVELOPE','VELOCITY ▼')]:
 txt(s,x+7,508,12.4,black);ledp(x-36,508);plate(x,547,94,54,red,2,.13);btn(x,547);txt(t,x+(0 if x==27 else 8),587 if x!=678 else 582,12.7,black);ledp(x-36,587) if x not in [27,678] else None
for x,y,a,s,k,c in [(-121,550,37,'MOD AMT','0',black),(-252,647,-49,'RATE/TIME','0',black),(27,665,-36,'OSC CTRL','0',ink),(175,665,45,'ENV AMT','env',black),(334,665,-38,'FREQ','0',ink),(467,665,0,'RES/FREQ HP','0',black),(557,539,-8,'ENV AMT','0',black)]:
 if c==ink:plate(x,669,110,119,blue,24,.11)
 dial(x,y,a,k,c);txt(s,x+5,y+48,12.2,c);ledp(x-41,y+48)
plate(-262,718,81,20,red,1,.11);field(-286,718,'MST CLK')
for i,s in enumerate(['OSC PITCH','OSC CTRL']):txt(s,-169,641+i*24,12.7,black);ledp(-119,640+i*25)
txt('FILTER',-88,653,12.6,black);btn(-119,705)
txt('FILTER',574,617,12.7,black);txt('ON',583,635,12.5,black);ledp(554,632,bright);btn(572,686,None,True)
for i in range(2):txt(str(1+i),639+i*48,597,12,black);ledp(655+i*48,597,bright if i else None)
ring(678,678,110,112);plate(678,623,84,15,blue,1,.11);title('UNISON',678,623,11)
btn(678,709)
for j in range(2):ledp(678,641+25*j,bright if not j else None);txt(str(2-j),661,641+25*j)
txt('3',696,654)
plate(226,199,114,153,pale,9,.09);plate(226,123,72,19,blue,6,.12);title('MODE',226,124,11.7)
for j,s in enumerate(['SAMPLES','ANALOG','EXTERN']):
 yy=[152,178,258][j];txt(s,234,yy,13,black);ledp(193,yy,bright if j==1 else None)
btn(226,219);txt('WAVEFORM',247,304);field(210,321,'KEEP EDITS ▼',bright,11);plate(247,381,54,95,red,2,.12)
btn(247,381,None,True);txt('SOUND',247,435);txt('INIT',247,449)
ring(517,212,433,178);ring(422,385,244,168);ring(639,385,190,168)
for x,y,s in [(516,123,'ARPEGGIATOR/GATE'),(415,301,'VOICE'),(647,301,'VIBRATO')]:
 plate(x,y,len(s)*10+22,17,blue,2,.11);title(s,x,y,11.5)
for x,y,a,s in [(357,195,29,'RATE/TIME'),(447,377,55,'GLIDE')]:
 dial(x,y,a,'0');field(x-32,y+49,s)
plate(355,270,81,20,red,1,.11);field(325,270,'MST CLK',bright);field(475,156,'POLY');field(475,195,'ARP',bright);plate(503,175,36,16,pale,2,.12);txt('GATE',503,175,12,black);btn(475,230);field(436,269,'PATTERN ▼')
for i in range(4):
 t=-112+i*57;path(arc(593,196,41,t-115,t-65,12),redbtn,16)
 txt(str(i+1),593+52*m.sin(m.radians(t)),196-52*m.cos(m.radians(t)),11)
dial(593,196,0);field(561,246,'RANGE ENV')
for y in [213,401]:
 plate(693,y,54,94,red,3,.11);btn(693,y,None,True);field(669,y-60,'MENU');field(659,y+59,'GROUP ▼' if y==213 else 'MENU') if y==213 else None
field(323,345,'MONO');field(323,371,'LEGATO');btn(356,410);field(323,451,'LO ▼');field(371,451,'HI ▼')
for i,s in enumerate(['WHL','DLY','ON']):
 ledp(604,326+25*i);txt(s,579,326+25*i)
txt('A.T.',628,339);txt('PED',628,364);btn(604,416)
group('08   Layer FX · Modulation · EQ · Delay · Reverb')
off=3282
plate(1304,412,893,662,blue,15);plate(1252,96,995,27,pale,4,.076);plate(980,78,450,56,pale,7,.061)
title('LAYER EFFECTS',889,82,19.5,black);txt('FX FOCUS',805,113,12,black,1.2,'arialbd');plate(805,114,102,18,pale,1,.08)
txt('ON',1083,70,13,black);ledp(1083,86,bright);btn(1139,79)
for j,s in enumerate(['ORGAN','PIANO','SYNTH']):
 y=235+149*j;txt(s,803,y-70);btn(803,y)
 for i in range(j+1):
  x=803+(i-.5*j)*34;ledp(x,y-54,amber if j==2 else None);txt('ABC'[i] if j else 'A B',x,y-36)
 txt('GROUP ▼' if j else 'ALL FX OFF',803,y+31)
shift(802,False)
for x,y,w,h,s in [(1102,203,474,176,'MOD 1'),(1102,371,474,160,'MOD 2'),(1102,592,474,283,'AMP SIM / EQ'),(1539,293,400,356,'DELAY'),(1412,602,146,263,'COMP'),(1612,602,254,263,'REVERB')]:
 ring(x,y,w,h)
 cx=997 if x<1200 else x
 plate(cx,y-h/2,len(s)*10.2+20,18,blue,3,.11);title(s,cx,y-h/2,11.8)
for x,y,a,t,scale in [(930,195,-52,'RATE   SENS','0'),(1073,195,29,'AMOUNT','0'),(930,363,30,'RATE','0'),(1073,363,-46,'AMOUNT','0'),(930,522,-45,'DRIVE','0'),(1073,522,0,'FREQ','hz'),(930,665,42,'BASS','eq'),(1073,665,55,'MID  RES','eq'),(1215,665,0,'TREBLE','eq'),(1420,211,-67,'TEMPO','0'),(1685,171,29,'FEEDBACK','0'),(1550,392,-77,'DRY    WET','0'),(1419,554,-99,'AMOUNT','0'),(1553,669,26,'DRY    WET','0')]:
 dial(x,y,a,scale,r=6.9,name=t);txt(t,x+5,y+52,12.8)
 if y not in [665,554]:ledp(x-41,y+52)
for x,y in [(933,270),(1421,284)]:plate(x,y,82,20,red,2,.11);field(x-31,y,'MST CLK')
for x,y in [(1305,228),(1305,393),(1305,658)]:
 btn(x,y,gray,True);txt('ON',x-18,y-56);ledp(x+12,y-56,bright)
for x,y,k,l,r in [(1195,173,0,['RM','TREM','A-PAN'],['A-WAH','WAH','PUMP']),(1195,336,2,['CHOR','FLANG','PHAS'],['VIBE','ENS','SPIN']),(1215,501,0,['SMALL','JC','TWIN'],['TO ROTARY','LP FILTER','HP']),(1664,521,3,['ROOM','BOOTH','SPRING'],['STAGE','HALL','CATH'])]:
 select(x,y,k)
 for i in range(3):
  txt(l[i],x-24,y-26+i*26,12.6,align='RIGHT')
  if x==1215 and i==0:plate(x+54,y-26,73,20,red,2,.11)
  txt(r[i],x+24,y-26+i*26,12.5,align='LEFT')
 btn(x,y+66);txt('VAR | CHORALE' if x==1664 else 'VARIATION ▼',x,y+98,13);ledp(x+55 if x==1664 else x-56,y+73,bright if x==1664 or y==336 else None)
txt('ON',880,462);ledp(880,478,bright)
txt('EFFECTS',1543,149)
for i,s in enumerate(['CHOR','VIBE','ENS']):txt(s,1513,170+i*25);ledp(1543,170+i*25,bright if i else None)
txt('FLAM',1573,183);txt('SPACE',1573,208);btn(1543,260);field(1505,300,'VARIATION ▼')
txt('FILTER',1668,246);txt('HP',1648,266);txt('LP',1648,291);txt('BP',1687,279);ledp(1668,266);ledp(1668,291);btn(1668,330);txt('PING PONG',1678,362);ledp(1724,338)
plate(1415,378,107,113,pale,8,.12);btn(1415,377)
for i,s in enumerate(['TAP/SET ▼','ANALOG ▼']):txt(s,1425,338+i*80,13,black);ledp(1382,338+i*80)
for x,y in [(1684,411),(1415,679),(1684,679)]:
 btn(x,y,gray);txt('ON',x-59,y-15);ledp(x-56,y+3,bright if x==1684 else None);plate(x,y+40,90,19,red,1,.11);field(x-34,y+40,'GLOBAL ▼')
field(1366,491,'ACTIVE');field(1378,625,'FAST');field(1509,496,'BRIGHT');field(1509,522,'DARK');btn(1544,562)
txt('EMBER STAGE   /   PERFORMANCE KEYBOARD',1760,547,11,spacing=1.22,rot=m.pi/2)
for x in [604,961,1437,1794,2271,2629,3109,3469,3948,4308,4789]:ledp(x-3282,760,amber if x==1437 else None)


group('09   Wordmark · Hammer Action 88')
printlabel('EMBER STAGE',1195,136,H+.15,12,ink,'ARIALBD')
printlabel('H A M M E R   A C T I O N   8 8',1195,145,H+.15,3,ink,'ARIALBD')
# rear panel: place geometry in flat local coordinates then rotate 90 degrees
group('10   Rear panel · Audio · MIDI · Foot controllers')
def rear(x,y):return (x+1240-131)*1282/3528,100.2-y*.362
def rp(x,y):return rear(x,y)[0],100-rear(x,y)[1]
def rearlabel(s,x,y,h=2.21):
 return printlabel(s,*rp(x,y),.2,h,ink,'ARIALNB',.84)
def rearbox(x,y,w,h,d,mat,r=.2,z=0,name=None):
 return box(*rp(x,y),z+d*.5,w,h,d,mat,r,name)
def socket(x,y,r,mat,z=0,h=.25):
 return disc(*rp(x,y),z,r,mat,h)
def jack(x,s,y=196):
 for i,t in enumerate(s.split('/')):rearlabel(t,x,149+i*7)
 socket(x,y,8.27,black)
 socket(x,y,7.9,chrome,.24,.65)
 lathe(*rp(x,y),.75,[(7.8,0),(7.8,2.8),(7.2,3.32)],chrome,6,name=s+' · nut')
 lathe(*rp(x,y),4,[(6.43,0),(6.43,.74),(5.89,1.12),(4.61,1.12),(4.13,.18),(4.13,-.53)],chrome,40)
 socket(x,y,4.19,black,3.97,.19)
for x,s in [(854,'FOOT SWITCH'),(946,'ROTOR/PEDAL'),(1369,'SUSTAIN/PEDAL'),(1414,'ORGAN/SWELL'),(1459,'CONTROL/PEDAL'),(1505,'OUT 4'),(1550,'OUT 3'),(1595,'OUT 2'),(1640,'OUT 1'),(1685,'HEADPHONES')]:jack(x,s)
socket(1721,197,4.1,chrome,0,1.34);socket(1721,197,2.65,black,1.34);rearlabel('MONITOR',1721,149);rearlabel('IN',1721,156)
for i,(x,s) in enumerate([(1000,'MIDI OUT'),(1058,'MIDI IN'),(1316,'TRIPLE')]):
 rearlabel(s,x,149)
 if i==2:rearlabel('PEDAL',x,156)
 socket(x,186,8.27,chrome,0,1.27);socket(x,186,7.47,black,1.27,.52);socket(x,186,6.57,dark,1.83)
 for j in range(5):
  u=x+12.4*m.cos(j*m.pi/4);v=186+12.4*m.sin(j*m.pi/4)
  socket(u,v,1.05,black,2.1)
 for j in [-1,1]:socket(x+j*21,208,1.56,black)
 rearbox(x,169,2.5,2.8,.35,black,.1,2)
rearlabel('USB',900,149);rearbox(900,199,12.45,10.75,1.3,chrome,.8);rearbox(900,199,11.43,9.4,.47,black,.9,1.26);rearbox(900,199,5.6,3.51,.27,dark,.16,1.7)
for i in range(3):rearbox(1094+i*6,210,1.46,2.81,.2,black,.05)
for x in [73,1235]:
 rearbox(x,186,26.5,54,8.94,dark,2,name='Music rest holder')
 for y in [140,235]:
  socket(x-14,y,4.69,black,8.88);socket(x-14,y,3.64,steel,9.12)
 rearbox(x+1,121,6.8,2,.47,black,.22,8.53)
for x in [-1026,-758,-526,59,655,1222,1801,2067,2334]:screw(*rp(x,90),0,3.77)
for x in [-757,2067]:
 for y in [130,234]:screw(*rp(x,y),0,4.95)
# IEC socket, fuse, mains switch
rearlabel('POWER ON/OFF',191,146)
socket(137,197,6.1,black,.1,.84);socket(137,197,5.59,dark,1.0,.5)
rearbox(137,197,9,.87,.13,black,.05,1.54)
rearbox(191,192,26,23,2,dark,.81);rearbox(191,192,22,17,1.8,black,.7,1.97);rearbox(191,197,19,10,3.2,gray,.73,3.47,'Power rocker')
rearbox(319,170,30,22.5,1.5,steel,.7);rearbox(319,170,25.24,16,.33,black,.16,1.44)
for x,y in [(300,176),(319,164),(338,176)]:rearbox(x,y,1.7,4.9,4,chrome,.26,1.8)
for x in [263,375]:screw(*rp(x,170),0,3)
for i,v in enumerate(['CAUTION!','TO REDUCE THE RISK OF ELECTRIC SHOCK,','DO NOT REMOVE COVER.','NO USER SERVICEABLE PARTS INSIDE.','REFER SERVICING TO QUALIFIED SERVICE PERSONNEL.','WARNING!','DO NOT EXPOSE THIS PRODUCT TO RAIN OR MOISTURE.']):
 printlabel(v,*rp(524,148+i*7),.1,2 if i==0 else 1.58,ink,'ARIALNB',.96,align='LEFT')
for i,v in enumerate(['ATTENTION !','AFIN DE RÉDUIRE LE RISQUE DE CHOC ÉLECTRIQUE,','NE PAS ENLEVER LE COUVERCLE.','CONFIER ENTRETIEN À UN PERSONNEL QUALIFIÉ.','AVERTISSEMENT','NE PAS EXPOSER CE PRODUIT À LA PLUIE.']):
 printlabel(v,*rp(664,148+i*8),.1,2 if i==0 else 1.58,ink,'ARIALNB',.93,align='LEFT')
rearbox(661,204,99,.28,.1,ink,.01)
rearlabel('THIS DEVICE COMPLIES WITH PART 15 OF THE FCC RULES. OPERATION IS SUBJECT TO THE FOLLOWING',661,211,1.39)
rearlabel('TWO CONDITIONS. THIS DEVICE MAY NOT CAUSE HARMFUL INTERFERENCE AND MUST ACCEPT ANY',661,218,1.39)
rearlabel('INTERFERENCE RECEIVED, INCLUDING INTERFERENCE THAT MAY CAUSE UNDESIRED OPERATION.',661,225,1.39)
rearlabel('FCC    C E    N382    EAC',662,241,5.2)
printlabel('EMBER STAGE',269,43,.19,28,ink,'ARIALBD')
import math
# Preflight glyph outlines in physical units. Each guard is a clear box
# between neighbouring LEDs, caps, silk rules and/or the bezel.
def typeset():
 b.context.view_layer.update()
 dg=b.context.evaluated_depsgraph_get()
 measured=[]
 for o in list(S.objects):
  if o.type!='FONT' or not o.data.body:continue
  e=o.evaluated_get(dg)
  me=e.to_mesh()
  if not me.vertices:e.to_mesh_clear();continue
  xy=[v.co.copy() for v in me.vertices]
  xx=[v.x for v in xy]; yy=[v.y for v in xy]
  measured.append((o,min(xx),max(xx),min(yy),max(yy)))
  e.to_mesh_clear()
 for o,x0,x1,y0,y1 in measured:
  mat=o.matrix_world.copy()
  cs=int(o.users_collection[0].name[:2])
  s=o.data.body
  unit=.01*K if cs<10 else .01*.362
  u=(100*o.location.x+641-120.8)/K-{5:1624,6:1624,7:3282,8:3282}.get(cs,0)
  v=(171-100*o.location.y-11.55)/K
  sw=(x1-x0)*o.scale.x/unit;sh=(y1-y0)*o.scale.y/unit
  limitX,limitY=sw,sh
  def fit(w,h):
   nonlocal limitX,limitY
   limitX=min(w,limitX);limitY=min(h,limitY)
  if cs<9:fit(sw,12.9)
  if cs==3 and s in ['ROTARY','SPEAKER']:fit(81,9.4)
  if cs==3 and s=='MASTER LEVEL':limitY=14
  if s in ['SOLO ▼']:fit(42,11.7)
  if s in ['A','B','C'] and abs(v-376)<.5:fit(13,12)
  if s=='AUX KB':fit(42,11.7)
  if s=='ON/OFF ▼':fit(54,11)
  if s in ['SUSTPED','PSTICK/RNG','PSTICK','PAN ▼']:fit(66,11.8)
  if s=='CLOSE MIC ▼':fit(70,11.7)
  if cs in [4,5,7,8] and v<90 and s in ['ORGAN','PIANO','SYNTH','LAYER EFFECTS']:
   limitX,limitY={'ORGAN':(111,19.8),'PIANO':(103,19.8),'SYNTH':(107,19.8),'LAYER EFFECTS':(243,19.8)}[s]
  if s=='SECTION' and v<110:fit(62,11.6)
  if cs==4:
   if 342<v<370:fit(65,10.55)
   if s in ['BASS','B3'] and u>953:fit(32,10.3)
   if s in ['ORGAN','MODEL'] and 120<v<150:fit(63,10)
   if s=='VIB / CHORUS':fit(121,11)
   if s=='B3 PERCUSSION':fit(149,11)
   if 720<v<738:fit(58,12.7)
  if cs==5:
   if s=='PIANO SELECT':fit(119,11)
   if s in ['ELECTRIC','BRIGHT']:fit(55 if s=='ELECTRIC' else 41,12.3)
   if s in ['MED','HEAVY']:fit(39,11.3)
  if cs==6:
   if s=='MORPH ASSIGN':fit(137,11)
   if s=='MST CLK':fit(73,11)
   if s=='PRESET LIBRARY':fit(154,10.7)
   if s in ['WHEEL','CTRLPED']:fit(52,12)
   if s in ['STORE AS…','PAGE NAME','SCENE II','LAYER','SECTION','EDIT']:fit(71,10.8)
   if s in ['ORGAN','PIANO','SYNTH'] and v<225:fit(44,12)
   if s=='ORGANIZE':fit(62,12.3)
   if s=='A:11':limitX,limitY=68,21
   if s=='Ember Stage':limitX,limitY=167,22
   if s.startswith('≡'):limitX,limitY=266,15
  if cs==7:
   if s=='OSC WAVEFORM':limitX,limitY=145,15.5
   if s=='Super Saw':limitX,limitY=124,20
   if o.data.font==fonts['consola']:
    if v>=240:fit(65,10.6)
    if v>=260:fit(52,9.8)
   if s in ['ARPEGGIATOR/GATE','VOICE','VIBRATO']:fit(10*len(s)+5,10.6)
   if s in ['LFO','OSCILLATORS','FILTER','AMP','MODE','UNISON'] and o.data.font==fonts['arialbd']:fit(10*len(s)+6,10.5)
   if 502<v<514:fit(61,11.2)
   if s=='ENV TO PITCH ▼':fit(89,11)
   if s=='VELOCITY ▼':fit(61,11.1)
   if s in ['RES/FREQ HP','OSC PITCH','OSC CTRL','MOD AMT','RATE/TIME']:fit(62,11.4)
   if s in ['FILTER','SOUND','INIT','MENU']:fit(43,11.8)
   if s=='SAMPLES':fit(53,11.9)
   if s=='WAVEFORM' and v<400:fit(74,11.9)
   if s in ['KEEP EDITS ▼','KB HOLD','KB SYNC ▼','EXCLUDE ▼']:fit(62,11.1)
   if s in ['ARP','POLY','GATE','A.T.','PED','LO ▼','HI ▼']:fit(26,11)
   if s=='RANGE ENV':fit(64,11.9)
   if s=='MST CLK':fit(48,11.2)
  if cs==8:
   if s in ['MOD 1','MOD 2','AMP SIM / EQ','DELAY','COMP','REVERB']:fit(10.1*len(s)+4,11)
   if s in ['GLOBAL ▼','ANALOG ▼','TAP/SET ▼']:fit(57,11)
   if s in ['A-WAH','TREM','A-PAN','LP FILTER','TO ROTARY']:fit(61,11.5)
   if s in ['ORGAN','PIANO','SYNTH','ON']:fit(48,11.9)
   if s in ['CHOR','ENS','VIBE','SPACE','FLAM']:fit(34,11.9)
   if s in ['RATE   SENS','FEEDBACK','DRY    WET']:fit(66,11.4)
   if s=='VAR | CHORALE':fit(94,12)
   if s=='STAGE':fit(40,12.2)
   if s=='MST CLK':fit(49,11.2)
   if s=='VARIATION ▼':fit(78,11.7)
   if s in ['200','250','400','600','1K','2K','4K','8K']:fit(19,8.5)
   if s in ['-15','-10','15','10']:fit(13.1,8.5)
   if s.startswith('HANDMADE'):limitX,limitY=360,10.6
  if cs==9:limitX,limitY=558,12.1
  if cs==10:
   if sh<6.4:fit(246,5 if sw<49 else 4.4)
   if s in ['HEADPHONES','MONITOR']:fit(29,4.7)
  # Place actual glyph box, not the font metrics, at its specified anchor.
  fx=min(1,limitX/sw);fy=min(1,limitY/sh)
  if fx<.84:fy=min(fy,max(.87,fx))
  if fy<.91:fx=min(fx,max(.90,fy))
  o.scale.x*=fx;o.scale.y*=fy
  center={'LEFT':x0,'RIGHT':x1}.get(o.data.align_x,(x0+x1)/2)
  o.location-=mat.to_3x3() @ Vector((center*fx,(y0+y1)*.5*fy,0))
  o['Marking']=s
  o['Glyph box mm']=[round(sw*fx*unit*100,3),round(sh*fy*unit*100,3)]
 b.context.view_layer.update()
typeset()

matri=Matrix.Translation((6.41,1.71,1)) @ Matrix.Rotation(m.pi,4,'Z') @ Matrix.Rotation(m.pi/2,4,'X') @ Matrix.Translation((6.41,-1.71,0))
b.context.view_layer.update()
for ob in col.objects:ob.matrix_world=matri@ob.matrix_world


group('11   Studio · Cameras')
floor=material('Warm graphite • sweep',(.056,.061,.074),.7,.08,.09)
box(641,170,-3,27000,24000,5,floor,0,'Studio plinth')
def lamp(name,x,y,z,w,h,e,c):
 data=b.data.lights.new(name,'AREA');data.shape='RECTANGLE';data.energy=e;data.size=w;data.size_y=h;data.color=c
 o=link(b.data.objects.new(name,data));o.location=(x,y,z)
 o.rotation_euler=(Vector((0,0,.75))-o.location).to_track_quat('-Z','Y').to_euler()
lamp('Softbox • overhead',-3,1,10,11,5,1140,(1,.96,.93))
lamp('Wrap • front',-4,-5,5.15,5,2,630,(1,.9,.79))
lamp('Rim • right',6.9,2.8,4.75,6,1.2,526,(.80,.87,1))
lamp('Fill • front',4,-4,3.1,4,.85,156,(.81,.9,1))
lamp('Rear key',-1,6,3.8,11,.7,488,(.91,.95,1))
def camera(name,loc,target,lens,orth=0):
 d=b.data.cameras.new(name);d.lens=lens
 if orth:d.type='ORTHO';d.ortho_scale=orth
 o=link(b.data.objects.new(name,d));o.location=loc;o.rotation_euler=(Vector(target)-o.location).to_track_quat('-Z','Y').to_euler()
 return o
top=camera('01 • Elevation',(0,0,24),(0,0,.85),55,13.62)
hero=camera('02 • Perspective',(-9.25,-16.5,12.85),(-.56,-.08,.69),55)
back=camera('03 • Connectivity',(0,23,2.34),(0,.85,.6),55,13.6)
front=camera('04 • Front',(0,-21,11.65),(0,0,.62),59)
panel=camera('05 • Controls',(.07,.82,20),(.07,.82,.6),50,10.39)
def setup(cam,f,w,h):
 S.camera=cam;S.render.resolution_x=w;S.render.resolution_y=h;S.render.filepath='//'+f+'.png'
 print('VIEW',f,'objects',len(S.objects),flush=True)
def render(cam,f,w,h):
 setup(cam,f,w,h);S.render.filepath=str(base/(f+'.png'))
 b.ops.render.render(write_still=True)
if draft:
 render(top,'dTop',2100,650)
 render(hero,'dHero',1792,849)
 render(back,'dRear',1890,392)
 render(panel,'dPanel',4200,728)
else:
 setup(hero,'Stage4_Perspective',4608,2160)
 if 'live-text' in sys.argv:
  b.context.preferences.filepaths.save_version=0
  b.ops.wm.save_as_mainfile(filepath=str(base/'Stage4_LiveType.blend'),compress=True)
  sys.exit(0)
 # Embed outlined lettering to avoid font dependencies
 dg=b.context.evaluated_depsgraph_get()
 keep=[]
 for o in list(S.objects):
  if o.type=='FONT':
   me=b.data.meshes.new_from_object(o.evaluated_get(dg))
   obj=b.data.objects.new(o.name+' • ink',me);o.users_collection[0].objects.link(obj);obj.matrix_world=o.matrix_world.copy()
   if 'Marking' in o:obj['Marking']=o['Marking'];obj['Glyph box mm']=list(o['Glyph box mm'])
   keep.append(o)
 for o in keep:
  fontcurve=o.data
  b.data.objects.remove(o,do_unlink=True)
  if fontcurve.users==0:b.data.curves.remove(fontcurve)
 for font in list(fonts.values()):
  b.data.fonts.remove(font,do_unlink=True)
 b.context.preferences.filepaths.save_version=0
 b.ops.wm.save_as_mainfile(filepath=str(base/'Nord Stage 4 88.blend'),compress=True)
 if 'model-only' in sys.argv:sys.exit(0)
 S.cycles.samples=11;render(panel,'Stage4_Panel',7600,1330)
 S.cycles.samples=14;render(hero,'Stage4_Perspective',4608,2160)
 render(top,'Stage4_Top',6400,1940)
 render(front,'Stage4_Front',5000,1360)
 render(back,'Stage4_Rear',5000,960)
