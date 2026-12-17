# Copyright (c) 2026 Aarush Bhat
# SPDX-License-Identifier: MPL-2.0
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.
# One-command bootstrap for a fresh Windows machine: verifies the Rust and
# Visual Studio toolchains, then creates the tooling venv with libclang
# (bindgen needs it). Run from the repo root before the first build:
#   powershell -File scripts\setup.ps1
# After it passes, run scripts\dev-env.ps1 in each build shell (or with
# -Persist once) and then just cargo build.

$ErrorActionPreference = "Stop"

$fail = $false

# Rust: rustc must be on PATH.
if (Get-Command rustc -ErrorAction SilentlyContinue) {
    Write-Host "ok      rustc $((rustc --version))"
} else {
    Write-Host "MISSING rust. Install from https://rustup.rs and reopen the terminal."
    $fail = $true
}

# Visual Studio Build Tools with the C++ workload (cl.exe location proves it).
$vsRoot = "C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools"
if (-not (Test-Path $vsRoot)) {
    $vsRoot = "C:\Program Files\Microsoft Visual Studio\2022\BuildTools"
}
if (Test-Path $vsRoot) {
    Write-Host "ok      Visual Studio Build Tools at $vsRoot"
} else {
    Write-Host "MISSING Visual Studio Build Tools with the C++ workload (and the C++ ATL component; prism's JAWS/SAPI backends include atlbase.h)."
    $fail = $true
}

# uv + the tooling venv with libclang. wxdragon-sys's bindgen step cannot
# run without libclang; this venv is the project's canonical copy of it.
$venv = "tests\uiauto\.venv"
$libclang = Join-Path $venv "Lib\site-packages\clang\native\libclang.dll"
if (Test-Path $libclang) {
    Write-Host "ok      libclang (in $venv)"
} else {
    if (Get-Command uv -ErrorAction SilentlyContinue) {
        Write-Host "creating $venv with libclang via uv..."
        uv venv $venv
        uv pip install --python (Join-Path $venv "Scripts\python.exe") libclang pywinauto comtypes pillow
        if (Test-Path $libclang) {
            Write-Host "ok      libclang (in $venv)"
        } else {
            Write-Host "MISSING libclang even after the venv install; see docs\BUILDING.md step 1."
            $fail = $true
        }
    } else {
        Write-Host "MISSING uv (https://docs.astral.sh/uv/). It creates the venv that carries libclang for bindgen."
        $fail = $true
    }
}

if ($fail) {
    Write-Host ""
    Write-Host "Fix the MISSING items above, then rerun scripts\setup.ps1."
    exit 1
}

Write-Host ""
Write-Host "Setup complete. Next:"
Write-Host "  powershell -File scripts\dev-env.ps1 -Persist   # build paths, once"
Write-Host "  cargo build --release -p riscfree -p riscfree-cli"
