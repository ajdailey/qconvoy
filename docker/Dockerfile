# Build image for QConvoy: the pinned Rust toolchain with the musl and Windows
# targets, and the gate's tools, the cross toolchain and the packaging tools
# at the versions CI installs. compose.yaml mounts the working tree at run time; nothing from it
# is baked in.

# Pinned by multi-platform index digest.
FROM debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0

# gcc, libc6-dev: the linker and blake3's C and assembly. git: check.sh lists
# files with git ls-files. g++: libFuzzer for the fuzz job. python3-venv:
# Semgrep. xz-utils: the cargo-cyclonedx and zig archives. install-gtk-deps.sh: GTK 4, pkg-config
# and Xvfb, as the Linux CI jobs install them.
COPY scripts/install-gtk-deps.sh /tmp/gtk/
RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      ca-certificates curl gcc g++ libc6-dev git python3 python3-venv xz-utils \
 && /tmp/gtk/install-gtk-deps.sh \
 && rm -rf /var/lib/apt/lists/* /tmp/gtk

# HOME and the directories compose.yaml backs with named volumes are
# world-writable so the container can run as the caller's uid; a named volume
# takes the directory's mode on any mount while empty. The toolchain in
# RUSTUP_HOME stays read-only.
ENV HOME=/opt/qconvoy \
    RUSTUP_HOME=/opt/rustup \
    CARGO_HOME=/opt/qconvoy/.cargo \
    CARGO_TARGET_DIR=/opt/qconvoy/target \
    QCONVOY_CROSS=/opt/cross \
    QCONVOY_PKGTOOLS=/opt/pkgtools \
    PATH=/opt/qconvoy/.cargo/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin

COPY rust-toolchain.toml scripts/tools.env scripts/install-tools.sh \
     scripts/install-llvm-cov.sh scripts/install-nightly.sh \
     scripts/install-cross.sh scripts/gtk-sysroot.txt scripts/install-package-tools.sh \
     scripts/semgrep-requirements.txt /tmp/setup/

# rustup toolchain install reads rust-toolchain.toml: channel and components.
RUN cd /tmp/setup \
 && . ./tools.env \
 && curl -sSfL --retry 5 --retry-all-errors --retry-delay 10 -o rustup-init \
      "https://static.rust-lang.org/rustup/archive/${RUSTUP_VERSION}/x86_64-unknown-linux-gnu/rustup-init" \
 && echo "${RUSTUP_SHA256}  rustup-init" | sha256sum -c - \
 && chmod 755 rustup-init \
 && ./rustup-init -y --no-modify-path --profile minimal --default-toolchain none \
 && rustup toolchain install \
 && rustup default "$(sed -n 's/^channel = "\(.*\)"/\1/p' rust-toolchain.toml)" \
 && rustup target add x86_64-unknown-linux-musl aarch64-unknown-linux-musl \
      aarch64-unknown-linux-gnu x86_64-pc-windows-msvc aarch64-pc-windows-msvc \
 && ./install-nightly.sh \
 && ./install-tools.sh /usr/local/bin \
 && ./install-cross.sh "$QCONVOY_CROSS" \
 && ./install-package-tools.sh "$QCONVOY_PKGTOOLS" \
 && mkdir -p "$CARGO_HOME/registry" "$CARGO_HOME/git" "$CARGO_TARGET_DIR" \
 && chmod a+rwx "$HOME" "$CARGO_HOME" "$CARGO_HOME/registry" "$CARGO_HOME/git" "$CARGO_TARGET_DIR" \
 && rm -rf /tmp/setup

WORKDIR /work
