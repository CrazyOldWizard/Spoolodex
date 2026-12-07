#!/usr/bin/env python3
"""Reference webhook receiver for Spoolodex.

Webhooks are not implemented in Spoolodex yet; this exists so the documented
event contract can be exercised today. Run it, then replay a sample:

    python receiver.py --port 9000
    curl -X POST http://127.0.0.1:9000/ \
      -H 'Content-Type: application/json' \
      --data-binary @sample-spool-moved.json

Standard library only, deliberately: a plugin example that needs a package
manager installed is a plugin example nobody runs.
"""

from __future__ import annotations

import argparse
import json
from http.server import BaseHTTPRequestHandler, HTTPServer

# Field names each event type must carry. Keep in step with src/events.rs and
# with the sample-*.json files; tests/event_contract.rs guards the samples.
EVENT_FIELDS = {
    "spool_created": ("spool_id", "short_code"),
    "spool_moved": ("spool_id", "to_location_id"),
    "location_created": ("location_id", "short_code"),
}


def validate(payload: object) -> str | None:
    """Return an error message, or None when the payload is acceptable."""
    if not isinstance(payload, dict):
        return "body must be a JSON object"

    event_type = payload.get("type")
    if not isinstance(event_type, str):
        return "missing string field 'type'"

    expected = EVENT_FIELDS.get(event_type)
    if expected is None:
        return f"unknown event type {event_type!r}; expected one of {sorted(EVENT_FIELDS)}"

    for field in expected:
        if field not in payload:
            return f"{event_type} is missing field {field!r}"

    # The one nullable field in the contract.
    if event_type == "spool_moved":
        target = payload["to_location_id"]
        if target is not None and not isinstance(target, int):
            return "'to_location_id' must be an integer or null"

    return None


class Handler(BaseHTTPRequestHandler):
    def do_POST(self) -> None:  # noqa: N802 - name mandated by http.server
        length = int(self.headers.get("Content-Length") or 0)
        raw = self.rfile.read(length)

        try:
            payload = json.loads(raw)
        except json.JSONDecodeError as error:
            return self._reply(400, {"error": f"invalid JSON: {error}"})

        problem = validate(payload)
        if problem is not None:
            self.log_message("rejected: %s", problem)
            return self._reply(400, {"error": problem})

        self.log_message("event: %s", json.dumps(payload, sort_keys=True))
        self._reply(200, {"ok": True})

    def _reply(self, status: int, body: dict) -> None:
        encoded = json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(encoded)))
        self.end_headers()
        self.wfile.write(encoded)

    def log_message(self, fmt: str, *args: object) -> None:
        # Quieter than the default, and without the client address noise.
        print(fmt % args, flush=True)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=9000)
    args = parser.parse_args()

    server = HTTPServer((args.host, args.port), Handler)
    print(f"listening on http://{args.host}:{args.port}/", flush=True)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        print("\nstopping", flush=True)
    finally:
        server.server_close()


if __name__ == "__main__":
    main()
