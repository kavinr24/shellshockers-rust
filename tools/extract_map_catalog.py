#!/usr/bin/env python3
"""Extract the live Shell Shockers map catalog (`oi` array in shellshock.js).

Usage:
  python tools/extract_map_catalog.py analysis/raw/shellshock.js --rust src/maps.rs
  python tools/extract_map_catalog.py analysis/raw/shellshock.js --json
"""

import argparse
import json
import re
from pathlib import Path

ENTRY_RE = re.compile(
    r'\{filename:"([^"]*)",hash:"([^"]*)",name:"([^"]*)",'
    r'modes:\{([^}]*)\},availability:"([^"]*)",numPlayers:"([^"]*)"\}'
)
MODE_RE = re.compile(r'(FFA|Teams|Spatula|King):(!0|!1|true|false)')


def extract_array(text: str) -> str:
    marker = "var oi=["
    start = text.index(marker) + len("var oi=")
    depth = 0
    instr = None
    esc = False
    for i in range(start, len(text)):
        c = text[i]
        if instr:
            if esc:
                esc = False
            elif c == "\\":
                esc = True
            elif c == instr:
                instr = None
            continue
        if c in "\"'":
            instr = c
        elif c == "[":
            depth += 1
        elif c == "]":
            depth -= 1
            if depth == 0:
                return text[start : i + 1]
    raise ValueError("unterminated oi array")


def parse_maps(text: str) -> list[dict]:
    arr = extract_array(text)
    maps = []
    for filename, hash_, name, modes_raw, availability, num_players in ENTRY_RE.findall(arr):
        modes = {k: v in ("!0", "true") for k, v in MODE_RE.findall(modes_raw)}
        for key in ("FFA", "Teams", "Spatula", "King"):
            if key not in modes:
                raise ValueError(f"{filename}: missing mode {key}")
        maps.append(
            {
                "filename": filename,
                "hash": hash_,
                "name": name,
                "modes": {
                    "ffa": modes["FFA"],
                    "teams": modes["Teams"],
                    "spatula": modes["Spatula"],
                    "king": modes["King"],
                },
                "availability": availability,
                "num_players": int(num_players),
            }
        )
    return maps


def rust_escape(value: str) -> str:
    return value.replace("\\", "\\\\").replace('"', '\\"')


def render_rust(maps: list[dict]) -> str:
    lines = [
        "//! Live map catalog extracted from the `oi` array in shellshock.js (live 1.2).",
        "//!",
        "//! `gameJoined.map_idx` indexes this list. Regenerate with:",
        "//! `python tools/extract_map_catalog.py analysis/raw/shellshock.js --rust src/maps.rs`",
        "",
        "#[derive(Debug, Clone, Copy, PartialEq, Eq)]",
        "pub struct MapModes {",
        "    pub ffa: bool,",
        "    pub teams: bool,",
        "    pub spatula: bool,",
        "    pub king: bool,",
        "}",
        "",
        "#[derive(Debug, Clone, Copy, PartialEq, Eq)]",
        "pub struct MapInfo {",
        "    pub filename: &'static str,",
        "    pub hash: &'static str,",
        "    pub name: &'static str,",
        "    pub modes: MapModes,",
        "    pub availability: &'static str,",
        "    pub num_players: u8,",
        "}",
        "",
        f"pub const MAPS: [MapInfo; {len(maps)}] = [",
    ]
    for m in maps:
        modes = m["modes"]
        lines.extend(
            [
                "    MapInfo {",
                f'        filename: "{rust_escape(m["filename"])}",',
                f'        hash: "{rust_escape(m["hash"])}",',
                f'        name: "{rust_escape(m["name"])}",',
                "        modes: MapModes { "
                f"ffa: {str(modes['ffa']).lower()}, "
                f"teams: {str(modes['teams']).lower()}, "
                f"spatula: {str(modes['spatula']).lower()}, "
                f"king: {str(modes['king']).lower()} "
                "},",
                f'        availability: "{rust_escape(m["availability"])}",',
                f'        num_players: {m["num_players"]},',
                "    },",
            ]
        )
    lines.extend(
        [
            "];",
            "",
            "/// Look up a map by the index from `gameJoined.map_idx`.",
            "pub fn map_info(idx: u8) -> Option<&'static MapInfo> {",
            "    MAPS.get(idx as usize)",
            "}",
            "",
            "#[cfg(test)]",
            "mod tests {",
            "    use super::*;",
            "",
            "    #[test]",
            "    fn catalog_matches_live_indices() {",
            f"        assert_eq!(MAPS.len(), {len(maps)});",
            '        let dirt = map_info(28).unwrap();',
            '        assert_eq!(dirt.name, "Dirt Eggsmas");',
            '        assert_eq!(dirt.filename, "dirtc");',
            '        assert_eq!(dirt.hash, "2fh0fc2pn37");',
            '        assert_eq!(dirt.availability, "both");',
            "        assert_eq!(dirt.num_players, 18);",
            '        let mud = map_info(64).unwrap();',
            '        assert_eq!(mud.name, "Mud Gulch Eggsmas");',
            '        assert_eq!(mud.filename, "mudGulchc");',
            "        assert_eq!(mud.num_players, 14);",
            "        assert!(mud.modes.spatula && mud.modes.king && mud.modes.ffa && mud.modes.teams);",
            '        let maze = map_info(59).unwrap();',
            '        assert_eq!(maze.name, "Maze Runner Eggsmas");',
            '        assert_eq!(maze.filename, "mazerunnerc");',
            '        assert_eq!(maze.hash, "1epkcbe77ti");',
            '        assert_eq!(map_info(115).unwrap().name, "Zoomies");',
            "        assert!(map_info(116).is_none());",
            "    }",
            "}",
            "",
        ]
    )
    return "\n".join(lines)


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("js", help="path to shellshock.js")
    parser.add_argument("--rust", help="write generated Rust catalog to this path")
    parser.add_argument("--json", action="store_true", help="print JSON catalog")
    args = parser.parse_args()
    text = Path(args.js).read_text(encoding="utf-8", errors="replace")
    maps = parse_maps(text)
    if not maps:
        raise SystemExit("no maps found")
    if args.rust:
        Path(args.rust).write_text(render_rust(maps), encoding="utf-8", newline="\n")
        print(f"wrote {len(maps)} maps to {args.rust}")
    if args.json:
        print(json.dumps(maps, indent=2))
    if not args.rust and not args.json:
        print(f"{len(maps)} maps; first={maps[0]['name']!r} last={maps[-1]['name']!r}")


if __name__ == "__main__":
    main()
