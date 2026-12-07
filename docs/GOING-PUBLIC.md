# Before making this repository public

A checklist for flipping Spoolodex from private to public. Written after
inspecting this repository, so the "already clean" section reflects what was
actually verified rather than what is usually true.

## Already verified clean

Checked against the tracked files and the full commit history:

- **No credentials.** Scanned for `sk-…` keys, PEM private keys, and
  `OPENAI_API_KEY=…` assignments: no matches. `OPENAI_API_KEY` is `serde(skip)`
  in `src/config.rs`, so it cannot arrive via `config.toml`.
- **No data or key material ever committed.** Nothing matching `*.pem`,
  `*.key`, `*.db`, `*.db-wal`, `.env`, or `data/` appears in the history, not
  just the current tree.
- **No personal paths.** No `C:\Users\…` or similar leaks into tracked files.
- **IP addresses are placeholders.** `192.168.1.50` in the docs is an example,
  not the author's real address.
- **Third-party attribution present.** `LICENSE` (MIT) and
  `static/vendor/ZXING-LICENSE.txt` (MIT, for `@zxing/browser`) both ship.

## Decide before flipping

### 1. Your email address becomes public

Commit authors in the history are:

```
Ben Haycraft <haycraft2@gmail.com>
CrazyOldWizard <CrazyOldWizard@users.noreply.github.com>
```

The first is a real address, attached to every commit authored locally. Once
the repository is public, anyone can read it and scrapers will.

Pick one:

- **Accept it.** Fine for most hobby projects, and it is already in the history
  either way unless you rewrite.
- **Use the noreply address from now on** — future commits stop leaking it,
  past ones still do:

  ```bash
  git config user.email "CrazyOldWizard@users.noreply.github.com"
  ```

- **Rewrite the history** with `git-filter-repo --email-callback`. This changes
  every commit SHA and is irreversible without a backup. Only worth it if the
  address matters to you.

### 2. `PLAN.md` reads as an internal planning document

It contains the original design rationale, including a "do NOT run Postgres"
style of directness. It is genuinely useful context for a reader trying to
understand the constraints, so keeping it is reasonable — just know it was
written for you, not for an audience.

### 3. The security posture must be obvious, not buried

`SECURITY.md` states plainly that there is **no authentication**. Once public,
strangers may deploy this and port-forward it. Make sure the README's opening
section still leads with "LAN only", and consider adding a one-line warning
near the top if the audience grows.

## Do immediately after flipping

These become free on a public repository, and are unavailable while private on
GitHub Free.

### Enable branch protection

Now that the `migrations` CI job can actually gate merges:

```bash
gh api repos/CrazyOldWizard/Spoolodex/branches/main/protection \
  --method PUT -H "Accept: application/vnd.github+json" \
  --input - <<'JSON'
{
  "required_status_checks": {
    "strict": true,
    "contexts": ["migrations are append-only"]
  },
  "enforce_admins": false,
  "required_pull_request_reviews": null,
  "restrictions": null
}
JSON
```

Then **verify it took effect** — a `403` here means it silently did not:

```bash
gh api repos/CrazyOldWizard/Spoolodex/branches/main/protection \
  --jq '{enforce_admins: .enforce_admins, checks: .required_status_checks.contexts}'
```

If you configured a rule through the web UI while the repo was private, check
whether it survived the flip. A rule that was never enforced is easy to mistake
for one that is working.

### Turn on secret scanning and push protection

Free for public repositories, and it stops the *next* leak rather than this one.
Nested fields need a JSON body; bracket syntax does not work here.

```bash
gh api repos/CrazyOldWizard/Spoolodex \
  --method PATCH -H "Accept: application/vnd.github+json" \
  --input - <<'JSON'
{
  "security_and_analysis": {
    "secret_scanning": { "status": "enabled" },
    "secret_scanning_push_protection": { "status": "enabled" }
  }
}
JSON
```

Push protection blocks a push containing a recognised credential before it
lands — directly relevant given this app reads an API key.

### Turn on Dependabot alerts

A separate endpoint, and it takes no body:

```bash
gh api repos/CrazyOldWizard/Spoolodex/vulnerability-alerts --method PUT
```

Rust dependencies get advisories like anything else, and nothing currently
watches them.

## No action needed

- **Actions minutes become unlimited.** The 2,000-minute private-repo cap on
  GitHub Free stops applying; current usage is around one minute per CI run,
  so this was never the constraint.
- **The release workflow needs no repository secrets.** It publishes to GHCR
  with the built-in `GITHUB_TOKEN` and attaches assets to the release with
  `contents: write`, both of which work on public repositories.
- **The pre-push hook is opt-in and can stay that way.** It protects a
  contributor's own pushes; the CI job is the shared guard. Do not make it
  mandatory, because contributors who have not run
  `git config core.hooksPath .githooks` are unaffected either way.
