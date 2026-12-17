"""Summarize a capture produced by capture_web.py."""
import argparse
import base64
import json
from pathlib import Path

STATIC_EXT = (".png", ".jpg", ".jpeg", ".webp", ".gif", ".svg", ".css", ".woff", ".woff2",
              ".ttf", ".mp3", ".ogg", ".mp4", ".ico", ".wasm")


def preview(payload):
    if payload["type"] == "text":
        text = payload["data"]
        return text if len(text) <= 600 else text[:600] + f"... ({len(text)} chars)"
    raw = base64.b64decode(payload["b64"])
    hexpart = " ".join(f"{b:02x}" for b in raw[:96])
    extra = f" ... ({len(raw)} bytes)" if len(raw) > 96 else ""
    ascii_preview = "".join(chr(b) if 32 <= b < 127 else "." for b in raw[:96])
    return f"[{len(raw)} bytes] hex={hexpart}{extra}\n      ascii={ascii_preview}"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("capture")
    ap.add_argument("--ws", action="store_true")
    ap.add_argument("--http", action="store_true")
    ap.add_argument("--console", action="store_true")
    ap.add_argument("--frames", type=int, default=6)
    args = ap.parse_args()
    data = json.loads(Path(args.capture).read_text(encoding="utf-8"))

    if args.http:
        print("=== interesting HTTP ===")
        for r in data["requests"]:
            url = r["url"].split("?")[0]
            if r["type"] in ("image", "stylesheet", "font", "media"):
                continue
            if url.lower().endswith(STATIC_EXT):
                continue
            print(f"{r['t']:>7}s {r['method']:<5} {r['type']:<10} {r['url'][:180]}")
    if args.ws:
        print("=== websockets ===")
        for ws in data["websockets"]:
            print(f"\n{ws['url']}  frames={len(ws['frames'])} closed={ws.get('closed')}")
            for f in ws["frames"][:args.frames]:
                print(f"  {f['dir']:<4} {f['type']:<6} {preview(f)}")
    if args.console:
        print("=== console / page errors ===")
        for c in data["console"][-80:]:
            print(f"{c['t']:>7}s {c['type']:<8} {c['text'][:300]}")
        for e in data["page_errors"][-20:]:
            print(f"{e['t']:>7}s PAGEERROR {e['error'][:300]}")
    print("\nfinal_url=", data.get("final_url"), "| clicks=", data.get("clicks"))


if __name__ == "__main__":
    main()
