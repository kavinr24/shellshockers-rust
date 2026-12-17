"""Join a live game, wiggle the mouse, and record view -> coords pairs.

Usage:
  python tools/capture_view_probe.py --out analysis/captures/view_probe.json > analysis/raw/view_probe.log 2>&1
"""
import argparse
import base64
import json
import os
import time
from collections import Counter
from pathlib import Path

from playwright.sync_api import sync_playwright


def frame_to_json(payload):
    if isinstance(payload, bytes):
        return {"type": "binary", "len": len(payload), "b64": base64.b64encode(payload).decode("ascii")}
    return {"type": "text", "data": payload}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--url", default="https://shellshock.io/")
    ap.add_argument("--out", default="analysis/captures/view_probe.json")
    ap.add_argument("--steps", type=int, default=110)
    args = ap.parse_args()

    out = {"url": args.url, "started": time.time(), "websockets": [], "console": [], "page_errors": []}
    Path(args.out).parent.mkdir(parents=True, exist_ok=True)
    t0 = time.time()

    def log(*parts):
        print(f"[{time.time() - t0:6.2f}s]", *parts, flush=True)

    with sync_playwright() as p:
        browser = p.chromium.launch(
            channel="chrome",
            headless=True,
            args=["--enable-unsafe-swiftshader", "--ignore-gpu-blocklist", "--autoplay-policy=no-user-gesture-required", "--mute-audio"],
        )
        page = browser.new_context(viewport={"width": 1280, "height": 800}).new_page()
        page.on("pageerror", lambda e: out["page_errors"].append(str(e)[:300]))
        game_recs = []

        def on_websocket(ws):
            path = ws.url.split("?")[0].rstrip("/")
            if "/game/" not in path or path.endswith("/game"):
                return
            rec = {"t": round(time.time() - t0, 3), "url": ws.url, "frames": []}
            out["websockets"].append(rec)
            game_recs.append(rec)
            ws.on("framesent", lambda payload: rec["frames"].append({"t": round(time.time() - t0, 3), "dir": "sent", **frame_to_json(payload)}))
            ws.on("framereceived", lambda payload: rec["frames"].append({"t": round(time.time() - t0, 3), "dir": "recv", **frame_to_json(payload)}))

        page.on("websocket", on_websocket)
        page.goto(args.url, wait_until="domcontentloaded", timeout=60000)
        page.wait_for_selector("button.play-button", timeout=40000)
        page.click("button.play-button")
        deadline = time.time() + 45
        while time.time() < deadline and not game_recs:
            page.wait_for_timeout(150)
        if not game_recs:
            log("no game socket")
            os._exit(1)
        rec = game_recs[0]
        deadline = time.time() + 30
        while time.time() < deadline:
            if any(f["dir"] == "recv" and f["type"] == "binary" and f["len"] > 100 for f in rec["frames"]):
                break
            page.wait_for_timeout(150)
        log("state frames arrived")
        page.wait_for_timeout(4200)
        page.keyboard.press("Escape")
        page.wait_for_timeout(350)
        clicked = False
        for loc in [page.get_by_role("button", name="PLAY", exact=True), page.get_by_text("PLAY", exact=True)]:
            try:
                if loc.count() > 0 and loc.last.is_visible():
                    loc.last.click(timeout=3000)
                    clicked = True
                    break
            except Exception:
                pass
        if not clicked:
            page.mouse.click(700, 395)
        log("clicked PLAY" if clicked else "PLAY fallback click")
        page.wait_for_timeout(800)
        # Click the view to grab pointer lock, then wiggle the mouse.
        page.mouse.click(640, 430)
        page.wait_for_timeout(300)
        log("wiggling mouse")
        for i in range(args.steps):
            x = 640 + ((i * 73) % 400) - 200
            y = 430 + ((i * 37) % 240) - 120
            page.mouse.move(x, y)
            page.wait_for_timeout(45)
        page.wait_for_timeout(400)
        out["finished"] = time.time()
        sent = [f for f in rec["frames"] if f["dir"] == "sent" and f["type"] == "binary" and f["len"] > 0]
        log("sent", len(sent), Counter(base64.b64decode(f["b64"])[0] for f in sent))
        Path(args.out).write_text(json.dumps(out), encoding="utf-8")
        log("saved", args.out)
        os._exit(0)


if __name__ == "__main__":
    main()
