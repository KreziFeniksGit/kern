"""A stand-in kernel that simply uses OpenCASCADE. It shows the exact command-line
behaviour the Rust kernel must have, and proves the checker works end to end:

    python oracle.py run -- python reference_kernel.py

Do NOT call this (or FreeCAD) from the Rust kernel: that would be faking the work.
"""
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import oracle  # noqa: E402


def main():
    command, recipe_path, flag, step_path = sys.argv[1:5]
    assert command == "run" and flag == "--out"
    with open(recipe_path) as fh:
        recipe = json.load(fh)
    built = oracle.occt([{"key": "r", "type": "build", "recipe": recipe, "export": step_path}])["r"]
    if built["status"] == "ok":
        return 0
    if built["status"] == "empty":
        last = next(op for op in recipe["ops"] if op["id"] == recipe["result"])
        error = {"op": last["id"], "line": last.get("line"), "code": "EMPTY_RESULT",
                 "message": "the operation removed everything"}
    else:
        error = dict(built["error"], code="OCCT_FAILED")
    print(json.dumps({"ok": False, "error": error}))
    return 1


sys.exit(main())
