# Security model

Spoolodex is designed for a trusted home network. Being explicit about that is
more useful than a checklist nobody reads.

## There is no authentication

**Any device that can reach the port can read and change everything.** There
are no user accounts, no tokens, and no per-request authorisation. This is a
deliberate v1 scope decision from the project plan, not an oversight.

Practical consequences:

- Do not port-forward it to the internet.
- Do not put it on a network you do not trust, including guest Wi-Fi.
- If you need remote access, put it behind something that does authentication —
  Tailscale, WireGuard, or a reverse proxy with auth — rather than exposing the
  port.

Adding local users and OIDC is planned as a later milestone.

## What is protected

| Concern | Handling |
|---|---|
| Injected SQL | All queries are parameterised. The one dynamic construction is a `QueryBuilder` that only ever binds values, never interpolates them. |
| Full-text search injection | User text is reduced to alphanumeric prefix terms before reaching FTS5, so quotes and operators cannot become syntax. |
| Path traversal | `GET /images/{file}` accepts only `{digits}.jpg`, which are names the server generates. Anything else 404s. |
| Malicious uploads | Uploads are size-capped and identified by sniffing the bytes, not by trusting the declared content type. |
| Oversized uploads | Rejected at 8 MB before any decoding happens. |
| Secret leakage | `OPENAI_API_KEY` is `serde(skip)`, so it cannot be read from `config.toml`. It is never logged, and provider error bodies are returned without it. |
| Internal errors | Clients get "internal server error"; details go to the log only. |

## Outbound requests

Spoolodex makes outbound requests only when you invoke a feature that needs
them:

- **Barcode lookup** — `world.openfoodfacts.org` and `api.upcitemdb.com`, when
  `BARCODE_LOOKUP` is on. A scanned barcode is sent to both.
- **Photo recognition** — the configured provider (currently OpenAI) when
  `VISION_PROVIDER=openai` and you submit a photo. The image is sent to that
  provider.

Set `BARCODE_LOOKUP=off` and leave `VISION_PROVIDER` unset to make the app fully
offline. Nothing else phones home; there is no telemetry.

## Transport

Plain HTTP is the default. Set `TLS_CERT` and `TLS_KEY` to serve HTTPS
directly, or terminate TLS in front of it. Note that browsers will not expose
the phone camera or Web NFC over plain HTTP on a LAN address — see
[docs/INSTALL-PI.md](./docs/INSTALL-PI.md).

## Reporting a problem

Use GitHub's private vulnerability reporting:
<https://github.com/CrazyOldWizard/Spoolodex/security/advisories/new>.
If that is unavailable, open an issue asking for a private contact route;
please do not include vulnerability details in a public issue.

## Dependencies

Dependabot is configured for Cargo, Docker and GitHub Actions updates. Minor
and patch updates are grouped; major updates are left for manual review.
`cargo deny` is not wired into CI yet. Third-party code is limited to the crates
in `Cargo.toml`; the one vendored asset is `@zxing/browser` (MIT, see
`static/vendor/ZXING-LICENSE.txt`).
