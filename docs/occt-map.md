# Where things are in OCCT (tag V7_8_1)

Measured 2026-12-14: lines in the C/C++ source and header files, comments included; about 2.7 million in total. Every package: docs/occt-packages.md.
Layout: src/<package>/ holds code; a toolkit src/TKxxx/ lists its packages in PACKAGES and what it links to in EXTERNLIB; adm/MODULES groups toolkits.

| Toolkit or area | Lines | What it is | Decision |
|---|---|---|---|
| TKernel | 173k | memory, collections, strings, OS layer, units | Do not port, use Rust std (its Resource package, 79k, is mostly character-set tables) |
| TKMath | 134k | points, transforms, B-spline math, solvers, bounding boxes | Port what is used (phase 1); skip Expr, ExprIntrp |
| TKG2d, TKG3d | 68k | 2D and 3D curves and surfaces | Port (phase 2) |
| TKGeomBase | 194k | projection, distance, approximation, conversion | Port as needed (phases 2-6); AdvApp2Var (59k) only when approximation needs it |
| TKBRep | 39k | topology data | Redesign in Rust (phase 3) |
| TKPrim | 14k | primitives, sweeps | Port (phases 3-4) |
| TKTopAlgo | 85k | builders, validity check, mass properties, classification | Port (phases 3, 6) |
| TKGeomAlgo | 204k | intersections, constructions, surface filling | Intersections in phase 5, the rest later |
| TKBO | 71k | the boolean operations | Port (phase 6) |
| TKBool | 138k | pipes and lofts (BRepFill) plus the OLD boolean code (TopOpeBRep*, about 100k) | See the warning below |
| TKFillet | 90k | fillets and chamfers | Port (phase 7) |
| TKOffset | 45k | offset, shell, draft | Port (phase 7) |
| TKShHealing | 79k | shape analysis and repair | Phase 8; booleans already use parts of it |
| TKMesh | 22k | triangulation | Port (phase 4) |
| TKFeat, TKHLR | 73k | local features, hidden line removal | Phase 9 |
| Data exchange | 637k | STEP 354k, IGES 134k, others | The STEP geometry subset in phases 3 and 8; the rest in phase 9 |
| Visualization | 256k | 3D viewer | Phase 9 (an AI needs no viewer) |
| Application framework | 129k | documents, undo, saving | Phase 9 |
| Draw | 194k | OCCT's test console | Do not port; oracle/ replaces it |

## Warning: fillets sit on the old boolean code
The current booleans (BOPAlgo, BOPDS, BOPTools, IntTools, BRepAlgoAPI) include no TopOpeBRep header. The fillet code does: 32 files in ChFi3d and ChFiKPart use the old data structure (TopOpeBRepDS) and builder (TopOpeBRepBuild) for the new faces. Porting fillets as they are drags in about 100k old lines.
Suggestion: port the blend surface math, but keep the new faces in your own structure and join them with the phase 6 machinery. Try this early on one edge between two planes.

## Where to start reading
- Booleans: dox/specification/boolean_operations/boolean_operations.md describes the whole algorithm. Then BRepAlgoAPI_BooleanOperation -> BOPAlgo_PaveFiller (finds all interferences, fills BOPDS_DS) -> BOPAlgo_Builder (splits faces, builds solids) -> BOPAlgo_BOP (keeps what cut, fuse or common need).
- Topology and tolerances: dox/specification/brep_format.md and dox/user_guides/modeling_data/.
- Algorithm overview: dox/user_guides/modeling_algos/.
- STEP: src/StepFile holds a generated lexer and parser (lex.step.cxx, step.tab.cxx): write your own parser, do not translate them. A part uses only a small share of the STEP entity classes.

## Do not rely on OCCT's own tests
tests/ holds about 18,500 script files for the Draw console, and about 11,600 of them load model files through locate_data_file that you should not count on having. Use oracle/ and add cases.

## Books
Piegl and Tiller, The NURBS Book. Patrikalakis and Maekawa, Shape Interrogation for Computer Aided Design and Manufacturing. Mantyla, An Introduction to Solid Modeling. Hoffmann, Geometric and Solid Modeling.
