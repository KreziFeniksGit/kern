# Kern cookbook: 42 working, 3D-printable parts

This cookbook is a set of 42 complete recipes that build with the current
kernel and pass their own rule files. Every file lives in `docs/cookbook/`:
`<name>.json` is a standalone recipe and `<name>.rules.json` is the small
rule file checked against it. Lengths are millimetres and each recipe
is self-contained in one coordinate frame, with its own print note.

Each section gives the part's purpose, the full recipe, the exact output
of `kern measure <recipe> --json`, the full rule file, and an independent
volume check. The rule files all ask for the same six things: a valid
solid, exactly one solid, a volume within ±0.5% of the measured volume,
and X/Y/Z bounding-box sizes within ±0.05 mm of the measured size.

## How to use a recipe

From the repository root, with a release build of `kern`:

```console
kern validate docs/cookbook/l_bracket.json --json
kern measure  docs/cookbook/l_bracket.json --json
kern check    docs/cookbook/l_bracket.json --rules docs/cookbook/l_bracket.rules.json --json
kern build    docs/cookbook/l_bracket.json -o l_bracket.step --json
kern mesh     docs/cookbook/l_bracket.json --out l_bracket.stl --json
```

`docs/AI-CLI.md` documents `validate`, `measure` and `check`; `docs/for-ai.md`
is the full recipe language reference. The recipes use only operations this
build makes today; designs that were refused are collected at the end in
[Known refusals](#known-refusals).

### Independent verification used in this cookbook

Every volume is checked independently of the kernel in at least one of two
ways:

- **Hand formula** — a closed-form expression (or a one-dimensional
  integral evaluated by quadrature) derived from the part's dimensions, with
  the arithmetic shown for each part below.
- **FreeCAD 1.1 (OCCT) rebuild** — a throwaway script (outside the repository;
  the tester's FreeCAD runner and tester scripts were used read-only and not
  modified) reads the recipe JSON and rebuilds the same primitives, booleans,
  patterns, fillets, shells, holes and slots directly in FreeCAD, then reports
  OCCT's solid validity, solid count and volume. It never reads kern's STEP
  output.

The tables below quote both where available. `hand − kern` and
`FreeCAD − kern` are absolute differences in mm³ and relative differences as
a percentage of kern's volume; differences below 0.0000005 mm³ (or 0.000005%)
print as zero. All 33 parts with a FreeCAD rebuild are one valid solid in FreeCAD
as well. The six polygon loft and sweep parts and the three thread parts are
checked by closed-form hand formulas; three clipped cylindrical/slot parts
(pipe clip, cable clip and desk cable grommet) have the FreeCAD rebuild only,
with no hand formula written.

The exact `kern measure --json` lines in each section are regenerated from the
current release build, which takes its mass integrals about each part's local
bounding-box centre so inertia stays accurate far from the origin. Beyond these
42 parts, the repository's evidence suites verify transformed, tiny and
far-origin models: `evidence/multiaxis40/` (40 recipes, 40/40 OK),
`evidence/multiaxis_rigid/` (40 mirrored/rotated/offset rebuilds, 40/40 OK),
`evidence/tiny_features/` (20 micro-feature recipes with 0.05 mm holes and
0.1 mm chamfers: 20/20 OK near the origin, 20/20 OK at 1e4 mm, STEP readback
valid 20/20) and `evidence/far_origin/` (40 multiaxis recipes translated to
1e4 mm: 40/40 OK, STEP readback valid 40/40). The two round-8 audit extras
refused before now build (`evidence/round8_extras/`): a hole beside a filleted
box edge trims the fillet strip, and a cylinder rim fillet selected at the
parameter-seam point builds as one rim. Worker 6's round-10 audited hollow pipe
with flange rings sharing its bore (`evidence/round10_flanges/`) now matches
its closed-form volume and area instead of building a spurious disk face.
Newer blend and shell work also builds variable-radius fillets along one
straight edge between planar faces with square ends, asymmetric chamfers
(two distances or a distance and an angle from a reference face), closed
inner partial rims (slots, holes and rounded outlines), circular blends on
boolean-trimmed cone, sphere and torus faces and tilted sphere caps, and
shells of cylinders and cones with either or both ends open; the 133 refusals
of the 300-case seeded blend fuzz are grouped by exact named message in
`evidence/blends/REFUSALS.md` (the original seed's 188 refusals by family in
`evidence/blend_fuzz/NOTES.md`). `kern measure FILE.step` also reads an
imported STEP solid: inch, metre or millimetre units, AP203/AP214/AP242
headers, multi-solid files and assemblies (transforms applied) are accepted,
colours and names are ignored, and the file's declared geometric uncertainty
is honoured within a 4x validation allowance (`docs/limits.md`, "STEP
reading").

## Operations not shown in the 42 parts

The 42 parts below use mostly boxes, cylinders, prisms, revolutions, lofts,
sweeps, revolved cuts, shells, fillets, a few holes and slots, and one mirror.
For the other common workshop features, `kern ops --json` prints every
operation's fields, units, limits and a complete example recipe, and
`docs/for-ai.md` has a worked snippet for each. The four requests that come up
most often when starting from this cookbook are:

- **Counterbored or countersunk screw hole** (`hole`). The step is a nested
  object: `"counterbore": {"diameter": 11, "depth": 3}` or
  `"countersink": {"diameter": 10, "angle_deg": 90}`; both diameters are
  measured at the entry face plane. Several holes on one face share one call
  with `"positions": [[x, y, z], ...]`.
- **Bevel instead of a radius** (`chamfer`). Same edge selectors as `fillet`:
  `{"id": "part", "op": "chamfer", "base": "body", "distance": 1.5,
  "edges": [{"near": [40, 0, 12]}]}`.
- **Hexagonal or other polygonal prism** (`prism`). Write the corners in order
  in one plane and give the extrusion `vector`; for rounded corners follow a
  corner with `{"arc_through": [x, y, z]}`.
- **Square-to-round transition** (`loft`). Give two or more section outlines
  in matching order; a round section is written from two opposite corners and
  two `arc_through` half arcs, for example
  `[[-10, 0, 0], {"arc_through": [0, -10, 0]}, [10, 0, 0], {"arc_through": [0, 10, 0]}]`.

`kern ops --json` is the authoritative list of fields for this build: the
operations marked `"status": "refusal"` (today `knurl`) are named refusals,
and the output also includes the common `id` and `line` fields and the edge
selector fields (`near`, `face`, `all_edges`, `reference`).

## Index

| # | Part | Recipe | Volume (mm³) | Size x × y × z (mm) | Hand formula | FreeCAD |
| ---: | --- | --- | ---: | --- | :---: | :---: |
| 1 | L bracket (`l_bracket`) | [`l_bracket.json`](cookbook/l_bracket.json) | 24940.4567 | 60 × 40 × 40 | yes | 24940.4567 |
| 2 | Gusseted bracket (`gusseted_bracket`) | [`gusseted_bracket.json`](cookbook/gusseted_bracket.json) | 24679.7266 | 60 × 40 × 40 | yes | 24679.7266 |
| 3 | Mounting plate with holes and slots (`mounting_plate_slots`) | [`mounting_plate_slots.json`](cookbook/mounting_plate_slots.json) | 31313.2390 | 100 × 70 × 5 | yes | 31313.2390 |
| 4 | Motor mount plate (`motor_mount_plate`) | [`motor_mount_plate.json`](cookbook/motor_mount_plate.json) | 25190.3819 | 70 × 50 × 14 | yes | 25190.3819 |
| 5 | Bearing pillow block (`bearing_pillow_block`) | [`bearing_pillow_block.json`](cookbook/bearing_pillow_block.json) | 29314.5140 | 50 × 32 × 24 | yes | 29314.5140 |
| 6 | Pipe flange (`pipe_flange`) | [`pipe_flange.json`](cookbook/pipe_flange.json) | 26414.5110 | 56 × 56 × 22 | yes | 26414.5110 |
| 7 | Adapter ring (`adapter_ring`) | [`adapter_ring.json`](cookbook/adapter_ring.json) | 12982.6316 | 60 × 60 × 10 | yes | 12982.6316 |
| 8 | Shaft coupler (`shaft_coupler`) | [`shaft_coupler.json`](cookbook/shaft_coupler.json) | 5232.2579 | 20 × 20 × 22 | yes | 5232.3415 |
| 9 | 2020 T-slot beam (`tslot_beam_2020`) | [`tslot_beam_2020.json`](cookbook/tslot_beam_2020.json) | 25943.3629 | 100 × 20 × 20 | yes | 25943.3629 |
| 10 | Spacer (`spacer`) | [`spacer.json`](cookbook/spacer.json) | 1809.5574 | 16 × 16 × 12 | yes | 1809.5574 |
| 11 | Washer (`washer`) | [`washer.json`](cookbook/washer.json) | 455.1382 | 20 × 20 × 2 | yes | 455.1382 |
| 12 | Hex standoff (`hex_standoff`) | [`hex_standoff.json`](cookbook/hex_standoff.json) | 568.5978 | 9.2376 × 8 × 12 | yes | 568.5978 |
| 13 | Knob (`knob`) | [`knob.json`](cookbook/knob.json) | 6553.3437 | 28 × 28 × 16 | yes | 6553.3437 |
| 14 | Flanged pulley (`flanged_pulley`) | [`flanged_pulley.json`](cookbook/flanged_pulley.json) | 7822.5657 | 32 × 32 × 16 | yes | 7822.5657 |
| 15 | Gear with hub and keyway (`gear_hub_keyway`) | [`gear_hub_keyway.json`](cookbook/gear_hub_keyway.json) | 8055.6368 | 35.955 × 35.955 × 16 | yes | 8055.6367 |
| 16 | Clamp collar (`clamp_collar`) | [`clamp_collar.json`](cookbook/clamp_collar.json) | 6101.1835 | 31.8745 × 32 × 14 | yes | 6101.1835 |
| 17 | O-ring boss (`o_ring_boss`) | [`o_ring_boss.json`](cookbook/o_ring_boss.json) | 8756.8884 | 36 × 36 × 12 | yes | 8756.8884 |
| 18 | Pipe clip (`pipe_clip`) | [`pipe_clip.json`](cookbook/pipe_clip.json) | 6878.7556 | 45.5 × 31 × 17 | — | 6878.7556 |
| 19 | Cable clip (`cable_clip`) | [`cable_clip.json`](cookbook/cable_clip.json) | 5631.1936 | 41 × 26 × 14 | — | 5631.1936 |
| 20 | Hinge half A (`hinge_half_a`) | [`hinge_half_a.json`](cookbook/hinge_half_a.json) | 5927.0415 | 46 × 30 × 12 | yes | 5927.0415 |
| 21 | Hinge half B (`hinge_half_b`) | [`hinge_half_b.json`](cookbook/hinge_half_b.json) | 5927.0415 | 46 × 30 × 12 | yes | 5927.0415 |
| 22 | Wall hook (`wall_hook`) | [`wall_hook.json`](cookbook/wall_hook.json) | 6747.4690 | 30 × 16 × 50 | yes | 6747.4690 |
| 23 | Enclosure box (`enclosure_box`) | [`enclosure_box.json`](cookbook/enclosure_box.json) | 43092.1598 | 90 × 64 × 35 | yes | 43092.1598 |
| 24 | Enclosure lid (`enclosure_lid`) | [`enclosure_lid.json`](cookbook/enclosure_lid.json) | 25536.6528 | 90 × 64 × 8 | yes | 25536.6528 |
| 25 | Small parts tray (`small_parts_tray`) | [`small_parts_tray.json`](cookbook/small_parts_tray.json) | 42528.0000 | 120 × 80 × 24 | yes | 42528.0000 |
| 26 | Vial rack (`vial_rack`) | [`vial_rack.json`](cookbook/vial_rack.json) | 76328.4959 | 100 × 50 × 46 | yes | 76328.4959 |
| 27 | Desk cable grommet (`desk_cable_grommet`) | [`desk_cable_grommet.json`](cookbook/desk_cable_grommet.json) | 11286.5760 | 47.8333 × 48 × 8 | — | 11286.5760 |
| 28 | Phone stand (`phone_stand`) | [`phone_stand.json`](cookbook/phone_stand.json) | 120600.0000 | 80 × 90 × 78 | yes | 120600.0000 |
| 29 | Funnel (`funnel`) | [`funnel.json`](cookbook/funnel.json) | 4825.4863 | 60 × 60 × 30 | yes | 4825.4863 |
| 30 | Cone planter (`cone_planter`) | [`cone_planter.json`](cookbook/cone_planter.json) | 23704.3638 | 60 × 60 × 40 | yes | 23704.3638 |
| 31 | Transition hopper (`transition_hopper`) | [`transition_hopper.json`](cookbook/transition_hopper.json) | 140000.0000 | 80 × 60 × 50 | yes | — |
| 32 | Post cap (`post_cap`) | [`post_cap.json`](cookbook/post_cap.json) | 49093.3333 | 48 × 48 × 40 | yes | — |
| 33 | Wedge block (`wedge_block`) | [`wedge_block.json`](cookbook/wedge_block.json) | 44000.0000 | 80 × 40 × 25 | yes | — |
| 34 | Elbow spout (`elbow_spout`) | [`elbow_spout.json`](cookbook/elbow_spout.json) | 90000.0000 | 75 × 30 × 55 | yes | — |
| 35 | Carry handle (`carry_handle`) | [`carry_handle.json`](cookbook/carry_handle.json) | 13000.0000 | 60 × 10 × 45 | yes | — |
| 36 | Corner guard (`corner_guard`) | [`corner_guard.json`](cookbook/corner_guard.json) | 14400.0000 | 52 × 36 × 36 | yes | — |
| 37 | Tapered post (`tapered_post`) | [`tapered_post.json`](cookbook/tapered_post.json) | 16838.9366 | 28 × 28 × 40 | yes | 16838.9366 |
| 38 | Hollow elbow pipe (`elbow_pipe`) | [`elbow_pipe.json`](cookbook/elbow_pipe.json) | 10885.6185 | 37 × 24 × 42 | yes | 10885.6185 |
| 39 | Bent round handle (`bent_handle`) | [`bent_handle.json`](cookbook/bent_handle.json) | 4599.4444 | 35 × 10 × 40 | yes | 4599.4444 |
| 40 | Partially threaded bolt (`bolt`) | [`bolt.json`](cookbook/bolt.json) | 1397.6508 | 8 × 8 × 30 | yes | — |
| 41 | Fully threaded rod (`threaded_rod`) | [`threaded_rod.json`](cookbook/threaded_rod.json) | 1373.5815 | 10 × 10 × 20 | yes | — |
| 42 | Threaded nut (`nut`) | [`nut.json`](cookbook/nut.json) | 488.6576 | 12 × 12 × 6 | yes | — |

## Mounts, brackets and plates

### 1. L bracket (`l_bracket`)

**Purpose.** Right-angle mounting bracket with a 60 × 40 mm base, a 40 mm tall × 8 mm thick back wall, two Ø4.4 base clearance holes and one Ø5 wall clearance hole. Print flat on the base; the vertical wall and horizontal base need no supports.

**Files.** `docs/cookbook/l_bracket.json` and `docs/cookbook/l_bracket.rules.json`

**Recipe** (`docs/cookbook/l_bracket.json`):

```json
{
  "ops": [
    {
      "id": "base",
      "op": "box",
      "size": [
        60,
        40,
        6
      ]
    },
    {
      "id": "wall",
      "op": "box",
      "size": [
        8,
        40,
        34
      ],
      "at": [
        0,
        0,
        6
      ]
    },
    {
      "id": "body",
      "op": "fuse",
      "base": "base",
      "tools": [
        "wall"
      ]
    },
    {
      "id": "base_hole_a",
      "op": "cylinder",
      "radius": 2.2,
      "height": 8,
      "at": [
        20,
        20,
        -1
      ]
    },
    {
      "id": "base_hole_b",
      "op": "cylinder",
      "radius": 2.2,
      "height": 8,
      "at": [
        45,
        20,
        -1
      ]
    },
    {
      "id": "wall_hole",
      "op": "cylinder",
      "radius": 2.5,
      "height": 12,
      "at": [
        -2,
        20,
        24
      ],
      "dir": [
        1,
        0,
        0
      ]
    },
    {
      "id": "bracket",
      "op": "cut",
      "base": "body",
      "tools": [
        "base_hole_a",
        "base_hole_b",
        "wall_hole"
      ]
    }
  ],
  "result": "bracket"
}
```

**Measured by `kern measure docs/cookbook/l_bracket.json --json`:**

```json
{"ok":true,"result":"bracket","volume":24940.45666600002,"area":9455.448656309763,"center":[18.803248771931116,20.0,11.592518195782525],"inertia":[6902054.111526411,12001149.439002708,11839496.224800315,5.389437740018368e-10,3172355.8663014923,3.4413203940104717e-10],"bbox":{"min":[0.0,0.0,0.0],"max":[60.0,40.0,40.0],"size":[60.0,40.0,40.0]}}
```

Volume **24940.4567 mm³**, surface area **9455.4487 mm²**, bounding box **60 × 40 × 40 mm** (min [0.0, 0.0, 0.0], max [60.0, 40.0, 40.0]), centroid [18.803248771931116, 20.0, 11.592518195782525].

**Rule file** (`docs/cookbook/l_bracket.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 24815.75,
      "max": 25065.16
    },
    {
      "type": "size",
      "axis": "x",
      "min": 59.95,
      "max": 60.05
    },
    {
      "type": "size",
      "axis": "y",
      "min": 39.95,
      "max": 40.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 39.95,
      "max": 40.05
    }
  ]
}
```

**Independent volume check (hand formula + FreeCAD 1.1).**

- **Hand formula:** 60·40·6 + 8·40·34 − 2·π·2.2²·6 − π·2.5²·8 = **24940.4567 mm³** (hand − kern = 0.000000 mm³, 0.00000%).
- **FreeCAD 1.1 independent rebuild:** **24940.4567 mm³** (FreeCAD − kern = 0.000000 mm³, 0.00000%; valid solid, 1 solid).

### 2. Gusseted bracket (`gusseted_bracket`)

**Purpose.** The 60 × 40 mm L bracket with a 6 mm wall and two triangular gusset ribs (5 mm thick, 22 × 22 mm legs) tying the wall to the base, plus two Ø4.4 base holes and one Ø5 wall hole. Print base-down; the 45° ribs are self-supporting.

**Files.** `docs/cookbook/gusseted_bracket.json` and `docs/cookbook/gusseted_bracket.rules.json`

**Recipe** (`docs/cookbook/gusseted_bracket.json`):

```json
{
  "ops": [
    {
      "id": "base",
      "op": "box",
      "size": [
        60,
        40,
        6
      ]
    },
    {
      "id": "wall",
      "op": "box",
      "size": [
        6,
        40,
        34
      ],
      "at": [
        0,
        0,
        6
      ]
    },
    {
      "id": "rib_a",
      "op": "prism",
      "vector": [
        0,
        5,
        0
      ],
      "polygon": [
        [
          6,
          4,
          6
        ],
        [
          28,
          4,
          6
        ],
        [
          6,
          4,
          28
        ]
      ]
    },
    {
      "id": "rib_b",
      "op": "prism",
      "vector": [
        0,
        5,
        0
      ],
      "polygon": [
        [
          6,
          31,
          6
        ],
        [
          28,
          31,
          6
        ],
        [
          6,
          31,
          28
        ]
      ]
    },
    {
      "id": "body",
      "op": "fuse",
      "base": "base",
      "tools": [
        "wall",
        "rib_a",
        "rib_b"
      ]
    },
    {
      "id": "base_hole_a",
      "op": "cylinder",
      "radius": 2.2,
      "height": 12,
      "at": [
        22,
        20,
        -1
      ]
    },
    {
      "id": "base_hole_b",
      "op": "cylinder",
      "radius": 2.2,
      "height": 12,
      "at": [
        45,
        20,
        -1
      ]
    },
    {
      "id": "wall_hole",
      "op": "cylinder",
      "radius": 2.5,
      "height": 12,
      "at": [
        -2,
        20,
        26
      ],
      "dir": [
        1,
        0,
        0
      ]
    },
    {
      "id": "bracket",
      "op": "cut",
      "base": "body",
      "tools": [
        "base_hole_a",
        "base_hole_b",
        "wall_hole"
      ]
    }
  ],
  "result": "bracket"
}
```

**Measured by `kern measure docs/cookbook/gusseted_bracket.json --json`:**

```json
{"ok":true,"result":"bracket","volume":24679.726574169905,"area":10127.15971349595,"center":[19.54157401418144,20.0,10.516170912407484],"inertia":[6413154.849206431,11177627.100531707,11671835.867112324,4.177644930203525e-10,2842546.39957835,1.1432487083711459e-10],"bbox":{"min":[0.0,0.0,0.0],"max":[60.0,40.0,40.0],"size":[60.0,40.0,40.0]}}
```

Volume **24679.7266 mm³**, surface area **10127.1597 mm²**, bounding box **60 × 40 × 40 mm** (min [0.0, 0.0, 0.0], max [60.0, 40.0, 40.0]), centroid [19.541574014181425, 19.999999999999996, 10.51617091240747].

**Rule file** (`docs/cookbook/gusseted_bracket.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 24556.33,
      "max": 24803.13
    },
    {
      "type": "size",
      "axis": "x",
      "min": 59.95,
      "max": 60.05
    },
    {
      "type": "size",
      "axis": "y",
      "min": 39.95,
      "max": 40.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 39.95,
      "max": 40.05
    }
  ]
}
```

**Independent volume check (hand formula + FreeCAD 1.1).**

- **Hand formula:** 60·40·6 + 6·40·34 + 2·(½·22·22·5) − 2·π·2.2²·6 − π·2.5²·6 = **24679.7266 mm³** (hand − kern = 0.000000 mm³, 0.00000%).
- **FreeCAD 1.1 independent rebuild:** **24679.7266 mm³** (FreeCAD − kern = 0.000000 mm³, 0.00000%; valid solid, 1 solid).

### 3. Mounting plate with holes and slots (`mounting_plate_slots`)

**Purpose.** 100 × 70 × 5 mm fixture or machine-mount plate with four Ø4.4 through holes (cut with the `hole` operation) and two 36 mm centre-to-centre × 8 mm wide rounded slots for adjustable alignment.

**Files.** `docs/cookbook/mounting_plate_slots.json` and `docs/cookbook/mounting_plate_slots.rules.json`

**Recipe** (`docs/cookbook/mounting_plate_slots.json`):

```json
{
  "ops": [
    {
      "id": "plate",
      "op": "box",
      "size": [
        100,
        70,
        5
      ]
    },
    {
      "id": "holes",
      "op": "hole",
      "base": "plate",
      "diameter": 4.4,
      "face": [
        50,
        37,
        5
      ],
      "positions": [
        [
          12,
          12,
          5
        ],
        [
          88,
          12,
          5
        ],
        [
          88,
          58,
          5
        ],
        [
          12,
          58,
          5
        ]
      ]
    },
    {
      "id": "slot_a",
      "op": "slot",
      "base": "holes",
      "to": [
        68,
        25,
        5
      ],
      "width": 8,
      "from": [
        32,
        25,
        5
      ]
    },
    {
      "id": "slot_b",
      "op": "slot",
      "base": "slot_a",
      "to": [
        68,
        48,
        5
      ],
      "width": 8,
      "from": [
        32,
        48,
        5
      ]
    }
  ],
  "result": "slot_b"
}
```

**Measured by `kern measure docs/cookbook/mounting_plate_slots.json --json`:**

```json
{"ok":true,"result":"slot_b","volume":31313.239006558164,"area":15473.083168426338,"center":[50.0,34.837960479406206,2.5],"inertia":[13722502.570615727,28285774.5224943,41877805.26391603,-5.181594781203127e-11,1.3312284107644138e-11,1.141614027762809e-11],"bbox":{"min":[0.0,0.0,0.0],"max":[100.0,70.0,5.0],"size":[100.0,70.0,5.0]}}
```

Volume **31313.2390 mm³**, surface area **15473.0832 mm²**, bounding box **100 × 70 × 5 mm** (min [0.0, 0.0, 0.0], max [100.0, 70.0, 5.0]), centroid [49.99999999999999, 34.8379604794062, 2.499999999999999].

**Rule file** (`docs/cookbook/mounting_plate_slots.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 31156.67,
      "max": 31469.81
    },
    {
      "type": "size",
      "axis": "x",
      "min": 99.95,
      "max": 100.05
    },
    {
      "type": "size",
      "axis": "y",
      "min": 69.95,
      "max": 70.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 4.95,
      "max": 5.05
    }
  ]
}
```

**Independent volume check (hand formula + FreeCAD 1.1).**

- **Hand formula:** 100·70·5 − 4·π·2.2²·5 − 2·(8·36 + π·4²)·5 = **31313.2390 mm³** (hand − kern = 0.000000 mm³, 0.00000%).
- **FreeCAD 1.1 independent rebuild:** **31313.2390 mm³** (FreeCAD − kern = 0.000000 mm³, 0.00000%; valid solid, 1 solid).

### 4. Motor mount plate (`motor_mount_plate`)

**Purpose.** 70 × 50 × 6 mm motor plate with a Ø30 raised boss 8 mm high, a Ø10 shaft clearance bore and four Ø4.4 mounting holes on a 31 × 31 mm square. Print boss-up; the boss and plate are self-supporting.

**Files.** `docs/cookbook/motor_mount_plate.json` and `docs/cookbook/motor_mount_plate.rules.json`

**Recipe** (`docs/cookbook/motor_mount_plate.json`):

```json
{
  "ops": [
    {
      "id": "plate",
      "op": "box",
      "size": [
        70,
        50,
        6
      ]
    },
    {
      "id": "boss",
      "op": "cylinder",
      "radius": 15,
      "height": 8,
      "at": [
        35,
        25,
        6
      ]
    },
    {
      "id": "body",
      "op": "fuse",
      "base": "plate",
      "tools": [
        "boss"
      ]
    },
    {
      "id": "bore",
      "op": "cylinder",
      "radius": 5,
      "height": 16,
      "at": [
        35,
        25,
        -1
      ]
    },
    {
      "id": "hole_a",
      "op": "cylinder",
      "radius": 2.2,
      "height": 8,
      "at": [
        19.5,
        9.5,
        -1
      ]
    },
    {
      "id": "hole_b",
      "op": "cylinder",
      "radius": 2.2,
      "height": 8,
      "at": [
        50.5,
        9.5,
        -1
      ]
    },
    {
      "id": "hole_c",
      "op": "cylinder",
      "radius": 2.2,
      "height": 8,
      "at": [
        50.5,
        40.5,
        -1
      ]
    },
    {
      "id": "hole_d",
      "op": "cylinder",
      "radius": 2.2,
      "height": 8,
      "at": [
        19.5,
        40.5,
        -1
      ]
    },
    {
      "id": "mount",
      "op": "cut",
      "base": "body",
      "tools": [
        "bore",
        "hole_a",
        "hole_b",
        "hole_c",
        "hole_d"
      ]
    }
  ],
  "result": "mount"
}
```

**Measured by `kern measure docs/cookbook/motor_mount_plate.json --json`:**

```json
{"ok":true,"result":"mount","volume":25190.38194506421,"area":9686.835292356718,"center":[35.0,25.0,4.396796515310477],"inertia":[4882551.818538716,9082551.818538714,13396197.303209089,-1.418811734765768e-10,-1.0667061753237899e-10,3.625720323932476e-11],"bbox":{"min":[0.0,0.0,0.0],"max":[70.0,50.0,14.0],"size":[70.0,50.0,14.0]}}
```

Volume **25190.3819 mm³**, surface area **9686.8353 mm²**, bounding box **70 × 50 × 14 mm** (min [0.0, 0.0, 0.0], max [70.0, 50.0, 14.0]), centroid [35.00000000000001, 25.000000000000004, 4.396796515310478].

**Rule file** (`docs/cookbook/motor_mount_plate.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 25064.43,
      "max": 25316.33
    },
    {
      "type": "size",
      "axis": "x",
      "min": 69.95,
      "max": 70.05
    },
    {
      "type": "size",
      "axis": "y",
      "min": 49.95,
      "max": 50.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 13.95,
      "max": 14.05
    }
  ]
}
```

**Independent volume check (hand formula + FreeCAD 1.1).**

- **Hand formula:** 70·50·6 + π·15²·8 − π·5²·14 − 4·π·2.2²·6 = **25190.3819 mm³** (hand − kern = 0.000000 mm³, 0.00000%).
- **FreeCAD 1.1 independent rebuild:** **25190.3819 mm³** (FreeCAD − kern = 0.000000 mm³, 0.00000%; valid solid, 1 solid).

### 5. Bearing pillow block (`bearing_pillow_block`)

**Purpose.** 50 × 32 × 24 mm pillow block with a Ø18 horizontal bearing bore along Y at mid-height and two Ø5 base mounting holes on 34 mm centres. Print on its base; the horizontal bore may need light support or bridging cleanup.

**Files.** `docs/cookbook/bearing_pillow_block.json` and `docs/cookbook/bearing_pillow_block.rules.json`

**Recipe** (`docs/cookbook/bearing_pillow_block.json`):

```json
{
  "ops": [
    {
      "id": "block",
      "op": "box",
      "size": [
        50,
        32,
        24
      ]
    },
    {
      "id": "bore",
      "op": "cylinder",
      "radius": 9,
      "height": 40,
      "at": [
        25,
        -4,
        12
      ],
      "dir": [
        0,
        1,
        0
      ]
    },
    {
      "id": "hole_a",
      "op": "cylinder",
      "radius": 2.5,
      "height": 28,
      "at": [
        8,
        16,
        -2
      ]
    },
    {
      "id": "hole_b",
      "op": "cylinder",
      "radius": 2.5,
      "height": 28,
      "at": [
        42,
        16,
        -2
      ]
    },
    {
      "id": "pillow",
      "op": "cut",
      "base": "block",
      "tools": [
        "bore",
        "hole_a",
        "hole_b"
      ]
    }
  ],
  "result": "pillow"
}
```

**Measured by `kern measure docs/cookbook/bearing_pillow_block.json --json`:**

```json
{"ok":true,"result":"pillow","volume":29314.51404581832,"area":9112.061779107979,"center":[25.0,16.0,12.0],"inertia":[4213522.499538713,9194320.530762464,10141712.729127802,-1.0653955622546138e-10,5.5274415933664416e-11,3.632510818357593e-11],"bbox":{"min":[0.0,0.0,0.0],"max":[50.0,32.0,24.0],"size":[50.0,32.0,24.0]}}
```

Volume **29314.5140 mm³**, surface area **9112.0618 mm²**, bounding box **50 × 32 × 24 mm** (min [0.0, 0.0, 0.0], max [50.0, 32.0, 24.0]), centroid [25.0, 16.0, 12.000000000000002].

**Rule file** (`docs/cookbook/bearing_pillow_block.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 29167.94,
      "max": 29461.09
    },
    {
      "type": "size",
      "axis": "x",
      "min": 49.95,
      "max": 50.05
    },
    {
      "type": "size",
      "axis": "y",
      "min": 31.95,
      "max": 32.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 23.95,
      "max": 24.05
    }
  ]
}
```

**Independent volume check (hand formula + FreeCAD 1.1).**

- **Hand formula:** 50·32·24 − π·9²·32 − 2·π·2.5²·24 = **29314.5140 mm³** (hand − kern = 0.000000 mm³, 0.00000%).
- **FreeCAD 1.1 independent rebuild:** **29314.5140 mm³** (FreeCAD − kern = 0.000000 mm³, 0.00000%; valid solid, 1 solid).

### 6. Pipe flange (`pipe_flange`)

**Purpose.** Revolved pipe flange: Ø56 flange 8 mm thick, Ø36 hub rising to 22 mm overall height, Ø20 bore and four Ø5 bolt holes on a Ø44 bolt circle. Print flange-down; the hub rises with no overhang.

**Files.** `docs/cookbook/pipe_flange.json` and `docs/cookbook/pipe_flange.rules.json`

**Recipe** (`docs/cookbook/pipe_flange.json`):

```json
{
  "ops": [
    {
      "id": "body",
      "op": "revolve",
      "angle_deg": 360,
      "at": [
        0,
        0,
        0
      ],
      "dir": [
        0,
        0,
        1
      ],
      "polygon": [
        [
          10,
          0,
          0
        ],
        [
          28,
          0,
          0
        ],
        [
          28,
          0,
          8
        ],
        [
          18,
          0,
          8
        ],
        [
          18,
          0,
          22
        ],
        [
          10,
          0,
          22
        ]
      ]
    },
    {
      "id": "bolt_a",
      "op": "cylinder",
      "radius": 2.5,
      "height": 10,
      "at": [
        22,
        0,
        -1
      ]
    },
    {
      "id": "bolt_b",
      "op": "cylinder",
      "radius": 2.5,
      "height": 10,
      "at": [
        0,
        22,
        -1
      ]
    },
    {
      "id": "bolt_c",
      "op": "cylinder",
      "radius": 2.5,
      "height": 10,
      "at": [
        -22,
        0,
        -1
      ]
    },
    {
      "id": "bolt_d",
      "op": "cylinder",
      "radius": 2.5,
      "height": 10,
      "at": [
        0,
        -22,
        -1
      ]
    },
    {
      "id": "flange",
      "op": "cut",
      "base": "body",
      "tools": [
        "bolt_a",
        "bolt_b",
        "bolt_c",
        "bolt_d"
      ]
    }
  ],
  "result": "flange"
}
```

**Measured by `kern measure docs/cookbook/pipe_flange.json --json`:**

```json
{"ok":true,"result":"flange","volume":26414.51103138299,"area":9016.370915802709,"center":[-1.6322549369223222e-15,7.230642548915471e-16,8.102759276879164],"inertia":[5687166.692668146,5687166.692668146,9380893.052991385,-4.3192037179834353e-10,-5.463759491230835e-11,-3.16886645901264e-11],"bbox":{"min":[-28.0,-28.0,0.0],"max":[28.0,28.0,22.0],"size":[56.0,56.0,22.0]}}
```

Volume **26414.5110 mm³**, surface area **9016.3709 mm²**, bounding box **56 × 56 × 22 mm** (min [-28.0, -28.0, 0.0], max [28.0, 28.0, 22.0]), centroid [-1.3912335186251402e-15, 6.369851769282678e-16, 8.10275927687916].

**Rule file** (`docs/cookbook/pipe_flange.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 26282.44,
      "max": 26546.58
    },
    {
      "type": "size",
      "axis": "x",
      "min": 55.95,
      "max": 56.05
    },
    {
      "type": "size",
      "axis": "y",
      "min": 55.95,
      "max": 56.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 21.95,
      "max": 22.05
    }
  ]
}
```

**Independent volume check (hand formula + FreeCAD 1.1).**

- **Hand formula:** π·[(28² − 10²)·8 + (18² − 10²)·14 − 4·2.5²·8] = **26414.5110 mm³** (hand − kern = 0.000000 mm³, 0.00000%).
- **FreeCAD 1.1 independent rebuild:** **26414.5110 mm³** (FreeCAD − kern = 0.000000 mm³, 0.00000%; valid solid, 1 solid).

### 7. Adapter ring (`adapter_ring`)

**Purpose.** Stepped adapter ring revolved from a Ø60 flange 4 mm thick to a Ø44 neck 10 mm tall, with a Ø30 through bore and six Ø4.5 bolt holes on a Ø50 bolt circle cut with a `polar` pattern. Print flange-down.

**Files.** `docs/cookbook/adapter_ring.json` and `docs/cookbook/adapter_ring.rules.json`

**Recipe** (`docs/cookbook/adapter_ring.json`):

```json
{
  "ops": [
    {
      "id": "ring",
      "op": "revolve",
      "angle_deg": 360,
      "at": [
        0,
        0,
        0
      ],
      "dir": [
        0,
        0,
        1
      ],
      "polygon": [
        [
          15,
          0,
          0
        ],
        [
          30,
          0,
          0
        ],
        [
          30,
          0,
          4
        ],
        [
          22,
          0,
          4
        ],
        [
          22,
          0,
          10
        ],
        [
          15,
          0,
          10
        ]
      ]
    },
    {
      "id": "bolt_tool",
      "op": "cylinder",
      "radius": 2.25,
      "height": 6,
      "at": [
        25,
        0,
        -1
      ]
    },
    {
      "id": "adapter",
      "op": "polar",
      "base": "ring",
      "tool": "bolt_tool",
      "count": 6,
      "angle_deg": 360,
      "at": [
        0,
        0,
        0
      ],
      "dir": [
        0,
        0,
        1
      ],
      "mode": "cut"
    }
  ],
  "result": "adapter"
}
```

**Measured by `kern measure docs/cookbook/adapter_ring.json --json`:**

```json
{"ok":true,"result":"adapter","volume":12982.631640959822,"area":6915.4308287145295,"center":[-1.865207078532958e-15,4.2032835572573706e-16,3.8802177858439197],"inertia":[3232823.512658133,3232823.512658134,6262444.365218432,-8.913048077374698e-11,-9.491303488261445e-12,-1.8843541770308073e-11],"bbox":{"min":[-30.0,-30.0,0.0],"max":[30.0,30.0,10.0],"size":[60.0,60.0,10.0]}}
```

Volume **12982.6316 mm³**, surface area **6915.4308 mm²**, bounding box **60 × 60 × 10 mm** (min [-30.0, -30.0, 0.0], max [30.0, 30.0, 10.0]), centroid [-1.7951523525786683e-15, -2.101641778628685e-16, 3.8802177858439206].

**Rule file** (`docs/cookbook/adapter_ring.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 12917.72,
      "max": 13047.54
    },
    {
      "type": "size",
      "axis": "x",
      "min": 59.95,
      "max": 60.05
    },
    {
      "type": "size",
      "axis": "y",
      "min": 59.95,
      "max": 60.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 9.95,
      "max": 10.05
    }
  ]
}
```

**Independent volume check (hand formula + FreeCAD 1.1).**

- **Hand formula:** π·[(30² − 15²)·4 + (22² − 15²)·6 − 6·2.25²·4] = **12982.6316 mm³** (hand − kern = 0.000000 mm³, 0.00000%).
- **FreeCAD 1.1 independent rebuild:** **12982.6316 mm³** (FreeCAD − kern = 0.000000 mm³, 0.00000%; valid solid, 1 solid).

### 8. Shaft coupler (`shaft_coupler`)

**Purpose.** Ø20 × 22 mm cross-drilled shaft coupler barrel with a Ø9 through bore and two Ø4 pin holes at mid-height, 90° apart. Print upright. The two pin-hole cylinders intersect only inside the central bore (their crossing radius 2√2 mm is less than the 4.5 mm bore radius), so each hole removes material independently outside the bore.

**Files.** `docs/cookbook/shaft_coupler.json` and `docs/cookbook/shaft_coupler.rules.json`

**Recipe** (`docs/cookbook/shaft_coupler.json`):

```json
{
  "ops": [
    {
      "id": "barrel",
      "op": "cylinder",
      "radius": 10,
      "height": 22
    },
    {
      "id": "bore",
      "op": "cylinder",
      "radius": 4.5,
      "height": 28,
      "at": [
        0,
        0,
        -3
      ]
    },
    {
      "id": "pin_x",
      "op": "cylinder",
      "radius": 2,
      "height": 24,
      "at": [
        -12,
        0,
        11
      ],
      "dir": [
        1,
        0,
        0
      ]
    },
    {
      "id": "pin_y",
      "op": "cylinder",
      "radius": 2,
      "height": 24,
      "at": [
        0,
        -12,
        11
      ],
      "dir": [
        0,
        1,
        0
      ]
    },
    {
      "id": "coupler",
      "op": "cut",
      "base": "barrel",
      "tools": [
        "bore",
        "pin_x",
        "pin_y"
      ]
    }
  ],
  "result": "coupler"
}
```

**Measured by `kern measure docs/cookbook/shaft_coupler.json --json`:**

```json
{"ok":true,"result":"coupler","volume":5232.257866934769,"area":2686.307496949105,"center":[-1.879242407251597e-11,-9.50602832813842e-16,10.999999999999547],"inertia":[380052.1966650046,380052.1966646876,316032.9808354409,-1.3815521640460823e-11,-3.336895309976364e-8,-2.206399739283701e-12],"bbox":{"min":[-10.000000000022899,-10.000000000022899,0.0],"max":[10.0000000000229,10.000000000022899,22.0],"size":[20.0000000000458,20.000000000045798,22.0]}}
```

Volume **5232.2579 mm³**, surface area **2686.3075 mm²**, bounding box **20 × 20 × 22 mm** (min [-10.0, -10.0, 0.0], max [10.000000000000002, 10.0, 22.0]), centroid [-1.8937778537395674e-11, -6.572739586869116e-16, 10.999999999937017].

**Rule file** (`docs/cookbook/shaft_coupler.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 5206.1,
      "max": 5258.42
    },
    {
      "type": "size",
      "axis": "x",
      "min": 19.95,
      "max": 20.05
    },
    {
      "type": "size",
      "axis": "y",
      "min": 19.95,
      "max": 20.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 21.95,
      "max": 22.05
    }
  ]
}
```

**Independent volume check (hand formula + FreeCAD 1.1).**

- **Hand formula:** π·10²·22 − π·4.5²·22 − 2·(∫₋₂² 4√(4−y²)√(100−y²)dy − ∫₋₂² 4√(4−y²)√(20.25−y²)dy), with both one-dimensional integrals evaluated by Simpson quadrature (pin-in-barrel 250.064411, pin-in-bore overlap 110.231190) = **5232.2579 mm³** (hand − kern = +0.000001 mm³, 0.00000%).
- **FreeCAD 1.1 independent rebuild:** **5232.3415 mm³** (FreeCAD − kern = +0.083637 mm³, +0.00160%; valid solid, 1 solid).

### 9. 2020 T-slot beam (`tslot_beam_2020`)

**Purpose.** 100 mm length of 2020 T-slot extrusion profile (20 × 20 mm cross-section): four 8 mm channels with 4 mm necks and a Ø4 centre bore. A printable stand-in for aluminium extrusion in light-duty frames; print lying on one 100 × 20 face.

**Files.** `docs/cookbook/tslot_beam_2020.json` and `docs/cookbook/tslot_beam_2020.rules.json`

**Recipe** (`docs/cookbook/tslot_beam_2020.json`):

```json
{
  "ops": [
    {
      "id": "bar",
      "op": "box",
      "size": [
        100,
        20,
        20
      ]
    },
    {
      "id": "top_neck",
      "op": "box",
      "size": [
        100,
        4,
        3
      ],
      "at": [
        0,
        8,
        18
      ]
    },
    {
      "id": "top_channel",
      "op": "box",
      "size": [
        100,
        8,
        3
      ],
      "at": [
        0,
        6,
        15
      ]
    },
    {
      "id": "bottom_neck",
      "op": "box",
      "size": [
        100,
        4,
        3
      ],
      "at": [
        0,
        8,
        -1
      ]
    },
    {
      "id": "bottom_channel",
      "op": "box",
      "size": [
        100,
        8,
        3
      ],
      "at": [
        0,
        6,
        2
      ]
    },
    {
      "id": "left_neck",
      "op": "box",
      "size": [
        100,
        3,
        4
      ],
      "at": [
        0,
        -1,
        8
      ]
    },
    {
      "id": "left_channel",
      "op": "box",
      "size": [
        100,
        3,
        8
      ],
      "at": [
        0,
        2,
        6
      ]
    },
    {
      "id": "right_neck",
      "op": "box",
      "size": [
        100,
        3,
        4
      ],
      "at": [
        0,
        18,
        8
      ]
    },
    {
      "id": "right_channel",
      "op": "box",
      "size": [
        100,
        3,
        8
      ],
      "at": [
        0,
        15,
        6
      ]
    },
    {
      "id": "center_bore",
      "op": "cylinder",
      "radius": 2,
      "height": 110,
      "at": [
        -5,
        10,
        10
      ],
      "dir": [
        1,
        0,
        0
      ]
    },
    {
      "id": "beam",
      "op": "cut",
      "base": "bar",
      "tools": [
        "top_neck",
        "top_channel",
        "bottom_neck",
        "bottom_channel",
        "left_neck",
        "left_channel",
        "right_neck",
        "right_channel",
        "center_bore"
      ]
    }
  ],
  "result": "beam"
}
```

**Measured by `kern measure docs/cookbook/tslot_beam_2020.json --json`:**

```json
{"ok":true,"result":"beam","volume":25943.362938564085,"area":16975.5043202072,"center":[50.0,10.0,10.0],"inertia":[1935620.0592104644,22587279.145075288,22587279.145075288,-7.070616779199336e-11,6.52005264025646e-11,1.8189894035458532e-12],"bbox":{"min":[0.0,0.0,0.0],"max":[100.0,20.0,20.0],"size":[100.0,20.0,20.0]}}
```

Volume **25943.3629 mm³**, surface area **16975.5043 mm²**, bounding box **100 × 20 × 20 mm** (min [0.0, 0.0, 0.0], max [100.0, 20.0, 20.0]), centroid [50.00000000000004, 10.00000000000001, 10.000000000000012].

**Rule file** (`docs/cookbook/tslot_beam_2020.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 25813.65,
      "max": 26073.08
    },
    {
      "type": "size",
      "axis": "x",
      "min": 99.95,
      "max": 100.05
    },
    {
      "type": "size",
      "axis": "y",
      "min": 19.95,
      "max": 20.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 19.95,
      "max": 20.05
    }
  ]
}
```

**Independent volume check (hand formula + FreeCAD 1.1).**

- **Hand formula:** (400 − 4·(4·2 + 8·3) − 4π)·100 = **25943.3629 mm³** (hand − kern = 0.000000 mm³, 0.00000%).
- **FreeCAD 1.1 independent rebuild:** **25943.3629 mm³** (FreeCAD − kern = 0.000000 mm³, 0.00000%; valid solid, 1 solid).

## Spacers, knobs and rotational parts

### 10. Spacer (`spacer`)

**Purpose.** Plain Ø16 × 12 mm spacer sleeve with a Ø8 bore for an M8 bolt or 8 mm shaft. Print standing on an end.

**Files.** `docs/cookbook/spacer.json` and `docs/cookbook/spacer.rules.json`

**Recipe** (`docs/cookbook/spacer.json`):

```json
{
  "ops": [
    {
      "id": "tube",
      "op": "cylinder",
      "radius": 8,
      "height": 12
    },
    {
      "id": "bore",
      "op": "cylinder",
      "radius": 4,
      "height": 18,
      "at": [
        0,
        0,
        -3
      ]
    },
    {
      "id": "spacer",
      "op": "cut",
      "base": "tube",
      "tools": [
        "bore"
      ]
    }
  ],
  "result": "spacer"
}
```

**Measured by `kern measure docs/cookbook/spacer.json --json`:**

```json
{"ok":true,"result":"spacer","volume":1809.5573684677213,"area":1206.3715789784806,"center":[-5.915982767448525e-16,-1.8144103146980622e-32,6.0],"inertia":[57905.835790967074,57905.835790967074,72382.29473870885,-3.264644914136079e-12,5.94715660792462e-14,7.032443483778092e-13],"bbox":{"min":[-8.0,-8.0,0.0],"max":[8.0,8.0,12.0],"size":[16.0,16.0,12.0]}}
```

Volume **1809.5574 mm³**, surface area **1206.3716 mm²**, bounding box **16 × 16 × 12 mm** (min [-8.0, -8.0, 0.0], max [8.0, 8.0, 12.0]), centroid [-5.915982767448525e-16, -8.127393961422073e-17, 5.999999999999998].

**Rule file** (`docs/cookbook/spacer.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 1800.51,
      "max": 1818.61
    },
    {
      "type": "size",
      "axis": "x",
      "min": 15.95,
      "max": 16.05
    },
    {
      "type": "size",
      "axis": "y",
      "min": 15.95,
      "max": 16.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 11.95,
      "max": 12.05
    }
  ]
}
```

**Independent volume check (hand formula + FreeCAD 1.1).**

- **Hand formula:** π·(8² − 4²)·12 = **1809.5574 mm³** (hand − kern = 0.000000 mm³, 0.00000%).
- **FreeCAD 1.1 independent rebuild:** **1809.5574 mm³** (FreeCAD − kern = 0.000000 mm³, 0.00000%; valid solid, 1 solid).

### 11. Washer (`washer`)

**Purpose.** Ø20 × 2 mm flat washer with a Ø10.5 clearance bore for an M10 bolt. Print flat; the 2 mm thickness is four or five layers at a typical layer height.

**Files.** `docs/cookbook/washer.json` and `docs/cookbook/washer.rules.json`

**Recipe** (`docs/cookbook/washer.json`):

```json
{
  "ops": [
    {
      "id": "disc",
      "op": "cylinder",
      "radius": 10,
      "height": 2
    },
    {
      "id": "bore",
      "op": "cylinder",
      "radius": 5.25,
      "height": 6,
      "at": [
        0,
        0,
        -2
      ]
    },
    {
      "id": "washer",
      "op": "cut",
      "base": "disc",
      "tools": [
        "bore"
      ]
    }
  ],
  "result": "washer"
}
```

**Measured by `kern measure docs/cookbook/washer.json --json`:**

```json
{"ok":true,"result":"washer","volume":455.1382356888215,"area":646.7753875577989,"center":[-1.1264158761359171e-15,-3.371859401795125e-16,1.0],"inertia":[14666.355542743424,14666.355542743424,29029.28559502763,-6.250260348431463e-13,1.1218596595749727e-15,8.0836086083471e-14],"bbox":{"min":[-10.0,-10.0,0.0],"max":[10.0,10.0,2.0],"size":[20.0,20.0,2.0]}}
```

Volume **455.1382 mm³**, surface area **646.7754 mm²**, bounding box **20 × 20 × 2 mm** (min [-10.0, -10.0, 0.0], max [10.0, 10.0, 2.0]), centroid [-1.1264158761359171e-15, -1.7593233618258215e-16, 0.9999999999999997].

**Rule file** (`docs/cookbook/washer.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 452.86,
      "max": 457.41
    },
    {
      "type": "size",
      "axis": "x",
      "min": 19.95,
      "max": 20.05
    },
    {
      "type": "size",
      "axis": "y",
      "min": 19.95,
      "max": 20.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 1.95,
      "max": 2.05
    }
  ]
}
```

**Independent volume check (hand formula + FreeCAD 1.1).**

- **Hand formula:** π·(10² − 5.25²)·2 = **455.1382 mm³** (hand − kern = 0.000000 mm³, 0.00000%).
- **FreeCAD 1.1 independent rebuild:** **455.1382 mm³** (FreeCAD − kern = 0.000000 mm³, 0.00000%; valid solid, 1 solid).

### 12. Hex standoff (`hex_standoff`)

**Purpose.** 12 mm long hex standoff, 8 mm across flats, with a Ø3.2 through bore for an M3 screw. Print standing on one hex end.

**Files.** `docs/cookbook/hex_standoff.json` and `docs/cookbook/hex_standoff.rules.json`

**Recipe** (`docs/cookbook/hex_standoff.json`):

```json
{
  "ops": [
    {
      "id": "hex",
      "op": "prism",
      "vector": [
        0,
        0,
        12
      ],
      "polygon": [
        [
          4.618802,
          0.0,
          0
        ],
        [
          2.309401,
          4.0,
          0
        ],
        [
          -2.309401,
          4.0,
          0
        ],
        [
          -4.618802,
          0.0,
          0
        ],
        [
          -2.309401,
          -4.0,
          0
        ],
        [
          2.309401,
          -4.0,
          0
        ]
      ]
    },
    {
      "id": "bore",
      "op": "cylinder",
      "radius": 1.6,
      "height": 16,
      "at": [
        0,
        0,
        -2
      ]
    },
    {
      "id": "standoff",
      "op": "cut",
      "base": "hex",
      "tools": [
        "bore"
      ]
    }
  ],
  "result": "standoff"
}
```

**Measured by `kern measure docs/cookbook/hex_standoff.json --json`:**

```json
{"ok":true,"result":"standoff","volume":568.5977616817214,"area":547.9572010380806,"center":[1.63346673095049e-17,-4.630512131058433e-17,6.0],"inertia":[9717.440195336962,9717.439998835203,5788.533913810847,1.747156987800344e-13,3.2152464885676e-14,-6.018449251964173e-14],"bbox":{"min":[-4.6188020000000005,-4.0,0.0],"max":[4.6188020000000005,4.0,12.0],"size":[9.237604000000001,8.0,12.0]}}
```

Volume **568.5978 mm³**, surface area **547.9572 mm²**, bounding box **9.2376 × 8 × 12 mm** (min [-4.6188020000000005, -4.0, 0.0], max [4.6188020000000005, 4.0, 12.0]), centroid [1.63346673095049e-17, -4.630512131058433e-17, 6.000000000000003].

**Rule file** (`docs/cookbook/hex_standoff.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 565.75,
      "max": 571.44
    },
    {
      "type": "size",
      "axis": "x",
      "min": 9.188,
      "max": 9.288
    },
    {
      "type": "size",
      "axis": "y",
      "min": 7.95,
      "max": 8.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 11.95,
      "max": 12.05
    }
  ]
}
```

**Independent volume check (hand formula + FreeCAD 1.1).**

- **Hand formula:** (√3/2)·8²·12 − π·1.6²·12 = **568.5978 mm³** (hand − kern = +0.000022 mm³, +0.00000%).
- **FreeCAD 1.1 independent rebuild:** **568.5978 mm³** (FreeCAD − kern = 0.000000 mm³, 0.00000%; valid solid, 1 solid).

### 13. Knob (`knob`)

**Purpose.** Ø28 × 10 mm grip knob with a 4 mm radius rounded top rim (one `fillet` edge) and a Ø12 × 6 mm stem for a press fit or glue into a matching bore. Print stem-up with the flat Ø20 centre of the rounded top face on the bed (the 45° rounded rim then widens to the full Ø28); the single convex fillet prints cleanly.

**Files.** `docs/cookbook/knob.json` and `docs/cookbook/knob.rules.json`

**Recipe** (`docs/cookbook/knob.json`):

```json
{
  "ops": [
    {
      "id": "cap",
      "op": "cylinder",
      "radius": 14,
      "height": 10
    },
    {
      "id": "soft",
      "op": "fillet",
      "base": "cap",
      "radius": 4,
      "edges": [
        {
          "near": [
            -14,
            0,
            10
          ]
        }
      ]
    },
    {
      "id": "stem",
      "op": "cylinder",
      "radius": 6,
      "height": 10,
      "at": [
        0,
        0,
        -6
      ]
    },
    {
      "id": "knob",
      "op": "fuse",
      "base": "soft",
      "tools": [
        "stem"
      ]
    }
  ],
  "result": "knob"
}
```

**Measured by `kern measure docs/cookbook/knob.json --json`:**

```json
{"ok":true,"result":"knob","volume":6553.343673873221,"area":2179.2088032825773,"center":[-6.368111076467692e-16,1.5740118775972588e-16,3.995520037415294],"inertia":[368598.8118695497,368598.81186954974,566610.5410835198,1.9790998660447503e-12,-1.172282161228452e-11,-4.795085720211613e-13],"bbox":{"min":[-14.0,-14.0,-6.0],"max":[14.0,14.0,10.0],"size":[28.0,28.0,16.0]}}
```

Volume **6553.3437 mm³**, surface area **2179.2088 mm²**, bounding box **28 × 28 × 16 mm** (min [-14.0, -14.0, -6.0], max [14.0, 14.0, 10.0]), centroid [-3.7103565503685933e-16, 4.0474660017917155e-16, 3.995520037415295].

**Rule file** (`docs/cookbook/knob.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 6520.58,
      "max": 6586.11
    },
    {
      "type": "size",
      "axis": "x",
      "min": 27.95,
      "max": 28.05
    },
    {
      "type": "size",
      "axis": "y",
      "min": 27.95,
      "max": 28.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 15.95,
      "max": 16.05
    }
  ]
}
```

**Independent volume check (hand formula + FreeCAD 1.1).**

- **Hand formula:** π·14²·10 − 2π·[r(R² − (R−r)²)/2 − (R−r)πr²/4 − r³/3] + π·6²·6 with R = 14, r = 4 (the bracket is the 282.7619 mm³ removed by the rounded rim; the last term is the 6 mm of stem outside the cap) = **6553.3437 mm³** (hand − kern = 0.000000 mm³, 0.00000%).
- **FreeCAD 1.1 independent rebuild:** **6553.3437 mm³** (FreeCAD − kern = 0.000000 mm³, 0.00000%; valid solid, 1 solid).

### 14. Flanged pulley (`flanged_pulley`)

**Purpose.** Ø32 flanged pulley with a Ø22 × 10 mm belt groove between two 3 mm flanges, a Ø8 bore and 16 mm overall width. Print flat on a flange face with the bore vertical; the upper flange overhangs the Ø22 drum, so add supports under it (or print on its side with supports).

**Files.** `docs/cookbook/flanged_pulley.json` and `docs/cookbook/flanged_pulley.rules.json`

**Recipe** (`docs/cookbook/flanged_pulley.json`):

```json
{
  "ops": [
    {
      "id": "flange_low",
      "op": "cylinder",
      "radius": 16,
      "height": 3
    },
    {
      "id": "drum",
      "op": "cylinder",
      "radius": 11,
      "height": 10,
      "at": [
        0,
        0,
        3
      ]
    },
    {
      "id": "flange_high",
      "op": "cylinder",
      "radius": 16,
      "height": 3,
      "at": [
        0,
        0,
        13
      ]
    },
    {
      "id": "body",
      "op": "fuse",
      "base": "flange_low",
      "tools": [
        "drum",
        "flange_high"
      ]
    },
    {
      "id": "bore",
      "op": "cylinder",
      "radius": 4,
      "height": 20,
      "at": [
        0,
        0,
        -2
      ]
    },
    {
      "id": "pulley",
      "op": "cut",
      "base": "body",
      "tools": [
        "bore"
      ]
    }
  ],
  "result": "pulley"
}
```

**Measured by `kern measure docs/cookbook/flanged_pulley.json --json`:**

```json
{"ok":true,"result":"pulley","volume":7822.5657074385845,"area":4052.654523130833,"center":[-1.092500984575114e-15,3.8633865585462685e-17,8.0],"inertia":[642620.6312734262,642620.6312734262,841208.5568884711,-3.137726754923256e-11,-7.365097359001924e-13,1.1803164350765418e-11],"bbox":{"min":[-16.0,-16.0,0.0],"max":[16.0,16.0,16.0],"size":[32.0,32.0,16.0]}}
```

Volume **7822.5657 mm³**, surface area **4052.6545 mm²**, bounding box **32 × 32 × 16 mm** (min [-16.0, -16.0, 0.0], max [16.0, 16.0, 16.0]), centroid [-9.74418811662233e-16, 3.9100341709240515e-16, 7.999999999999996].

**Rule file** (`docs/cookbook/flanged_pulley.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 7783.45,
      "max": 7861.68
    },
    {
      "type": "size",
      "axis": "x",
      "min": 31.95,
      "max": 32.05
    },
    {
      "type": "size",
      "axis": "y",
      "min": 31.95,
      "max": 32.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 15.95,
      "max": 16.05
    }
  ]
}
```

**Independent volume check (hand formula + FreeCAD 1.1).**

- **Hand formula:** π·(16²·3 + 11²·10 + 16²·3 − 4²·16) = **7822.5657 mm³** (hand − kern = 0.000000 mm³, 0.00000%).
- **FreeCAD 1.1 independent rebuild:** **7822.5657 mm³** (FreeCAD − kern = 0.000000 mm³, 0.00000%; valid solid, 1 solid).

### 15. Gear with hub and keyway (`gear_hub_keyway`)

**Purpose.** 16-tooth straight-flank spur gear blank in module-2 proportions (Ø27 root, Ø36 tip, 10 mm face) on a Ø16 hub 16 mm overall height, with a Ø8 bore and a 5.4 mm wide keyway. The teeth are a straight-sided four-point prism repeated with a `polar` fuse pattern, not an involute `gear` operation; use it for low-speed printed prototypes or as a starting blank. Print flat on the gear face.

**Files.** `docs/cookbook/gear_hub_keyway.json` and `docs/cookbook/gear_hub_keyway.rules.json`

**Recipe** (`docs/cookbook/gear_hub_keyway.json`):

```json
{
  "ops": [
    {
      "id": "core",
      "op": "cylinder",
      "radius": 13.5,
      "height": 10
    },
    {
      "id": "tooth",
      "op": "prism",
      "vector": [
        0,
        0,
        10
      ],
      "polygon": [
        [
          13.367916,
          -1.883832,
          0
        ],
        [
          17.977505,
          -0.899625,
          0
        ],
        [
          17.977505,
          0.899625,
          0
        ],
        [
          13.367916,
          1.883832,
          0
        ]
      ]
    },
    {
      "id": "blank",
      "op": "polar",
      "base": "core",
      "tool": "tooth",
      "count": 16,
      "angle_deg": 360,
      "at": [
        0,
        0,
        0
      ],
      "dir": [
        0,
        0,
        1
      ],
      "mode": "fuse"
    },
    {
      "id": "hub",
      "op": "cylinder",
      "radius": 8,
      "height": 8,
      "at": [
        0,
        0,
        8
      ]
    },
    {
      "id": "body",
      "op": "fuse",
      "base": "blank",
      "tools": [
        "hub"
      ]
    },
    {
      "id": "bore",
      "op": "cylinder",
      "radius": 4,
      "height": 18,
      "at": [
        0,
        0,
        -1
      ]
    },
    {
      "id": "keyway",
      "op": "box",
      "size": [
        5.4,
        3,
        18
      ],
      "at": [
        0,
        -1.5,
        -1
      ]
    },
    {
      "id": "part",
      "op": "cut",
      "base": "body",
      "tools": [
        "bore",
        "keyway"
      ]
    }
  ],
  "result": "part"
}
```

**Measured by `kern measure docs/cookbook/gear_hub_keyway.json --json`:**

```json
{"ok":true,"result":"part","volume":8055.636769232112,"area":4231.837831544178,"center":[-0.04144178909295908,1.291092137422661e-15,5.871790694503537],"inertia":[630556.3746500756,629033.2975567854,1034572.4355191938,0.00012982902436206402,710.4813945469276,-1.5156607449115324e-11],"bbox":{"min":[-17.977505000000004,-17.977505000000004,0.0],"max":[17.977505000000004,17.977505000000004,16.0],"size":[35.95501000000001,35.95501000000001,16.0]}}
```

Volume **8055.6368 mm³**, surface area **4231.8378 mm²**, bounding box **35.955 × 35.955 × 16 mm** (min [-17.977505000000004, -17.977505000000004, 0.0], max [17.977505000000004, 17.977505000000004, 16.0]), centroid [-0.041441789092958946, 3.9956600392995084e-16, 5.871790750282905].

**Rule file** (`docs/cookbook/gear_hub_keyway.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 8015.36,
      "max": 8095.91
    },
    {
      "type": "size",
      "axis": "x",
      "min": 35.905,
      "max": 36.005
    },
    {
      "type": "size",
      "axis": "y",
      "min": 35.905,
      "max": 36.005
    },
    {
      "type": "size",
      "axis": "z",
      "min": 15.95,
      "max": 16.05
    }
  ]
}
```

**Independent volume check (hand formula + FreeCAD 1.1).**

- **Hand formula:** blank = [π·13.5² + 16·(A_quad − 13.5²·(0.14 − sin0.14·cos0.14))]·10, where the rounded polygon gives A_quad = 12.830592; add hub π·8²·6, subtract bore π·4²·16 and keyway extra [5.4·3 − ∫₋₁.₅¹·⁵√(16−y²)dy]·16 = **8055.6366 mm³** (hand − kern = -0.000190 mm³, -0.00000%).
- **FreeCAD 1.1 independent rebuild:** **8055.6367 mm³** (FreeCAD − kern = -0.000112 mm³, -0.00000%; valid solid, 1 solid).

### 16. Clamp collar (`clamp_collar`)

**Purpose.** Ø32 × 14 mm split collar with a Ø21 bore and a 4 mm wide radial slit from the bore through the outer wall, giving a sprung collar that can be slipped over a 21 mm shaft (add a lug or hose clamp if clamping force is needed). Print flat; the slit is a vertical gap.

**Files.** `docs/cookbook/clamp_collar.json` and `docs/cookbook/clamp_collar.rules.json`

**Recipe** (`docs/cookbook/clamp_collar.json`):

```json
{
  "ops": [
    {
      "id": "ring",
      "op": "cylinder",
      "radius": 16,
      "height": 14
    },
    {
      "id": "bore",
      "op": "cylinder",
      "radius": 10.5,
      "height": 18,
      "at": [
        0,
        0,
        -2
      ]
    },
    {
      "id": "slit",
      "op": "box",
      "size": [
        12,
        4,
        18
      ],
      "at": [
        10,
        -2,
        -2
      ]
    },
    {
      "id": "collar",
      "op": "cut",
      "base": "ring",
      "tools": [
        "bore",
        "slit"
      ]
    }
  ],
  "result": "collar"
}
```

**Measured by `kern measure docs/cookbook/clamp_collar.json --json`:**

```json
{"ok":true,"result":"collar","volume":6101.183481722566,"area":3246.0370719892585,"center":[-0.6688866204770825,-2.329196418657747e-18,7.0],"inertia":[686193.0869961461,629233.407754846,1116121.1676813883,-4.125970831760141e-11,-6.594577026984709e-13,1.1276812816873871e-11],"bbox":{"min":[-16.0,-16.0,0.0],"max":[15.874507866387544,16.0,14.0],"size":[31.874507866387546,32.0,14.0]}}
```

Volume **6101.1835 mm³**, surface area **3246.0371 mm²**, bounding box **31.8745 × 32 × 14 mm** (min [-16.0, -16.0, 0.0], max [15.874507866387544, 16.0, 14.0]), centroid [-0.6688866204770818, 2.3524883828443233e-16, 6.999999999999997].

**Rule file** (`docs/cookbook/clamp_collar.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 6070.68,
      "max": 6131.69
    },
    {
      "type": "size",
      "axis": "x",
      "min": 31.825,
      "max": 31.925
    },
    {
      "type": "size",
      "axis": "y",
      "min": 31.95,
      "max": 32.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 13.95,
      "max": 14.05
    }
  ]
}
```

**Independent volume check (hand formula + FreeCAD 1.1).**

- **Hand formula:** π·(16² − 10.5²)·14 − [∫₋₂²√(16²−y²)dy − ∫₋₂²√(10.5²−y²)dy]·14, where ∫₋ₐᵃ√(R²−y²)dy = a√(R²−a²) + R²·asin(a/R) = **6101.1835 mm³** (hand − kern = 0.000000 mm³, 0.00000%).
- **FreeCAD 1.1 independent rebuild:** **6101.1835 mm³** (FreeCAD − kern = 0.000000 mm³, 0.00000%; valid solid, 1 solid).

### 17. O-ring boss (`o_ring_boss`)

**Purpose.** Ø36 × 12 mm boss with a Ø16 bore and a semicircular O-ring groove (2.5 mm radius) around its outer cylindrical face at mid-height. The revolved groove is a radial seal gland; print axially with the bore vertical.

**Files.** `docs/cookbook/o_ring_boss.json` and `docs/cookbook/o_ring_boss.rules.json`

**Recipe** (`docs/cookbook/o_ring_boss.json`):

```json
{
  "ops": [
    {
      "id": "boss",
      "op": "revolve",
      "angle_deg": 360,
      "at": [
        0,
        0,
        0
      ],
      "dir": [
        0,
        0,
        1
      ],
      "polygon": [
        [
          8,
          0,
          0
        ],
        [
          18,
          0,
          0
        ],
        [
          18,
          0,
          3.5
        ],
        {
          "arc_through": [
            15.5,
            0,
            6
          ]
        },
        [
          18,
          0,
          8.5
        ],
        [
          18,
          0,
          12
        ],
        [
          8,
          0,
          12
        ]
      ]
    }
  ],
  "result": "boss"
}
```

**Measured by `kern measure docs/cookbook/o_ring_boss.json --json`:**

```json
{"ok":true,"result":"boss","volume":8756.88843102739,"area":3838.2198978188603,"center":[1.20342254360612e-16,1.345851157900053e-15,6.0],"inertia":[916154.3111613618,916154.3111613621,1600372.3226018036,3.566708040025901e-11,1.6253665080512302e-13,-2.2488094719719243e-11],"bbox":{"min":[-18.0,-18.0,0.0],"max":[18.0,18.0,12.0],"size":[36.0,36.0,12.0]}}
```

Volume **8756.8884 mm³**, surface area **3838.2199 mm²**, bounding box **36 × 36 × 12 mm** (min [-18.0, -18.0, 0.0], max [18.0, 18.0, 12.0]), centroid [5.599997234627299e-16, 8.747143065616834e-16, 6.000000000000001].

**Rule file** (`docs/cookbook/o_ring_boss.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 8713.1,
      "max": 8800.67
    },
    {
      "type": "size",
      "axis": "x",
      "min": 35.95,
      "max": 36.05
    },
    {
      "type": "size",
      "axis": "y",
      "min": 35.95,
      "max": 36.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 11.95,
      "max": 12.05
    }
  ]
}
```

**Independent volume check (hand formula + FreeCAD 1.1).**

- **Hand formula:** π·(18² − 8²)·12 − 2π·(18 − 4·2.5/(3π))·(½π·2.5²) (Pappus's centroid theorem for the semicircular groove removed from the annular cylinder) = **8756.8884 mm³** (hand − kern = 0.000000 mm³, 0.00000%).
- **FreeCAD 1.1 independent rebuild:** **8756.8884 mm³** (FreeCAD − kern = 0.000000 mm³, 0.00000%; valid solid, 1 solid).

## Clips, hinges and hooks

### 18. Pipe clip (`pipe_clip`)

**Purpose.** Ø31 snap clip for a 20 mm pipe (Ø20.8 bore, 12 mm wide) with a 4.5 mm mouth so the pipe presses in, and a 26 × 18 × 5 mm screw tab with a Ø4.4 fixing hole. The tab sits 5 mm below the ring; print with supports under the ring (or reorient as your slicer prefers). The bore and mouth are vertical.

**Files.** `docs/cookbook/pipe_clip.json` and `docs/cookbook/pipe_clip.rules.json`

**Recipe** (`docs/cookbook/pipe_clip.json`):

```json
{
  "ops": [
    {
      "id": "ring",
      "op": "cylinder",
      "radius": 15.5,
      "height": 12
    },
    {
      "id": "tab",
      "op": "box",
      "size": [
        26,
        18,
        5
      ],
      "at": [
        -30,
        -9,
        -5
      ]
    },
    {
      "id": "body",
      "op": "fuse",
      "base": "ring",
      "tools": [
        "tab"
      ]
    },
    {
      "id": "bore",
      "op": "cylinder",
      "radius": 10.4,
      "height": 14,
      "at": [
        0,
        0,
        -1
      ]
    },
    {
      "id": "mouth",
      "op": "box",
      "size": [
        20,
        4.5,
        12
      ],
      "at": [
        -20,
        -2.25,
        0
      ]
    },
    {
      "id": "screw",
      "op": "cylinder",
      "radius": 2.2,
      "height": 8,
      "at": [
        -23,
        0,
        -6
      ]
    },
    {
      "id": "clip",
      "op": "cut",
      "base": "body",
      "tools": [
        "bore",
        "mouth",
        "screw"
      ]
    }
  ],
  "result": "clip"
}
```

**Measured by `kern measure docs/cookbook/pipe_clip.json --json`:**

```json
{"ok":true,"result":"clip","volume":6878.755568381928,"area":4009.7764623792036,"center":[-4.925094254654709,-4.3746478577558555e-16,3.2856168258060143],"inertia":[664928.7636412272,1154267.024698787,1478567.7628025895,-4.303382739736134e-11,-227495.66762044906,4.783073336695209e-12],"bbox":{"min":[-30.0,-15.5,-5.0],"max":[15.5,15.5,12.0],"size":[45.5,31.0,17.0]}}
```

Volume **6878.7556 mm³**, surface area **4009.7765 mm²**, bounding box **45.5 × 31 × 17 mm** (min [-30.0, -15.5, -5.0], max [15.5, 15.5, 12.0]), centroid [-4.925094254654708, -2.0506934023213025e-16, 3.285616825806012].

**Rule file** (`docs/cookbook/pipe_clip.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 6844.36,
      "max": 6913.15
    },
    {
      "type": "size",
      "axis": "x",
      "min": 45.45,
      "max": 45.55
    },
    {
      "type": "size",
      "axis": "y",
      "min": 30.95,
      "max": 31.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 16.95,
      "max": 17.05
    }
  ]
}
```

**Independent volume check (FreeCAD 1.1 only).**

- **Hand formula:** none written; this part's clipped cylindrical/slot
  booleans are checked by an independent OCCT rebuild instead.
- **FreeCAD 1.1 independent rebuild:** **6878.7556 mm³** (FreeCAD − kern = 0.000000 mm³, 0.00000%; valid solid, 1 solid).

### 19. Cable clip (`cable_clip`)

**Purpose.** Ø26 × 10 mm snap clip for a 9 mm cable (Ø9.2 bore, 3.6 mm mouth) with a 24 × 14 × 4 mm screw tab and a Ø4 fixing hole. The tab sits 4 mm below the ring; print with supports under the ring (or reorient as your slicer prefers). The bore and mouth are vertical.

**Files.** `docs/cookbook/cable_clip.json` and `docs/cookbook/cable_clip.rules.json`

**Recipe** (`docs/cookbook/cable_clip.json`):

```json
{
  "ops": [
    {
      "id": "ring",
      "op": "cylinder",
      "radius": 13,
      "height": 10
    },
    {
      "id": "tab",
      "op": "box",
      "size": [
        24,
        14,
        4
      ],
      "at": [
        -28,
        -7,
        -4
      ]
    },
    {
      "id": "body",
      "op": "fuse",
      "base": "ring",
      "tools": [
        "tab"
      ]
    },
    {
      "id": "bore",
      "op": "cylinder",
      "radius": 4.6,
      "height": 14,
      "at": [
        0,
        0,
        -1
      ]
    },
    {
      "id": "mouth",
      "op": "box",
      "size": [
        16,
        3.6,
        10
      ],
      "at": [
        -16,
        -1.8,
        0
      ]
    },
    {
      "id": "screw",
      "op": "cylinder",
      "radius": 2,
      "height": 6,
      "at": [
        -22,
        0,
        -5
      ]
    },
    {
      "id": "clip",
      "op": "cut",
      "base": "body",
      "tools": [
        "bore",
        "mouth",
        "screw"
      ]
    }
  ],
  "result": "clip"
}
```

**Measured by `kern measure docs/cookbook/cable_clip.json --json`:**

```json
{"ok":true,"result":"clip","volume":5631.19355801894,"area":2905.947129974195,"center":[-3.14839563325004,7.298146059354409e-16,3.3935894679969727],"inertia":[329059.9839506692,610806.4408030766,766483.7702824599,-4.558113419970943e-12,-114263.72362472455,1.6458726237864037e-12],"bbox":{"min":[-28.0,-13.0,-4.0],"max":[13.0,13.0,10.0],"size":[41.0,26.0,14.0]}}
```

Volume **5631.1936 mm³**, surface area **2905.9471 mm²**, bounding box **41 × 26 × 14 mm** (min [-28.0, -13.0, -4.0], max [13.0, 13.0, 10.0]), centroid [-3.148395633250039, 1.0544944271562412e-16, 3.3935894679969736].

**Rule file** (`docs/cookbook/cable_clip.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 5603.04,
      "max": 5659.35
    },
    {
      "type": "size",
      "axis": "x",
      "min": 40.95,
      "max": 41.05
    },
    {
      "type": "size",
      "axis": "y",
      "min": 25.95,
      "max": 26.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 13.95,
      "max": 14.05
    }
  ]
}
```

**Independent volume check (FreeCAD 1.1 only).**

- **Hand formula:** none written; this part's clipped cylindrical/slot
  booleans are checked by an independent OCCT rebuild instead.
- **FreeCAD 1.1 independent rebuild:** **5631.1936 mm³** (FreeCAD − kern = 0.000000 mm³, 0.00000%; valid solid, 1 solid).

### 20. Hinge half A (`hinge_half_a`)

**Purpose.** One half of a two-part hinge: 40 × 30 × 3 mm leaf, 30 mm long Ø12 barrel with a Ø4.4 pin bore along the leaf edge, and two Ø4 screw holes. The barrel is Ø12 around the 3 mm leaf, so it protrudes 4.5 mm below the leaf plane; print with supports for the barrel (or orient with the barrel axis vertical and clean up the bore).

**Files.** `docs/cookbook/hinge_half_a.json` and `docs/cookbook/hinge_half_a.rules.json`

**Recipe** (`docs/cookbook/hinge_half_a.json`):

```json
{
  "ops": [
    {
      "id": "leaf",
      "op": "box",
      "size": [
        40,
        30,
        3
      ]
    },
    {
      "id": "barrel",
      "op": "cylinder",
      "radius": 6,
      "height": 30,
      "at": [
        40,
        0,
        1.5
      ],
      "dir": [
        0,
        1,
        0
      ]
    },
    {
      "id": "body",
      "op": "fuse",
      "base": "leaf",
      "tools": [
        "barrel"
      ]
    },
    {
      "id": "pin",
      "op": "cylinder",
      "radius": 2.2,
      "height": 36,
      "at": [
        40,
        -3,
        1.5
      ],
      "dir": [
        0,
        1,
        0
      ]
    },
    {
      "id": "screw_a",
      "op": "cylinder",
      "radius": 2,
      "height": 5,
      "at": [
        12,
        8,
        -1
      ]
    },
    {
      "id": "screw_b",
      "op": "cylinder",
      "radius": 2,
      "height": 5,
      "at": [
        12,
        22,
        -1
      ]
    },
    {
      "id": "part",
      "op": "cut",
      "base": "body",
      "tools": [
        "pin",
        "screw_a",
        "screw_b"
      ]
    }
  ],
  "result": "part"
}
```

**Measured by `kern measure docs/cookbook/hinge_half_a.json --json`:**

```json
{"ok":true,"result":"part","volume":5927.041537467142,"area":4021.4255845286334,"center":[28.476105776377583,14.999999999999995,1.5000000000000002],"inertia":[478643.5307608105,1129635.834769162,1543818.4458127304,-1.3066308806806524e-10,3.343885684857138e-12,1.1811350715092885e-11],"bbox":{"min":[0.0,0.0,-4.5],"max":[46.0,30.0,7.5],"size":[46.0,30.0,12.0]}}
```

Volume **5927.0415 mm³**, surface area **4021.4256 mm²**, bounding box **46 × 30 × 12 mm** (min [0.0, 0.0, -4.5], max [46.0, 30.0, 7.5]), centroid [28.476105776377587, 14.999999999999991, 1.5000000000000002].

**Rule file** (`docs/cookbook/hinge_half_a.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 5897.41,
      "max": 5956.68
    },
    {
      "type": "size",
      "axis": "x",
      "min": 45.95,
      "max": 46.05
    },
    {
      "type": "size",
      "axis": "y",
      "min": 29.95,
      "max": 30.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 11.95,
      "max": 12.05
    }
  ]
}
```

**Independent volume check (hand formula + FreeCAD 1.1).**

- **Hand formula:** 40·30·3 + π·6²·30 − 30·∫₋₁.₅¹·⁵√(36−t²)dt − π·2.2²·30 − 2·π·2²·3 (the integral is the barrel/leaf overlap, 17.810702 mm²) = **5927.0415 mm³** (hand − kern = 0.000000 mm³, 0.00000%).
- **FreeCAD 1.1 independent rebuild:** **5927.0415 mm³** (FreeCAD − kern = 0.000000 mm³, 0.00000%; valid solid, 1 solid).

### 21. Hinge half B (`hinge_half_b`)

**Purpose.** Mirror image of `hinge_half_a` across X = 0 (built with a `mirror` operation): the same leaf, barrel bore and screw holes on the opposite side, forming the mating half when printed with `hinge_half_a`. Supports are needed for the barrel as for half A.

**Files.** `docs/cookbook/hinge_half_b.json` and `docs/cookbook/hinge_half_b.rules.json`

**Recipe** (`docs/cookbook/hinge_half_b.json`):

```json
{
  "ops": [
    {
      "id": "leaf",
      "op": "box",
      "size": [
        40,
        30,
        3
      ]
    },
    {
      "id": "barrel",
      "op": "cylinder",
      "radius": 6,
      "height": 30,
      "at": [
        40,
        0,
        1.5
      ],
      "dir": [
        0,
        1,
        0
      ]
    },
    {
      "id": "body",
      "op": "fuse",
      "base": "leaf",
      "tools": [
        "barrel"
      ]
    },
    {
      "id": "pin",
      "op": "cylinder",
      "radius": 2.2,
      "height": 36,
      "at": [
        40,
        -3,
        1.5
      ],
      "dir": [
        0,
        1,
        0
      ]
    },
    {
      "id": "screw_a",
      "op": "cylinder",
      "radius": 2,
      "height": 5,
      "at": [
        12,
        8,
        -1
      ]
    },
    {
      "id": "screw_b",
      "op": "cylinder",
      "radius": 2,
      "height": 5,
      "at": [
        12,
        22,
        -1
      ]
    },
    {
      "id": "half_a",
      "op": "cut",
      "base": "body",
      "tools": [
        "pin",
        "screw_a",
        "screw_b"
      ]
    },
    {
      "id": "part",
      "op": "mirror",
      "base": "half_a",
      "at": [
        0,
        0,
        0
      ],
      "normal": [
        1,
        0,
        0
      ]
    }
  ],
  "result": "part"
}
```

**Measured by `kern measure docs/cookbook/hinge_half_b.json --json`:**

```json
{"ok":true,"result":"part","volume":5927.041537467141,"area":4021.4255845286343,"center":[-28.476105776377583,14.999999999999998,1.4999999999999998],"inertia":[478643.5307608105,1129635.8347691617,1543818.4458127301,1.079891090388733e-10,-5.0697775119020826e-11,1.8429406553177152e-11],"bbox":{"min":[-46.0,0.0,-4.5],"max":[0.0,30.0,7.5],"size":[46.0,30.0,12.0]}}
```

Volume **5927.0415 mm³**, surface area **4021.4256 mm²**, bounding box **46 × 30 × 12 mm** (min [-46.0, 0.0, -4.5], max [0.0, 30.0, 7.5]), centroid [-28.476105776377587, 14.999999999999996, 1.499999999999999].

**Rule file** (`docs/cookbook/hinge_half_b.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 5897.41,
      "max": 5956.68
    },
    {
      "type": "size",
      "axis": "x",
      "min": 45.95,
      "max": 46.05
    },
    {
      "type": "size",
      "axis": "y",
      "min": 29.95,
      "max": 30.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 11.95,
      "max": 12.05
    }
  ]
}
```

**Independent volume check (hand formula + FreeCAD 1.1).**

- **Hand formula:** same closed form as hinge half A; the mirror leaves the volume unchanged: 40·30·3 + π·6²·30 − 30·∫₋₁.₅¹·⁵√(36−t²)dt − π·2.2²·30 − 2·π·2²·3 = **5927.0415 mm³** (hand − kern = 0.000000 mm³, 0.00000%).
- **FreeCAD 1.1 independent rebuild:** **5927.0415 mm³** (FreeCAD − kern = 0.000000 mm³, 0.00000%; valid solid, 1 solid).

### 22. Wall hook (`wall_hook`)

**Purpose.** 16 mm wide wall hook: 50 mm tall back plate with two Ø4 screw holes, a 30 mm reach arm and a 12 mm upturned lip. Print with the 16 mm thickness vertical (the profile lies flat on the bed) so every layer has the same outline and no supports are needed.

**Files.** `docs/cookbook/wall_hook.json` and `docs/cookbook/wall_hook.rules.json`

**Recipe** (`docs/cookbook/wall_hook.json`):

```json
{
  "ops": [
    {
      "id": "hook",
      "op": "prism",
      "vector": [
        0,
        16,
        0
      ],
      "polygon": [
        [
          0,
          0,
          0
        ],
        [
          4,
          0,
          0
        ],
        [
          4,
          0,
          30
        ],
        [
          30,
          0,
          30
        ],
        [
          30,
          0,
          48
        ],
        [
          24,
          0,
          48
        ],
        [
          24,
          0,
          36
        ],
        [
          4,
          0,
          36
        ],
        [
          4,
          0,
          50
        ],
        [
          0,
          0,
          50
        ]
      ]
    },
    {
      "id": "screw_a",
      "op": "cylinder",
      "radius": 2,
      "height": 6,
      "at": [
        -1,
        8,
        12
      ],
      "dir": [
        1,
        0,
        0
      ]
    },
    {
      "id": "screw_b",
      "op": "cylinder",
      "radius": 2,
      "height": 6,
      "at": [
        -1,
        8,
        42
      ],
      "dir": [
        1,
        0,
        0
      ]
    },
    {
      "id": "part",
      "op": "cut",
      "base": "hook",
      "tools": [
        "screw_a",
        "screw_b"
      ]
    }
  ],
  "result": "part"
}
```

**Measured by `kern measure docs/cookbook/wall_hook.json --json`:**

```json
{"ok":true,"result":"part","volume":6747.469035085129,"area":3850.265482457436,"center":[11.817014299075524,8.000000000000002,30.831955339928996],"inertia":[1074025.767028453,1707553.2295360523,925507.7339111029,-3.252865769686867e-11,-402811.27828310325,4.585339273892173e-11],"bbox":{"min":[0.0,0.0,0.0],"max":[30.0,16.0,50.0],"size":[30.0,16.0,50.0]}}
```

Volume **6747.4690 mm³**, surface area **3850.2655 mm²**, bounding box **30 × 16 × 50 mm** (min [0.0, 0.0, 0.0], max [30.0, 16.0, 50.0]), centroid [11.817014299075513, 8.000000000000004, 30.831955339928992].

**Rule file** (`docs/cookbook/wall_hook.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 6713.73,
      "max": 6781.21
    },
    {
      "type": "size",
      "axis": "x",
      "min": 29.95,
      "max": 30.05
    },
    {
      "type": "size",
      "axis": "y",
      "min": 15.95,
      "max": 16.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 49.95,
      "max": 50.05
    }
  ]
}
```

**Independent volume check (hand formula + FreeCAD 1.1).**

- **Hand formula:** (4·50 + 26·6 + 6·12)·16 − 2·π·2²·4 = **6747.4690 mm³** (hand − kern = 0.000000 mm³, 0.00000%).
- **FreeCAD 1.1 independent rebuild:** **6747.4690 mm³** (FreeCAD − kern = 0.000000 mm³, 0.00000%; valid solid, 1 solid).

## Enclosures, trays and desk parts

### 23. Enclosure box (`enclosure_box`)

**Purpose.** 90 × 64 × 35 mm electronics enclosure base, shelled to 2.5 mm walls with an open top, four Ø8 screw posts inside the corners and Ø3.2 pilot holes aligned for M3 screws. Print open-top-up; no supports are needed.

**Files.** `docs/cookbook/enclosure_box.json` and `docs/cookbook/enclosure_box.rules.json`

**Recipe** (`docs/cookbook/enclosure_box.json`):

```json
{
  "ops": [
    {
      "id": "body",
      "op": "box",
      "size": [
        90,
        64,
        35
      ]
    },
    {
      "id": "shell",
      "op": "shell",
      "base": "body",
      "thickness": 2.5,
      "open_faces": [
        {
          "near": [
            45,
            32,
            35
          ]
        }
      ]
    },
    {
      "id": "post_a",
      "op": "cylinder",
      "radius": 4,
      "height": 27,
      "at": [
        12,
        12,
        2.5
      ]
    },
    {
      "id": "post_b",
      "op": "cylinder",
      "radius": 4,
      "height": 27,
      "at": [
        78,
        12,
        2.5
      ]
    },
    {
      "id": "post_c",
      "op": "cylinder",
      "radius": 4,
      "height": 27,
      "at": [
        78,
        52,
        2.5
      ]
    },
    {
      "id": "post_d",
      "op": "cylinder",
      "radius": 4,
      "height": 27,
      "at": [
        12,
        52,
        2.5
      ]
    },
    {
      "id": "posts",
      "op": "fuse",
      "base": "shell",
      "tools": [
        "post_a",
        "post_b",
        "post_c",
        "post_d"
      ]
    },
    {
      "id": "pilot_a",
      "op": "cylinder",
      "radius": 1.6,
      "height": 30.5,
      "at": [
        12,
        12,
        -1
      ]
    },
    {
      "id": "pilot_b",
      "op": "cylinder",
      "radius": 1.6,
      "height": 30.5,
      "at": [
        78,
        12,
        -1
      ]
    },
    {
      "id": "pilot_c",
      "op": "cylinder",
      "radius": 1.6,
      "height": 30.5,
      "at": [
        78,
        52,
        -1
      ]
    },
    {
      "id": "pilot_d",
      "op": "cylinder",
      "radius": 1.6,
      "height": 30.5,
      "at": [
        12,
        52,
        -1
      ]
    },
    {
      "id": "case",
      "op": "cut",
      "base": "posts",
      "tools": [
        "pilot_a",
        "pilot_b",
        "pilot_c",
        "pilot_d"
      ]
    }
  ],
  "result": "case"
}
```

**Measured by `kern measure docs/cookbook/enclosure_box.json --json`:**

```json
{"ok":true,"result":"case","volume":43092.15979660667,"area":35496.26162115157,"center":[44.99999999999999,32.0,12.64371987162747],"inertia":[28574594.595394894,48076180.195256926,66193213.49490211,2.4156179279088974e-9,9.763491387360839e-10,-5.522159665608311e-10],"bbox":{"min":[0.0,0.0,0.0],"max":[90.0,64.0,35.0],"size":[90.0,64.0,35.0]}}
```

Volume **43092.1598 mm³**, surface area **35496.2616 mm²**, bounding box **90 × 64 × 35 mm** (min [0.0, 0.0, 0.0], max [90.0, 64.0, 35.0]), centroid [45.00000000000011, 32.00000000000005, 12.643719871627491].

**Rule file** (`docs/cookbook/enclosure_box.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 42876.7,
      "max": 43307.62
    },
    {
      "type": "size",
      "axis": "x",
      "min": 89.95,
      "max": 90.05
    },
    {
      "type": "size",
      "axis": "y",
      "min": 63.95,
      "max": 64.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 34.95,
      "max": 35.05
    }
  ]
}
```

**Independent volume check (hand formula + FreeCAD 1.1).**

- **Hand formula:** 90·64·35 − 85·59·32.5 + 4·π·4²·27 − 4·π·1.6²·29.5 = **43092.1598 mm³** (hand − kern = 0.000000 mm³, 0.00000%).
- **FreeCAD 1.1 independent rebuild:** **43092.1598 mm³** (FreeCAD − kern = 0.000000 mm³, 0.00000%; valid solid, 1 solid).

### 24. Enclosure lid (`enclosure_lid`)

**Purpose.** Matching 90 × 64 mm lid for `enclosure_box`: a 4 mm top plate with a 4 mm perimeter lip (84.2 × 58.2 mm outside, 79.4 × 53.4 mm inside) that drops into the box opening and clears the posts, and four Ø3.4 clearance holes aligned with the post pilots. Print with the top plate on the bed and the lip pointing up (flip the model over); the lip walls then rise without supports.

**Files.** `docs/cookbook/enclosure_lid.json` and `docs/cookbook/enclosure_lid.rules.json`

**Recipe** (`docs/cookbook/enclosure_lid.json`):

```json
{
  "ops": [
    {
      "id": "plate",
      "op": "box",
      "size": [
        90,
        64,
        4
      ]
    },
    {
      "id": "lip_outer",
      "op": "box",
      "size": [
        84.2,
        58.2,
        4
      ],
      "at": [
        2.9,
        2.9,
        -4
      ]
    },
    {
      "id": "lip_inner",
      "op": "box",
      "size": [
        79.4,
        53.4,
        6
      ],
      "at": [
        5.3,
        5.3,
        -5
      ]
    },
    {
      "id": "lip",
      "op": "cut",
      "base": "lip_outer",
      "tools": [
        "lip_inner"
      ]
    },
    {
      "id": "lid_body",
      "op": "fuse",
      "base": "plate",
      "tools": [
        "lip"
      ]
    },
    {
      "id": "hole_a",
      "op": "cylinder",
      "radius": 1.7,
      "height": 6,
      "at": [
        12,
        12,
        -1
      ]
    },
    {
      "id": "hole_b",
      "op": "cylinder",
      "radius": 1.7,
      "height": 6,
      "at": [
        78,
        12,
        -1
      ]
    },
    {
      "id": "hole_c",
      "op": "cylinder",
      "radius": 1.7,
      "height": 6,
      "at": [
        78,
        52,
        -1
      ]
    },
    {
      "id": "hole_d",
      "op": "cylinder",
      "radius": 1.7,
      "height": 6,
      "at": [
        12,
        52,
        -1
      ]
    },
    {
      "id": "lid",
      "op": "cut",
      "base": "lid_body",
      "tools": [
        "hole_a",
        "hole_b",
        "hole_c",
        "hole_d"
      ]
    }
  ],
  "result": "lid"
}
```

**Measured by `kern measure docs/cookbook/enclosure_lid.json --json`:**

```json
{"ok":true,"result":"lid","volume":25536.65275569802,"area":15051.86901820429,"center":[45.0,32.0,1.5861759917755056],"inertia":[9380876.5933409,18136352.518016838,27373336.25006634,-4.838511813431977e-10,3.8618766051256733e-10,1.0063918277877062e-10],"bbox":{"min":[0.0,0.0,-4.0],"max":[90.0,64.0,4.0],"size":[90.0,64.0,8.0]}}
```

Volume **25536.6528 mm³**, surface area **15051.8690 mm²**, bounding box **90 × 64 × 8 mm** (min [0.0, 0.0, -4.0], max [90.0, 64.0, 4.0]), centroid [45.0, 32.00000000000001, 1.586175991775506].

**Rule file** (`docs/cookbook/enclosure_lid.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 25408.97,
      "max": 25664.34
    },
    {
      "type": "size",
      "axis": "x",
      "min": 89.95,
      "max": 90.05
    },
    {
      "type": "size",
      "axis": "y",
      "min": 63.95,
      "max": 64.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 7.95,
      "max": 8.05
    }
  ]
}
```

**Independent volume check (hand formula + FreeCAD 1.1).**

- **Hand formula:** 90·64·4 + (84.2·58.2 − 79.4·53.4)·4 − 4·π·1.7²·4 = **25536.6528 mm³** (hand − kern = 0.000000 mm³, 0.00000%).
- **FreeCAD 1.1 independent rebuild:** **25536.6528 mm³** (FreeCAD − kern = 0.000000 mm³, 0.00000%; valid solid, 1 solid).

### 25. Small parts tray (`small_parts_tray`)

**Purpose.** 120 × 80 × 24 mm open-top tray with 2 mm walls and floor, divided into three compartments by two 2 mm × 20 mm tall dividers. Print floor-down; no supports.

**Files.** `docs/cookbook/small_parts_tray.json` and `docs/cookbook/small_parts_tray.rules.json`

**Recipe** (`docs/cookbook/small_parts_tray.json`):

```json
{
  "ops": [
    {
      "id": "block",
      "op": "box",
      "size": [
        120,
        80,
        24
      ]
    },
    {
      "id": "shell",
      "op": "shell",
      "base": "block",
      "thickness": 2,
      "open_faces": [
        {
          "near": [
            60,
            40,
            24
          ]
        }
      ]
    },
    {
      "id": "divider_a",
      "op": "box",
      "size": [
        2,
        76,
        20
      ],
      "at": [
        39,
        2,
        2
      ]
    },
    {
      "id": "divider_b",
      "op": "box",
      "size": [
        2,
        76,
        20
      ],
      "at": [
        79,
        2,
        2
      ]
    },
    {
      "id": "tray",
      "op": "fuse",
      "base": "shell",
      "tools": [
        "divider_a",
        "divider_b"
      ]
    }
  ],
  "result": "tray"
}
```

**Measured by `kern measure docs/cookbook/small_parts_tray.json --json`:**

```json
{"ok":true,"result":"tray","volume":42528.00000000009,"area":43168.00000000001,"center":[60.0,40.0,7.439428141459752],"inertia":[34811595.96689243,63789835.9668924,93880128.00000001,1.774337248078583e-9,-5.917385361075723e-10,-8.215600039751884e-11],"bbox":{"min":[0.0,0.0,0.0],"max":[120.0,80.0,24.0],"size":[120.0,80.0,24.0]}}
```

Volume **42528.0000 mm³**, surface area **43168.0000 mm²**, bounding box **120 × 80 × 24 mm** (min [0.0, 0.0, 0.0], max [120.0, 80.0, 24.0]), centroid [59.99999999999991, 40.00000000000002, 7.439428141459753].

**Rule file** (`docs/cookbook/small_parts_tray.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 42315.36,
      "max": 42740.64
    },
    {
      "type": "size",
      "axis": "x",
      "min": 119.95,
      "max": 120.05
    },
    {
      "type": "size",
      "axis": "y",
      "min": 79.95,
      "max": 80.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 23.95,
      "max": 24.05
    }
  ]
}
```

**Independent volume check (hand formula + FreeCAD 1.1).**

- **Hand formula:** 120·80·24 − 116·76·22 + 2·2·76·20 = **42528.0000 mm³** (hand − kern = 0.000000 mm³, 0.00000%).
- **FreeCAD 1.1 independent rebuild:** **42528.0000 mm³** (FreeCAD − kern = 0.000000 mm³, 0.00000%; valid solid, 1 solid).

### 26. Vial rack (`vial_rack`)

**Purpose.** 100 × 50 × 46 mm two-tier vial rack: 6 mm base and top plates joined by two 6 mm side walls, with six Ø12 holes (three × two) through the top plate for 12 mm vials. Print upright with supports under the top plate, or lay it on a side.

**Files.** `docs/cookbook/vial_rack.json` and `docs/cookbook/vial_rack.rules.json`

**Recipe** (`docs/cookbook/vial_rack.json`):

```json
{
  "ops": [
    {
      "id": "base",
      "op": "box",
      "size": [
        100,
        50,
        6
      ]
    },
    {
      "id": "wall_a",
      "op": "box",
      "size": [
        6,
        50,
        34
      ],
      "at": [
        0,
        0,
        6
      ]
    },
    {
      "id": "wall_b",
      "op": "box",
      "size": [
        6,
        50,
        34
      ],
      "at": [
        94,
        0,
        6
      ]
    },
    {
      "id": "top",
      "op": "box",
      "size": [
        100,
        50,
        6
      ],
      "at": [
        0,
        0,
        40
      ]
    },
    {
      "id": "frame",
      "op": "fuse",
      "base": "base",
      "tools": [
        "wall_a",
        "wall_b",
        "top"
      ]
    },
    {
      "id": "hole_a",
      "op": "cylinder",
      "radius": 6,
      "height": 10,
      "at": [
        25,
        15,
        38
      ]
    },
    {
      "id": "hole_b",
      "op": "cylinder",
      "radius": 6,
      "height": 10,
      "at": [
        50,
        15,
        38
      ]
    },
    {
      "id": "hole_c",
      "op": "cylinder",
      "radius": 6,
      "height": 10,
      "at": [
        75,
        15,
        38
      ]
    },
    {
      "id": "hole_d",
      "op": "cylinder",
      "radius": 6,
      "height": 10,
      "at": [
        25,
        35,
        38
      ]
    },
    {
      "id": "hole_e",
      "op": "cylinder",
      "radius": 6,
      "height": 10,
      "at": [
        50,
        35,
        38
      ]
    },
    {
      "id": "hole_f",
      "op": "cylinder",
      "radius": 6,
      "height": 10,
      "at": [
        75,
        35,
        38
      ]
    },
    {
      "id": "rack",
      "op": "cut",
      "base": "frame",
      "tools": [
        "hole_a",
        "hole_b",
        "hole_c",
        "hole_d",
        "hole_e",
        "hole_f"
      ]
    }
  ],
  "result": "rack"
}
```

**Measured by `kern measure docs/cookbook/vial_rack.json --json`:**

```json
{"ok":true,"result":"rack","volume":76328.49592094755,"area":30015.999999999993,"center":[50.00000000000001,24.999999999999996,21.933162764462384],"inertia":[40723717.26840167,117809207.64336842,109697902.48573333,-9.313225746154802e-10,7.275166443612909e-10,-5.218795161768649e-10],"bbox":{"min":[0.0,0.0,0.0],"max":[100.0,50.0,46.0],"size":[100.0,50.0,46.0]}}
```

Volume **76328.4959 mm³**, surface area **30016.0000 mm²**, bounding box **100 × 50 × 46 mm** (min [0.0, 0.0, 0.0], max [100.0, 50.0, 46.0]), centroid [50.00000000000011, 25.000000000000036, 21.9331627644624].

**Rule file** (`docs/cookbook/vial_rack.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 75946.85,
      "max": 76710.14
    },
    {
      "type": "size",
      "axis": "x",
      "min": 99.95,
      "max": 100.05
    },
    {
      "type": "size",
      "axis": "y",
      "min": 49.95,
      "max": 50.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 45.95,
      "max": 46.05
    }
  ]
}
```

**Independent volume check (hand formula + FreeCAD 1.1).**

- **Hand formula:** 100·50·6 + 2·6·50·34 + 100·50·6 − 6·π·6²·6 = **76328.4959 mm³** (hand − kern = 0.000000 mm³, 0.00000%).
- **FreeCAD 1.1 independent rebuild:** **76328.4959 mm³** (FreeCAD − kern = 0.000000 mm³, 0.00000%; valid solid, 1 solid).

### 27. Desk cable grommet (`desk_cable_grommet`)

**Purpose.** Ø48 × 8 mm desk cable grommet with a Ø18 centre hole, a radial 8 mm cable slot from the centre hole through the rim (cut with the `slot` operation) so a cable can be slipped in, and two Ø4 fixing holes. Print flat; the slot opens through the edge as intended.

**Files.** `docs/cookbook/desk_cable_grommet.json` and `docs/cookbook/desk_cable_grommet.rules.json`

**Recipe** (`docs/cookbook/desk_cable_grommet.json`):

```json
{
  "ops": [
    {
      "id": "disc",
      "op": "cylinder",
      "radius": 24,
      "height": 8
    },
    {
      "id": "bore",
      "op": "cylinder",
      "radius": 9,
      "height": 14,
      "at": [
        0,
        0,
        -2
      ]
    },
    {
      "id": "screw_a",
      "op": "cylinder",
      "radius": 2,
      "height": 12,
      "at": [
        -15,
        11,
        -2
      ]
    },
    {
      "id": "screw_b",
      "op": "cylinder",
      "radius": 2,
      "height": 12,
      "at": [
        -15,
        -11,
        -2
      ]
    },
    {
      "id": "body",
      "op": "cut",
      "base": "disc",
      "tools": [
        "bore",
        "screw_a",
        "screw_b"
      ]
    },
    {
      "id": "grommet",
      "op": "slot",
      "base": "body",
      "to": [
        21,
        0,
        8
      ],
      "width": 8,
      "from": [
        10,
        0,
        8
      ]
    }
  ],
  "result": "grommet"
}
```

**Measured by `kern measure docs/cookbook/desk_cable_grommet.json --json`:**

```json
{"ok":true,"result":"grommet","volume":11286.576022056228,"area":4832.338795978997,"center":[-1.1021099239350096,-4.2525883586659683e-16,4.0],"inertia":[2074078.8982434114,1776021.505509661,3729710.259517806,-1.6828363707367492e-10,-4.344905967169007e-12,5.872635711057228e-12],"bbox":{"min":[-24.0,-24.0,0.0],"max":[23.833333333333336,24.0,8.0],"size":[47.833333333333336,48.0,8.0]}}
```

Volume **11286.5760 mm³**, surface area **4832.3388 mm²**, bounding box **47.8333 × 48 × 8 mm** (min [-24.0, -24.0, 0.0], max [23.833333333333336, 24.0, 8.0]), centroid [-1.1021099239350098, -1.4574007476405218e-15, 4.000000000000006].

**Rule file** (`docs/cookbook/desk_cable_grommet.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 11230.14,
      "max": 11343.01
    },
    {
      "type": "size",
      "axis": "x",
      "min": 47.783,
      "max": 47.883
    },
    {
      "type": "size",
      "axis": "y",
      "min": 47.95,
      "max": 48.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 7.95,
      "max": 8.05
    }
  ]
}
```

**Independent volume check (FreeCAD 1.1 only).**

- **Hand formula:** none written; this part's clipped cylindrical/slot
  booleans are checked by an independent OCCT rebuild instead.
- **FreeCAD 1.1 independent rebuild:** **11286.5760 mm³** (FreeCAD − kern = 0.000000 mm³, 0.00000%; valid solid, 1 solid).

## Stands, funnel and planter

### 28. Phone stand (`phone_stand`)

**Purpose.** 80 × 90 mm phone stand: 6 mm base, 72 mm tall triangular back support (the face leans back 15.5° from vertical) and a 10 mm wide × 14 mm front lip. Print flat on the base; the back brace has no overhang beyond 16° from vertical.

**Files.** `docs/cookbook/phone_stand.json` and `docs/cookbook/phone_stand.rules.json`

**Recipe** (`docs/cookbook/phone_stand.json`):

```json
{
  "ops": [
    {
      "id": "base",
      "op": "box",
      "size": [
        80,
        90,
        6
      ]
    },
    {
      "id": "back",
      "op": "prism",
      "vector": [
        0,
        90,
        0
      ],
      "polygon": [
        [
          0,
          0,
          6
        ],
        [
          20,
          0,
          6
        ],
        [
          0,
          0,
          78
        ]
      ]
    },
    {
      "id": "lip",
      "op": "box",
      "size": [
        10,
        90,
        14
      ],
      "at": [
        66,
        0,
        6
      ]
    },
    {
      "id": "stand",
      "op": "fuse",
      "base": "base",
      "tools": [
        "back",
        "lip"
      ]
    }
  ],
  "result": "stand"
}
```

**Measured by `kern measure docs/cookbook/phone_stand.json --json`:**

```json
{"ok":true,"result":"stand","volume":120600.00000000012,"area":32085.35500921699,"center":[25.32835820895522,45.00000000000001,18.552238805970166],"inertia":[119732220.89552253,121060817.91044787,164138597.0149255,1.8885297756798477e-8,29487868.656716432,-2.9034208186666415e-8],"bbox":{"min":[-1.0658141036401503e-14,0.0,0.0],"max":[80.0,90.0,78.00000000000004],"size":[80.00000000000001,90.0,78.00000000000004]}}
```

Volume **120600.0000 mm³**, surface area **32085.3550 mm²**, bounding box **80 × 90 × 78 mm** (min [-1.0658141036401503e-14, 0.0, 0.0], max [80.0, 90.0, 78.00000000000004]), centroid [25.328358208955226, 45.0, 18.552238805970145].

**Rule file** (`docs/cookbook/phone_stand.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 119997.0,
      "max": 121203.0
    },
    {
      "type": "size",
      "axis": "x",
      "min": 79.95,
      "max": 80.05
    },
    {
      "type": "size",
      "axis": "y",
      "min": 89.95,
      "max": 90.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 77.95,
      "max": 78.05
    }
  ]
}
```

**Independent volume check (hand formula + FreeCAD 1.1).**

- **Hand formula:** 80·90·6 + ½·20·72·90 + 10·90·14 = **120600.0000 mm³** (hand − kern = 0.000000 mm³, 0.00000%).
- **FreeCAD 1.1 independent rebuild:** **120600.0000 mm³** (FreeCAD − kern = 0.000000 mm³, 0.00000%; valid solid, 1 solid).

### 29. Funnel (`funnel`)

**Purpose.** Revolved funnel with a 60 mm mouth, 30 mm height, a 3 mm long outlet spout with a Ø8.8 bore and a 1.6 mm radial wall through the cone. Print spout-down; the cone wall flares outward at about 42° from vertical.

**Files.** `docs/cookbook/funnel.json` and `docs/cookbook/funnel.rules.json`

**Recipe** (`docs/cookbook/funnel.json`):

```json
{
  "ops": [
    {
      "id": "funnel",
      "op": "revolve",
      "angle_deg": 360,
      "at": [
        0,
        0,
        0
      ],
      "dir": [
        0,
        0,
        1
      ],
      "polygon": [
        [
          4.4,
          0,
          0
        ],
        [
          6,
          0,
          0
        ],
        [
          6,
          0,
          3
        ],
        [
          30,
          0,
          30
        ],
        [
          28.4,
          0,
          30
        ],
        [
          4.4,
          0,
          3
        ]
      ]
    }
  ],
  "result": "funnel"
}
```

**Measured by `kern measure docs/cookbook/funnel.json --json`:**

```json
{"ok":true,"result":"funnel","volume":4825.486315913911,"area":8349.929538563216,"center":[7.988788245933507e-15,1.0599124798102441e-14,19.05000000000002],"inertia":[1318042.9833013592,1318042.9833013604,2060791.4880194631,3.240422062622543e-10,-1.7992887388351622e-10,1.0382062937217785e-10],"bbox":{"min":[-30.0,-30.0,0.0],"max":[30.0,30.0,30.0],"size":[60.0,60.0,30.0]}}
```

Volume **4825.4863 mm³**, surface area **8349.9295 mm²**, bounding box **60 × 60 × 30 mm** (min [-30.0, -30.0, 0.0], max [30.0, 30.0, 30.0]), centroid [5.973577042933537e-16, -8.986780134012848e-16, 19.05000000000002].

**Rule file** (`docs/cookbook/funnel.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 4801.36,
      "max": 4849.61
    },
    {
      "type": "size",
      "axis": "x",
      "min": 59.95,
      "max": 60.05
    },
    {
      "type": "size",
      "axis": "y",
      "min": 59.95,
      "max": 60.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 29.95,
      "max": 30.05
    }
  ]
}
```

**Independent volume check (hand formula + FreeCAD 1.1).**

- **Hand formula:** π·[(27/3)(30² + 30·6 + 6²) − (27/3)(28.4² + 28.4·4.4 + 4.4²) + 3·(6² − 4.4²)] = π·1536 = **4825.4863 mm³** (hand − kern = 0.000000 mm³, 0.00000%).
- **FreeCAD 1.1 independent rebuild:** **4825.4863 mm³** (FreeCAD − kern = 0.000000 mm³, 0.00000%; valid solid, 1 solid).

### 30. Cone planter (`cone_planter`)

**Purpose.** Tapered round planter: Ø60 top, Ø40 base, 40 mm tall, with a 4 mm floor, a 3–4 mm wall and a Ø8 drainage hole. Print base-down and open-top-up; the outer taper is only 14° from vertical and the inner bowl opens upward, so no supports are needed.

**Files.** `docs/cookbook/cone_planter.json` and `docs/cookbook/cone_planter.rules.json`

**Recipe** (`docs/cookbook/cone_planter.json`):

```json
{
  "ops": [
    {
      "id": "pot",
      "op": "revolve",
      "angle_deg": 360,
      "at": [
        0,
        0,
        0
      ],
      "dir": [
        0,
        0,
        1
      ],
      "polygon": [
        [
          4,
          0,
          0
        ],
        [
          20,
          0,
          0
        ],
        [
          30,
          0,
          40
        ],
        [
          27,
          0,
          40
        ],
        [
          17,
          0,
          4
        ],
        [
          4,
          0,
          4
        ]
      ]
    }
  ],
  "result": "pot"
}
```

**Measured by `kern measure docs/cookbook/cone_planter.json --json`:**

```json
{"ok":true,"result":"pot","volume":23704.363768886167,"area":14343.03073795334,"center":[-4.686731717372535e-15,-2.9941159159337295e-15,17.992224774695174],"inertia":[9592923.991340812,9592923.99134082,11891022.441616975,6.996632041095244e-10,-1.7927560701395984e-10,7.08924724823068e-10],"bbox":{"min":[-30.0,-30.0,0.0],"max":[30.0,30.0,40.0],"size":[60.0,60.0,40.0]}}
```

Volume **23704.3638 mm³**, surface area **14343.0307 mm²**, bounding box **60 × 60 × 40 mm** (min [-30.0, -30.0, 0.0], max [30.0, 30.0, 40.00000000000001]), centroid [9.678250199038275e-16, 2.452963349532517e-15, 17.99222477469517].

**Rule file** (`docs/cookbook/cone_planter.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 23585.84,
      "max": 23822.89
    },
    {
      "type": "size",
      "axis": "x",
      "min": 59.95,
      "max": 60.05
    },
    {
      "type": "size",
      "axis": "y",
      "min": 59.95,
      "max": 60.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 39.95,
      "max": 40.05
    }
  ]
}
```

**Independent volume check (hand formula + FreeCAD 1.1).**

- **Hand formula:** π·[40/3·(30² + 30·20 + 20²) − 36/3·(27² + 27·17 + 17²) − 4²·4] = **23704.3638 mm³** (hand − kern = 0.000000 mm³, 0.00000%).
- **FreeCAD 1.1 independent rebuild:** **23704.3638 mm³** (FreeCAD − kern = 0.000000 mm³, 0.00000%; valid solid, 1 solid).

## Lofts and sweeps

### 31. Transition hopper (`transition_hopper`)

**Purpose.** Rectangular transition hopper: 80 × 60 mm base tapering uniformly over 50 mm to a 40 × 30 mm top. Print base-down; all four walls lean inward as they rise (15–22° from vertical), so no supports are needed.

**Files.** `docs/cookbook/transition_hopper.json` and `docs/cookbook/transition_hopper.rules.json`

**Recipe** (`docs/cookbook/transition_hopper.json`):

```json
{
  "ops": [
    {
      "id": "hopper",
      "op": "loft",
      "sections": [
        [
          [
            -40,
            -30,
            0
          ],
          [
            40,
            -30,
            0
          ],
          [
            40,
            30,
            0
          ],
          [
            -40,
            30,
            0
          ]
        ],
        [
          [
            -20,
            -15,
            50
          ],
          [
            20,
            -15,
            50
          ],
          [
            20,
            15,
            50
          ],
          [
            -20,
            15,
            50
          ]
        ]
      ]
    }
  ],
  "result": "hopper"
}
```

**Measured by `kern measure docs/cookbook/transition_hopper.json --json`:**

```json
{"ok":true,"result":"hopper","volume":140000.0,"area":17110.83223176738,"center":[0.0,9.037161891838657e-16,19.64285714285714],"inertia":[53882142.8571429,75582142.8571429,77500000.00000007,-1.7826762288564169e-10,4.656612873077393e-10,-9.369203012627688e-10],"bbox":{"min":[-40.0,-30.0,0.0],"max":[40.0,30.0,50.0],"size":[80.0,60.0,50.0]}}
```

Volume **140000.0000 mm³**, surface area **17110.8322 mm²**, bounding box **80 × 60 × 50 mm** (min [-40.0, -30.0, 0.0], max [40.0, 30.0, 50.0]), centroid [0.0, -2.0605382479642115e-16, 19.64285714285713].

**Rule file** (`docs/cookbook/transition_hopper.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 139300.0,
      "max": 140700.0
    },
    {
      "type": "size",
      "axis": "x",
      "min": 79.95,
      "max": 80.05
    },
    {
      "type": "size",
      "axis": "y",
      "min": 59.95,
      "max": 60.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 49.95,
      "max": 50.05
    }
  ]
}
```

**Independent volume check (hand formula).**

- **Hand formula:** 50/3·(80·60 + 40·30 + √((80·60)·(40·30))) = 50/3·(4800 + 1200 + 2400) = **140000.0000 mm³** (hand − kern = 0.000000 mm³, 0.00000%).

### 32. Post cap (`post_cap`)

**Purpose.** Octagonal post cap for a 48 mm square post: 48 × 48 mm base with 10 mm corner chamfers tapering uniformly over 40 mm to a 24 × 24 mm top with 7 mm corner chamfers. Print base-down; the eight faces lean inward, so no supports are needed.

**Files.** `docs/cookbook/post_cap.json` and `docs/cookbook/post_cap.rules.json`

**Recipe** (`docs/cookbook/post_cap.json`):

```json
{
  "ops": [
    {
      "id": "cap",
      "op": "loft",
      "sections": [
        [
          [
            24,
            -14,
            0
          ],
          [
            24,
            14,
            0
          ],
          [
            14,
            24,
            0
          ],
          [
            -14,
            24,
            0
          ],
          [
            -24,
            14,
            0
          ],
          [
            -24,
            -14,
            0
          ],
          [
            -14,
            -24,
            0
          ],
          [
            14,
            -24,
            0
          ]
        ],
        [
          [
            12,
            -7,
            40
          ],
          [
            12,
            7,
            40
          ],
          [
            7,
            12,
            40
          ],
          [
            -7,
            12,
            40
          ],
          [
            -12,
            7,
            40
          ],
          [
            -12,
            -7,
            40
          ],
          [
            -7,
            -12,
            40
          ],
          [
            7,
            -12,
            40
          ]
        ]
      ]
    }
  ],
  "result": "cap"
}
```

**Measured by `kern measure docs/cookbook/post_cap.json --json`:**

```json
{"ok":true,"result":"cap","volume":49093.333333333336,"area":7928.166436734231,"center":[-2.2230994883097107e-16,3.7051658138495174e-16,15.714285714285715],"inertia":[11346523.047619049,11346523.047619049,11030874.666666672,2.9103830456733704e-10,-1.1433647679431102e-11,1.548739549304758e-10],"bbox":{"min":[-24.0,-24.0,0.0],"max":[24.0,24.0,40.0],"size":[48.0,48.0,40.0]}}
```

Volume **49093.3333 mm³**, surface area **7928.1664 mm²**, bounding box **48 × 48 × 40 mm** (min [-24.0, -24.0, 0.0], max [24.0, 24.0, 40.0]), centroid [-4.446198976619423e-16, -2.9641326510796155e-16, 15.714285714285728].

**Rule file** (`docs/cookbook/post_cap.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 48847.87,
      "max": 49338.8
    },
    {
      "type": "size",
      "axis": "x",
      "min": 47.95,
      "max": 48.05
    },
    {
      "type": "size",
      "axis": "y",
      "min": 47.95,
      "max": 48.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 39.95,
      "max": 40.05
    }
  ]
}
```

**Independent volume check (hand formula).**

- **Hand formula:** 40/3·(2104 + 526 + √(2104·526)) with octagon areas 48² − 4·(10·10/2) = 2104 and 24² − 4·(5·5/2) = 526; the corner cuts scale by 1/2, so √(2104·526) = 1052, giving 40/3·3682 = **49093.3333 mm³** (hand − kern = 0.000000 mm³, 0.00000%).

### 33. Wedge block (`wedge_block`)

**Purpose.** Tapered wedge block: 80 × 40 mm base narrowing over 25 mm to an 80 × 4 mm top, with two mirrored 54° ramp faces. Print base-down for a clamp-ready flat bottom, or on one ramp face to use the other as a stop.

**Files.** `docs/cookbook/wedge_block.json` and `docs/cookbook/wedge_block.rules.json`

**Recipe** (`docs/cookbook/wedge_block.json`):

```json
{
  "ops": [
    {
      "id": "wedge",
      "op": "loft",
      "sections": [
        [
          [
            -40,
            -20,
            0
          ],
          [
            40,
            -20,
            0
          ],
          [
            40,
            20,
            0
          ],
          [
            -40,
            20,
            0
          ]
        ],
        [
          [
            -40,
            -2,
            25
          ],
          [
            40,
            -2,
            25
          ],
          [
            40,
            2,
            25
          ],
          [
            -40,
            2,
            25
          ]
        ]
      ]
    }
  ],
  "result": "wedge"
}
```

**Measured by `kern measure docs/cookbook/wedge_block.json --json`:**

```json
{"ok":true,"result":"wedge","volume":44000.00000000004,"area":9548.934976239798,"center":[1.3229013843969855e-15,7.092020113536041e-16,9.09090909090909],"inertia":[4742969.696969692,25246969.696969714,26429333.33333335,-4.885568338774959e-10,2.672260796481912e-10,-3.772931112498712e-10],"bbox":{"min":[-40.0,-20.0,0.0],"max":[40.0,20.0,25.0],"size":[80.0,40.0,25.0]}}
```

Volume **44000.0000 mm³**, surface area **9548.9350 mm²**, bounding box **80 × 40 × 25 mm** (min [-40.0, -20.0, 0.0], max [40.0, 20.0, 25.0]), centroid [0.0, 4.77513191551113e-17, 9.090909090909085].

**Rule file** (`docs/cookbook/wedge_block.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 43780.0,
      "max": 44220.0
    },
    {
      "type": "size",
      "axis": "x",
      "min": 79.95,
      "max": 80.05
    },
    {
      "type": "size",
      "axis": "y",
      "min": 39.95,
      "max": 40.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 24.95,
      "max": 25.05
    }
  ]
}
```

**Independent volume check (hand formula).**

- **Hand formula:** constant width times the mean depth over the height: 80 · 25 · (40 + 4)/2 = **44000.0000 mm³** (hand − kern = 0.000000 mm³, 0.00000%).

### 34. Elbow spout (`elbow_spout`)

**Purpose.** 30 × 30 mm square elbow duct: a 40 mm vertical leg turns through a sharp 90° mitre into a 60 mm horizontal leg. Print lying on the y = −15 face so the sweep runs in the build plane with no supports.

**Files.** `docs/cookbook/elbow_spout.json` and `docs/cookbook/elbow_spout.rules.json`

**Recipe** (`docs/cookbook/elbow_spout.json`):

```json
{
  "ops": [
    {
      "id": "spout",
      "op": "sweep",
      "profile": [
        [
          -15,
          -15,
          0
        ],
        [
          15,
          -15,
          0
        ],
        [
          15,
          15,
          0
        ],
        [
          -15,
          15,
          0
        ]
      ],
      "path": [
        [
          0,
          0,
          0
        ],
        [
          0,
          0,
          40
        ],
        [
          60,
          0,
          40
        ]
      ]
    }
  ],
  "result": "spout"
}
```

**Measured by `kern measure docs/cookbook/elbow_spout.json --json`:**

```json
{"ok":true,"result":"spout","volume":89999.99999999993,"area":13800.0,"center":[16.874999999999993,-7.262015063365847e-17,33.125],"inertia":[25746093.749999985,60867187.49999997,48621093.74999998,-2.1672561141550245e-10,-10441406.249999996,1.7361787580522092e-9],"bbox":{"min":[-15.0,-15.0,0.0],"max":[60.0,15.0,55.0],"size":[75.0,30.0,55.0]}}
```

Volume **90000.0000 mm³**, surface area **13800.0000 mm²**, bounding box **75 × 30 × 55 mm** (min [-15.0, -15.0, 0.0], max [60.0, 15.0, 55.0]), centroid [16.87500000000002, 3.917499041211022e-16, 33.125000000000014].

**Rule file** (`docs/cookbook/elbow_spout.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 89550.0,
      "max": 90450.0
    },
    {
      "type": "size",
      "axis": "x",
      "min": 74.95,
      "max": 75.05
    },
    {
      "type": "size",
      "axis": "y",
      "min": 29.95,
      "max": 30.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 54.95,
      "max": 55.05
    }
  ]
}
```

**Independent volume check (hand formula).**

- **Hand formula:** profile area times centre-line length, the mitre plane through the elbow passing through the profile centroid: (30·30)·(40 + 60) = **90000.0000 mm³** (hand − kern = 0.000000 mm³, 0.00000%).

### 35. Carry handle (`carry_handle`)

**Purpose.** U-shaped carry handle: a 10 × 10 mm bar with 40 mm legs set 50 mm apart, joined by a mitred horizontal grip; overall 60 × 10 × 45 mm. Print on the y = −5 face so the U lies flat in the build plane with no supports.

**Files.** `docs/cookbook/carry_handle.json` and `docs/cookbook/carry_handle.rules.json`

**Recipe** (`docs/cookbook/carry_handle.json`):

```json
{
  "ops": [
    {
      "id": "handle",
      "op": "sweep",
      "profile": [
        [
          -5,
          -5,
          0
        ],
        [
          5,
          -5,
          0
        ],
        [
          5,
          5,
          0
        ],
        [
          -5,
          5,
          0
        ]
      ],
      "path": [
        [
          0,
          0,
          0
        ],
        [
          0,
          0,
          40
        ],
        [
          50,
          0,
          40
        ],
        [
          50,
          0,
          0
        ]
      ]
    }
  ],
  "result": "handle"
}
```

**Measured by `kern measure docs/cookbook/carry_handle.json --json`:**

```json
{"ok":true,"result":"handle","volume":13000.0,"area":5399.999999999996,"center":[25.0,-1.4842604309079228e-15,27.884615384615387],"inertia":[2508493.5897435863,8633493.58974359,6341666.666666671,-6.82468248580648e-11,-9.626651612611914e-11,-1.9073485712848e-11],"bbox":{"min":[-5.0,-5.0,0.0],"max":[55.0,5.0,45.0],"size":[60.0,10.0,45.0]}}
```

Volume **13000.0000 mm³**, surface area **5400.0000 mm²**, bounding box **60 × 10 × 45 mm** (min [-5.0, -5.0, 0.0], max [55.0, 5.0, 45.0]), centroid [24.999999999999982, -1.4849830766759344e-15, 27.884615384615437].

**Rule file** (`docs/cookbook/carry_handle.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 12935.0,
      "max": 13065.0
    },
    {
      "type": "size",
      "axis": "x",
      "min": 59.95,
      "max": 60.05
    },
    {
      "type": "size",
      "axis": "y",
      "min": 9.95,
      "max": 10.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 44.95,
      "max": 45.05
    }
  ]
}
```

**Independent volume check (hand formula).**

- **Hand formula:** profile area times centre-line length with both 90° mitres through the profile centroid: (10·10)·(40 + 50 + 40) = **13000.0000 mm³** (hand − kern = 0.000000 mm³, 0.00000%).

### 36. Corner guard (`corner_guard`)

**Purpose.** 12 × 12 mm square corner guard bar bent around two 90° turns in different planes: 30 mm up, 40 mm along +X, then 30 mm along +Y. Print with supports under the horizontal run or sliced on its side; both mitres stay sharp and planar.

**Files.** `docs/cookbook/corner_guard.json` and `docs/cookbook/corner_guard.rules.json`

**Recipe** (`docs/cookbook/corner_guard.json`):

```json
{
  "ops": [
    {
      "id": "guard",
      "op": "sweep",
      "profile": [
        [
          -6,
          -6,
          0
        ],
        [
          6,
          -6,
          0
        ],
        [
          6,
          6,
          0
        ],
        [
          -6,
          6,
          0
        ]
      ],
      "path": [
        [
          0,
          0,
          0
        ],
        [
          0,
          0,
          30
        ],
        [
          40,
          0,
          30
        ],
        [
          40,
          30,
          30
        ]
      ]
    }
  ],
  "result": "guard"
}
```

**Measured by `kern measure docs/cookbook/corner_guard.json --json`:**

```json
{"ok":true,"result":"guard","volume":14400.000000000007,"area":5088.0,"center":[20.0,4.320000000000004,25.679999999999993],"inertia":[2296442.8800000018,5683261.440000004,5683261.440000003,-1244159.9999999998,-1244160.0000000019,-268738.5599999989],"bbox":{"min":[-6.0,-6.0,0.0],"max":[46.0,30.0,36.0],"size":[52.0,36.0,36.0]}}
```

Volume **14400.0000 mm³**, surface area **5088.0000 mm²**, bounding box **52 × 36 × 36 mm** (min [-6.0, -6.0, 0.0], max [46.0, 30.0, 36.0]), centroid [20.00000000000001, 4.319999999999996, 25.679999999999996].

**Rule file** (`docs/cookbook/corner_guard.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 14328.0,
      "max": 14472.0
    },
    {
      "type": "size",
      "axis": "x",
      "min": 51.95,
      "max": 52.05
    },
    {
      "type": "size",
      "axis": "y",
      "min": 35.95,
      "max": 36.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 35.95,
      "max": 36.05
    }
  ]
}
```

**Independent volume check (hand formula).**

- **Hand formula:** profile area times the three centre-line lengths, each bisector mitre plane passing through the path point and profile centroid: (12·12)·(30 + 40 + 30) = **14400.0000 mm³** (hand − kern = 0.000000 mm³, 0.00000%).

## Curved lofts and sweeps

### 37. Tapered post (`tapered_post`)

**Purpose.** Round tapered post: Ø28 base tapering over 30 mm to a Ø20 neck, then a straight Ø20 × 10 mm tenon, 40 mm overall. Built as a `loft` through three co-axial circle sections (two exact cone-frustum bands and a cylinder band in one solid). Print base-down; the 7.6° taper needs no support.

**Files.** `docs/cookbook/tapered_post.json` and `docs/cookbook/tapered_post.rules.json`

**Recipe** (`docs/cookbook/tapered_post.json`):

```json
{
  "params": {
    "base_r": 14,
    "neck_r": 10,
    "shoulder": 30,
    "height": 40
  },
  "ops": [
    {
      "id": "post",
      "op": "loft",
      "sections": [
        [
          [
            -14,
            0,
            0
          ],
          {
            "arc_through": [
              0,
              -14,
              0
            ]
          },
          [
            14,
            0,
            0
          ],
          {
            "arc_through": [
              0,
              14,
              0
            ]
          }
        ],
        [
          [
            -10,
            0,
            30
          ],
          {
            "arc_through": [
              0,
              -10,
              30
            ]
          },
          [
            10,
            0,
            30
          ],
          {
            "arc_through": [
              0,
              10,
              30
            ]
          }
        ],
        [
          [
            -10,
            0,
            "height"
          ],
          {
            "arc_through": [
              0,
              -10,
              "height"
            ]
          },
          [
            10,
            0,
            "height"
          ],
          {
            "arc_through": [
              0,
              10,
              "height"
            ]
          }
        ]
      ]
    }
  ],
  "result": "post"
}
```

**Measured by `kern measure docs/cookbook/tapered_post.json --json`:**

```json
{"ok":true,"result":"post","volume":16838.9366232413,"area":3840.1942844918226,"center":[3.8665101314209446e-16,3.9655563227606746e-16,17.388059701492534],"inertia":[2815967.106458894,2815967.106458895,1188678.129153463,6.191380741427113e-12,2.2002996439765912e-11,-3.1990426062727553e-12],"bbox":{"min":[-14.0,-14.0,0.0],"max":[14.0,14.0,40.0],"size":[28.0,28.0,40.0]}}
```

Volume **16838.9366 mm³**, surface area **3840.1943 mm²**, bounding box **28 × 28 × 40 mm**, centroid [-6.514071362533078e-18, -1.9542214087599232e-17, 17.388059701492555].

**Rule file** (`docs/cookbook/tapered_post.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 16754.7,
      "max": 16923.1
    },
    {
      "type": "size",
      "axis": "x",
      "min": 27.95,
      "max": 28.05
    },
    {
      "type": "size",
      "axis": "y",
      "min": 27.95,
      "max": 28.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 39.95,
      "max": 40.05
    }
  ]
}
```

**Independent volume check (hand formula).**

- **Hand formula:** π·30/3·(14² + 14·10 + 10²) + π·10²·10 = π·(4360 + 1000) = 5360π = **16838.9366 mm³** (hand − kern = 0.000000 mm³, 0.00000%).
- **FreeCAD 1.1 independent rebuild:** **16838.9366 mm³** (FreeCAD − kern = 0.000000 mm³, 0.00000%; valid solid, 1 solid).

### 38. Hollow elbow pipe (`elbow_pipe`)

**Purpose.** Hollow round pipe elbow: 3 mm wall, Ø24 outside and Ø18 bore, 30 mm vertical leg and 25 mm horizontal leg joined by a sharp 90° mitre. Built as a hollow round `sweep`; the mitre cut is an elliptical plane section of both cylinders and both end caps are annuli. Print vertical leg down or split at the mitre.

**Files.** `docs/cookbook/elbow_pipe.json` and `docs/cookbook/elbow_pipe.rules.json`

**Recipe** (`docs/cookbook/elbow_pipe.json`):

```json
{
  "ops": [
    {
      "id": "pipe",
      "op": "sweep",
      "profile": [
        [
          -12.0,
          0.0,
          0
        ],
        {
          "arc_through": [
            0.0,
            -12.0,
            0
          ]
        },
        [
          12.0,
          0.0,
          0
        ],
        {
          "arc_through": [
            0.0,
            12.0,
            0
          ]
        }
      ],
      "holes": [
        [
          [
            -9.0,
            0.0,
            0
          ],
          {
            "arc_through": [
              0.0,
              -9.0,
              0
            ]
          },
          [
            9.0,
            0.0,
            0
          ],
          {
            "arc_through": [
              0.0,
              9.0,
              0
            ]
          }
        ]
      ],
      "path": [
        [
          0,
          0,
          0
        ],
        [
          0,
          0,
          30
        ],
        [
          25,
          0,
          30
        ]
      ]
    }
  ],
  "result": "pipe"
}
```

**Measured by `kern measure docs/cookbook/elbow_pipe.json --json`:**

```json
{"ok":true,"result":"pipe","volume":10885.618544688637,"area":7652.9197041447405,"center":[4.147727272727267,-3.2040105623425907e-16,23.352272727272734],"inertia":[2190864.2721188143,2756101.6081605465,1789869.422319204,1.2703944740588318e-11,-300148.7215592257,-2.2702725634608797e-11],"bbox":{"min":[-12.0,-12.0,0.0],"max":[25.0,12.0,42.0],"size":[37.0,24.0,42.0]}}
```

Volume **10885.6185 mm³**, surface area **7652.9197 mm²**, bounding box **37 × 24 × 42 mm**, centroid [4.147727272727271, -8.815552057888925e-17, 23.35227272727271].

**Rule file** (`docs/cookbook/elbow_pipe.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 10831.2,
      "max": 10940.0
    },
    {
      "type": "size",
      "axis": "x",
      "min": 36.95,
      "max": 37.05
    },
    {
      "type": "size",
      "axis": "y",
      "min": 23.95,
      "max": 24.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 41.95,
      "max": 42.05
    }
  ]
}
```

**Independent volume check (hand formula).**

- **Hand formula:** π·(12² − 9²)·(30 + 25) = 3465π = **10885.6185 mm³** (hand − kern = 0.000000 mm³, 0.00000%).
- **FreeCAD 1.1 independent rebuild:** **10885.6185 mm³** (FreeCAD − kern = 0.000000 mm³, 0.00000%; valid solid, 1 solid).

### 39. Bent round handle (`bent_handle`)

**Purpose.** Round bar handle: Ø10 bar rising 20 mm, bending through a quarter circle of 15 mm centre-line radius (exact torus piece) and running 15 mm horizontally, with tangent joins and no seam step. Built as a round `sweep` whose path carries one `arc_through` arc. Print on its side or split at the bends.

**Files.** `docs/cookbook/bent_handle.json` and `docs/cookbook/bent_handle.rules.json`

**Recipe** (`docs/cookbook/bent_handle.json`):

```json
{
  "ops": [
    {
      "id": "handle",
      "op": "sweep",
      "profile": [
        [
          -5.0,
          0.0,
          0
        ],
        {
          "arc_through": [
            0.0,
            -5.0,
            0
          ]
        },
        [
          5.0,
          0.0,
          0
        ],
        {
          "arc_through": [
            0.0,
            5.0,
            0
          ]
        }
      ],
      "path": [
        [
          0,
          0,
          0
        ],
        [
          0,
          0,
          20
        ],
        {
          "arc_through": [
            4.3933982822,
            0,
            30.6066017178
          ]
        },
        [
          15,
          0,
          35
        ],
        [
          30,
          0,
          35
        ]
      ]
    }
  ],
  "result": "handle"
}
```

**Measured by `kern measure docs/cookbook/bent_handle.json --json`:**

```json
{"ok":true,"result":"handle","volume":4599.444397095325,"area":1996.8573915176185,"center":[7.849451965755222,5.954365579879984e-17,24.375708498567693],"inertia":[648092.1511265836,1061314.3065095132,470715.2103468819,3.34736297645806e-12,-368485.48673938925,8.166077802682907e-12],"bbox":{"min":[-5.0,-5.0,0.0],"max":[30.0,5.0,40.0],"size":[35.0,10.0,40.0]}}
```

Volume **4599.4444 mm³**, surface area **1996.8574 mm²**, bounding box **35 × 10 × 40 mm**, centroid [7.849451965755222, 5.954365579879984e-17, 24.375708498567693].

**Rule file** (`docs/cookbook/bent_handle.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 4576.4,
      "max": 4622.4
    },
    {
      "type": "size",
      "axis": "x",
      "min": 34.95,
      "max": 35.05
    },
    {
      "type": "size",
      "axis": "y",
      "min": 9.95,
      "max": 10.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 39.95,
      "max": 40.05
    }
  ]
}
```

**Independent volume check (hand formula).**

- **Hand formula:** π·5²·(20 + 15π/2 + 15) = 25π·58.5619449 = **4599.4444 mm³** (hand − kern = 0.000000 mm³, 0.00000%).
- **FreeCAD 1.1 independent rebuild:** **4599.4444 mm³** (FreeCAD − kern = 0.000000 mm³, 0.00000%; valid solid, 1 solid).

## Threads

### 40. Partially threaded bolt (`bolt`)

**Purpose.** Partially threaded bolt: Ø8 × 30 mm shaft with an ISO 60° V thread (depth 5H/8 = 0.676582 mm, pitch 1.25 mm, right-hand) over the first 22 mm; the top 8 mm stays a plain Ø8 shank. Print thread-up or lying down; the helical flank is a true B-spline surface, not a cosmetic groove.

**Files.** `docs/cookbook/bolt.json` and `docs/cookbook/bolt.rules.json`

**Recipe** (`docs/cookbook/bolt.json`):

```json
{
  "ops": [
    {
      "id": "shaft",
      "op": "cylinder",
      "radius": 4,
      "height": 30,
      "at": [
        0,
        0,
        0
      ],
      "dir": [
        0,
        0,
        1
      ]
    },
    {
      "id": "bolt",
      "op": "thread",
      "base": "shaft",
      "pitch": 1.25,
      "depth": 0.6765823467065926,
      "length": 22,
      "internal": false,
      "hand": "right",
      "profile": "iso"
    }
  ],
  "result": "bolt"
}
```

**Measured by `kern measure docs/cookbook/bolt.json --json`:**

```json
{"ok":true,"result":"bolt","volume":1397.650760370615,"area":1142.3378426111483,"center":[-0.0036061776327827584,-0.00028381271361603864,15.315711810716072],"inertia":[111984.82349247891,111986.29865459839,10483.748187504432,-0.11682203203974352,-23.24861393347994,17.304970294540404],"bbox":{"min":[-4.000000001468952,-4.0000000004385186,-6.169359311244638e-12],"max":[4.0,4.0,30.0],"size":[8.000000001468951,8.000000000438519,30.00000000000617]}}
```

Volume **1397.6508 mm³**, surface area **1142.3378 mm²**, bounding box **8 × 8 × 30 mm**, centroid [-0.0036061774655204984, -0.00028381228433547887, 15.315711810988482].

**Rule file** (`docs/cookbook/bolt.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 1390.66,
      "max": 1404.64
    },
    {
      "type": "size",
      "axis": "x",
      "min": 7.95,
      "max": 8.05
    },
    {
      "type": "size",
      "axis": "y",
      "min": 7.95,
      "max": 8.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 29.95,
      "max": 30.05
    }
  ]
}
```

**Independent volume check (hand formula).**

- **Hand formula:** π·4²·30 − (2π/√3)·0.6765823467065926²·(4 − 0.6765823467065926/3)·(22/1.25) = **1397.6508 mm³** (hand − kern = 0.000000 mm³, 0.00000%).

### 41. Fully threaded rod (`threaded_rod`)

**Purpose.** Fully threaded rod: Ø10 × 20 mm cylinder with an ISO 60° V thread (pitch 2 mm, depth 5H/8 = 1.0825317547305482 mm, right-hand) over its whole length. Print upright; both ends are exact planes and the crest surface keeps its exact cylinder radius.

**Files.** `docs/cookbook/threaded_rod.json` and `docs/cookbook/threaded_rod.rules.json`

**Recipe** (`docs/cookbook/threaded_rod.json`):

```json
{
  "ops": [
    {
      "id": "blank",
      "op": "cylinder",
      "radius": 5,
      "height": 20,
      "at": [
        0,
        0,
        0
      ],
      "dir": [
        0,
        0,
        1
      ]
    },
    {
      "id": "rod",
      "op": "thread",
      "base": "blank",
      "pitch": 2,
      "depth": 1.0825317547305482,
      "internal": false,
      "hand": "right",
      "profile": "iso"
    }
  ],
  "result": "rod"
}
```

**Measured by `kern measure docs/cookbook/threaded_rod.json --json`:**

```json
{"ok":true,"result":"rod","volume":1373.581522001602,"area":1074.6978047238133,"center":[9.903920058164238e-10,-1.2266294879029808e-15,9.999999999999906],"inertia":[53462.26250218774,53462.26250876711,15352.423539714568,-3.199527212137116e-13,-1.136889353559265e-13,-204.74248942133545],"bbox":{"min":[-5.000000000010602,-5.00000000126037,-7.70333372256418e-12],"max":[5.000000000010603,5.000000001260364,20.0000000000106],"size":[10.000000000021206,10.000000002520734,20.000000000018304]}}
```

Volume **1373.5815 mm³**, surface area **1074.6978 mm²**, bounding box **10 × 10 × 20 mm**, centroid [9.9039226602625e-10, -8.861789942153156e-16, 10.000000000305898].

**Rule file** (`docs/cookbook/threaded_rod.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 1366.71,
      "max": 1380.45
    },
    {
      "type": "size",
      "axis": "x",
      "min": 9.95,
      "max": 10.05
    },
    {
      "type": "size",
      "axis": "y",
      "min": 9.95,
      "max": 10.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 19.95,
      "max": 20.05
    }
  ]
}
```

**Independent volume check (hand formula).**

- **Hand formula:** π·5²·20 − (2π/√3)·1.0825317547305482²·(5 − 1.0825317547305482/3)·(20/2) = **1373.5815 mm³** (hand − kern = 0.000000 mm³, 0.00000%).

### 42. Threaded nut (`nut`)

**Purpose.** Threaded nut: Ø12 × 6 mm ring with a Ø6 bore, revolved from a rectangle, with an ISO 60° V internal thread (M6×1 pitch, depth 5H/8 = 0.5412658773652741 mm, right-hand) over the full height. Print flat; the outer wall and both end faces are exact.

**Files.** `docs/cookbook/nut.json` and `docs/cookbook/nut.rules.json`

**Recipe** (`docs/cookbook/nut.json`):

```json
{
  "ops": [
    {
      "id": "blank",
      "op": "revolve",
      "angle_deg": 360,
      "at": [
        0,
        0,
        0
      ],
      "dir": [
        0,
        0,
        1
      ],
      "polygon": [
        [
          3,
          0,
          0
        ],
        [
          6,
          0,
          0
        ],
        [
          6,
          0,
          6
        ],
        [
          3,
          0,
          6
        ]
      ]
    },
    {
      "id": "nut",
      "op": "thread",
      "base": "blank",
      "pitch": 1,
      "depth": 0.5412658773652741,
      "internal": true,
      "hand": "right",
      "profile": "iso"
    }
  ],
  "result": "nut"
}
```

**Measured by `kern measure docs/cookbook/nut.json --json`:**

```json
{"ok":true,"result":"nut","volume":488.65760907325426,"area":585.7541012566132,"center":[-3.029315193936088e-10,3.9372716309413035e-16,3.000000000000002],"inertia":[7088.457589371711,7088.457588843859,11244.969523822409,-9.231778216635065e-14,3.0926515184485274e-20,-7.5004953519255295],"bbox":{"min":[-6.0,-6.0,-5.4559162548245886e-12],"max":[6.0,6.0,6.000000000005878],"size":[12.0,12.0,6.000000000011334]}}
```

Volume **488.6576 mm³**, surface area **585.7541 mm²**, bounding box **12 × 12 × 6 mm**, centroid [-3.029317066052178e-10, 3.3679684090729653e-16, 2.999999999972121].

**Rule file** (`docs/cookbook/nut.rules.json`) — `kern check` reports `OK 6 checks` and exits 0:

```json
{
  "rules": [
    {
      "type": "valid"
    },
    {
      "type": "solids",
      "count": 1
    },
    {
      "type": "volume",
      "min": 486.21,
      "max": 491.1
    },
    {
      "type": "size",
      "axis": "x",
      "min": 11.95,
      "max": 12.05
    },
    {
      "type": "size",
      "axis": "y",
      "min": 11.95,
      "max": 12.05
    },
    {
      "type": "size",
      "axis": "z",
      "min": 5.95,
      "max": 6.05
    }
  ]
}
```

**Independent volume check (hand formula).**

- **Hand formula:** π·(6² − 3²)·6 − (2π/√3)·0.5412658773652741²·(3 + 0.5412658773652741/3)·6 = **488.6576 mm³** (hand − kern = 0.000000 mm³, 0.00000%).

## Known refusals

These are real recipes tried during this cookbook work that the kernel
refused. Each was run with `kern build RECIPE.json --json` (or the same
recipe through `kern measure --json`) and exited 1 with code
`NOT_IMPLEMENTED`; none is quietly approximated. The files below are
reproduced exactly as tested and are not part of `docs/cookbook/`.

### Refusal 1: Diamond knurl on the knob

The knob cap was given a true diamond knurl (`knurl` operation) instead of a plain grip. Error code: `NOT_IMPLEMENTED`.

```json
{
  "ops": [
    {
      "id": "cap",
      "op": "cylinder",
      "radius": 14,
      "height": 10
    },
    {
      "id": "knurl",
      "op": "knurl",
      "base": "cap",
      "pitch": 2,
      "depth": 0.5
    }
  ],
  "result": "knurl"
}
```

```json
{"ok":false,"error":{"op":"knurl","code":"NOT_IMPLEMENTED","message":"the 'knurl' operation is not built yet: a true diamond knurl needs a swept pattern of crossing grooves, which this kernel does not make. Use a 'polar' pattern of small V-grooves (pitch 2 mm, depth 0.5 mm) or leave the grip plain for a printable part."}}
```

### Refusal 2: Polar pattern of an involute gear

A two-gear pair was attempted by rotating one `gear` tool with a `polar` pattern instead of writing two gear ops. Error code: `NOT_IMPLEMENTED`.

```json
{
  "ops": [
    {
      "id": "g",
      "op": "gear",
      "module": 1,
      "teeth": 12,
      "thickness": 4
    },
    {
      "id": "pair",
      "op": "polar",
      "base": "g",
      "tool": "g",
      "count": 2,
      "angle_deg": 360,
      "at": [
        0,
        0,
        0
      ],
      "dir": [
        0,
        0,
        1
      ],
      "mode": "fuse"
    }
  ],
  "result": "pair"
}
```

```json
{"ok":false,"error":{"op":"g","code":"NOT_IMPLEMENTED","message":"the pattern cannot rotate or mirror a 'gear' tool: a rotated gear needs a frame whose X axis fixes the tooth phase, which a pattern placement does not carry. Pattern a cylinder or prism instead, or write the gears out as separate operations."}}
```

### Refusal 3: Shelling the enclosure after a rim fillet

The enclosure box was tried with a 4 mm fillet around its top rim and then an inward 2.5 mm shell with the top open. Error code: `NOT_IMPLEMENTED`.

```json
{
  "ops": [
    {
      "id": "body",
      "op": "box",
      "size": [
        90,
        64,
        35
      ]
    },
    {
      "id": "soft",
      "op": "fillet",
      "base": "body",
      "radius": 4,
      "edges": [
        {
          "near": [
            45,
            0,
            35
          ]
        },
        {
          "near": [
            90,
            32,
            35
          ]
        },
        {
          "near": [
            45,
            64,
            35
          ]
        },
        {
          "near": [
            0,
            32,
            35
          ]
        }
      ]
    },
    {
      "id": "shell",
      "op": "shell",
      "base": "soft",
      "thickness": 2.5,
      "open_faces": [
        {
          "near": [
            45,
            32,
            35
          ]
        }
      ]
    }
  ],
  "result": "shell"
}
```

```json
{"ok":false,"error":{"op":"shell","code":"NOT_IMPLEMENTED","message":"'shell' (shell) cannot be built by this kernel yet: shelling this solid is only built when it is a prism: every side face must be a plane or a cylinder parallel to one axis, with two planar ends. A rounded rim (a fillet round an end) is not such a prism: its blend faces are not parallel to the ends, and offsetting the blend is not derived yet."}}
```

### Not a refusal, but not used: `gear` op with a fused hub and cut keyway

The first draft of `gear_hub_keyway` used the `gear` operation (module 2,
24 teeth, 8 mm thick) fused to a Ø20 hub and cut by a Ø8 bore and a keyway
box. That recipe did not finish within a 45-second `kern measure` timeout
in this environment, so it was replaced by the straight-flank 16-tooth
gear blank above, which builds in under a second. This was a timeout, not
a refusal; no error code was returned. The timed-out draft is kept here
for reference, not as a working cookbook recipe:

```json
{
  "ops": [
    {
      "id": "gear",
      "op": "gear",
      "module": 2,
      "teeth": 24,
      "thickness": 8,
      "pressure_angle_deg": 20
    },
    {
      "id": "hub",
      "op": "cylinder",
      "radius": 10,
      "height": 8,
      "at": [
        0,
        0,
        6
      ]
    },
    {
      "id": "body",
      "op": "fuse",
      "base": "gear",
      "tools": [
        "hub"
      ]
    },
    {
      "id": "bore",
      "op": "cylinder",
      "radius": 4,
      "height": 16,
      "at": [
        0,
        0,
        -1
      ]
    },
    {
      "id": "keyway",
      "op": "box",
      "size": [
        5.4,
        3,
        16
      ],
      "at": [
        0,
        -1.5,
        -1
      ]
    },
    {
      "id": "part",
      "op": "cut",
      "base": "body",
      "tools": [
        "bore",
        "keyway"
      ]
    }
  ],
  "result": "part"
}
```

