//! Phase-10 step 11: four to six chained operations build or refuse cleanly.
//!
//! The generator below builds a plate, then a short chain of booleans, fillets,
//! chamfers and shells on top of it. Every recipe goes through `build_result`,
//! the same path `kern run` takes, so a success is a validated closed solid and
//! a failure is the one JSON refusal. Three things fail this test:
//!
//! - a panic while building;
//! - a success whose shape does not validate or has no positive volume;
//! - a failure that is not a clean kernel refusal naming an operation.
//!
//! The seeds were picked for this test and are not the seeds of the oracle
//! fuzz runs recorded in `PROGRESS.md` (1, 2, 3 and 100-104), so the chains are
//! new geometry rather than a replay.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{ErrorCode, Recipe, build_result};
use kern_topo::validate;

/// The seeds of this run. Chosen once, then fixed: a failure is reproducible.
const SEEDS: [u64; 3] = [77_003, 512_927, 20_261_216];
/// Recipes per seed; each has four to six operations.
const PER_SEED: usize = 12;

/// xorshift64\*, so a seed alone reproduces the chain and the test needs no
/// dependency.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, limit: u64) -> u64 {
        self.next() % limit
    }

    fn between(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * (self.below(1_000_001) as f64 / 1_000_000.0)
    }

    fn round3(&mut self, low: f64, high: f64) -> f64 {
        (self.between(low, high) * 1000.0).round() / 1000.0
    }
}

/// A circle on the plate that a later feature has to keep clear of.
struct Footprint {
    x: f64,
    y: f64,
    radius: f64,
}

/// One recipe under construction, with the state the generator needs.
struct Chain {
    plate: (f64, f64, f64),
    lines: Vec<String>,
    current: String,
    taken: Vec<Footprint>,
    corners: Vec<(f64, f64)>,
    shelled: bool,
}

impl Chain {
    fn new(rng: &mut Rng) -> Self {
        let plate = (
            rng.round3(40.0, 80.0),
            rng.round3(30.0, 60.0),
            rng.round3(6.0, 20.0),
        );
        let (x, y, z) = plate;
        let mut chain = Self {
            plate,
            lines: Vec::new(),
            current: String::new(),
            taken: Vec::new(),
            corners: vec![(0.0, 0.0), (x, 0.0), (x, y), (0.0, y)],
            shelled: false,
        };
        chain.emit(&format!(
            r#""op": "box", "size": [{x}, {y}, {z}], "at": [0, 0, 0]"#
        ));
        chain
    }

    fn op_count(&self) -> usize {
        self.lines.len()
    }

