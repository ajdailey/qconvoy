# Continuous integration

`.github/workflows/ci.yml` runs on every push to `main`, every pull request and
every pushed `v*` tag, with the toolchain `rust-toolchain.toml` pins. A manual
run repeats one named test, the multi-GB test or the display tests
([building.md](building.md#repeating-a-test)).

- A newer run of the same event on the same ref cancels the running one;
  `coverage-badge` and `continuous` run one at a time, and a newer run waits
  for the running one.
- Actions are pinned by commit SHA, and every checkout sets
  `persist-credentials: false`.
- Every pinned tool is downloaded through `scripts/fetch.sh` and checked
  against a pinned SHA-256, from `scripts/tools.env` or, for jsign,
  `.github/scripts/sign.sh`.

```text
gate --------------------------------+
fuzz --------------------------------+--> release          v* tag
test x5 -----------------------------+--> continuous       push to main
build x6 --> package --> bundle x6 --+
coverage x3 -----------------------------> coverage-badge  push to main
```

| Job | Runners | Does |
|---|---|---|
| `gate` | `ubuntu-latest` | `scripts/check.sh`, `scripts/slow-tests.sh` and `check-container-args.ps1` (below) |
| `fuzz` | `ubuntu-latest` | `scripts/fuzz.sh 60` on the pinned nightly; a crash uploads `fuzz/regressions` as `fuzz-regressions` |
| `test` | `windows-latest`, `windows-11-arm`, `macos-15`, `macos-15-intel`, `ubuntu-24.04-arm` | Clippy, `scripts/test.sh` and `scripts/slow-tests.sh` natively, and on Windows `check-container-args.ps1`; Windows and macOS upload the layout screenshots as `layout-shots-<runner>`, kept 7 days |
| `coverage` | `ubuntu-24.04`, `windows-2025`, `macos-15` | `scripts/coverage.sh`; uploads the lcov report as `coverage-<target>` |
| `coverage-badge` | `ubuntu-24.04` | Pushes to `main` only, after the three `coverage` jobs pass: `publish-badge.sh` commits `coverage.svg`, from the three reports merged, to the `badges` branch |
| `build` | `ubuntu-24.04` (Linux and Windows targets), `macos-15-intel`, `macos-15` | `scripts/build.sh <target>` for each of the six targets; uploads the three programs as `qconvoy-bin-<target>`, kept 14 days |
| `package` | `ubuntu-24.04` | `scripts/package.sh <target> bin/qconvoy-bin-<target>` for the six targets and `scripts/sbom.sh`; uploads the `SHA256SUMS` of the 12 package files as `qconvoy-unsigned-sha256`; a push to `main` or a `v*` tag then packages again signed ([Signing](#signing)). Uploads the packages and the SBOM as `qconvoy-archives`. Both artifacts are kept 90 days for a tag, 14 otherwise |
| `bundle` | `ubuntu-24.04`, `ubuntu-24.04-arm`, `windows-2025`, `windows-11-arm`, `macos-15-intel`, `macos-15` | Installs and runs the target's packages on its own platform and checks their signatures ([packaging testing](../packaging/TESTING.md#ci-bundle-check)) |
| `release` | `ubuntu-24.04` | Pushed `v*` tags only, after `gate`, `fuzz` and every `test` and `bundle` job pass: fails unless the tag is `v` plus the workspace version, optionally followed by `-rc<N>`; rebuilds the Linux and Windows programs from source, packages the six targets again, checks them against `qconvoy-unsigned-sha256` and creates a draft GitHub Release ([Releases](#releases)) |
| `continuous` | `ubuntu-24.04` | Pushes to `main` only, after `gate`, `fuzz` and every `test` and `bundle` job pass: `publish-continuous.sh` replaces the `continuous` pre-release and moves the `continuous` tag to the commit |
| `analyze` (`codeql.yml`) | `ubuntu-24.04`, one job per language | CodeQL code scanning of `rust` and `actions`; skipped while the repository is private ([Code scanning](#code-scanning)) |

Only `coverage-badge`, `release` and `continuous` have `contents: write`, and
they run only on a push to `main` or a `v*` tag.

`check-container-args.ps1` runs `container.sh` on `gate` and `container.bat` on
the Windows `test` runners with `QCONVOY_CONTAINER_DRYRUN=1` and fails when the
printed lines are not the ones it expects. Update the script with any change to
those lines.

## Signing

A push to `main` or a `v*` tag signs every Windows executable with
Authenticode through Azure Artifact Signing, and the macOS `qconvoy`, both
bundles and each disk image with an Apple Developer ID certificate
([macOS signing](#macos-signing)); pull requests, other branches and manual
runs stay unsigned, with the macOS files ad-hoc signed. The `package` job's
`environment` expression names `signing` only on those refs and no
environment on any other run, so no other run can obtain the Azure token or
the Apple secrets.

`.github/scripts/sign.sh login` fetches jsign 7.6 and logs in; `sign.sh
<file>...` signs each file in place. `sign.sh` checks jsign's pinned SHA-256
on every use, cache hit included.

`QCONVOY_SIGN` and `QCONVOY_MACSIGN` turn signing on in `scripts/package.sh`
([packaging](../packaging/README.md#signing)):

```text
package job on main or v*
 1. unsigned packages ------------------------> qconvoy-unsigned-sha256
 2. sign.sh login
 3. macsign.sh setup
 4. empty dist/, package.sh each target with QCONVOY_SIGN=sign.sh,
    QCONVOY_MACSIGN=macsign.sh, then sbom.sh
      each Windows target:
        sign.sh the three programs               the zip and setup take them
        makensis uninstall.nsi:
          !finalize       -> sign uninstall.exe    stored in the setup
        makensis qconvoy.nsi -DWORKER_OUT:
          !uninstfinalize -> sign the uninstaller  copied out as uninstall-worker.exe
        makensis qconvoy.nsi -DWORKER_FILE:      stores uninstall-worker.exe
          !finalize       -> sign <target>-setup.exe
      each macOS target, the two side by side:
        ad-hoc sign -> macsign.sh both .apps     sign, notarize, staple
        DmgImage                                 takes the stapled bundles
        macsign.sh <target>.dmg                  sign, notarize, staple
 5. remove the Apple signing files (always)
 6. files other than the Windows and macOS packages match step 1
 7. dist/ ------------------------------------> qconvoy-archives
```

Every Authenticode signature carries an RFC 3161 timestamp from
`http://timestamp.acs.microsoft.com`, which keeps a signature valid after its
short-lived Artifact Signing certificate expires.

The login uses no stored secret:

```text
package job (environment signing, id-token: write)
  |  ACTIONS_ID_TOKEN_REQUEST_URL, audience api://AzureADTokenExchange
  v
GitHub OIDC token, sub repo:ajdailey@31244497/qconvoy@1475959465:environment:signing
  |  client_credentials grant, the OIDC token as client_assertion
  v
Entra ID (AZURE_TENANT_ID): app ci-signing, federated credential qconvoy-signing
  |  access token, scope https://codesigning.azure.net/.default
  v
jsign --storetype TRUSTEDSIGNING -> SIGNING_ENDPOINT
  |  account SIGNING_ACCOUNT, certificate profile SIGNING_PROFILE
  v
signed file, timestamped by timestamp.acs.microsoft.com
```

`.github/workflows/sign-check.yml`, run by hand, builds `qconvoy.exe` on
`windows-2025`, signs it with `sign.sh` on Linux and checks the signature on
a Windows runner; it publishes nothing.

### macOS signing

`.github/scripts/macsign.sh` signs with the Developer ID certificate (team
`66629G7K4U`):

- `macsign.sh setup` writes the certificate, its password and the App Store
  Connect API key from the `signing` environment's secrets into
  `$RUNNER_TEMP/macsign`, which an `always()` step deletes.
- `macsign.sh <path>...` runs `rcodesign sign --for-notarization` (hardened
  runtime, Apple timestamp) on each file, then `rcodesign notary-submit` on
  every file in parallel, each waiting up to an hour for Apple's verdict and
  stapling the ticket. A rejection or the hour passing fails the build.
- Each bundle, with every Mach-O file in it (the `qconvoy` CLI in QConvoy
  Send.app included), and each disk image goes through these steps.

Apple can take over half an hour per submission, so the two macOS targets
package side by side and the `package` job allows 180 minutes.

| Secret | Holds |
|---|---|
| `MACOS_SIGNING_P12` | The certificate and its key as a `.p12`, base64 |
| `MACOS_SIGNING_P12_PASSWORD` | The `.p12` password |
| `MACOS_NOTARY_KEY` | The App Store Connect API key, the `.p8` PEM text |
| `MACOS_NOTARY_KEY_ID` | The API key's ID |
| `MACOS_NOTARY_ISSUER_ID` | The API key's issuer ID |

The certificate is valid to 2027-12-29. Renew it and the Apple Developer
Program membership before expiry, then replace `MACOS_SIGNING_P12` and
`MACOS_SIGNING_P12_PASSWORD`; signatures and tickets already issued stay valid.
The API key does not expire; replace the `MACOS_NOTARY_*` secrets if it is
revoked.

### Rebuild and compare

Signing changes only the Windows and macOS files, so a local or container
package of the same commit, whose version `scripts/version.sh` derives from
it, must match the run's `qconvoy-unsigned-sha256`. A macOS target packages
from the run's own binaries:

```sh
gh run download <run-id> -n qconvoy-unsigned-sha256 -D unsigned
gh run download <run-id> -p 'qconvoy-bin-macos-*' -D bin
for t in linux-x86_64 linux-aarch64 windows-x86_64 windows-aarch64; do scripts/package.sh "$t"; done
for t in macos-x86_64 macos-aarch64; do scripts/package.sh "$t" "bin/qconvoy-bin-$t"; done
(cd dist && sha256sum -c ../unsigned/SHA256SUMS)
```

For a `v*` tag, set `QCONVOY_VERSION` to the tag without its `v`. In the
container, `scripts/container.sh build` runs the same packaging
([building.md](building.md#container-build)).

### Signing setup

| Piece | Value | Recreate |
|---|---|---|
| Artifact Signing account | `ajdailey-signing`, endpoint `https://eus.codesigning.azure.net/` | Azure portal, Artifact Signing accounts; the endpoint follows the account's region |
| Certificate profile | `public-trust`, Public Trust, subject the validated identity's name, which `check-signatures.ps1` matches | A new Public Trust profile in the account; it needs a validated identity |
| Entra app | `ci-signing`, single tenant | Entra ID, App registrations, New registration; no secret or certificate |
| Federated credential | `qconvoy-signing`: issuer `https://token.actions.githubusercontent.com`, subject `repo:ajdailey@31244497/qconvoy@1475959465:environment:signing`, audience `api://AzureADTokenExchange` | On the app, Certificates & secrets, Federated credentials, scenario GitHub Actions, entity type Environment `signing`, with the subject in the form below. QLogg and QCaret have their own |
| Role | Artifact Signing Certificate Profile Signer, for `ci-signing`, on the account | The account's Access control (IAM), Add role assignment |
| GitHub environment | `signing`: no reviewers, deployment refs branch `main` and tag `v*` | Repository Settings, Environments. Entra matches the subject exactly, so a credential cannot name `v*`; the environment's ref rule limits it instead |
| Environment variables | `AZURE_CLIENT_ID`, `AZURE_TENANT_ID`, `AZURE_SUBSCRIPTION_ID`, `SIGNING_ENDPOINT`, `SIGNING_ACCOUNT`, `SIGNING_PROFILE` | Variables, not secrets, on the `signing` environment: the app's client and tenant IDs, the subscription, and the endpoint, account and profile names |

The OIDC subject uses GitHub's immutable owner and repository IDs: the
credential subject is the `sub_claim_prefix` that `gh api
repos/ajdailey/qconvoy/actions/oidc/customization/sub` shows, plus
`:environment:signing`. On a mismatch Entra fails the login with "No matching
federated identity record found for presented assertion subject", naming the
subject the token carried.

## Releases

The draft Release carries the 12 package files the `bundle` jobs ran (four
portable archives, two setups, four Linux packages, two disk images),
`SHA256SUMS` and `qconvoy-<version>-sbom.cdx.json`, the SBOM of every program
([Dependencies](#dependencies)), with GitHub's generated release notes. A tag
with a suffix (`v0.1.0-rc1`) drafts a pre-release, which never becomes the
repository's latest release.

The [`continuous`](https://github.com/ajdailey/qconvoy/releases/tag/continuous)
pre-release holds the build of the newest `main` commit whose CI run passed,
with the same files, and is never marked Latest. A re-run of an older run does
not replace a newer build.

To release:

1. Set `version` in the root `Cargo.toml` `[workspace.package]` to the release
   version, dropping `-dev` (`0.1.1-dev` to `0.1.1`), and the `=<version>` of
   each `qconvoy-*` entry in `[workspace.dependencies]`. Run `cargo update -w`
   in the root and in `fuzz/`, and commit. The `release` job fails a tag that
   does not match this version.
2. Push an annotated tag on that commit. A release candidate adds `-rc<N>`
   (`v0.1.1-rc1`).

   ```sh
   git tag -a v<version> -m "QConvoy <version>" && git push origin v<version>
   ```

3. Review the draft on the repository's Releases page, then publish it there
   or with `gh release edit v<version> --draft=false`. Publishing starts the
   [package repository](distribution.md#package-repository) and [Homebrew
   tap](distribution.md#homebrew-tap) updates.
4. After a final release publishes, set the version to the next patch with
   `-dev` (`0.1.1` to `0.1.2-dev`) the same way and commit. A `main` build
   then names itself `0.1.2-dev+<short commit>`, which sorts after `0.1.1`
   and before `0.1.2-rc1` in the update check and the Linux packages.

To fix a bad draft, delete the draft and the tag
(`gh release delete v<version> --cleanup-tag`) and tag again.

## Code scanning

`.github/workflows/codeql.yml` runs GitHub CodeQL on every push to `main`,
every pull request to `main`, weekly and on manual dispatch. Job `analyze`
scans `rust` and `actions` with `build-mode: none`, so every platform module is
scanned without a build for its OS.

- `.github/codeql/codeql-config.yml`, passed to `init` as `config-file`,
  selects the `security-extended` query suite and skips the `fuzz/` crate
  and the test-only files `coverage.sh` leaves out
  ([Coverage](building.md#coverage)).
- Alerts appear on the repository's Security tab under Code scanning.
- The job skips while the repository is private, since code scanning of a
  private repository needs a GitHub Advanced Security license.
- CodeQL runs only in CI; `scripts/check.sh` and the container build have no
  counterpart.

## Dependencies

- Dependabot (`.github/dependabot.yml`) opens one grouped version-update pull
  request a week per ecosystem: the workspace crates, `libfuzzer-sys` in
  `fuzz/`, the workflow actions and the build image's digest (Debian trixie
  only). Dependabot security updates are off. Tools pinned in
  `scripts/tools.env` are updated by hand.
- `scripts/sbom.sh` writes one CycloneDX 1.6 SBOM of every shipped program to
  `dist/` ([packaging](../packaging/README.md#release-artifacts)).
- `cargo deny check`, run by the gate, enforces `deny.toml` over the targets
  it lists: advisories, yanked crates, the permissive license list, and no
  registry or git source other than crates.io.
- `Cargo.lock` is committed, and `build.sh` builds with `--locked`.
