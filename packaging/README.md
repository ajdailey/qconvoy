# packaging

The inputs `scripts/package.sh TARGET [BIN]` uses to write a target's portable
archive, setup, packages or disk image to the top-level `dist/`, which no
build step deletes. Packaging runs on Linux x86_64: `package.sh` refuses a
host other than Linux, and `scripts/install-package-tools.sh` installs x86_64
builds of its tools and unpacks NSIS with `dpkg-deb`. Without `BIN`,
`package.sh` builds the three programs with `scripts/build.sh`; a macOS target
takes `BIN`, the binaries a macOS host built. Commands are in [Archives](../docs/building.md#archives).

| Path | Holds |
|---|---|
| `build/GuideRenderer.java` | Renders `docs/user-guide.md` to `guide.html` with commonmark-java: images as `data:` URIs, GitHub heading ids, a CSP that blocks every other load; a link off the page fails the build |
| `build/InstallerArt.java` | Renders the hicolor PNGs and the NSIS bitmaps with jsvg ([Installers and packages](#installers-and-packages)) |
| `build/java/` | The disk image writer, package `io.github.ajdailey.qlogg.dist.dmg` ([macOS disk images](#macos-disk-images)) |
| `linux/nfpm.yaml`, `linux/*.desktop`, `linux/prerm.sh` | The `.deb` and `.rpm` configuration, the two desktop entries and the removal script |
| `macos/qconvoy-send.plist`, `macos/qconvoy-receive.plist` | Each bundle's `Info.plist`, with `@VERSION@` for the release number |
| `windows/qconvoy.nsi`, `windows/uninstall.nsi`, `windows/*.nsh` | The setup of both Windows targets and its parts (table below) |
| `icons/` | `qconvoy.ico`, `qconvoy-receive.ico`, `qconvoy.icns` and `qconvoy-receive.icns`, rendered from the SVGs ([Icons](#icons)) |
| `systemd/qconvoy-receive.service`, `qconvoy.sysusers`, `qconvoy.tmpfiles` | The receive service's unit, its `qconvoy` account and `/var/lib/qconvoy`; the packages install them, not enabled, and `qconvoy service install` writes them under `/etc` without a package |

The setup's sources ([Windows setup](docs/windows-setup.md)):

| File in `windows/` | Holds |
|---|---|
| `qconvoy.nsi` | The setup and its uninstaller, `uninstall-worker.exe` |
| `uninstall.nsi` | `uninstall.exe`, which runs a copy of `uninstall-worker.exe` and returns its exit code |
| `service.nsh` | The Receive service component |
| `service-file.nsh` | The reader of the port and landing folder in `qconvoy.toml` |
| `service-values.nsh` | The port and landing folder of the installed service, and the check of the service options |
| `service-control.nsh` | The stop of the service before the files change, and its start again |
| `switches.nsh` | Setup's switches: their list, the reader that refuses an unknown one, and the checks of the service switches |
| `run.nsh` | The hidden command runner |
| `delete.nsh` | The deletes that retry while Windows holds a file |
| `recheck.nsh` | How long a silent run waits for a held file |
| `path.nsh` | The `Path` editor |
| `longpath.nsh` | The long name of a folder, and whether an Installed apps entry names the install folder |
| `folder-name.nsh` | The refusal of a folder that a `Path` entry cannot hold |
| `entry.nsh` | Which install the account's Installed apps entry names |
| `plugins.nsh` | The arm64 plugin folder clean-up |
| `current-user.nsh` | The second start of an elevated setup for the current user or portable |
| `environment.nsh` | The environment variables that name the Windows folders |
| `cmd.nsh` | The `cmd.exe` commands that delete temporary folders after setup or the uninstaller exits |
| `temp.nsh` | The temporary folder |
| `limited.nsh` | The token without administrator rights, and when it is needed |
| `start.nsh` | The start of a program with that token, or this process's own |
| `output.nsh` | The pipes that bring back what a program started with that token writes |
| `stderr.nsh` | A message to standard error, for `qconvoy.nsi` and `uninstall.nsi` |

The scripts live in `scripts/`:

| Script | Does |
|---|---|
| `scripts/build.sh TARGET OUT` | The release binaries `qconvoy`, `qconvoy-send` and `qconvoy-receive` of one target |
| `scripts/package.sh TARGET [BIN]` | Every package of one target |
| `scripts/package-all.sh BIN` | Every target from `BIN/qconvoy-bin-<target>`, the two macOS targets side by side (CI) |
| `scripts/windows-setup.sh STAGE OUT.exe` | One setup from a stage folder |
| `scripts/nsis-files.py` | The setup's `files.nsh` |
| `scripts/archive.py` | A portable `.zip` or `.tar.gz` |
| `scripts/sbom.sh` | The CycloneDX SBOM ([Release artifacts](#release-artifacts)) |
| `scripts/sbom.py` | Merges and checks the SBOM |
| `scripts/version.sh` | The version every file name carries |
| `scripts/install-package-tools.sh DIR` | nfpm, makensis, rcodesign, a Temurin JDK, jsvg and commonmark-java, at the `scripts/tools.env` versions |
| `scripts/icons.sh` | The committed `.ico` and `.icns` files in `packaging/icons/` ([Icons](#icons)) |

## Bundles

Each target's portable archive holds `qconvoy/`:

| Target | Archive | Layout |
|---|---|---|
| Linux | `-portable.tar.gz` | `qconvoy`, `qconvoy-send`, `qconvoy-receive`, `LICENSE`, `NOTICE`, `THIRD-PARTY.txt`, `guide.html`, `portable.txt` |
| Windows | `-portable.zip` | The same with `.exe` names; `portable.txt` has CRLF |

`portable.txt` holds one line, `While this file is here, QConvoy keeps its
settings, logs and outbox in this folder.`, and puts every program in the
folder in portable mode
([Settings folder](../docs/user-guide.md#settings-folder)). Only the
archives hold it: `package.sh` writes it into the stage for the archive and
deletes it before the setup and packages take the stage. No archive holds
`qconvoy.toml`, which QConvoy writes at its first save, so unpacking a newer
archive over a portable folder keeps the settings.

The Linux CLI is static musl and the Windows programs link the C runtime
statically. The Linux desktop programs run on glibc 2.35 or later with the
system's GTK 4.12 or later. Toolchain detail is in
[Cross toolchain](../docs/building.md#cross-toolchain).

## Installers and packages

`InstallerArt.java` renders the hicolor PNGs of `qconvoy.svg` and
`qconvoy-receive.svg` (16 to 512 px), and from `qconvoy.svg` the NSIS bitmaps
`welcome-<scale>.bmp` and `header-<scale>.bmp` at 100 to 300%, plus `art.nsh`,
which defines the scales, widths and background colors for `qconvoy.nsi`. The
images hold no text, so host fonts do not change them.

| Output | Tool | Contents |
|---|---|---|
| `qconvoy-<version>-windows-<arch>-setup.exe` | `makensis` 3.09 from Ubuntu 24.04's `nsis` and `nsis-common` packages, unpacked with `dpkg-deb`; `windows/qconvoy.nsi` | The three programs, the notices and `guide.html`, installed per machine, per user or portable |
| `qconvoy-<version>-linux-<arch>.deb`, `.rpm` | `nfpm` 2.49.2; `linux/nfpm.yaml` | `/opt/qconvoy` (the three programs, the notices, `guide.html`, `package.txt`), `/usr/bin` links, the desktop entries, icons and systemd files ([Linux packages](#linux-packages)) |
| `qconvoy-<version>-macos-<arch>.dmg` | `DmgImage`, compiled by the packaging JDK | `QConvoy Send.app`, `QConvoy Receive.app`, an `Applications` link |

### Windows setup

`qconvoy.nsi` builds one setup for both Windows targets, with three choices:
all users (`/MACHINE`), the current user (`/USER`) and portable (`/PORTABLE`).
Folders, elevation, upgrades, refusals and exit codes, uninstall and the
bitmaps are in [Windows setup](docs/windows-setup.md).

### Linux packages

- The package version is the version with `-` replaced by `~` (`0.1.0-rc1`
  as `0.1.0~rc1`, `0.1.1-dev+<commit>` as `0.1.1~dev+<commit>`, release `1`),
  so a release candidate or `-dev` build sorts before its release.
- The `.deb` recommends `libgtk-4-1 (>= 4.12)` and the `.rpm` `gtk4 >= 4.12`
  rather than depending on them: a host below GTK 4.12 still runs the CLI.
- `package.txt` holds `apt` in the `.deb` and `yum` in the `.rpm`; Check for
  Updates reads it.
- Installed outside `/opt/qconvoy`: the desktop entries
  `io.github.ajdailey.qconvoy.Send.desktop` and `.Receive.desktop` in
  `/usr/share/applications/`; the hicolor PNGs and `scalable/apps/` SVGs of
  `qconvoy` and `qconvoy-receive`;
  `/usr/lib/systemd/system/qconvoy-receive.service`,
  `/usr/lib/sysusers.d/qconvoy.conf` and `/usr/lib/tmpfiles.d/qconvoy.conf`.
- Each desktop entry starts `/opt/qconvoy/<program>` and sets
  `StartupWMClass` to the program name and `Icon` to `qconvoy` (QConvoy Send)
  or `qconvoy-receive` (QConvoy Receive).
- The one package script, `prerm.sh`, runs `qconvoy service remove` on a
  removal (deb `remove`, rpm `0`) and not on an upgrade. The icon cache and
  desktop database update through the distributions' file triggers.
- Nothing enables the unit or creates the `qconvoy` account at install:
  `qconvoy service install` runs `systemd-sysusers` and `systemd-tmpfiles` on
  the packaged files.

### macOS disk images

`package.sh` assembles each bundle:

| Path | Holds |
|---|---|
| `Contents/Info.plist` | From `macos/`, with `CFBundleShortVersionString` and `CFBundleVersion` set to the version without a suffix |
| `Contents/MacOS/` | `qconvoy-send` or `qconvoy-receive`; QConvoy Send.app also holds the `qconvoy` CLI, which the Homebrew casks link onto the path |
| `Contents/Resources/` | `qconvoy.icns` or `qconvoy-receive.icns`, the notices and `guide.html`, sealed by the signature as resources |

The bundle identifiers are `io.github.ajdailey.qconvoy.Send` and
`io.github.ajdailey.qconvoy.Receive`; `LSMinimumSystemVersion` is 11.0, and
`NSLocalNetworkUsageDescription` gives the reason macOS shows for local network
access.

`qconvoy-<version>-macos-<arch>.dmg` is a zlib-compressed (UDZO) disk image
holding one HFS+ volume named `QConvoy`, with no partition map: the two
bundles, an `Applications` link to `/Applications` for drag install, and
`packaging/icons/qconvoy.icns` as `.VolumeIcon.icns`, Finder-invisible, with
the root folder's custom-icon flag set. The writer in `build/java` is QLogg's
(`DmgImage`, `HfsPlusVolume`, `BTree`, `Udif`, `Entry`), compiled with
`javac` on each run:

- Do not replace it with libdmg-hfsplus, whose images differ between builds.
- Names must be printable ASCII without `:`.
- Every owner is 99, which macOS maps to the user viewing the volume, and
  every mode is 755 or 644 from the owner-execute bit.

QConvoy carries no unit tests of the writer; `check-dmg.sh` checks the mounted
image on macOS ([CI bundle check](TESTING.md#ci-bundle-check)).

## Reproducible output

`package.sh` sets `SOURCE_DATE_EPOCH` to the commit time (1980-01-01 outside
a git tree) unless it is set, and every stored time comes from it:

- `archive.py` writes entries in name order with that time, owner 0, and mode
  0755 for an executable or `.exe` file and 0644 otherwise.
- `nfpm`, `makensis` and `DmgImage` store file times, so `package.sh` and
  `windows-setup.sh` date their inputs first. `nfpm.yaml` must give each
  `/usr/bin` link mode `0777`, or the entry takes the mode of its target on the
  build host.
- `nsis-files.py` sorts the setup's file lists. `DmgImage` sorts and dates the
  volume's entries and derives its UUIDs from the volume's SHA-256.
- The Windows link writes no PDB and passes `/Brepro`, which puts a content
  hash in place of the PE timestamp.

The ad-hoc rcodesign signature holds no build time. The version
(`scripts/version.sh`, [Archives](../docs/building.md#archives)) is part of
every file name, so two runs compare equal only with the same version. The
`release` job rebuilds the Linux and Windows programs from source, packages
all six targets again and checks every file against the `package` job's
unsigned hashes ([Rebuild and compare](../docs/ci.md#rebuild-and-compare)).

## Release artifacts

`scripts/sbom.sh` writes `dist/qconvoy-<version>-sbom.cdx.json`, the
CycloneDX 1.6 SBOM of every program in every package:

- cargo-cyclonedx lists `qconvoy-cli` and `qconvoy-gui`, each with every
  normal dependency on any target, build dependencies left out.
- `scripts/sbom.py merge` puts both under one `qconvoy` root, lists each
  component once, writes `/qconvoy` for the checkout path in the `path+file`
  references, and adds a `pkg:generic` component for each item cargo cannot
  see (table below).
- `scripts/sbom.py check` fails the run unless the file holds both crates,
  `gtk4`, `windows`, `objc2`, `objc2-app-kit`, `ureq`, `rustls`, `aws-lc-sys`
  and the six generic components.

| Component | In | Version from |
|---|---|---|
| `musl` | The Linux CLI, static | `.rodata.__libc_version` of the toolchain's self-contained musl `libc.a`; `sbom.sh` adds the two musl targets when missing |
| `glibc` | The Linux desktop programs: the startup objects zig builds and links; libc itself loads from the host | The `-linux-gnu.<version>` target in `scripts/cross/gnu-cc.sh` |
| `zig` | The Linux desktop programs: zig's build of LLVM libunwind, linked for `-lgcc_s` | `ZIG_VERSION` in `scripts/tools.env` |
| `msvc-crt` | The Windows programs, `+crt-static` | `XWIN_CRT_VERSION` in `scripts/tools.env` |
| `ucrt` | The Windows programs, `+crt-static` | `XWIN_SDK_VERSION` |
| `nsis` | The Windows setups' stubs and plugins | `NSIS_DEB` |

Libraries the programs load from the host at run time (glibc's `libc.so.6`,
GTK 4, Win32, AppKit) are not in any package and not in the SBOM. The
`release` and `continuous` jobs write `SHA256SUMS` over the 12 package files;
the draft Release, `continuous` and the release steps are in
[docs/ci.md](../docs/ci.md#releases).

## Signing

`QCONVOY_SIGN=<command>` signs the Windows executables:

- `package.sh` runs the command on `qconvoy.exe`, `qconvoy-send.exe` and
  `qconvoy-receive.exe` before the portable zip and the setup take them.
- `windows-setup.sh` passes it to makensis, which runs it on `uninstall.exe`
  and `uninstall-worker.exe` before the setup stores them, then on the setup.
- The command takes file arguments and signs each in place; it must hold no
  quote, `$`, backquote or backslash.

CI passes `.github/scripts/sign.sh`, which signs with Authenticode through
Azure Artifact Signing with an RFC 3161 timestamp, on a push to `main` or a
`v*` tag only ([docs/ci.md](../docs/ci.md#signing)). Without it nothing is
signed, so local and container builds match the CI build's unsigned hashes.

`rcodesign` 0.29.0 ad-hoc signs each bundle on Linux, every Mach-O file in it
included. `QCONVOY_MACSIGN=<command>` then runs the command, with `RCODESIGN`
set to the rcodesign binary, once with both bundles before the disk image
takes them, then on the disk image. CI passes `.github/scripts/macsign.sh`,
which signs with the Developer ID certificate, the hardened runtime and an
Apple timestamp, notarizes and staples the ticket
([docs/ci.md](../docs/ci.md#macos-signing)).

## Icons

`assets/icons/app/qconvoy.svg` (QConvoy Send and the CLI) and
`qconvoy-receive.svg` (QConvoy Receive) are the OS-facing icons; the
`-light.svg` variants are for in-app use with the light palette.
`assets/icons/app/` holds only SVGs, since a crate test reads every file there
as one.

- `scripts/icons.sh` renders `qconvoy.ico` and `qconvoy-receive.ico` (16 to
  256 px) and `qconvoy.icns` and `qconvoy-receive.icns` (16 to 1024 px) into
  `packaging/icons/` with ImageMagick 6 and Pillow, and fails when the
  ring or its tail is not drawn; the build reads the committed files and needs
  neither.
- The build scripts of `qconvoy-cli` and `qconvoy-gui` embed `qconvoy.ico` in
  `qconvoy.exe` and `qconvoy-send.exe` and `qconvoy-receive.ico` in
  `qconvoy-receive.exe`.
- The package icons and installer bitmaps are rendered at packaging time
  ([Installers and packages](#installers-and-packages)).

## Testing

`scripts/check.sh` runs `scripts/nsis-files-test.py`, and the CI `bundle` job
runs each target's archive, setup, packages or disk image on its own runner
([TESTING.md](TESTING.md)).
