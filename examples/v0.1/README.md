# Ten v0.1 example recipes

Ten small, working recipes chosen from `examples/` and `examples/parts/` as a
tour of what kern 0.1.1 does. Each row is the exact volume and area `kern
measure` reports (all dimensions are millimetres). `expected_volumes.json` holds
the same numbers at full precision with a relative tolerance of `1e-6`; the
release smoke test (`tools/release_smoke.py`) measures five of them from the
unzipped release against that file.

| Recipe | What it is | Operations | Volume (mm3) | Area (mm2) |
| --- | --- | --- | ---: | ---: |
| [`mounting_plate.json`](mounting_plate.json) | 120 x 80 x 8 plate, four r10 corner fillets, four M8 holes and a 24 mm centre bore | box, fillet, cylinder, cut | 70885.663947 | 22191.504320 |
| [`l_bracket.json`](l_bracket.json) | 60 x 40 x 40 angle: 6 mm base and 34 mm wall, two M5 base holes and one M6 wall hole | box, fuse, cylinder, cut | 26234.734548 | 10654.504411 |
| [`nema17_mount.json`](nema17_mount.json) | 60 x 60 x 6 stepper mount plate, r5 corners, one 24 mm hole and six M3/M4 holes | box, fillet, cylinder, cut | 18413.086945 | 8370.651313 |
| [`enclosure.json`](enclosure.json) | 100 x 70 x 40 open-top box shelled to 2.5 mm, 16 mm cable hole and 10 mm sensor hole | box, shell, cylinder, cut | 47738.495635 | 39245.000030 |
| [`pipe_flange.json`](pipe_flange.json) | 100 mm disc, 22 mm raised hub, 30 mm bore and four 10 mm bolt holes | cylinder, fuse, cut | 95975.655567 | 24535.838625 |
| [`knob.json`](knob.json) | 24 mm cap with an r3 rounded rim fused to a 10 mm stem | cylinder, fillet, fuse | 3952.860269 | 1595.373011 |
| [`pulley.json`](pulley.json) | 20 mm disc with a 6 mm bore and a round torus belt groove | cylinder, torus, cut | 2967.867503 | 1695.305874 |
| [`o_ring_boss.json`](o_ring_boss.json) | 40 mm rod with a 4 mm round O-ring groove revolved as one profile | revolve | 8668.719930 | 4006.559229 |
| [`counterbored_bracket.json`](counterbored_bracket.json) | 70 x 40 plate with an 8 x 30 wall, four counterbored holes and a cable slot | box, fuse, hole, slot | 28242.168298 | 11808.340629 |
| [`involute_gear.json`](involute_gear.json) | 20-tooth module-2 involute spur gear, 20 degree pressure angle, 10 mm thick, 8 mm bore | gear | 11758.396388 | 5235.796656 |

Run any recipe from the repository root:

    kern measure examples/v0.1/mounting_plate.json
    kern run examples/v0.1/mounting_plate.json --out mounting_plate.step

The recipes are copies of the five top-level examples and five of the printable
parts, kept here flat so a release zip can ship them next to one manifest. The
`crates/kern-script/tests/examples.rs` test builds all ten and checks their
volumes and areas against `expected_volumes.json`.
