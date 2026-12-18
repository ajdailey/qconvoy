# Distribution

The package repository, the Homebrew tap and WinGet, which publish a
release after it leaves draft ([releases](ci.md#releases)).

## Package repository

`ajdailey/packages` serves the signed apt and yum repository on GitHub Pages
for the apps listed in its `apps.txt`; its README covers the layout, the
workflow, pruning and the install checks. `.github/workflows/packages.yml`
runs when a `v*` release is published and sends `repository_dispatch` to
`ajdailey/packages`:

| Field | Value |
|---|---|
| `event_type` | `publish-packages` |
| `client_payload.app` | `ajdailey/qconvoy` |
| `client_payload.tag` | The release tag |
| `client_payload.channel` | `testing` for a `-rc<N>` tag, `stable` for a tag without a suffix; other suffixes send nothing |

Its job `dispatch`, step `Dispatch publish-packages`, reads the token from the
`PACKAGES_DISPATCH_TOKEN` repository secret and ends with a notice, passing,
when the secret is missing. The `continuous` pre-release never reaches it:
`publish-continuous.sh` publishes with `GITHUB_TOKEN`, which starts no
workflow, and the job runs only for `v*` tags. A release published before the
secret existed, or a run that failed, is sent again from `ajdailey/packages`:

```sh
gh workflow run publish.yml --repo ajdailey/packages -f app=ajdailey/qconvoy -f tag=v<version> -f channel=<testing|stable>
```

`-f operation=clear` instead removes every QConvoy package from the channel.

The repository's public key is `ajdailey-packages.asc` on the repository
site: the apt sources name it as `Signed-By:
/etc/apt/keyrings/ajdailey-packages.asc` and the yum `.repo` files as their
`gpgkey`. The install commands are in the [README](../README.md#installing).

### Dispatch token

`PACKAGES_DISPATCH_TOKEN` is a fine-grained personal access token of
`ajdailey`, repository access `ajdailey/packages` only, with Contents and
Actions read and write. To recreate it: GitHub Settings, Developer settings,
Fine-grained tokens, Generate new token with those permissions and no expiry;
then `gh secret set PACKAGES_DISPATCH_TOKEN --repo ajdailey/qconvoy`, and the
same in `ajdailey/qlogg` and `ajdailey/qcaret`, which use the same token.
Replace it only if it leaks. A revoked token fails the step with HTTP 401.

### Signing key

The repository's GPG key is RSA 4096, fingerprint
`CDFE1E1FA4D163623C3FDEAEF9EF0192786877D9`, expiring 2036-11-26. After expiry
apt and dnf refuse the repository's indexes. Before then, extend the key or
create a new one and replace the public key and the secret, as the
`ajdailey/packages` README describes. Users then download
`ajdailey-packages.asc` to `/etc/apt/keyrings/` again (apt) or import it with
`rpm --import` (dnf).

## Homebrew tap

`ajdailey/homebrew-tap` holds the apps' casks in `Casks/`. The `homebrew-tap`
job in `.github/workflows/packages.yml` runs
`.github/scripts/homebrew-tap.sh <tag>` when a `v*` release is published:

| Tag | Writes |
|---|---|
| Final (`v0.1.0`) | `Casks/qconvoy.rb` and `Casks/qconvoy@beta.rb` |
| `-rc<N>` (`v0.1.0-rc1`) | `Casks/qconvoy@beta.rb` |
| Other suffix | Nothing, with a notice |

Each cask:

- installs `QConvoy Send.app` and `QConvoy Receive.app` (two `app` stanzas)
  from the release's `.dmg` for the Mac's architecture, with the two SHA-256s
  from the release's `SHA256SUMS`;
- links `QConvoy Send.app/Contents/MacOS/qconvoy` onto the path (a `binary`
  stanza; the CLI is signed and notarized with the bundle);
- conflicts with its sibling;
- zaps `~/Library/Application Support/QConvoy` and, for each bundle
  identifier (`io.github.ajdailey.qconvoy.Send`,
  `io.github.ajdailey.qconvoy.Receive`), its cache folder, preferences and
  saved state.

`qconvoy` follows GitHub's latest release; `qconvoy@beta` follows every
release tag, pre-releases included. A file already at a later version is left
as it is, so publishing an older release never downgrades one. The script
clones the tap, writes only QConvoy's two casks, commits as Adam Dailey with a
one-line subject (`Update qconvoy and qconvoy@beta to 0.1.0`) and pushes to
`main`; an unchanged file pushes nothing, and a push that loses a race with
another app's push rebases and retries.

Step `Push the casks` reads the `HOMEBREW_TAP_TOKEN` repository secret and ends
with a notice, passing, when it is missing. A release published before the
secret existed, or a failed run, is pushed again by re-running the
`homebrew-tap` job.

To render without pushing, from the repository root:

```sh
.github/scripts/homebrew-tap.sh --dry-run v<version>
```

`--dry-run` clones the tap anonymously and prints the diff; `--sums <file>`
reads the hashes from a local `SHA256SUMS` in place of the release's.

### Tap token

`HOMEBREW_TAP_TOKEN` is the fine-grained personal access token
`homebrew-tap-publish` of `ajdailey`, repository access
`ajdailey/homebrew-tap` only, with Contents read and write; `ajdailey/qlogg`
and `ajdailey/qcaret` hold the same token. To replace it: Generate new token
with those permissions and no expiry, then `gh secret set HOMEBREW_TAP_TOKEN
--repo ajdailey/qconvoy` and the same in the other two repositories.

## WinGet

`.github/workflows/winget.yml` writes the WinGet manifests of package
`AdamDailey.QConvoy` for a release's two Windows setups, validates them, and
installs from them; a final release also opens the pull request that adds them
to `microsoft/winget-pkgs`. Release candidates are tested and never submitted;
`winget install AdamDailey.QConvoy` works once that pull request merges.

| Started by | Setups from | winget installs from | Pull request |
|---|---|---|---|
| `ci.yml` job `winget`, every run | The run's `qconvoy-archives` | An HTTP server on the runner (`winget-local-url.ps1`), signed runs only | Never |
| A published `v*` release | The release, checked against its `SHA256SUMS` | The release's asset URLs | Final tags |
| Manual run, input `tag` (default `continuous`) | The release, checked against its `SHA256SUMS` | The release's asset URLs | Final tags, with input `submit`; `dry_run` submits nothing |

A `ci.yml` run's manifests name the `continuous` release's asset URLs, or on
a `v*` tag, after waiting for the draft release, the URLs that release gets
when published. Neither holds the run's own setups yet, and a draft's assets
download only with a token, which winget does not send, so
`winget-local-url.ps1` serves the setups over HTTP and installs from a copy of
the manifests whose `InstallerUrl` points there. The URL names the address of
the runner's default route; the script exempts winget from loopback isolation
(`CheckNetIsolation LoopbackExempt`) and sets its `network.downloader` to
`wininet`. With the default downloader, or from `127.0.0.1` or `localhost`,
the download fails with `0x80072EFD`.

`.github/scripts/winget-manifests.sh <setup dir> <tag> <out dir>` writes
schema 1.28.0 manifests in the `winget-pkgs` layout:
`AdamDailey.QConvoy.yaml`, `AdamDailey.QConvoy.installer.yaml` and
`AdamDailey.QConvoy.locale.en-US.yaml`, with the version the setup file names.
The installer manifest sets `MinimumOSVersion` `10.0.16299.0`, Windows 10
version 1709, which the desktop programs need, and has four `nullsoft`
installers:

| Architecture | Scope | Switches | `ProductCode` | Installed apps name |
|---|---|---|---|---|
| `x64`, `arm64` | `user` | `/S /USER /WINGET` | `QConvoy.User` | QConvoy (current user) |
| `x64`, `arm64` | `machine` | `/S /MACHINE /WINGET` | `QConvoy` | QConvoy |

- `ProductCode` and `AppsAndFeaturesEntries` name the setup's Installed apps
  keys, so winget finds an install made by setup or by winget.
  `AppsAndFeaturesEntries` carry Publisher `QConvoy`, the value setup writes.
- Machine scope carries `ElevationRequirement: elevationRequired`: silent
  `/MACHINE` from an unelevated caller exits 5 instead of asking for
  elevation.
- Every installer entry maps setup's exit codes to `ExpectedReturnCodes`: 2,
  setup refusing the folder, to `invalidParameter`; 7, a QConvoy program
  running from the folder, to `packageInUse`; 8, another program holding open
  a file setup would change, to `fileInUse`.
- The locale manifest names Adam Dailey as publisher, Apache-2.0 as license
  and `PRIVACY.md` as `PrivacyUrl`.

Job `test` runs on `windows-2025` and `windows-11-arm`:

1. `Manifests`: `winget-manifests.sh`; the x64 job uploads them as
   `winget-manifests`.
2. `winget`: when no winget 1.28 or later is on `PATH`, `winget-setup.ps1`
   registers the image's App Installer if it is 1.28 or later, and otherwise
   installs WinGet 1.29.380, SHA-256 checked; then it enables
   `LocalManifestFiles`.
3. `Validate`: `winget validate --manifest`.
4. `Install, run and uninstall`: `winget-install-test.ps1` once per scope,
   user then machine: `winget install --manifest` for the runner's
   architecture, checks the three programs and the Installed apps key, name
   and version, runs the installed `qconvoy.exe --version` and checks its
   version, then `winget uninstall --manifest` and checks that the folder and
   key are gone. A winget command that runs past 300 s lists the processes
   started after it and fails the step, except an install held by
   `CHXSmartScreen.exe` with no QConvoy setup started: winget is stopped, that
   scope ends untested with a warning, and the next scope runs.

The install test runs only on signed setups: a `ci.yml` run passes input
`signed` true on a push to `main` or a `v*` tag, the rule `EXPECT_SIGNED`
follows, and `winget.yml`'s own release and manual runs take release assets,
which signed builds produce. Any other run (pull requests, other branches,
manual `ci.yml` runs) validates only and skips the install with a notice
(step `Unsigned setups`): on `windows-2025`, winget installing an unsigned
setup stops after `Starting package install...` and never exits (cause not
found). A signed setup can stop the same way there with `CHXSmartScreen.exe`
running, the warning case in step 4.

Job `submit` runs on `windows-2025` and submits the manifests the `test`
job's `Manifests` step wrote, from the `winget-manifests` artifact:

1. `wingetcreate`: `wingetcreate-setup.ps1` downloads `wingetcreate.exe`
   1.28.1.0 from the `microsoft/winget-create` release, checks its SHA-256,
   and writes its settings: telemetry off, no browser after a pull request,
   target `microsoft/winget-pkgs`. 1.28.1.0 is the first release on manifest
   schema 1.28.0.
2. `Open the winget-pkgs pull request`: `winget-submit.ps1` ends with a
   notice, passing, when the `WINGET_PAT` secret is missing, when the tag is
   not final (`v` and digits and dots only), when `winget-pkgs` holds the
   version, or when an open pull request's title names the package and
   version. Otherwise it runs `wingetcreate submit --prtitle <title> --no-open
   --token <WINGET_PAT>`, which forks `winget-pkgs` to the token user's
   account when needed and opens the pull request. The title is `New package:
   AdamDailey.QConvoy version <version>` for the first version and `New
   version:` after. The step log holds only the masked secret.

A manual run with `dry_run` runs both steps, reports every check, and prints
the `wingetcreate submit` command instead of running it. A release published
before the secret existed, or a failed run, is submitted again with:

```sh
gh workflow run winget.yml -f tag=v<version> -f submit=true
```

### WinGet token

`WINGET_PAT` is a personal access token (classic) of `ajdailey` with the
`public_repo` scope: `wingetcreate` does not support fine-grained tokens, which
cannot contribute to a repository the user is not a member of.
`public_repo` grants write access to every public repository of the account;
the token has no expiry, so revoke and replace it if it leaks.

1. Optional: fork `microsoft/winget-pkgs` to `ajdailey/winget-pkgs`
   (`gh repo fork microsoft/winget-pkgs --clone=false --default-branch-only`);
   the first submission creates the fork otherwise.
2. GitHub Settings, Developer settings, Personal access tokens, Tokens
   (classic), Generate new token (classic): note `winget-pkgs submit`, scope
   `public_repo` only, no expiry.
3. `gh secret set WINGET_PAT --repo ajdailey/qconvoy`, and the same in
   `ajdailey/qlogg` and `ajdailey/qcaret`, which use the same token.
4. On the first pull request, sign the Microsoft Contributor License Agreement
   when its bot asks.

A revoked token fails the `Open the winget-pkgs pull request` step
(`wingetcreate` 1.28.1.0's resources word it "Token was invalid"; not
observed). To rotate, use Regenerate token on the token's page, which keeps
the scope, and set the secret again in each repository.
