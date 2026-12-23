# How it must behave

## Layers
agent -> recipe or script -> model layer (named features, history) -> kernel -> checks -> STEP
- kernel: Rust library crates, no text formats inside;
- model layer: runs operations in order, names what they create, keeps history;
- interfaces: CLI first, then an MCP server. No GUI.

Suggested crates: kern-math, kern-geom, kern-topo, kern-bool, kern-blend, kern-mesh, kern-step, kern-script (recipes and checks), kern-cli, kern-mcp.
Libraries to consider: glam or nalgebra (vectors), robust (exact predicates), thiserror, serde and serde_json.

## Recipe (version 1 is what the judge sends)
A list of operations, each with an id and a script line number: box, cylinder, sphere, cone, torus, prism (extrude a polygon), revolve, gear (involute spur gear), hole (drilled, counterbored or countersunk), slot (rounded), linear/polar/mirror (feature patterns), translate/rotate/scale, thread (helical groove), knurl (named refusal with an alternative), cut, fuse, common, fillet, chamfer, shell, draft, loft, sweep, import.
Exact fields and meaning: oracle/cases.py and oracle/occt_side.py. Do not invent other meanings.
- A prism or revolve polygon entry is a corner `[x, y, z]` or `{"arc_through": [x, y, z]}`; the latter makes the side between the corners before and after it a three-point arc (a leading one closes the outline; two in a row are BAD_INPUT). Arcs give exact cylinder, sphere and torus faces; a slanted prism of arcs, a revolve under 360 degrees, or an arc whose circle reaches past the axis without being centred on it is NOT_IMPLEMENTED. Polygons without arc entries are unchanged.
- An edge or face is selected by a point `near` it. Exactly one must be within 1e-6, else SELECTOR_NO_MATCH or SELECTOR_AMBIGUOUS.
- Later: a short script language that compiles to the recipe, with names instead of indices, e.g. `flange = box(4, 2, 0.4) | cut(cyl(0.5, 1))` (the style of Forma).

## Errors
{"ok": false, "error": {"op": "f", "line": 5, "code": "FILLET_TOO_LARGE", "message": "..."}}
When an operation has no `line`, the error object omits `line` instead of
printing `"line": 0`.
Codes: BAD_INPUT, UNKNOWN_REFERENCE, SELECTOR_NO_MATCH, SELECTOR_AMBIGUOUS, EMPTY_RESULT, FILLET_TOO_LARGE, BLEND_FAILED, BOOLEAN_FAILED, INVALID_RESULT, NOT_IMPLEMENTED.
A message says what was asked, what stopped it, and what would work. OCCT often says only "BRep_API: command not done". Do better.

## Names and history (the most important AI feature)
- Every face, edge and vertex knows the operation that made it, e.g. `plate.top`, `hole2.side`.
- Every operation returns history: what each input face or edge was changed into, what was generated from it, or that it was deleted. OCCT has the same idea: Modified(), Generated(), IsDeleted() (BRepBuilderAPI_MakeShape, BRepTools_History).
- Names never depend on face order or memory addresses.
Put this in the data model in phase 3. Adding it later means rewriting the booleans.

## Checks
Valid solid, volume, size, number of solids, overlaps between parts, minimum wall, holes (diameter, position), distance rules such as "keep 2.4 mm from that hole".
Short output with names, lines and a hint:

    FAIL min_wall 0.42 mm (needs 1.2)
      between hole3.side (line 42) and pocket.wall (line 57)
      hint: move hole3 +0.8 in X, or make its radius 1.6

Each check is fast and can run alone.

## CLI and MCP
    kern build recipe.json -o part.step --stl part.stl   (one build, both outputs)
    kern run recipe.json --out part.step        (the judge contract)
    kern read part.step --out part.step         (read a STEP file, write it again)
    kern check recipe.json --rules rules.json
    kern measure recipe.json
Every command has `--help`; exit 0 is success, exit 1 a refused recipe, an
unreadable recipe or rule file, or a failed check rule, exit 2 a command-line
mistake.
MCP server with about four tools: run_model, check, measure, export. Answers are a few lines of text: the agent pays for every token.

## Data model (how OCCT does it; keep the ideas)
- Kinds: compound, compsolid, solid, shell, face, wire, edge, vertex.
- A shape = shared record with geometry and children (TShape) + placement (Location) + orientation (forward, reversed, internal, external).
- Face: surface and tolerance. Edge: 3D curve, a 2D curve on each face (pcurve; a seam edge has two on the same face), flags SameParameter, SameRange, Degenerated, and tolerance. Vertex: point and tolerance.
- Tolerance is how far the pieces may be apart. Connected shapes keep vertex >= edge >= face (BRepLib::UpdateTolerances).
- Constants (Precision.hxx): Confusion 1e-7 (same point), Angular 1e-12, Intersection = Confusion/100, Approximation = Confusion*10, Infinite 2e100.
- Curves: line, circle, ellipse, hyperbola, parabola, Bezier, B-spline, offset, trimmed. Surfaces: plane, cylinder, cone, sphere, torus, Bezier, B-spline, revolution, extrusion, offset, trimmed. In Rust: two enums.

## Speed
Rust alone will not make geometry much faster than C++. The agent gets faster because errors are clear, checks are targeted and every problem has a name and a line.
