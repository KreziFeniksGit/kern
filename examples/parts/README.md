# Dogfooded parts

Thirty-three printable parts, every one of them built only through `kern-mcp` over
stdio: `run_model`, `measure`, `check`, `render`, and `export` wrote the STEP
and STL. `evidence/mcp/dogfood.py` is the record; `evidence/mcp/dogfood.json`
is what the server answered. The gallery grew from fifteen to thirty-three
without changing the kernel to suit a part: every recipe uses the operations
and selectors documented in [`../../docs/for-ai.md`](../../docs/for-ai.md).

Each folder holds:

    <name>.json   the recipe
    rules.json    valid, one solid, and the measured volume within 0.5%
    <name>.png    the four-view render
    <name>.step   the solid as STEP AP214
    <name>.stl    the same part as an ASCII STL mesh for a printer

Every part is one closed solid. All dimensions are millimetres. The volume in
the table is the exact mass property `measure` reports for the recipe, rounded
to two decimals; the STL is a chord mesh at the exporter's 0.05 mm default and
is checked separately by `evidence/printable/check.py` and by
`crates/kern-mesh/tests/examples.rs` at 0.005 mm.

| Part | What it is | Operations | Volume (mm³) |
| --- | --- | --- | ---: |
| [`washer`](washer/washer.png) | 20 mm disc, 2 mm thick, 9 mm bore. | cylinder, cut | 501.08 |
| [`hex_nut`](hex_nut/hex_nut.png) | 17 mm across flats, 8 mm high, M8 bore. | prism, cut | 1558.85 |
| [`standoff`](standoff/standoff.png) | 6.4 mm post, 12 mm high, M3 through hole. | cylinder, cut | 301.22 |
| [`mounting_block`](mounting_block/mounting_block.png) | 30 x 40 x 10 block, r4 uprights, two 6 mm holes. | box, fillet, cut | 11297.17 |
| [`shaft_coupler`](shaft_coupler/shaft_coupler.png) | 16 mm barrel, 4 mm bore, cross pin hole on two axes. | cylinder, cut | 2811.54 |
| [`pulley`](pulley/pulley.png) | 20 mm disc with a 6 mm bore and a torus belt groove. | cylinder, torus, cut | 2967.87 |
| [`angle_bracket`](angle_bracket/angle_bracket.png) | 60 x 40 base, 8 mm wall, two base holes, one wall hole. | box, fuse, cut | 23966.56 |
| [`cup`](cup/cup.png) | 60 x 60 x 40 open-top cup with a 2 mm wall. | box, shell | 24832.00 |
| [`funnel`](funnel/funnel.png) | 28 mm top, 6 mm spout, 1.5 mm wall, revolved as one profile. | revolve | 1447.54 |
| [`gusset`](gusset/gusset.png) | 40 x 40 right-triangle plate, 6 mm thick. | prism | 4800.00 |
| [`knob`](knob/knob.png) | 24 mm cap with an r3 rounded rim and a 10 mm stem. | cylinder, fillet, fuse | 3952.86 |
| [`chamfered_plate`](chamfered_plate/chamfered_plate.png) | 60 x 40 x 8 plate, 2 mm corner chamfers, two holes. | box, chamfer, cut | 18821.84 |
| [`bearing_block`](bearing_block/bearing_block.png) | 40 x 30 x 20 block with an 8 mm half-round channel and two holes. | box, cylinder, cut | 19221.77 |
| [`panel`](panel/panel.png) | 80 x 60 x 4 panel with a window and four corner holes. | box, cut | 15158.94 |
| [`clamp_collar`](clamp_collar/clamp_collar.png) | 28 mm ring, 10.2 mm bore, one 5 mm slot. | cylinder, box, cut | 3801.63 |
| [`spur_gear`](spur_gear/spur_gear.png) | 20 straight-flank teeth (module 2) on a core, 8 mm bore, five lightening holes. | cylinder, prism, fuse, cut | 10081.38 |
| [`involute_gear`](involute_gear/involute_gear.png) | True involute spur gear: 20 teeth, module 2, 20 degree pressure angle, 10 mm thick, 8 mm bore. | gear | 11758.40 |
| [`heat_sink`](heat_sink/heat_sink.png) | 60 x 40 base with twelve 2 mm fins, 30 mm tall. | box, fuse | 36000.00 |
| [`enclosure`](enclosure/enclosure.png) | 80 x 60 x 30 open shell, 2 mm wall, four posts with through pilot holes. | box, shell, fuse, cut | 29158.85 |
| [`hinge`](hinge/hinge.png) | 50 x 30 leaf with a 10 mm knuckle, pin bore and three screw holes. | box, cylinder, fuse, cut | 5932.50 |
| [`pipe_flange`](pipe_flange/pipe_flange.png) | Revolved hub and flange, 18 mm bore, four 5 mm bolt holes. | revolve, cut | 18472.56 |
| [`phone_stand`](phone_stand/phone_stand.png) | 70 x 80 base, triangular back rest and front lip. | box, prism, fuse | 106400.00 |
| [`cable_clip`](cable_clip/cable_clip.png) | C-ring for a 9 mm cable on a screw tab. | cylinder, box, fuse, cut | 4322.67 |
| [`ribbed_bracket`](ribbed_bracket/ribbed_bracket.png) | 60 x 40 L with two gussets and three holes. | box, prism, fuse, cut | 32301.05 |
| [`v_block`](v_block/v_block.png) | 80 x 50 x 35 block with an open 90-degree V and two mounting holes. | box, prism, cut | 108854.13 |
| [`motor_mount`](motor_mount/motor_mount.png) | 70 x 50 plate, 15 mm boss, 10 mm bore, four corner holes. | box, cylinder, fuse, cut | 35137.17 |
| [`flanged_bushing`](flanged_bushing/flanged_bushing.png) | Revolved flange and body, 12 mm bore, 20 mm long. | revolve | 5592.03 |
| [`test_tube_rack`](test_tube_rack/test_tube_rack.png) | 110 x 60 base, two walls, drilled top plate with six 14 mm holes. | box, fuse, cut | 149810.97 |
| [`rack_gear`](rack_gear/rack_gear.png) | 10-tooth straight-flank rack, 100 x 15 x 20, two 5 mm holes. | prism, cut | 27524.78 |
| [`o_ring_boss`](o_ring_boss/o_ring_boss.png) | 40 mm rod, 10 mm tall, with a 4 mm round O-ring groove revolved as one profile. | revolve, arc segment | 8668.72 |
| [`desk_grommet`](desk_grommet/desk_grommet.png) | 40 mm flanged disc with a 16 mm bore, keyhole slot and two screw holes. | cylinder, box, cut | 5625.08 |
| [`tilted_boss`](tilted_boss/tilted_boss.png) | 60 x 40 x 6 plate with a 12 mm boss tilted 30 degrees into place by `translate` and `rotate`. | box, cylinder, translate, rotate, fuse | 16352.61 |
| [`counterbored_bracket`](counterbored_bracket/counterbored_bracket.png) | 70 x 40 plate with an 8 x 30 wall, four counterbored mounting holes and a cable slot. | box, fuse, hole, slot | 28242.17 |

