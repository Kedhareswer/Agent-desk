# Package managers

Every tagged release (see "Releasing" in [CONTRIBUTING.md](../CONTRIBUTING.md))
runs `scripts/packaging.mjs`, which writes manifests for Scoop, winget and
Chocolatey with the release's SHA-256 hashes. They are attached to the
workflow run as the `release` artifact under `packaging/`. Names and
descriptions live in the `ID` block at the top of that script.

To generate them by hand from two release files in a folder:

```bash
node scripts/packaging.mjs 0.2.0 dist
```

## Scoop (automatic)

The release workflow commits `bucket/agent-desk.json` to the default
branch, so this repository is its own Scoop bucket. Users install with:

```powershell
scoop bucket add agent-desk https://github.com/Kedhareswer/Agent-desk
scoop install agent-desk
```

Scoop uses the portable zip (just `agent-desk.exe`). Settings and the speech
model live in the user's app data folder, so updates keep them.

## winget (one-time setup)

1. The first version has to be submitted by hand: the three files in
   `packaging/winget/` of the `release` artifact, as a pull request to
   [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs) under
   `manifests/k/Kedhareswer/AgentDesk/<version>/`. Done for 0.4.0:
   [microsoft/winget-pkgs#523242](https://github.com/microsoft/winget-pkgs/pull/523242).
   Microsoft's contributor agreement has to be accepted there once.
2. After it is merged, create a classic personal access token with the
   `public_repo` scope and add it, then switch publishing on (the fork
   `Kedhareswer/winget-pkgs` that it uses already exists):

   ```bash
   gh secret set WINGET_TOKEN
   gh variable set PUBLISH_WINGET --body true
   ```

From then on each release opens the winget pull request itself. Users
install with `winget install Kedhareswer.AgentDesk`.

To test a manifest, use a machine you can throw away: `winget install
--manifest` waits for a click on SmartScreen's warning, because the
installer is not code signed.

## Chocolatey (one-time setup)

1. Create an account on [chocolatey.org](https://community.chocolatey.org/)
   and copy your API key.
2. Add it and switch publishing on:

   ```bash
   gh secret set CHOCOLATEY_API_KEY
   gh variable set PUBLISH_CHOCOLATEY --body true
   ```

3. Publish the current release: `gh workflow run chocolatey.yml -f version=0.4.0`

Each later release then packs and pushes `agent-desk` itself. New packages go
through Chocolatey's moderation, which can take a few days. Users install with
`choco install agent-desk`.

## In-app updates (one-time setup)

Copies installed with the installer update themselves from the latest
release. The release workflow needs the updater's private signing key:

```bash
gh secret set TAURI_SIGNING_PRIVATE_KEY < ~/.tauri/agent-desk.key
```

The matching public key is already in `src-tauri/tauri.conf.json`. Keep a
backup of the private key: without it, installed copies cannot verify new
versions.

## Notes

- The installer is per-user (no admin prompt) and is not code signed, so
  SmartScreen asks users to confirm. Code signing would remove that and is
  needed for a smooth winget and Chocolatey review.
- Pre-release tags (`v1.2.3-beta.1`) only publish to GitHub Releases.

## Phone page (GitHub Pages, one time)

The phone link's QR code opens `https://<owner>.github.io/Agent-desk/remote/`
(the default in `src-tauri/src/remote.rs`, `DEFAULT_PAGE`, and in Settings →
Advanced → Phone page). It is the static page in `docs/remote/`. Turn it on
once: repository **Settings → Pages → Build and deployment → Deploy from a
branch**, branch `main`, folder `/docs`. Nothing else is needed; the page has
no build step. If the repository moves, change `DEFAULT_PAGE` to match.
