# Before making this repository public

A checklist for flipping Spoolodex from private to public. Written after
inspecting this repository, so the "already clean" section reflects what was
actually verified rather than what is usually true.

## Already verified clean

Checked against the tracked files and the commit history at the time of writing:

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
- **Commit authorship resolves.** The author email is verified on the GitHub
  account, so commits will attribute to the profile once public.

## Things to know before flipping

### 1. The commit author email — resolved

Commit authors in the history are:

```
Ben Haycraft <haycraft2@gmail.com>                              (23 commits)
CrazyOldWizard <CrazyOldWizard@users.noreply.github.com>        (1 commit)
```

`haycraft2@gmail.com` is **verified** on the GitHub account, so all commits will
attribute to the profile once the repository is public. That part needs no
action — without a verified address they would have appeared unattributed.

What "verified" does not do, and what the account's **Private** email setting
does not do either:

| | Effect |
|---|---|
| Private email setting — profile | Hides the address on the profile page |
| Private email setting — web UI commits | Uses `noreply` for commits made on github.com |
| Private email setting — **git history** | **No effect.** The address stays in every existing commit object |

So the string remains readable by anyone who clones:

```bash
git log --format='%an <%ae>'
```

The same is visible through the web UI via any commit's `.patch` URL, which has
a `From:` line.

**Going forward is already handled.** This clone uses the account's noreply
address, set at repository scope so other projects are unaffected:

```bash
git config --local user.email "24765692+CrazyOldWizard@users.noreply.github.com"
```

The ID-prefixed form is used rather than `CrazyOldWizard@users.noreply.github.com`
because it survives a username change. `git var GIT_AUTHOR_IDENT` prints exactly
what the next commit will use.

**History is deliberately left alone.** A personal address in the history of a
hobby project is ordinary, and a rewrite buys partial erasure at the cost of an
irreversible history change. If you decide otherwise, it is cheapest before the
first tag: `git filter-repo --mailmap` across 24 commits with no tags, no
releases and no collaborators takes seconds. Note that a force-push makes old
commits unreachable but does not guarantee their removal — GitHub keeps them
addressable by SHA until garbage collection.

Optional enforcement, in **Settings → Emails**: *Block command line pushes that
expose my email*. This rejects a push whose commits carry a private address, so
a wrong identity fails loudly instead of leaking quietly. It is currently **off**
— the pushes in this repository succeeded while using the real address.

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
