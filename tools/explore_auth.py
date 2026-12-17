"""Test the guest auth flow used by the web client.

Creates a Firebase anonymous user, then authenticates to the Shell Shockers
services WebSocket and prints the reply shape (secrets redacted).
"""
import asyncio
import json

import requests
import websockets

FIREBASE_API_KEY = "AIzaSyDP4SIjKaw6A4c-zvfYxICpbEjn1rRnN50"
SIGNUP_URL = f"https://identitytoolkit.googleapis.com/v1/accounts:signUp?key={FIREBASE_API_KEY}"
SERVICES_WS = "wss://shellshock.io/services/"


def redact(value):
    if isinstance(value, dict):
        out = {}
        for k, v in value.items():
            if k in ("sessionId", "firebaseId", "idToken", "refreshToken", "firebaseToken", "token"):
                out[k] = f"<redacted {type(v).__name__} len={len(v) if hasattr(v, '__len__') else '?'}>"
            else:
                out[k] = redact(v)
        return out
    if isinstance(value, str) and len(value) > 120:
        return value[:60] + f"...<{len(value)} chars>"
    return value


async def main():
    r = requests.post(SIGNUP_URL, json={"returnSecureToken": True}, timeout=20)
    print("firebase status:", r.status_code)
    data = r.json()
    if r.status_code != 200:
        print(json.dumps(redact(data)))
        return
    print("firebase keys:", sorted(data.keys()))
    token = data["idToken"]
    async with websockets.connect(SERVICES_WS, open_timeout=20) as ws:
        await ws.send(json.dumps({"cmd": "auth", "firebaseToken": token}))
        for _ in range(4):
            try:
                msg = await asyncio.wait_for(ws.recv(), timeout=12)
            except asyncio.TimeoutError:
                print("timeout waiting for services reply")
                break
            try:
                parsed = json.loads(msg)
            except Exception:
                print("non-json:", str(msg)[:200])
                continue
            if isinstance(parsed, dict) and "playerOutput" in parsed:
                po = parsed["playerOutput"]
                print("playerOutput keys:", sorted(po.keys()))
                print("playerOutput sample:", json.dumps(redact({k: po[k] for k in po if k not in ("statsLifetime", "ownedItemIds")}), indent=1)[:1600])
                break
            print("services msg:", json.dumps(redact(parsed))[:700])


if __name__ == "__main__":
    asyncio.run(main())
