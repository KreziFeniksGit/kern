# Contributing to kern

kern is a CAD kernel in Rust for parts written as JSON recipes. Contributions
are welcome: bug reports with a small recipe, recipes that fail or disagree with
FreeCAD, documentation fixes, tests, and fixes to the kernel. This file says
how to build it, what to run before sending a change, and what a pull request
should contain.

Please read [`CODE_OF_CONDUCT.md`](CODE_OF_CONDUCT.md) first. For the project
rules on geometry and the judge, see [`AGENTS.md`](AGENTS.md); for the command
and error contract, see [`docs/design.md`](docs/design.md).

## Licence

kern is licensed under the GNU Lesser General Public License, version 2.1 only
(SPDX: `LGPL-2.1-only`), with the OCCT exception for code that comes from
OpenCASCADE Technology. The two licence files are
[`LICENSE_LGPL_21.txt`](LICENSE_LGPL_21.txt) and
[`OCCT_LGPL_EXCEPTION.txt`](OCCT_LGPL_EXCEPTION.txt).

By submitting a pull request, patch or other change, you agree that
contributions are accepted under the project's LGPL 2.1 licence, with the
existing OCCT exception where it applies. Only send code you wrote or code you
are allowed to submit under those terms. Do not copy code from a source whose
licence is incompatible with LGPL 2.1.

If a new file ports, adapts or translates an OCCT file, start it with a comment
naming the OCCT file it came from, saying that it was changed, and giving the
date, as `AGENTS.md` section 9 asks. The kernel is Rust only: do not add a C or
C++ dependency, and do not call FreeCAD or OCCT from kernel code. They are used
only as judges by the tests and tools.

## Build from source

You need Rust 1.85 or newer (the crates use edition 2024). No OCCT, FreeCAD,
Python or C/C++ compiler is needed to build or use the kernel.

```bash
cargo build --release
```

This leaves `target/release/kern` and `target/release/kern-mcp`
(`kern.exe` and `kern-mcp.exe` on Windows). On a machine with little memory or
several builds running, add `-j 2`. The first build takes one to three minutes.

To run the judge and the benchmark you also need Python 3.12+ and FreeCAD 1.1
(which contains OCCT 7.8.1). Those are only needed for the checks below, not
for using kern.

## Checks to run

Run these from the repository root before opening a pull request.