    /// Append one operation that builds `id` from the current shape and make it
    /// the current shape.
    fn emit(&mut self, body: &str) -> String {
        let id = format!("op{}", self.lines.len() + 1);
        let line = self.lines.len() + 1;
        self.lines
            .push(format!(r#"{{"id": "{id}", {body}, "line": {line}}}"#));
        self.current = id.clone();
        id
    }

    /// A point inside the plate that keeps `radius` clear of the border and of
    /// every earlier feature.
    fn free_spot(&mut self, rng: &mut Rng, radius: f64) -> Option<(f64, f64)> {
        let (width, depth, _) = self.plate;
        for _ in 0..200 {
            if radius + 2.0 >= width - radius - 2.0 || radius + 2.0 >= depth - radius - 2.0 {
                return None;
            }
            let x = rng.round3(radius + 2.0, width - radius - 2.0);
            let y = rng.round3(radius + 2.0, depth - radius - 2.0);
            let clear = self
                .taken
                .iter()
                .all(|other| (x - other.x).hypot(y - other.y) > radius + other.radius + 1.0);
            if clear {
                self.taken.push(Footprint { x, y, radius });
                return Some((x, y));
            }
        }
        None
    }

    /// A tool primitive followed by `kind` with that tool.
    fn tool_and_boolean(&mut self, tool: &str, kind: &str) -> bool {
        let base = self.current.clone();
        let tool_id = self.emit(tool);
        self.emit(&format!(
            r#""op": "{kind}", "base": "{base}", "tools": ["{tool_id}"]"#
        ));
        true
    }

    fn hole(&mut self, rng: &mut Rng) -> bool {
        let radius = rng.round3(1.0, 3.0);
        let Some((x, y)) = self.free_spot(rng, radius) else {
            return false;
        };
        let height = self.plate.2 + 4.0;
        let tool = format!(
            r#""op": "cylinder", "radius": {radius}, "height": {height}, "at": [{x}, {y}, -2], "dir": [0, 0, 1]"#
        );
        self.tool_and_boolean(&tool, "cut")
    }

    fn pocket(&mut self, rng: &mut Rng) -> bool {
        if self.shelled {
            return false;
        }
        let size = rng.round3(8.0, 16.0);
        let Some((x, y)) = self.free_spot(rng, size * 0.5 + 1.0) else {
            return false;
        };
        let top = self.plate.2;
        let tool = format!(
            r#""op": "box", "size": [{size}, {size}, 5], "at": [{x}, {y}, {}]"#,
            top - 4.0
        );
        self.tool_and_boolean(&tool, "cut")
    }

    fn boss(&mut self, rng: &mut Rng) -> bool {
        if self.shelled {
            return false;
        }
        let size = rng.round3(8.0, 16.0);
        let Some((x, y)) = self.free_spot(rng, size * 0.5 + 2.0) else {
            return false;
        };
        let top = self.plate.2;
        let tool = format!(
            r#""op": "box", "size": [{size}, {size}, 8], "at": [{x}, {y}, {}]"#,
            top - 2.0
        );
        self.tool_and_boolean(&tool, "fuse")
    }

    fn shell(&mut self, rng: &mut Rng) -> bool {
        if self.shelled || !self.taken.is_empty() {
            return false;
        }
        let (width, depth, top) = self.plate;
        let thickness = rng.round3(1.0, 3.0);
        if thickness >= 0.4 * width.min(depth) {
            return false;
        }
        let mid = (width * 0.5).round();
        let half = (depth * 0.5).round();
        let base = self.current.clone();
        self.emit(&format!(
            r#""op": "shell", "base": "{base}", "thickness": {thickness}, "open_faces": [{{"near": [{mid}, {half}, {top}]}}]"#
        ));
        self.shelled = true;
        true
    }

    fn edge_op(&mut self, rng: &mut Rng, chamfer: bool) -> bool {
        if self.corners.is_empty() {
            return false;
        }
        let index = rng.below(self.corners.len() as u64) as usize;
        let (x, y) = self.corners.swap_remove(index);
        let top = self.plate.2;
        let base = self.current.clone();
        let near = format!(r#"[{x}, {y}, {}]"#, top * 0.5);
        if chamfer {
            let distance = rng.round3(0.5, 1.5);
            self.emit(&format!(
                r#""op": "chamfer", "base": "{base}", "distance": {distance}, "edges": [{{"near": {near}}}]"#
            ));
        } else {
            let radius = rng.round3(1.0, 2.5);
            self.emit(&format!(
                r#""op": "fillet", "base": "{base}", "radius": {radius}, "edges": [{{"near": {near}}}]"#
            ));
        }
        true
    }
}

/// One recipe as JSON, or `None` when the generator could not place a feature.
fn recipe(rng: &mut Rng) -> Option<String> {
    let mut chain = Chain::new(rng);
    let wanted = 4 + rng.below(3) as usize; // four to six operations
    let mut guard = 0;
    while chain.op_count() < wanted && guard < 40 {
        guard += 1;
        let remaining = wanted - chain.op_count();
        let choice = rng.below(100);
        if remaining >= 2 {
            // A boolean is a tool operation plus the boolean itself, so it
            // needs two slots; a feature needs one.
            match choice {
                0..=39 => chain.hole(rng),
                40..=49 => chain.pocket(rng),
                50..=59 => chain.boss(rng),
                60..=64 => chain.shell(rng),
                65..=84 => chain.edge_op(rng, false),
                _ => chain.edge_op(rng, true),
            };
        } else if choice < 50 {
            chain.shell(rng);
        } else if choice < 85 {
            chain.edge_op(rng, false);
        } else {
            chain.edge_op(rng, true);
        }
    }
    if chain.op_count() < 4 {
        return None;
    }
    Some(format!(
        "{{\"ops\": [{}], \"result\": \"{}\"}}",
        chain.lines.join(", "),
        chain.current
    ))
}

#[test]
fn four_to_six_chained_operations_build_or_refuse_cleanly() {
    let mut built_count = 0;
    let mut refused = Vec::new();
    for seed in SEEDS {
        let mut rng = Rng(seed);
        for index in 0..PER_SEED {
            let Some(text) = recipe(&mut rng) else {
                continue;
            };
            let parsed = Recipe::parse(&text).unwrap_or_else(|error| {
                panic!(
                    "seed {seed} recipe {index} does not parse: {}\n{text}",
                    error.message
                )
            });
            let op_count = parsed.ops.len();
            assert!(
                (4..=6).contains(&op_count),
                "seed {seed} recipe {index} has {op_count} operations"
            );
            match build_result(&parsed) {
                Ok(built) => {
                    let mass = validate(&built.shape).unwrap_or_else(|error| {
                        panic!(
                            "seed {seed} recipe {index} built an invalid shape: {error:?}\n{text}"
                        )
                    });
                    assert!(
                        mass.volume.is_finite() && mass.volume > 0.0,
                        "seed {seed} recipe {index} has volume {}\n{text}",
                        mass.volume
                    );
                    built_count += 1;
                }
                Err(error) => {
                    assert_eq!(
                        error.code,
                        ErrorCode::NotImplemented,
                        "seed {seed} recipe {index} failed with {:?}: {}\n{text}",
                        error.code,
                        error.message
                    );
                    assert!(
                        !error.op.is_empty() && error.line > 0,
                        "seed {seed} recipe {index} refusal names no operation: {}\n{text}",
                        error.message
                    );
                    refused.push((error.op, error.message));
                }
            }
        }
    }
    // The generator is meant to place features that fit, so most chains must
    // build rather than refuse; a sudden drop means a regression, not luck.
    assert!(
        built_count >= SEEDS.len() * PER_SEED / 2,
        "only {built_count} of {} chains built",
        SEEDS.len() * PER_SEED
    );
    // A refusal is a result too: print them so a run shows which limits the
    // chains reached.
    for (op, message) in &refused {
        eprintln!("refused at {op}: {message}");
    }
}
