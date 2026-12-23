import json, math, os
out = os.path.dirname(os.path.abspath(__file__))
def n(x): return round(x, 9)
cases = {}
def add(name, ops):
    cases[name] = {"ops": ops, "result": ops[-1]["id"]}
# 1. Cylinder top fillet band bored by vertical holes at different azimuths
for tag, ang, r, z in [("az0",0.0,0.4,9.5), ("az40",0.7,0.4,9.5), ("az180",math.pi,0.4,9.5), ("big",0.0,0.75,9.3)]:
    cx, cy = 4.8*math.cos(ang), 4.8*math.sin(ang)
    add(f"fillet_vertical_{tag}", [
        {"id":"b","op":"cylinder","radius":5,"height":10,"at":[0,0,0],"dir":[0,0,1],"line":1},
        {"id":"f","op":"fillet","base":"b","radius":1,"edges":[{"near":[0,5,10]}],"line":2},
        {"id":"c","op":"cylinder","radius":r,"height":3,"at":[n(cx),n(cy),z-1.5],"dir":[0,0,1],"line":3},
        {"id":"u","op":"cut","base":"f","tools":["c"],"line":4}])
# 2. Two holes on fillet band
add("fillet_two_holes", [
    {"id":"b","op":"cylinder","radius":5,"height":10,"at":[0,0,0],"dir":[0,0,1],"line":1},
    {"id":"f","op":"fillet","base":"b","radius":1,"edges":[{"near":[0,5,10]}],"line":2},
    {"id":"c1","op":"cylinder","radius":0.35,"height":3,"at":[4.85,0,8.5],"dir":[0,0,1],"line":3},
    {"id":"c2","op":"cylinder","radius":0.35,"height":3,"at":[-2.425,4.2,8.5],"dir":[0,0,1],"line":4},
    {"id":"u","op":"cut","base":"f","tools":["c1","c2"],"line":5}])
# 3. Radial hole through fillet band at azimuth 0 and pi
for tag, ang in [("radial0",0.0), ("radial90",math.pi/2)]:
    dx, dy = math.cos(ang), math.sin(ang)
    add(f"fillet_radial_{tag}", [
        {"id":"b","op":"cylinder","radius":5,"height":10,"at":[0,0,0],"dir":[0,0,1],"line":1},
        {"id":"f","op":"fillet","base":"b","radius":1,"edges":[{"near":[0,5,10]}],"line":2},
        {"id":"c","op":"cylinder","radius":0.4,"height":6,"at":[2*dx,2*dy,9.5],"dir":[dx,dy,0],"line":3},
        {"id":"u","op":"cut","base":"f","tools":["c"],"line":4}])
# 4. Half ring (torus cut by half-space) with radial/vertical holes at several azimuths
for tag, ang in [("u0",0.0), ("u30",math.pi/6), ("u90",math.pi/2), ("u150",5*math.pi/6)]:
    hx, hy = 8*math.cos(ang), 8*math.sin(ang)
    add(f"half_ring_vertical_{tag}", [
        {"id":"t","op":"torus","radius1":8,"radius2":2,"at":[0,0,0],"dir":[0,0,1],"line":1},
        {"id":"h","op":"box","size":[30,20,20],"at":[-15,-20,-10],"line":2},
        {"id":"half","op":"cut","base":"t","tools":["h"],"line":3},
        {"id":"c","op":"cylinder","radius":0.8,"height":10,"at":[n(hx),n(hy),-5],"dir":[0,0,1],"line":4},
        {"id":"u","op":"cut","base":"half","tools":["c"],"line":5}])
# 5. Half ring with a radial hole (axis tangent to ring circle)
for tag, ang in [("u45",math.pi/4), ("u90",math.pi/2)]:
    hx, hy = 8*math.cos(ang), 8*math.sin(ang)
    tx, ty = -math.sin(ang), math.cos(ang)
    add(f"half_ring_radial_{tag}", [
        {"id":"t","op":"torus","radius1":8,"radius2":2,"at":[0,0,0],"dir":[0,0,1],"line":1},
        {"id":"h","op":"box","size":[30,20,20],"at":[-15,-20,-10],"line":2},
        {"id":"half","op":"cut","base":"t","tools":["h"],"line":3},
        {"id":"c","op":"cylinder","radius":0.7,"height":6,"at":[n(hx-3*tx),n(hy-3*ty),0],"dir":[n(tx),n(ty),0],"line":4},
        {"id":"u","op":"cut","base":"half","tools":["c"],"line":5}])
# 6. Full ring torus with radial hole along x through the tube centre
add("ring_radial_x", [
    {"id":"t","op":"torus","radius1":8,"radius2":2,"at":[0,0,0],"dir":[0,0,1],"line":1},
    {"id":"c","op":"cylinder","radius":0.8,"height":15,"at":[-7.5,0,0],"dir":[1,0,0],"line":2},
    {"id":"u","op":"cut","base":"t","tools":["c"],"line":3}])
# 7. Ring with two vertical holes
add("ring_two_vertical", [
    {"id":"t","op":"torus","radius1":8,"radius2":2,"at":[0,0,0],"dir":[0,0,1],"line":1},
    {"id":"c1","op":"cylinder","radius":0.6,"height":10,"at":[8,0,-5],"dir":[0,0,1],"line":2},
    {"id":"c2","op":"cylinder","radius":0.6,"height":10,"at":[-8,0,-5],"dir":[0,0,1],"line":3},
    {"id":"u","op":"cut","base":"t","tools":["c1","c2"],"line":4}])
# 8. Pulley: cylinder with fillet band and axial hole at ring radius crossing band
add("pulley_vertical_hole", [
    {"id":"b","op":"cylinder","radius":10,"height":6,"at":[0,0,0],"dir":[0,0,1],"line":1},
    {"id":"f","op":"fillet","base":"b","radius":1.5,"edges":[{"near":[0,10,6]}],"line":2},
    {"id":"c","op":"cylinder","radius":0.3,"height":6,"at":[9.25,0,2],"dir":[0,0,1],"line":3},
    {"id":"u","op":"cut","base":"f","tools":["c"],"line":4}])
# 9. Pulley radial hole through band at z=5.2
add("pulley_radial_hole", [
    {"id":"b","op":"cylinder","radius":10,"height":6,"at":[0,0,0],"dir":[0,0,1],"line":1},
    {"id":"f","op":"fillet","base":"b","radius":1.5,"edges":[{"near":[0,10,6]}],"line":2},
    {"id":"c","op":"cylinder","radius":0.3,"height":4,"at":[7,0,5.2],"dir":[1,0,0],"line":3},
    {"id":"u","op":"cut","base":"f","tools":["c"],"line":4}])
for name, rec in cases.items():
    with open(os.path.join(out, name + ".json"), "w") as f:
        json.dump(rec, f)
print(len(cases), "recipes")
