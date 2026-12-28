import bpy as b
from mathutils import Vector
S=b.context.scene
classes=[c for c in S.collection.children]
print('collections',[(c.name,len(c.objects)) for c in classes])
assert sorted(o['MIDI'] for o in S.objects if 'MIDI' in o)==list(range(21,109))
assert len([o for o in S.objects if 'Footage' in o])==9
assert len([o for o in S.objects if o.type=='FONT'])==0
deps=b.context.evaluated_depsgraph_get()
points=[]
for group in classes[:-1]:
 for o in group.objects:
  if o.type not in ['CURVE','MESH']:continue
  g=o.evaluated_get(deps)
  me=g.to_mesh()
  co=[100*(g.matrix_world@v.co) for v in me.vertices]
  g.to_mesh_clear()
  if not co:continue
  if min(p.x for p in co)<-641.05 or max(p.x for p in co)>641.05:print('outside',o.name,min(p.x for p in co),max(p.x for p in co))
  points.extend(co)
print('X, Y, Z (mm)',[round(max(p[a] for p in points)-min(p[a] for p in points),3) for a in range(3)])
print('drawbars',sum('Footage' in o for o in S.objects))
print('keys',sum('MIDI' in o for o in S.objects))
print('knobs',sum(o.name.startswith('Fluted barrel') for o in S.objects))
print('buttons',sum(o.name.startswith('Switch frame') for o in S.objects))
print('LEDs',sum(o.name.startswith('LED') for o in S.objects))

print('external files', list(b.utils.blend_paths()))

# Orthographic ink clearance in the final evaluated model. Include pairs from
# neighbouring sections and use X/Z for markings on the vertical back.
labels=[]
lamps=[]
for obj in S.objects:
 if not ('Marking' in obj or obj.name.startswith('LED')):continue
 rear=obj.users_collection[0].name.startswith('10 ')
 axis=2 if rear else 1
 g=obj.evaluated_get(deps)
 points=[100*(g.matrix_world @ Vector(v)) for v in g.bound_box]
 x=[pt.x for pt in points]; y=[pt[axis] for pt in points]
 if 'Marking' in obj:
  labels.append((obj.name,rear,min(x),max(x),min(y),max(y)))
 elif obj.name.startswith('LED') and abs(max(x)-min(x)-2.38)<.05:
  lamps.append((obj.name,(max(x)+min(x))/2,(max(y)+min(y))/2))
crossings=[]
for i,(name,back,x0,x1,y0,y1) in enumerate(labels):
 for other,rear,u0,u1,v0,v1 in labels[i+1:]:
  if back==rear and min(x1,u1)>max(x0,u0) and min(y1,v1)>max(y0,v0):
   crossings.append((name,other))
 if not back:
  for led,x,y in lamps:
   if max(x0-x,0,x-x1)**2+max(y0-y,0,y-y1)**2<1.19**2:
    crossings.append((name,led))
print('Checked',len(labels),'labels and',len(lamps),'indicator lenses. Overlaps',crossings)
assert labels and lamps and not crossings
assert not list(b.utils.blend_paths(absolute=True,packed=False))
