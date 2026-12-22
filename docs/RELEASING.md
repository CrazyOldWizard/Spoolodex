# Releasing Spoolodex

Releases are built on GitHub Actions by
[release.yml](../.github/workflows/release.yml). They need no repository
secrets: the workflow uses the built-in `GITHUB_TOKEN` to attach release assets
and push to GitHub Container Registry (GHCR).

## Before tagging

1. Update the version in [Cargo.toml](../Cargo.toml) and
   [Cargo.lock](../Cargo.lock), and move the relevant notes in
   [CHANGELOG.md](../CHANGELOG.md) out of Unreleased.
2. Make sure CI is green on `main`.
3. Commit the version bump.

## Cut a release

```bash
git tag -a v0.1.0 -m "v0.1.0"
git push origin v0.1.0
```

Replace `v0.1.0` with the version in [Cargo.toml](../Cargo.toml). The tag must
start with `v`, which is what triggers the release workflow.

The tagged run:

- constructs the multi-arch image (`linux/amd64` and `linux/arm64`) and pushes
  it to `ghcr.io/crazyoldwizard/spoolodex` with the version, `major.minor`, and
  `latest` tags;
- builds the six release archives for Linux, Windows and macOS;
- creates the GitHub Release and attaches those archives.

Running the workflow manually only validates the build. It does not push the
image or publish a release.

## Make the container image public

Repository visibility and GHCR package visibility are separate settings. After
the first tagged release has pushed the image, verify it can be pulled without
authentication:

```bash
docker pull ghcr.io/crazyoldwizard/spoolodex:latest
```

If that asks for authentication, make the package public:

1. Open the `spoolodex` package from the repository's Packages sidebar (or your
   GitHub Packages page).
2. Open **Package settings → Danger Zone → Change visibility**, choose
   **Public**, and confirm.
3. Try the pull command again from a clean, logged-out terminal.

Docker Hub is optional; the project's image lives on GHCR. If you later mirror
it to Docker Hub, update [docker-compose.yml](../docker-compose.yml) and the
install guide to point at that registry.
