"""Group LLVM line counters by Cargo package."""

import json
from pathlib import Path
import subprocess
import sys


def main():
    metadata = json.loads(
        subprocess.check_output(
            ["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"]
        )
    )
    packages = sorted(
        (Path(package["manifest_path"]).parent / "src", package["name"])
        for package in metadata["packages"]
    )
    workspace_root = Path(metadata["workspace_root"])
    report = json.loads(Path(sys.argv[1]).read_text())
    totals = {name: [0, 0] for _, name in packages}

    for group in report["data"]:
        for file in group["files"]:
            path = (workspace_root / file["filename"]).resolve()
            for source, name in packages:
                if path.is_relative_to(source):
                    lines = file["summary"]["lines"]
                    totals[name][0] += lines["covered"]
                    totals[name][1] += lines["count"]
                    break

    rows = ["Package                            Lines         Coverage"]
    for name, (covered, count) in sorted(totals.items()):
        percent = f"{covered / count:6.1%}" if count else "  N/A "
        rows.append(f"{name:32} {covered:5}/{count:<5}    {percent}")
    summary = "\n".join(rows) + "\n"
    Path(sys.argv[1]).with_name("by-package.txt").write_text(summary)
    print(summary, end="")


if __name__ == "__main__":
    main()
