# Webhook plugins (phase 2)

Spoolodex already emits domain events on an in-process bus
(`src/events.rs`). Nothing subscribes to that bus yet, so **outbound webhooks
are not implemented** — this directory documents the contract they will use, so
that external scripts can be written against a stable shape and the
implementation has something to satisfy.

Treat this as an interface specification, not a feature. When webhooks ship, the
payloads below are what your receiver will see; until then you can replay the
sample files at your own receiver to develop against them.

## Event shape

Every request is `POST` with `Content-Type: application/json` and a body that is
internally tagged by `type`:

```json
{ "type": "spool_created", "spool_id": 1, "short_code": "SP-0001" }
```

| `type` | Fields |
|---|---|
| `spool_created` | `spool_id`, `short_code` |
| `spool_moved` | `spool_id`, `to_location_id` (may be `null`) |
| `location_created` | `location_id`, `short_code` |

Sample bodies are in this directory as `sample-*.json`. There is a test
(`tests/event_contract.rs`) that fails if these files drift from what the code
actually serialises.

## Trying it now

The receiver here is a standard-library Python script that validates and logs
whatever it is sent:

```bash
python plugins.example/webhook/receiver.py --port 9000
```

It rejects anything that is not a known event type, which is the quickest way to
notice a contract change.

Replay a sample at it:

```bash
curl -sS -X POST http://127.0.0.1:9000/ \
  -H 'Content-Type: application/json' \
  --data-binary @plugins.example/webhook/sample-spool-moved.json
```

## What a real plugin would do

The intended shape is one HTTP POST per event, in-process, best-effort: a slow
or failing subscriber must never block a scan or fail a request. Once
implemented, configuring a webhook URL will be a setting rather than code.

Later milestones may add sandboxed in-process plugins (Rhai or Extism/WASM) for
things that should run close to the data rather than over HTTP. That is why the
event enum exists now rather than being bolted on later.
