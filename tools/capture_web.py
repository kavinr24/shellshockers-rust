"""Capture HTTP and WebSocket traffic from a page in Chrome.

Usage:
  python tools/capture_web.py https://shellshock.io/ --seconds 15 --out analysis/captures/home.json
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
    ap.add_argument("url")
    ap.add_argument("--seconds", type=float, default=15)
    ap.add_argument("--out", default="analysis/captures/capture.json")
    ap.add_argument("--screenshot", default=None)
    ap.add_argument("--click", action="append", default=[], help="Text or CSS selector to click after load")
    ap.add_argument("--wait-after-click", type=float, default=10)
    ap.add_argument("--headed", action="store_true")
    ap.add_argument("--ignore-https-errors", action="store_true")
    args = ap.parse_args()

    out = {"url": args.url, "started": time.time(), "requests": [], "responses": [], "websockets": [],
           "console": [], "page_errors": [], "clicks": []}
    Path(args.out).parent.mkdir(parents=True, exist_ok=True)

    with sync_playwright() as p:
        browser = p.chromium.launch(
            channel="chrome",
            headless=not args.headed,
            args=[
                "--enable-unsafe-swiftshader",
                "--ignore-gpu-blocklist",
                "--autoplay-policy=no-user-gesture-required",
                "--mute-audio",
            ],
        )
        context = browser.new_context(
            viewport={"width": 1280, "height": 800},
            ignore_https_errors=args.ignore_https_errors,
        )
        page = context.new_page()

        page.on("request", lambda r: out["requests"].append({
            "t": round(time.time() - out["started"], 3), "method": r.method, "url": r.url,
            "type": r.resource_type}))
        page.on("response", lambda r: out["responses"].append({
            "t": round(time.time() - out["started"], 3), "status": r.status, "url": r.url,
            "content_type": r.headers.get("content-type", "")}))
        page.on("console", lambda m: out["console"].append({
            "t": round(time.time() - out["started"], 3), "type": m.type, "text": m.text[:1000]}))
        page.on("pageerror", lambda e: out["page_errors"].append({
            "t": round(time.time() - out["started"], 3), "error": str(e)[:1000]}))

        def on_websocket(ws):
            rec = {"t": round(time.time() - out["started"], 3), "url": ws.url, "frames": []}
            out["websockets"].append(rec)

            def add(direction, payload):
                item = {"dir": direction, **frame_to_json(payload)}
                rec["frames"].append(item)

            ws.on("framesent", lambda payload: add("sent", payload))
            ws.on("framereceived", lambda payload: add("recv", payload))
            ws.on("socketerror", lambda err: rec.setdefault("errors", []).append(str(err)))
            ws.on("close", lambda: rec.__setitem__("closed", round(time.time() - out["started"], 3)))

        page.on("websocket", on_websocket)

        try:
            page.goto(args.url, wait_until="domcontentloaded", timeout=60000)
        except Exception as e:  # keep whatever we captured
            out["goto_error"] = str(e)
        page.wait_for_timeout(args.seconds * 1000)

        for sel in args.click:
            try:
                if sel.startswith("button:"):
                    loc = page.get_by_role("button", name=sel[len("button:"):], exact=True).first
                elif sel.startswith("text:"):
                    loc = page.get_by_text(sel[len("text:"):], exact=True).first
                else:
                    loc = page.locator(sel).first
                loc.click(timeout=5000)
                out["clicks"].append({"selector": sel, "ok": True, "url_after": page.url})
            except Exception as e:
                out["clicks"].append({"selector": sel, "ok": False, "error": str(e)[:300]})
                continue
            page.wait_for_timeout(args.wait_after_click * 1000)

        out["final_url"] = page.url
        out["title"] = page.title()
        if args.screenshot:
            Path(args.screenshot).parent.mkdir(parents=True, exist_ok=True)
            try:
                page.screenshot(path=args.screenshot, full_page=False)
            except Exception as e:
                out["screenshot_error"] = str(e)[:300]

        out["finished"] = time.time()
        Path(args.out).write_text(json.dumps(out, indent=1), encoding="utf-8")
        print(f"final_url={out.get('final_url')} title={out.get('title')!r}", flush=True)
        print(f"requests={len(out['requests'])} responses={len(out['responses'])} sockets={len(out['websockets'])}", flush=True)
        for ws in out["websockets"]:
            print(f"  ws {ws['url']} frames={len(ws['frames'])}", flush=True)
        # browser.close() can hang with some Chrome builds; the capture is already saved.
        os._exit(0)


if __name__ == "__main__":
    main()
