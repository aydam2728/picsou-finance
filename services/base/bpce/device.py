"""What makes the bank recognise Picsou's browser: the cookies and local storage a browser keeps.

A login used to start from an empty browser every time, so the bank saw an unknown device and
asked for a Sécur'Pass approval every time, which it does not ask of a member's own browser once
it knows it. A finished login now hands back what that browser would have kept, and the next one
starts from it. Whether to ask for an approval stays the bank's decision, at each login.

  * Only what outlives a browser is kept: cookies valid for more than a day, and local storage.
    The session cookies of the login itself (the SSO cookies) are never part of it.
  * Only the bank's own domain, like everything else in this package.
  * It is stored with the session, encrypted by the backend, and removed with it. An unreadable
    or stale one is ignored: the login goes on as from a new device.
  * Names and values are never logged.
"""

from __future__ import annotations

import json
import time
import urllib.parse
from typing import Any

from .site import Site

# A cookie that dies sooner belongs to the session, not to the device.
MIN_REMAINING_SECONDS = 24 * 3600
# The session state is at most 200 000 characters, cookies of the session included.
MAX_LENGTH = 60_000
_COOKIE_TEXT = ("name", "value", "domain", "path")


def _of_the_bank(site: Site, host: str) -> bool:
    bare = host.lstrip(".").lower()
    return bare == site.domain or bare.endswith("." + site.domain)


def _cookie(site: Site, raw: Any, now: float) -> dict[str, Any] | None:
    if not isinstance(raw, dict) or not all(isinstance(raw.get(k), str) for k in _COOKIE_TEXT):
        return None
    expires = raw.get("expires")
    if isinstance(expires, bool) or not isinstance(expires, (int, float)):
        return None
    if not raw["name"] or not _of_the_bank(site, raw["domain"]) or expires < now + MIN_REMAINING_SECONDS:
        return None
    same_site = raw.get("sameSite")
    return {
        **{k: raw[k] for k in _COOKIE_TEXT},
        "expires": expires,
        "httpOnly": raw.get("httpOnly") is True,
        "secure": raw.get("secure") is True,
        "sameSite": same_site if same_site in ("Strict", "Lax", "None") else "Lax",
    }


def _origin(site: Site, raw: Any) -> dict[str, Any] | None:
    if not isinstance(raw, dict) or not isinstance(raw.get("origin"), str):
        return None
    try:
        parts = urllib.parse.urlsplit(raw["origin"])
    except ValueError:
        return None
    if parts.scheme != "https" or not parts.hostname or not _of_the_bank(site, parts.hostname):
        return None
    entries = raw.get("localStorage")
    kept = [
        {"name": e["name"], "value": e["value"]}
        for e in (entries if isinstance(entries, list) else [])
        if isinstance(e, dict) and isinstance(e.get("name"), str) and isinstance(e.get("value"), str)
    ]
    return {"origin": raw["origin"], "localStorage": kept} if kept else None


def clean(site: Site, raw: Any, now: float | None = None) -> dict[str, Any] | None:
    """The part of a browser's storage state worth keeping, or None when there is none.

    The same filter reads what Playwright hands over and what the backend sends back, so nothing
    enters a browser that would not have been kept.
    """
    if not isinstance(raw, dict):
        return None
    now = time.time() if now is None else now
    cookies = raw.get("cookies")
    origins = raw.get("origins")
    kept_cookies = [c for c in (_cookie(site, r, now) for r in (cookies if isinstance(cookies, list) else [])) if c]
    kept_origins = [o for o in (_origin(site, r) for r in (origins if isinstance(origins, list) else [])) if o]
    for origins_kept in (kept_origins, []):
        device = {"cookies": kept_cookies, "origins": origins_kept}
        if len(json.dumps(device)) <= MAX_LENGTH:
            return device if kept_cookies or origins_kept else None
    return None
