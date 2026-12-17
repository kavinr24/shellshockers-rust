"""Open Shell Shockers in Chrome, complete the normal guest login, and save the session.

The web client does an anonymous Firebase sign-up, then authenticates on
wss://shellshock.io/services/. The server replies with a playerOutput object that
contains sessionId / session / firebaseId. Those three values are what the
matchmaker and game servers use. Cloudflare Turnstile is solved by the real
browser as part of this flow, so this helper does not bypass it.

Usage:
  python tools/get_session.py --out analysis/session.json
"""
import argparse
import json
import os
import re
import time
from pathlib import Path

from playwright.sync_api import sync_playwright


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", default="analysis/session.json")
    ap.add_argument("--seconds", type=float, default=75)
    ap.add_argument("--headed", action="store_true")
    args = ap.parse_args()

    saved = {"done": False}

    def save_from_text(text):
        if saved["done"] or "playerOutput" not in text:
            return
        try:
            msg = json.loads(text)
        except Exception:
            return
        po = msg.get("playerOutput") if isinstance(msg, dict) else None
        if not isinstance(po, dict) or not po.get("sessionId"):
            return
        session = {
            "id": po.get("id"),
            "firebaseId": po["firebaseId"],
            "sessionId": po["sessionId"],
            "session": po["session"],
            "savedAt": int(time.time()),
        }
        out = Path(args.out)
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_text(json.dumps(session, indent=1), encoding="utf-8")
        saved["done"] = True

    with sync_playwright() as p:
        browser = p.chromium.launch(
            channel="chrome",
            headless=not args.headed,
            args=["--enable-unsafe-swiftshader", "--mute-audio", "--autoplay-policy=no-user-gesture-required"],
        )
        page = browser.new_page(viewport={"width": 1280, "height": 800})

        def on_websocket(ws):
            def on_frame(payload):
                if isinstance(payload, str):
                    save_from_text(payload)
            ws.on("framereceived", on_frame)

        page.on("websocket", on_websocket)
        try:
            page.goto("https://shellshock.io/", wait_until="domcontentloaded", timeout=60000)
        except Exception as e:
            print("goto warning:", str(e)[:200], flush=True)

        # The guest login only starts when Play is clicked.
        try:
            page.locator("button.play-button").click(timeout=25000)
            print("clicked Play", flush=True)
        except Exception as e:
            print("could not click Play:", str(e)[:200], flush=True)

        deadline = time.time() + args.seconds
        while time.time() < deadline and not saved["done"]:
            page.wait_for_timeout(500)

        if saved["done"]:
            print("saved guest session to", args.out, flush=True)
        else:
            print("session was not received in time (Turnstile or network issue)", flush=True)
        # Playwright's close can hang with newer Chrome builds. Exit after flushing output.
        import sys
        sys.stdout.flush()
        sys.stderr.flush()
        os._exit(0 if saved["done"] else 1)


if __name__ == "__main__":
    main()
