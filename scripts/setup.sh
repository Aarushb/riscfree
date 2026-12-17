#!/usr/bin/env bash
# Copyright (c) 2026 Aarush Bhat
# SPDX-License-Identifier: MPL-2.0
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.
# One-command bootstrap for a fresh Linux machine: installs the system
# packages the vendored builds need (GTK for wxdragon, OpenSSL for prism,
# image libraries for wx, cmake/ninja/clang for the C++ glue and bindgen),
# then Rust itself if missing. Run from the repo root before the first build:
#   ./scripts/setup.sh
# Supported today: Ubuntu 22.04/24.04 and derivatives. The GUI needs a
# display; the CLI (riscfree-cli) does not.

set -euo pipefail

fail=0

if command -v sudo >/dev/null 2>&1; then SUDO=sudo; else SUDO=; fi

echo "Installing system packages (GTK, OpenSSL, image libraries, cmake, ninja, clang)..."
$SUDO apt-get update -qq
$SUDO apt-get install -y -qq \
    libgtk-3-dev libglib2.0-dev libgl1-mesa-dev \
    libssl-dev libjpeg-dev libtiff-dev libpng-dev \
    pkg-config cmake ninja-build clang libclang-dev curl

for tool in cmake ninja clang; do
    if command -v "$tool" >/dev/null 2>&1; then
        echo "ok      $tool"
    else
        echo "MISSING $tool even after installation; report this as a bug."
        fail=1
    fi
done

# libclang for bindgen: apt puts it under /usr/lib/llvm-<ver>/lib. bindgen
# usually finds it; export it explicitly for the build shell just in case.
if ls /usr/lib/llvm-*/lib/libclang* >/dev/null 2>&1; then
    echo "ok      libclang ($(ls -d /usr/lib/llvm-* 2>/dev/null | tail -1))"
else
    echo "MISSING libclang; report this as a bug."
    fail=1
fi

if command -v rustc >/dev/null 2>&1; then
    echo "ok      rustc $(rustc --version)"
else
    echo "installing Rust via rustup..."
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --default-toolchain stable --profile minimal
    if [ -f "$HOME/.cargo/env" ]; then
        # shellcheck disable=SC1091
        . "$HOME/.cargo/env"
        echo "ok      rustc $(rustc --version)"
    else
        echo "MISSING rust after rustup install; open a new shell or source \$HOME/.cargo/env."
        fail=1
    fi
fi

if [ "$fail" -ne 0 ]; then
    exit 1
fi

echo ""
echo "Setup complete. Next: cargo build --release -p riscfree-cli   # the CLI debugger"
echo "                    cargo build --release -p riscfree         # the GUI (needs a display)"
