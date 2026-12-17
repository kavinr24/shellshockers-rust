"""Join a live game in Chrome, respawn, press action keys, and record game frames.

Usage:
  python tools/capture_action_probe.py --out analysis/captures/action_probe.json > analysis/raw/action_probe.log 2>&1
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
    ap.add_argument("--out", default="analysis/captures/action_probe.json")
    args = ap.parse_args()

    out = {"url": args.url, "started": time.time(), "websockets": [], "markers": [], "console": [], "page_errors": []}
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
        page.on("console", lambda m: out["console"].append({"t": round(time.time() - t0, 3), "type": m.type, "text": m.text[:300]}))
        page.on("pageerror", lambda e: out["page_errors"].append({"t": round(time.time() - t0, 3), "error": str(e)[:400]}))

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
                rec["frames"].append({"t": round(time.time() - t0, 3), "dir": direction, **frame_to_json(payload)})

            ws.on("framesent", lambda payload: add("sent", payload))
            ws.on("framereceived", lambda payload: add("recv", payload))
            ws.on("close", lambda: rec.__setitem__("closed", round(time.time() - t0, 3)))

        page.on("websocket", on_websocket)
        page.goto(args.url, wait_until="domcontentloaded", timeout=60000)
        page.wait_for_selector("button.play-button", timeout=40000)
        log("clicking Play")
        page.click("button.play-button")

        deadline = time.time() + 45
        while time.time() < deadline and not game_recs:
            page.wait_for_timeout(150)
        if not game_recs:
            log("no game socket appeared")
            os._exit(1)
        rec = game_recs[0]
        deadline = time.time() + 30
        while time.time() < deadline:
            if any(f["dir"] == "recv" and f["type"] == "binary" and f["len"] > 100 for f in rec["frames"]):
                break
            page.wait_for_timeout(150)
        log("game state frames arrived")
        page.wait_for_timeout(4500)

        page.keyboard.press("Escape")
        page.wait_for_timeout(400)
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
                log("PLAY click", name, "failed:", str(e)[:100])
        if not clicked:
            log("PLAY button not found; clicking fixed coordinate")
            page.mouse.click(700, 395)
        page.wait_for_timeout(1000)

        def marker(name):
            t = round(time.time() - t0, 3)
            out["markers"].append({"t": t, "name": name})
            log("marker", name)

        def pause(ms):
            page.wait_for_timeout(ms)

        marker("idle")
        pause(500)
        page.mouse.click(640, 400)
        pause(600)
        marker("fire_primary_down")
        page.mouse.move(640, 400)
        page.mouse.down()
        pause(800)
        page.mouse.up()
        marker("fire_primary_up")
        pause(900)
        marker("reload_primary")
        page.keyboard.press("r")
        pause(1800)
        marker("swap_key")
        page.keyboard.press("e")
        pause(900)
        marker("fire_secondary_down")
        page.mouse.down()
        pause(500)
        page.mouse.up()
        marker("fire_secondary_up")
        pause(900)
        marker("reload_secondary")
        page.keyboard.press("r")
        pause(1600)
        marker("grenade_hold")
        page.keyboard.down("q")
        pause(600)
        page.keyboard.up("q")
        pause(1500)
        marker("melee_key")
        page.keyboard.press("f")
        pause(1000)
        marker("chat_enter")
        page.keyboard.press("Enter")
        pause(250)
        page.keyboard.type("gg")
        pause(150)
        page.keyboard.press("Enter")
        pause(900)
        marker("end")
        pause(500)

        out["finished"] = time.time()
        sent = [f for f in rec["frames"] if f["dir"] == "sent" and f["type"] == "binary" and f["len"] > 0]
        log("sent frames", len(sent), "opcodes", Counter(base64.b64decode(f["b64"])[0] for f in sent))
        Path(args.out).write_text(json.dumps(out), encoding="utf-8")
        log("saved", args.out)
        os._exit(0)


if __name__ == "__main__":
    main()
