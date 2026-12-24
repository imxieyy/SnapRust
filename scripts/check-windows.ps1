# Run in a Windows x64 Developer PowerShell with the MSVC toolchain and
# Windows SDK. The native GPUI renderer needs the SDK shader compiler.
$ErrorActionPreference = "Stop"
if ($env:OS -ne "Windows_NT") { throw "Run this check on Windows." }

function Invoke-SnapRustCargo {
    param([string[]] $Arguments)
    & cargo @Arguments
    if ($LASTEXITCODE -ne 0) { throw "cargo $Arguments failed ($LASTEXITCODE)" }
}

Push-Location (Join-Path $PSScriptRoot "..")
try {
    Invoke-SnapRustCargo -Arguments @('fmt', '--all', '--check')
    Invoke-SnapRustCargo -Arguments @('test', '--locked', '--workspace')
    Invoke-SnapRustCargo -Arguments @('clippy', '--locked', '--workspace', '--all-targets', '--', '-D', 'warnings')
    Invoke-SnapRustCargo -Arguments @('build', '--locked', '--release', '-p', 'snaprust')
} finally {
    Pop-Location
}