Formatting and lints:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --release --all-targets -j 2 -- -D warnings
```

Workspace tests (release mode, `RUST_TEST_THREADS=2` keeps the FreeCAD-backed
tests from starting too many processes; in PowerShell set
`$env:RUST_TEST_THREADS = '2'` first):

```bash
RUST_TEST_THREADS=2 cargo test --workspace --release -j 2 --no-fail-fast
```

Every test binary runs and must end with `0 failed`. The suite builds every
example and printable part, the cookbook parts, the STEP round trips, the
tutorial and every code block in `docs/for-ai.md`. The cookbook test alone is:

```bash
cargo test -p kern-cli --test cookbook --release
```

Release gate (no FreeCAD needed; replays the stored-reference recipes):

```bash
python tools/release_gate.py
```

Oracle (the judge is OCCT through FreeCAD; it is not needed to use kern):

```bash
python oracle/oracle.py selftest
python oracle/oracle.py run -- target/release/kern.exe
```

On Windows pass the absolute path to `target\release\kern.exe`; in PowerShell
at the repository root that is:

```powershell
python oracle/oracle.py run -- "$PWD\target\release\kern.exe"
```

The run has 30 cases and compares volume, area, centre of mass, inertia,
bounding box, solid count, validity, inside/outside samples and exact surface
kinds against OCCT.
Never edit `oracle/` to make a case pass: the oracle and its golden data are
read-only for kernel work. If a test or check fails, fix the kernel or the
recipe, not the judge.

50-part real-parts benchmark. It lives in a separate checkout beside this
repository, as `../bench`, and is not part of a clean clone of this repository;
its FreeCAD reference answers are cached in `../bench/occt_reference.json`. If
you do not have that checkout, skip this check and say so in your pull request;
a maintainer will run it.

```bash
python ../bench/run.py --kern target/release/kern
```

On Windows give the absolute path to `kern.exe`; in PowerShell at the
repository root:

```powershell
python ..\bench\run.py --kern "$PWD\target\release\kern.exe"
```

It writes results under `../bench/results/` (including `latest.json` and
`latest.md`). Do not edit the benchmark parts, runner or OCCT reference answers
to change a result. If a change is expected to affect speed or many parts,
include the before/after summary (`PASS`, `WRONG`, `REFUSED`, `CRASH`,
`TOO_SLOW`) in the pull request.

## Recipe and regression tests

Every bug fix or new feature needs a test that fails before the change and
passes after it.

- For a recipe-level bug, add a test under `crates/kern-script/tests/` (in an
  existing file that fits, or a new file for a new group). The pattern used by
  `crates/kern-script/tests/scorecard_regressions.rs` is:
  - keep the smallest recipe that shows the problem as a JSON string constant
    (or in `crates/kern-script/tests/data/` if it is large);
  - parse it with `Recipe::parse`, build with `build_result`, then check
    `validate(&built.shape)` and `measure(&built.shape)`;
  - for a shape that should build, assert the exact volume and area (with a
    stated relative tolerance);
  - for input the kernel cannot build yet, assert the refusal code
    (`ErrorCode::NotImplemented`), the operation id and the exact message, so
    the refusal cannot silently turn into a wrong solid.
- For command-line or end-to-end behaviour, add a test under
  `crates/kern-cli/tests/` (see `cli.rs` for the `run RECIPE.json --out FILE.step`
  contract: exit code 0 and STEP written, or exit code 1 and one JSON refusal
  line with no STEP file).
- A bug reported with a recipe should keep that minimal recipe in the test (or
  under `evidence/.../repros/` with a link from the test). Mention the failing
  recipe path in the pull request.
- Do not skip, weaken or delete an existing test to make a change pass. Do not
  special-case test inputs or relax a tolerance without recording why in
  `PROGRESS.md`.
- Kernel library code must not use `unwrap()`, `expect()` or `panic!()`, and
  must not return a wrong shape: unsupported geometry returns the named
  `NOT_IMPLEMENTED` refusal, and every returned solid is checked as a valid
  closed solid first. Exact planes, cylinders, cones, spheres and tori stay
  exact; the same input must give the same output.

Run the focused test while you work, for example:

```bash
cargo test -p kern-script --test scorecard_regressions --release
cargo test -p kern-cli --test cookbook --release
```

Then run the full workspace suite above before committing.

## Pull request checklist

- [ ] The change is focused, and the commit message says what changed and why.
- [ ] `cargo fmt --all -- --check` passes.
- [ ] `cargo clippy --workspace --release --all-targets -j 2 -- -D warnings`
      passes.
- [ ] `RUST_TEST_THREADS=2 cargo test --workspace --release -j 2 --no-fail-fast`
      has 0 failed; no existing test was skipped, weakened or deleted.
- [ ] New or fixed behaviour has a recipe or regression test, and a refusal has
      a test for its exact code, operation and message.
- [ ] `python tools/release_gate.py` passes.
- [ ] If the change touches geometry, STEP or booleans and you have FreeCAD:
      `python oracle/oracle.py run -- target/release/kern.exe` passes. If you do
      not have FreeCAD, say so in the pull request so a maintainer can run it.
- [ ] If speed or a shared geometry path changed: the 50-part benchmark result
      is attached or updated, with before/after rows where useful.
- [ ] `oracle/` is unchanged, and benchmark parts, runner and references are
      unchanged.
- [ ] New source files that port OCCT say which OCCT file they came from, that
      they were changed, and the date. No copied code with an incompatible
      licence and no new C/C++ dependency.
- [ ] `README.md`, `docs/` or `PROGRESS.md` are updated when behaviour, limits
      or commands change; `PROGRESS.md` records the command and result for each
      new claim.

## Reporting a bug

Open an issue with:

- the minimal recipe JSON (or the path to it in the repository);
- the exact command you ran and `kern --version`;
- what you expected and what you got (for a refusal, the full JSON line;
  for a wrong result, the measured volume/area and, if you can, the FreeCAD
  result).

Known gaps and limitations are listed in [`docs/limits.md`](docs/limits.md) and
[`docs/STATUS.md`](docs/STATUS.md). Tests, documentation fixes and minimal
reproductions are useful contributions too, not only kernel code.
