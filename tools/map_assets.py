#!/usr/bin/env python3
"""Download and inspect live map assets for the native renderer.

Live engine fetches:
  maps/<filename>.json?<hash>
  maps/<filename>.lightmap?<hash>
  models/map.glb?v

Usage:
  python tools/map_assets.py --map 64 --out analysis/maps/map64
  python tools/map_assets.py --js analysis/raw/shellshock.js --map 59 --out analysis/maps/map59
"""

import argparse
import json
import struct
import urllib.request
from collections import Counter
from pathlib import Path

from extract_map_catalog import parse_maps

BASE_URL = "https://shellshock.io/"
USER_AGENT = (
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 "
    "(KHTML, like Gecko) Chrome/159.0.0.0 Safari/537.36"
)


def fetch(url: str) -> bytes:
    req = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
    with urllib.request.urlopen(req, timeout=60) as res:
        return res.read()


def parse_glb(raw: bytes) -> dict:
    if raw[:4] != b"glTF":
        raise ValueError("not a GLB file")
    magic, version, length = struct.unpack_from("<4sII", raw, 0)
    if version != 2:
        raise ValueError(f"unsupported GLB version {version}")
    chunks = []
    off = 12
    while off + 8 <= len(raw):
        clen, ctype = struct.unpack_from("<II", raw, off)
        off += 8
        chunks.append((ctype, off, clen))
        off += clen
    if not chunks or chunks[0][0] != 0x4E4F534A:
        raise ValueError("GLB has no JSON chunk")
    _, joff, jlen = chunks[0]
    g = json.loads(raw[joff : joff + jlen].decode("utf-8").rstrip("\x00 "))
    acc = g.get("accessors", [])
    nodes = g.get("nodes", [])
    meshes = g.get("meshes", [])
    prefabs = {}
    total_vertices = 0
    total_triangles = 0
    for node in nodes:
        name = node.get("name")
        mesh_idx = node.get("mesh")
        if name is None or mesh_idx is None:
            continue
        mesh = meshes[mesh_idx]
        prims = mesh.get("primitives", [])
        lo = [float("inf")] * 3
        hi = [float("-inf")] * 3
        verts = 0
        tris = 0
        attrs = set()
        for prim in prims:
            attr = prim.get("attributes", {})
            attrs.update(attr.keys())
            if "POSITION" in attr:
                pa = acc[attr["POSITION"]]
                verts += pa.get("count", 0)
                if "min" in pa and "max" in pa:
                    for i in range(3):
                        lo[i] = min(lo[i], pa["min"][i])
                        hi[i] = max(hi[i], pa["max"][i])
            if "indices" in prim:
                tris += acc[prim["indices"]].get("count", 0) // 3
        prefabs[name] = {
            "mesh": mesh_idx,
            "primitives": len(prims),
            "vertices": verts,
            "triangles": tris,
            "attributes": sorted(attrs),
            "min": [round(v, 4) for v in lo] if verts else None,
            "max": [round(v, 4) for v in hi] if verts else None,
        }
        total_vertices += verts
        total_triangles += tris
    return {
        "version": version,
        "length": length,
        "chunks": [{"type": hex(c[0]), "length": c[2]} for c in chunks],
        "node_count": len(nodes),
        "mesh_count": len(meshes),
        "prefab_count": len(prefabs),
        "total_vertices": total_vertices,
        "total_triangles": total_triangles,
        "prefabs": prefabs,
    }


