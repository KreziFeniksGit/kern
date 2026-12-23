# Examples

Five parts, each a recipe, the STEP file written from it, and the rules it is
checked against. Every folder is a working `kern` run:

    kern run examples/mounting_plate/mounting_plate.json --out mounting_plate.step
    kern check examples/mounting_plate/mounting_plate.json --rules examples/mounting_plate/rules.json

`cargo test -p kern-script --test examples` builds all five and runs their
rules, so a part that stops working fails the test suite.

| Part | What it is | What the rules pin |
| --- | --- | --- |
| `mounting_plate` | 120 x 80 x 8 plate, four r10 vertical corner fillets, four M8 clearance holes and a 24 mm centre bore. | Volume, X and Z size, one solid, hole count and diameters, plate thickness. |
| `l_bracket` | 60 x 40 x 40 angle: a 6 mm base and a 34 mm wall fused on, two M5 base holes and one M6 wall hole. | Volume, Y and Z size, hole count and wall-hole position, wall height above the base. |
| `nema17_mount` | 60 x 60 x 6 plate with r5 corners, a 24 mm boss hole, four M3 holes and two M4 mounting holes. | Volume, X and Z size, three hole diameters and counts. |
| `enclosure` | 100 x 70 x 40 box shelled to 2.5 mm with the top open, a 16 mm cable hole through the side and a 10 mm sensor hole through the end. | Volume, X and Z size, both hole diameters and positions, wall thickness. |
| `pipe_flange` | 100 mm disc with a 22 mm raised hub, a 30 mm bore and four 10 mm bolt holes on a 70 mm circle. | Volume, X and Z size, bore and bolt-hole diameters, bore-to-hub wall. |

The recipes use only operations the kernel builds today: `box`, `cylinder`,
`fuse`, `cut`, `fillet` and `shell`. Each covers a different chain: rounded
plate then holes, fuse then holes, shell then holes, and a round part measured
through curved faces.

`examples/v0.1/` holds ten curated v0.1 recipes and their expected volumes in
`expected_volumes.json`; see `examples/v0.1/README.md`. `cargo test -p
kern-script --test examples` also builds all ten and checks their volumes and
areas against the manifest.

`examples/parts/` holds thirty-three printable parts, each built only through
`kern-mcp` over stdio and saved with its render, rules, STEP and STL; see
`examples/parts/README.md` and `evidence/mcp/dogfood.py`.