## What the loop found

Seven first drafts were refused, and the refusals were right:

- A knob made by fusing a stem into a cut sphere was refused with
  `NOT_IMPLEMENTED`: the kept part of the sphere is the complement of a boundary
  loop and needs the pole or seam edges this build does not emit. The saved knob
  rounds a cylinder rim instead.
- A funnel made by cutting a cone out of a cone was refused because the cavity
  ended outside the outer cone, which is a cone/plane tangency this build cannot
  follow. The saved funnel revolves one closed profile, which is exact and has
  no boolean at all.
- An angle bracket with a wall hole whose radius equalled the half-thickness of
  the wall was refused as an invalid solid: the cutter was tangent to both wall
  faces, so an edge was left used once. Widening the wall fixed the design; the
  refusal named the edge and the count, so the mistake was visible.
- A rack outline that wrote the root point at the end of one tooth and the start
  of the next was refused as `BAD_INPUT`: `an edge would have zero length`.
  Writing the shared root once fixed it.
- A spur gear as one 100-corner prism cut by a bore was refused with
  `NOT_IMPLEMENTED`: `the boundary left on the plane face does not close into a
  loop`. The saved gear fuses twenty four-sided teeth onto a core cylinder and
  then cuts the bore and lightening holes; the same shape prints and the
  straight flanks still mesh at the pitch circle. The later `involute_gear`
  uses the new `gear` operation, which generates the true involute profile and
  puts the bore in the cap as an inner wire instead of a boolean cut.
- A cable clip whose screw hole broke the seam where the tab meets the ring was
  refused when the cut was applied: `this solid type is not supported yet`.
  Moving the hole fully into the tab fixed it.
- A ribbed bracket whose gussets only touched the wall and the base built as a
  fuse, but the later hole cut across the touching seam was refused with
  `this solid type is not supported yet`. Extending the gussets into the wall
  and the base so the fuse has volume to join fixed it.

## Not yet

The alternatives below are what this build cannot do at all; each gallery part
uses a supported construction instead, and the refusal is recorded rather than
approximated:

- A single extruded gear polygon with 100 corners, cut by a cylinder:
  `NOT_IMPLEMENTED`: `the boundary left on the plane face does not close into a
  loop, so the result cannot be sewn; a pair of surfaces that leaves an open
  trace on a face is not built yet.` The `gear` operation does not take that
  path: it builds the bore as an inner wire of the same prism, which is exact
  and fast. A user `prism` with a matching `cut` is still refused.
- A cut that crosses a seam where two fused bodies only touch:
  `NOT_IMPLEMENTED`: `this solid type is not supported yet.`

`inspect` was used to choose the points: the knob's rim fillet uses the midpoint
of the top circle (`[-12, 0, 8]`), which `inspect` reports; the point `[12, 0,
8]` is the seam where the circle meets the side seam and selects nothing.
