#!/usr/bin/env bash
# Installs what the GTK crate builds and tests with on Debian or Ubuntu: the
# GTK 4 headers, pkg-config, the SVG loader that draws the UI icons, and Xvfb
# with xauth for xvfb-run. Runs apt-get through sudo unless run as root.
set -euo pipefail
packages=(libgtk-4-dev librsvg2-common pkg-config xvfb xauth)
sudo=()
[[ "$(id -u)" -eq 0 ]] || sudo=(sudo)
"${sudo[@]}" apt-get -o Acquire::Retries=5 update
"${sudo[@]}" env DEBIAN_FRONTEND=noninteractive apt-get -o Acquire::Retries=5 \
    install -y --no-install-recommends "${packages[@]}"
