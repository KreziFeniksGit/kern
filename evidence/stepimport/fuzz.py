"""Mutate the STEP import corpus and check that the reader never panics or hangs.

    python evidence/stepimport/fuzz.py --kern target/release/kern.exe --count 200

Each case truncates, flips, deletes or duplicates a random part of a corpus
file, then runs

    kern read MUTATED.step --out OUT.step

The only acceptable answers are

  READ     exit 0, a file was written (the mutation still describes a solid),
  REFUSED  exit 1, one JSON error object, no output file,

so a panic (exit 101), a timeout, or a broken contract is a failure. This is a
robustness check, not a correctness check: a mutation that still parses is not
compared with the reference here; `runner.py` does that for the pristine files.

Exit code 1 if any case panicked, hung, or broke the read contract.
"""
import argparse
import json
import os
import random
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))


def mutate(data, rng):
    """One random damage to a bytes file; returns bytes."""
    if not data:
        return b"#"
    kind = rng.choice(["truncate", "flip", "replace", "delete", "duplicate", "insert"])
    if kind == "truncate":
        return data[: rng.randrange(len(data))]
    if kind == "flip":
        at = rng.randrange(len(data))
        return data[:at] + bytes([rng.randrange(256)]) + data[at + 1:]
    if kind == "replace":
        start = rng.randrange(len(data))
        width = rng.randrange(1, min(64, len(data) - start) + 1)
        filler = bytes(rng.randrange(32, 127) for _ in range(width))
        return data[:start] + filler + data[start + width:]
    if kind == "delete":
        start = rng.randrange(len(data))
        width = rng.randrange(1, min(4096, len(data) - start) + 1)
        return data[:start] + data[start + width:]
    if kind == "duplicate":
        start = rng.randrange(len(data))
        width = rng.randrange(1, min(4096, len(data) - start) + 1)
        return data[: start + width] + data[start:start + width] + data[start + width:]
    at = rng.randrange(len(data) + 1)
    filler = bytes(rng.randrange(0, 256) for _ in range(rng.randrange(1, 65)))
    return data[:at] + filler + data[at:]


def run_case(kern, path, out, timeout):
    try:
        proc = subprocess.run(
            [kern, "read", path, "--out", out],
            capture_output=True, text=True, errors="replace", timeout=timeout,
        )
    except subprocess.TimeoutExpired:
        return "HANG", "no answer after %d s" % timeout
    produced = os.path.exists(out)
    if produced:
        size = os.path.getsize(out)
    if proc.returncode == 0:
        if produced and size > 0:
            return "READ", ""
        return "CRASH", "exit 0 but wrote no output file"
    if proc.returncode == 1:
        reply = None
        for line in reversed(proc.stdout.splitlines()):
            try:
                reply = json.loads(line)
            except ValueError:
                continue
            break
        if not isinstance(reply, dict) or reply.get("ok") is not False:
            return "CRASH", "exit 1 without a JSON refusal"
        error = reply.get("error") or {}
        if not error.get("code") or not error.get("message"):
            return "CRASH", "refusal without a code or message"
        if produced:
            return "CRASH", "refusal left an output file"
        return "REFUSED", error["code"]
    detail = (proc.stderr or proc.stdout or "").strip().replace("\n", " ")[-180:]
    return "CRASH", "exit %d: %s" % (proc.returncode, detail)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--kern", required=True)
    ap.add_argument("--corpus", default=os.path.join(HERE, "corpus"))
    ap.add_argument("--count", type=int, default=200)
    ap.add_argument("--seed", type=int, default=17)
    ap.add_argument("--timeout", type=int, default=20)
    ap.add_argument("--json", help="write the failing cases here")
    args = ap.parse_args()
    kern = os.path.abspath(args.kern)
    corpus = os.path.abspath(args.corpus)
    sources = sorted(
        os.path.join(corpus, name) for name in os.listdir(corpus) if name.endswith(".step")
    )
    if not sources:
        sys.exit("no .step files in " + corpus)
    rng = random.Random(args.seed)
    counts, failures = {}, {}
    with tempfile.TemporaryDirectory() as tmp:
        for index in range(args.count):
            source = rng.choice(sources)
            with open(source, "rb") as fh:
                data = fh.read()
            damaged = mutate(data, rng)
            case = os.path.join(tmp, "case%04d.step" % index)
            out = os.path.join(tmp, "out%04d.step" % index)
            with open(case, "wb") as fh:
                fh.write(damaged)
            verdict, detail = run_case(kern, case, out, args.timeout)
            counts[verdict] = counts.get(verdict, 0) + 1
            if verdict not in ("READ", "REFUSED"):
                failures[os.path.basename(source) + "#" + str(index)] = {
                    "verdict": verdict, "detail": detail,
                }
            for path in (case, out):
                try:
                    os.remove(path)
                except OSError:
                    pass
            if (index + 1) % 50 == 0:
                print("  %d/%d %s" % (index + 1, args.count,
                                      " ".join("%s %d" % kv for kv in sorted(counts.items()))),
                      flush=True)
    print("\n%d mutations: %s" % (
        args.count, "  ".join("%s %d" % kv for kv in sorted(counts.items()))))
    for name, failure in list(failures.items())[:20]:
        print("  %s: %s %s" % (name, failure["verdict"], failure["detail"]), flush=True)
    if args.json:
        with open(args.json, "w") as fh:
            json.dump(failures, fh, indent=1)
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
