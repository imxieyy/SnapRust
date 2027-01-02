# Package an existing x64 release. No compiler, package manager or network needed.
param(
    [switch] $Portable,
    [ValidateNotNullOrEmpty()]
    [string] $Executable
)

$ErrorActionPreference = 'Stop'
if ($env:OS -ne 'Windows_NT') { throw 'Run this script on Windows.' }

$root = Split-Path -Parent $PSScriptRoot
$manifest = Get-Content -LiteralPath (Join-Path $root 'Cargo.toml') -Raw
$package = [regex]::Match($manifest, '(?ms)^\[package\]\s*$(.*?)(?=^\[|\z)').Groups[1].Value
$version = [regex]::Match($package, '(?m)^version\s*=\s*"([0-9]+\.[0-9]+\.[0-9]+(?:[-+][0-9A-Za-z.+-]+)?)"').Groups[1].Value
if (!$version) { throw 'Cannot determine the package version from Cargo.toml.' }

$exe = if ($Executable) {
    (Get-Item -LiteralPath $Executable -Force).FullName
} else {
    Join-Path $root 'target\release\snaprust.exe'
}
if (!(Test-Path -LiteralPath $exe -PathType Leaf)) {
    throw 'Build first with cargo build --locked --release -p snaprust.'
}
$reader = [IO.BinaryReader]::new([IO.File]::OpenRead($exe))
try {
    $reader.BaseStream.Position = 0x3c
    $reader.BaseStream.Position = $reader.ReadUInt32()
    if ($reader.ReadUInt32() -ne 0x4550 -or $reader.ReadUInt16() -ne 0x8664) {
        throw 'Expected a Windows x64 executable.'
    }
} finally {
    $reader.Dispose()
}

Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
# .NET 6+ supports denser Deflate with the same ZIP reader compatibility.
# Windows PowerShell on .NET Framework still uses Optimal.
$level = if ([Enum]::IsDefined([IO.Compression.CompressionLevel], 'SmallestSize')) {
    [IO.Compression.CompressionLevel]::SmallestSize
} else {
    [IO.Compression.CompressionLevel]::Optimal
}
$dist = Join-Path $root 'dist'
$directory = [IO.Directory]::CreateDirectory($dist)
if ($directory.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Unsafe dist directory.' }
$suffix = if ($Portable) { '-Portable' } else { '' }
$zip = Join-Path $dist "SnapRust-$version-Windows-x64$suffix.zip"
$temporary = Join-Path $dist ("SnapRust-" + [guid]::NewGuid().ToString('N') + '.tmp')
$archive = [IO.Compression.ZipFile]::Open($temporary, 'Create', [Text.Encoding]::UTF8)
try {
    try {
        $files = [ordered]@{
            'snaprust.exe' = $exe
            '使用说明.txt' = Join-Path $PSScriptRoot 'windows\使用说明.txt'
            'LICENSE' = Join-Path $root 'LICENSE'
            'THIRD_PARTY_NOTICES.txt' = Join-Path $root 'THIRD_PARTY_NOTICES.txt'
        }
        if (!$Portable) {
            foreach ($name in '安装.cmd', '卸载.cmd', 'setup.ps1') {
                $files[$name] = Join-Path $PSScriptRoot "windows\$name"
            }
        }
        foreach ($name in $files.Keys) {
            [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
                $archive, $files[$name], $name, $level)
        }
    } finally {
        $archive.Dispose()
    }
    # Only publish a complete archive, including when packaging a second time.
    if ([IO.File]::Exists($zip)) {
        if ([IO.File]::GetAttributes($zip) -band [IO.FileAttributes]::ReparsePoint) {
            throw 'Refusing to replace a link.'
        }
        [IO.File]::Replace($temporary, $zip, [NullString]::Value)
    } else {
        [IO.File]::Move($temporary, $zip)
    }
    Write-Output $zip
} finally {
    [IO.File]::Delete($temporary)
}
