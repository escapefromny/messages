#!/usr/bin/env python3
"""Turn Hugeicons SF Symbols templates into plain icons.

    ./import.py ~/work/hugeicons/symbols cancel-01 search-01 ...

A template holds three weights and a page of guides. This keeps the Regular
outline, centered in a square the size of the original 24-unit Hugeicons grid,
so every icon drawn at one size has the same stroke width.
"""

import re
import sys
from pathlib import Path

# A 24-unit grid at the template's scale: a 1.5-unit stroke is 5.514 there.
SIDE = 24 * 5.514 / 1.5
# Symbols are centered between the baseline (0) and the capline.
MIDDLE = -70.459 / 2


def convert(text: str) -> str:
    def margin(side: str) -> float:
        line = re.search(rf'<line id="{side}-margin-Regular-S"[^>]* x1="([\d.]+)"', text)
        return float(line[1])

    group = re.search(r'<g id="Regular-S"[^>]*>(.*?)</g>', text, re.S)[1]
    paths = re.findall(r'<path [^>]*?\bd="([^"]+)"', group)
    if not paths or group.count("<") != len(paths):
        raise ValueError("the Regular symbol holds something other than paths")
    left = (margin("right") - margin("left") - SIDE) / 2
    box = f"{left:.3f} {MIDDLE - SIDE / 2:.3f} {SIDE:.3f} {SIDE:.3f}"
    body = "".join(f'<path d="{d}"/>' for d in paths)
    return f'<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="{box}">{body}</svg>\n'


def main() -> None:
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    source, here = Path(sys.argv[1]), Path.cwd()
    for name in sys.argv[2:]:
        (here / f"{name}.svg").write_text(convert((source / f"{name}.svg").read_text()))


if __name__ == "__main__":
    main()
