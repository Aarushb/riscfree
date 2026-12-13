# One-time build of the Prism screen reader bridge into target\prism-install,
# automating the cmake steps in docs/BUILDING.md. Run from the repo root:
#   powershell -File scripts\build-prism.ps1

$ErrorActionPreference = "Stop"

$registry = Get-ChildItem "$env:USERPROFILE\.cargo\registry\src" -Directory |
    Where-Object { $_.Name -like "index.crates.io-*" } | Select-Object -First 1
$prismSrc = Get-ChildItem $registry.FullName -Directory |
    Where-Object { $_.Name -like "prism-sys-*" } | Select-Object -First 1
if (-not $prismSrc) {
    Write-Host "prism-sys not found in the cargo registry; run 'cargo fetch' once first."
    exit 1
}
$source = Join-Path $prismSrc.FullName "prism"
$build = "target\prism-build"
$install = Join-Path (Get-Location) "target\prism-install"

$cmake = Join-Path $env:USERPROFILE ".cargo\bin\cmake.exe"
if (-not (Test-Path $cmake)) {
    $cmake = "C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin\cmake.exe"
}
$ninja = "C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools\Common7\IDE\CommonExtensions\Microsoft\CMake\Ninja"
$env:PATH = "$ninja;" + $env:PATH

Write-Host "Configuring Prism from $source"
& $cmake -S $source -B $build "-DCMAKE_INSTALL_PREFIX=$install" -G Ninja
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
& $cmake --build $build --target install --parallel
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
Write-Host ""
Write-Host "Prism installed into $install. prism.dll is staged beside the binaries by the app's build script."
