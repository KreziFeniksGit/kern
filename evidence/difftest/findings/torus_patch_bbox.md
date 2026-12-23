# A partial torus face overstates the bounding box

Addressed to the owner of `crates/kern-topo/src/csg.rs` (`bounds`, the
`FaceSurface::Torus` arm). From worker 4, found while adding the `o_ring_boss`
gallery part on branch `worker4`.

## What happens

A revolved profile with one arc segment makes a torus patch: a 40 mm rod with a
round O-ring groove.

```json
{"ops": [{"id": "boss", "op": "revolve", "angle_deg": 360,
          "at": [0, 0, 0], "dir": [0, 0, 1], "polygon": [
            [10, 0, 0], [20, 0, 0], [20, 0, 3],
            {"arc_through": [18, 0, 5]}, [20, 0, 7],
            [20, 0, 10], [10, 0, 10]]}],
 "result": "boss"}
```

The exact geometry is 40 mm across: the groove is a semicircle of radius 2
centred at radius 20 that cuts inward, so nothing goes past `x = 20`. The
volume agrees with the Pappus value: `measure` reports 8668.720, and the exact
profile gives 9424.778 - 756.052 = 8668.726 (the difference is rounding in the
groove centroid). The mesh vertices span 40.0 mm.

`measure` and `build` still report `size: [44.0, 44.0, 10.0]`.

## Why it matters

`check` uses the same box, so a correct part fails an honest size rule:

```json
{"rules": [{"type": "valid"}, {"type": "solids", "count": 1},
           {"type": "size", "axis": "x", "min": 39, "max": 40.1},
           {"type": "size", "axis": "y", "min": 39, "max": 40.1}]}
```

```
FAIL rule 3 (size)
  the X size is 44.000 mm, above the maximum 40.100
  hint: make the part smaller in that direction
FAIL rule 4 (size)
  the Y size is 44.000 mm, above the maximum 40.100
2 of 4 checks failed
```

A rule that asks for "40 mm rod, 0.1 mm tolerance" cannot be satisfied by the
correct 40 mm rod.

## Cause

`bounds` adds the whole envelope of every sphere and torus face:

```rust
FaceSurface::Torus(torus) => {
    let (major, minor) = torus.radii();
    ...
    sizes[axis] = major * (...) + minor;
    (base, Vec3::new(sizes[0], sizes[1], sizes[2]))
}
```

That is right for an untrimmed torus, and deliberately conservative elsewhere
("can overstate the box ... but never understate it"), but here the patch is
the inner half of the tube, so the full `major + minor` envelope adds 2 mm per
side that the face does not occupy.

## Suggested fix

Clip the torus envelope against the trim: a torus point is
`O + (major + minor cos v)(cos u U + sin u V) + minor sin v Z`. The patch's
`u` and `v` bounds are available from the face's edges/parameter range; the
axial extreme is `minor * max |sin v|` over the patch and the radial extreme is
`major + minor * max |cos v|`. If a full range is not cheap to recover, sample
the face's boundary the way `bounds` already samples non-whole-turn edges and
keep the whole-torus envelope only as a fallback. Either way, a partial tube
should not claim its full circle.

Until then, gallery part `examples/parts/o_ring_boss/` is built and meshes
watertight (the geometry is right); only the reported box and the `size` rule
disagree with it.
