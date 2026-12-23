"""Run the 30 generated recipes through the release CLI and record results."""

import glob
import json
import os
import subprocess
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
KERN = os.path.join(ROOT, "target", "release", "kern.exe")
OUT = os.path.join(HERE, "random_results.json")


def main():
    manifest = json.load(open(os.path.join(HERE, "random_manifest.json"), encoding="utf-8"))
    entries = []
    counts = {}
    for rec in manifest["recipes"]:
        path = os.path.join(HERE, "random_recipes", rec["file"])
        start = time.perf_counter()
        proc = subprocess.run(
            [KERN, "measure", path, "--json"],
            cwd=ROOT,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
        )
        elapsed = time.perf_counter() - start
        line = proc.stdout.strip().splitlines()[-1] if proc.stdout.strip() else ""
        try:
            reply = json.loads(line)
        except Exception:
            reply = {"ok": False, "unparsed": line[:500], "stderr": proc.stderr[-1000:]}
        entry = {
            "index": rec["index"],
            "file": rec["file"],
            "base": rec["base"],
            "sphere_template": rec.get("sphere_template"),
            "pattern": rec["pattern"],
            "pattern_mode": rec["pattern_mode"],
            "tool": rec["tool"],
            "count": rec["count"],
            "blend": rec["blend"],
            "blend_intent": rec["blend_intent"],
            "blend_size": rec["blend_size"],
            "asymmetric": rec["asymmetric"],
            "seconds": round(elapsed, 3),
            "exit": proc.returncode,
            "reply": reply,
        }
        entries.append(entry)
        if reply.get("ok"):
            key = "ok"
        else:
            key = reply.get("code") or reply.get("error_code") or "refused"
        counts[key] = counts.get(key, 0) + 1
        print(
            "%2d %-34s %-6s %-7s %-7s %s %.2fs %s"
            % (
                rec["index"],
                rec["file"],
                rec["base"],
                rec["blend"],
                reply.get("ok") and "OK" or "REFUSED",
                key,
                elapsed,
                reply.get("message", "")[:110],
            )
        )
    with open(OUT, "w", encoding="utf-8", newline="\n") as handle:
        json.dump({"count": len(entries), "counts": counts, "entries": entries}, handle, indent=1)
        handle.write("\n")
    print("summary:", counts)


if __name__ == "__main__":
    main()