def inspect_manifest(manifest: dict, glb: dict | None) -> dict:
    data = manifest.get("data", {})
    placements = [p for items in data.values() for p in items]
    sizes = Counter({key: len(items) for key, items in data.items()})
    special = sorted(key for key in data if key.startswith(("SPECIAL.", "DYNAMIC.")))
    summary = {
        "fileVersion": manifest.get("fileVersion"),
        "name": manifest.get("name"),
        "skybox": manifest.get("skybox"),
        "width": manifest.get("width"),
        "height": manifest.get("height"),
        "depth": manifest.get("depth"),
        "extents": manifest.get("extents"),
        "prefab_kinds": len(data),
        "total_placements": len(placements),
        "top_prefabs": sizes.most_common(10),
        "special_keys": special,
        "spawn_red": len(data.get("SPECIAL.spawn-red.none", [])),
        "spawn_blue": len(data.get("SPECIAL.spawn-blue.none", [])),
        "spatula_spawns": data.get("SPECIAL.spatula.none", []),
        "capture_zones": len(data.get("DYNAMIC.capture-zone.none", [])),
        "sun": manifest.get("sun"),
        "fog": manifest.get("fog"),
    }
    if glb is not None:
        names = set(glb["prefabs"])
        matched = [k for k in data if k in names]
        missing = [k for k in data if k not in names]
        summary["glb_matched_prefabs"] = len(matched)
        summary["glb_missing_prefabs"] = missing
        summary["glb_unused_prefabs"] = len(names - set(data))
    return summary


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--js", default="analysis/raw/shellshock.js", help="path to shellshock.js")
    parser.add_argument("--map", type=int, required=True, help="map index from the catalog")
    parser.add_argument("--out", help="output folder (default: analysis/maps/<idx>_<filename>)")
    parser.add_argument("--base-url", default=BASE_URL)
    parser.add_argument("--skip-glb", action="store_true", help="skip models/map.glb download")
    parser.add_argument("--summary-only", action="store_true", help="print summary JSON")
    args = parser.parse_args()

    maps = parse_maps(Path(args.js).read_text(encoding="utf-8", errors="replace"))
    if not 0 <= args.map < len(maps):
        raise SystemExit(f"map index must be 0..{len(maps) - 1}")
    info = maps[args.map]
    out = Path(args.out) if args.out else Path("analysis/maps") / f"{args.map}_{info['filename']}"
    out.mkdir(parents=True, exist_ok=True)
    base = args.base_url.rstrip("/") + "/"

    manifest_url = f"{base}maps/{info['filename']}.json?{info['hash']}"
    lightmap_url = f"{base}maps/{info['filename']}.lightmap?{info['hash']}"
    glb_url = f"{base}models/map.glb"

    manifest_raw = fetch(manifest_url)
    manifest = json.loads(manifest_raw.decode("utf-8"))
    (out / f"{info['filename']}.json").write_bytes(manifest_raw)
    print(f"map {args.map}: {info['name']} ({info['filename']}) -> {out}")
    print(f"  manifest {len(manifest_raw)} bytes from {manifest_url}")

    lightmap_raw = fetch(lightmap_url)
    (out / f"{info['filename']}.lightmap").write_bytes(lightmap_raw)
    print(f"  lightmap {len(lightmap_raw)} bytes from {lightmap_url}")

    glb = None
    if not args.skip_glb:
        glb_raw = fetch(glb_url)
        (out / "map.glb").write_bytes(glb_raw)
        glb = parse_glb(glb_raw)
        print(
            f"  map.glb {len(glb_raw)} bytes: {glb['prefab_count']} prefabs, "
            f"{glb['total_vertices']} verts, {glb['total_triangles']} tris"
        )

    summary = inspect_manifest(manifest, glb)
    (out / "summary.json").write_text(json.dumps(summary, indent=2), encoding="utf-8")
    if args.summary_only:
        print(json.dumps(summary, indent=2))
    else:
        print(
            f"  grid {summary['width']}x{summary['height']}x{summary['depth']}, "
            f"{summary['prefab_kinds']} prefab kinds, {summary['total_placements']} placements"
        )
        print(
            f"  spawns red={summary['spawn_red']} blue={summary['spawn_blue']} "
            f"spatula={summary['spatula_spawns']} capture_zones={summary['capture_zones']}"
        )
        if glb is not None:
            print(
                f"  prefab match: {summary['glb_matched_prefabs']}/{summary['prefab_kinds']} "
                f"missing={summary['glb_missing_prefabs']}"
            )
        print(f"  top prefabs: {summary['top_prefabs'][:5]}")


if __name__ == "__main__":
    main()
