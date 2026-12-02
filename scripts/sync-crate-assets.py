"""Copies the repository files that the crates embed into each crate.

    python scripts/sync-crate-assets.py           # copy and rewrite paths
    python scripts/sync-crate-assets.py --check   # fail if a copy is stale

`cargo publish` packages only a crate's own folder, so `include_str!` and
`include_bytes!` read from `crates/<crate>/embedded/<repository path>`. The
originals stay where they are (fixtures, docs, the Studio build) and remain
the files to edit; run this script after changing one. The Studio's benchmark
receipts are found through the `benchmark!("<id>", ...)` macro.
"""

import re
import shutil
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
INCLUDE = re.compile(r'(include_(?:str|bytes)!\(\s*(?:concat!\(\s*)?")(\.\./\.\./\.\./|\.\./embedded/)([^"]*)"')


def embedded_paths(crate: Path) -> set[str]:
    paths = set()
    for source in crate.glob("src/*.rs"):
        text = source.read_text(encoding="utf-8")
        for match in INCLUDE.finditer(text):
            rel = match.group(3)
            if rel.endswith("/"):
                # concat!("../../../benchmarks/raw/", $id, ".json")
                for receipt in re.findall(r'benchmark!\(\s*"([^"]+)"', text):
                    paths.add(f"{rel}{receipt}.json")
            else:
                paths.add(rel)
    return paths


def main() -> int:
    check = "--check" in sys.argv[1:]
    stale = []
    for crate in sorted((ROOT / "crates").iterdir()):
        if not (crate / "Cargo.toml").is_file():
            continue
        wanted = embedded_paths(crate)
        target = crate / "embedded"
        for rel in sorted(wanted):
            src, dst = ROOT / rel, target / rel
            if not dst.is_file() or dst.read_bytes() != src.read_bytes():
                stale.append(f"{crate.name}/embedded/{rel}")
                if not check:
                    dst.parent.mkdir(parents=True, exist_ok=True)
                    shutil.copyfile(src, dst)
        if target.is_dir():
            for extra in [p for p in target.rglob("*") if p.is_file()]:
                rel = extra.relative_to(target).as_posix()
                if rel not in wanted:
                    stale.append(f"{crate.name}/embedded/{rel} (no longer embedded)")
                    if not check:
                        extra.unlink()
        for source in crate.glob("src/*.rs"):
            text = source.read_text(encoding="utf-8")
            rewritten = INCLUDE.sub(lambda m: f'{m.group(1)}../embedded/{m.group(3)}"', text)
            if rewritten != text:
                stale.append(f"{source.relative_to(ROOT).as_posix()} (include paths)")
                if not check:
                    source.write_text(rewritten, encoding="utf-8", newline="")
    if check and stale:
        print("stale crate assets; run python scripts/sync-crate-assets.py:")
        for s in stale:
            print(f"  {s}")
        return 1
    print("crate assets up to date" if not stale else f"updated {len(stale)} files")
    return 0


if __name__ == "__main__":
    sys.exit(main())
