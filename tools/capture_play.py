"""Play a live match in Chrome and capture incoming/outgoing game frames.

Usage (redirect output to a file; Chrome children can hold pipes open):
  python tools/capture_play.py --out analysis/captures/play_live.json --play-seconds 8 > analysis/raw/capture_play.log 2>&1
"""
import argparse
import base64
import json
import os
import time
from pathlib import Path

from playwright.sync_api import sync_playwright


def frame_to_json(payload):
    if isinstance(payload, bytes):
        return {"type": "binary", "len": len(payload), "b64": base64.b64encode(payload).decode("ascii")}
    return {"type": "text", "data": payload}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--url", default="https://shellshock.io/")
    ap.add_argument("--out", default="analysis/captures/play_live.json")
    ap.add_argument("--play-seconds", type=float, default=8)
    ap.add_argument("--screenshot-prefix", default=None)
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
            args=[
                "--enable-unsafe-swiftshader",
                "--ignore-gpu-blocklist",
                "--autoplay-policy=no-user-gesture-required",
                "--mute-audio",
            ],
        )
        context = browser.new_context(viewport={"width": 1280, "height": 800})
        page = context.new_page()
        page.on("console", lambda m: out["console"].append({"t": round(time.time() - t0, 3), "type": m.type, "text": m.text[:400]}))
        page.on("pageerror", lambda e: out["page_errors"].append({"t": round(time.time() - t0, 3), "error": str(e)[:600]}))

        game_recs = []

        def on_websocket(ws):
            path = ws.url.split("?")[0].rstrip("/")
            if "/game/" not in path or path.endswith("/game"):
                return
            rec = {"t": round(time.time() - t0, 3), "url": ws.url, "frames": []}
            out["websockets"].append(rec)
            game_recs.append(rec)
            log("game socket:", ws.url)

            def add(direction, payload):
                item = {"t": round(time.time() - t0, 3), "dir": direction, **frame_to_json(payload)}
                rec["frames"].append(item)

            ws.on("framesent", lambda payload: add("sent", payload))
            ws.on("framereceived", lambda payload: add("recv", payload))
            ws.on("close", lambda: rec.__setitem__("closed", round(time.time() - t0, 3)))

        page.on("websocket", on_websocket)

        page.goto(args.url, wait_until="domcontentloaded", timeout=60000)
        page.wait_for_selector("button.play-button", timeout=40000)
        log("clicking Play")
        page.click("button.play-button")

        # Wait for the game socket and its first big state frame.
        deadline = time.time() + 50
        while time.time() < deadline and not game_recs:
            page.wait_for_timeout(200)
        if not game_recs:
            log("no game socket appeared")
        else:
            rec = game_recs[0]
            deadline = time.time() + 30
            while time.time() < deadline:
                if any(f["dir"] == "recv" and f["type"] == "binary" and f["len"] > 100 for f in rec["frames"]):
                    break
                page.wait_for_timeout(200)
            log("game state frames arrived")
            page.wait_for_timeout(4500)

        # Close the How To Play modal (Escape or the X at top-right).
        page.keyboard.press("Escape")
        page.wait_for_timeout(600)
        try:
            howto = page.get_by_text("HOW TO PLAY", exact=False).first
            if howto.is_visible():
                log("How To Play still visible; clicking X coordinate")
                page.mouse.click(941, 177)
                page.wait_for_timeout(600)
        except Exception as e:
            log("howto check:", str(e)[:120])

        if args.screenshot_prefix:
            page.screenshot(path=args.screenshot_prefix + "_before_play.png")

        # Click the green PLAY button in the game menu to respawn.
        log("clicking PLAY button")
        clicked = False
        for name, loc in [
            ("role", page.get_by_role("button", name="PLAY", exact=True)),
            ("text", page.get_by_text("PLAY", exact=True)),
        ]:
            try:
                if loc.count() > 0 and loc.last.is_visible():
                    loc.last.click(timeout=3000)
                    log("clicked PLAY via", name)
                    clicked = True
                    break
            except Exception as e:
                log("PLAY click", name, "failed:", str(e)[:120])
        if not clicked:
            log("PLAY button not found; clicking fixed coordinate")
            page.mouse.click(700, 395)
        page.wait_for_timeout(1800)
        page.screenshot(path=(args.screenshot_prefix or "analysis/captures/play_live") + "_spawned.png")

        # Move and look around for a few seconds.
        log("holding W and moving mouse")
        page.keyboard.down("w")
        page.mouse.move(640, 430)
        for step in range(20):
            page.mouse.move(640 + step * 6, 430 + (step % 5) * 3)
            if step == 8:
                page.mouse.down()
                page.mouse.up()
            if step == 12:
                page.keyboard.press("Space")
            page.wait_for_timeout(100)
        # Keep moving for the remainder.
        remaining = max(0.0, args.play_seconds - 2.0)
        page.wait_for_timeout(int(remaining * 1000))
        page.keyboard.up("w")
        page.screenshot(path=(args.screenshot_prefix or "analysis/captures/play_live") + "_end.png")

        out["finished"] = time.time()
        for rec in game_recs:
            sent = [f for f in rec["frames"] if f["dir"] == "sent"]
            recv = [f for f in rec["frames"] if f["dir"] == "recv"]
            log("socket frames: sent", len(sent), "recv", len(recv))
            from collections import Counter
            log("sent opcodes:", Counter(base64.b64decode(f["b64"])[0] for f in sent if f["type"] == "binary" and f["len"] > 0))
        Path(args.out).write_text(json.dumps(out), encoding="utf-8")
        log("saved", args.out)
        # browser.close() can hang with some Chrome builds; the capture is already saved.
        os._exit(0)


if __name__ == "__main__":
    main()
