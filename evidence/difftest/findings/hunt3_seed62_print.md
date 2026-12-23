# Hunt 3: 300 printable parts, and the elbow volume OpenCASCADE gets wrong

`python evidence/difftest/parts_run.py --kern target/release/kern.exe
--seed 62 --n 300 --jobs 3 --timeout 60 --groups print --tag item3a`

Totals: **296 OK, 3 REFUSED, 1 MINOR, 0 WRONG, 0 CRASH, 0 HANG, 0
ROUNDTRIP.** The three refusals are the same `fluted_knob` drilling cut
(`p62_00003`, `p62_00130`, `p62_00287`): `csg.rs` answers `NOT_IMPLEMENTED`
because the boundary left on the plane face has an open trace, which is a
clean refusal and belongs to worker 3.

## The one MINOR is OpenCASCADE, not kern

`p62_00199` is an elbow flange: a foot r29 h7.5, a riser r17.5 h37 stacked on
it, an arm r15.5 along +x from `(-1, 0, 28.5)`, then a vertical bore r15.5 and
a horizontal bore r14. The run compares kern's STEP with OCCT's build and
calls a 0.958 mm^3 volume difference (4.1e-5) and a 0.00062 centre shift
`MINOR`. Measuring the uncut fuse alone gives kern 70849.7862 and OCCT
70849.4724; the cuts add the rest.

The fuse has a closed form. Only the arm and riser overlap (the foot touches
the riser in a plane and never reaches the arm), so the union is the three
cylinder volumes minus the arm/riser lens. At a fixed x the lens is the disk
of radius 15.5 about `(y, z) = (0, 28.5)` clipped to
`|y| <= sqrt(17.5^2 - x^2)`, whose area is

    A(x) = 2 (a sqrt(r^2 - a^2) + r^2 asin(a/r)),  a = sqrt(R^2 - x^2),

or the whole disk once `a >= r`. Integrating from `x = -1` (the arm's flat
end) to `x = R` gives an intersection of **12490.3849967 mm^3** and a union of
**70849.7849177 mm^3**. A 400 000-step Simpson rule and a 40-million-point
Monte Carlo of the same membership test agree. Kern measures 70849.7849120
(8e-11 relative); **OCCT is 0.3125 mm^3 low**. Kern is right and the harness
class cannot say `OCCT_WRONG` because this family has no stored closed form.

`hunt3_tee_exact.json` is the replayable fuse with the exact volume in
`expected_volume`. Replaying it still reports `MINOR`, because OCCT's 4.4e-6
miss is under the harness's 1e-5 closed-form bar; the exact integral is what
says which side is loose. `crates/kern-topo/tests/cylinder_tee_volume.rs` pins
kern's union volume to 1e-8 relative, with the integral and its value in the
test's header.

## The other passes

- `evidence/printable/check.py` at the CLI default 0.05 mm over 249 parts:
  **no broken STL**; every complaint is the 0.1 % mesh-volume bar added in
  `fef1faf` after the recorded 0.05 mm baseline (mesh coarse: 0.104 % to
  1.8 %). At the **0.005 mm** deflection that checker's own doc names for
  shipped parts: **30/30 examples and 50/50 benchmark parts PASS**, 232 s.
- `evidence/difftest/checks_fuzz.py --seed 60 --tag _print`: **489/489 OK**
  (rules whose verdict OCCT settles), no pass/fail inversion. Checks up to
  135 s are reported `SLOW_CHECK`; none timed out at 180 s.
