# Copyright (c) 2026 Aarush Bhat
# SPDX-License-Identifier: MPL-2.0
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.
# Sets up the per-shell environment for building the native crates, and
# verifies every prerequisite it needs. Run before cargo build:
#   powershell -File scripts\dev-env.ps1
# With -Persist it writes the paths to the user's environment once, so
# plain terminals have them from then on:
#   powershell -File scripts\dev-env.ps1 -Persist

param(
    [switch]$Persist
)

$ErrorActionPreference = "Stop"

$vsRoot = "C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools"
$ninja = Join-Path $vsRoot "Common7\IDE\CommonExtensions\Microsoft\CMake\Ninja"
$msvc = Get-ChildItem (Join-Path $vsRoot "VC\Tools\MSVC") -Directory |
    Sort-Object Name -Descending | Select-Object -First 1
$clPath = ""
$clDir = ""
if ($msvc) {
    $clDir = Join-Path $msvc.FullName "bin\Hostx64\x64"
    $clPath = Join-Path $clDir "cl.exe"
}
$libclang = "tests\uiauto\.venv\Lib\site-packages\clang\native"

$checks = @(
    @{ Name = "Ninja";    Path = (Join-Path $ninja "ninja.exe") },
    @{ Name = "cl.exe";   Path = $clPath },
    @{ Name = "cmake";    Path = (Join-Path $vsRoot "Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin\cmake.exe") },
    @{ Name = "libclang"; Path = (Join-Path $libclang "libclang.dll") }
)

$missing = @()
foreach ($c in $checks) {
    if ($c.Path -and (Test-Path $c.Path)) {
        Write-Host "ok      $($c.Name)"
    } else {
        Write-Host "MISSING $($c.Name)  ($($c.Path))"
        $missing += $c.Name
    }
}
if ($missing.Count -gt 0) {
    Write-Host ""
    Write-Host "Missing: $($missing -join ', '). See docs/BUILDING.md for one-time setup."
    exit 1
}

# Ninja must be on PATH for the vendored cmake builds (wxdragon and prism);
# MSVC bin for link.exe; cmake's bin carries cmake.exe itself.
$cmakeBin = Join-Path $vsRoot "Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin"
$env:PATH = "$ninja;$cmakeBin;$clDir;$env:PATH"
# LIBCLANG_PATH is also set workspace-wide by .cargo/config.toml; export it
# here too so non-cargo tooling (bindgen probes) sees it.
$env:LIBCLANG_PATH = (Resolve-Path $libclang).Path

Write-Host ""
Write-Host "Environment ready: cargo build --workspace"

if ($Persist) {
    [Environment]::SetEnvironmentVariable("PATH", "$ninja;$cmakeBin;$clDir;" + [Environment]::GetEnvironmentVariable("PATH", "User"), "User")
    [Environment]::SetEnvironmentVariable("LIBCLANG_PATH", (Resolve-Path $libclang).Path, "User")
    Write-Host "Persisted to the user environment; new terminals pick this up."
}
