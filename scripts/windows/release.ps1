# Run in an x64 Developer PowerShell. Build once for all three downloads.
param([Parameter(Mandatory)] [string] $WixBin)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$wix = (Get-Item -LiteralPath $WixBin).FullName
$previous = $env:CARGO_ENCODED_RUSTFLAGS
Push-Location $root
try {
    $manifest = Get-Content -Raw -LiteralPath 'Cargo.toml'
    $version = [regex]::Match($manifest, '(?m)^version\s*=\s*"([0-9]+\.[0-9]+\.[0-9]+)"').Groups[1].Value
    if (!$version) { throw 'Expected a numeric three-part version in Cargo.toml.' }
    $target = 'x86_64-pc-windows-msvc'
    $buildProfile = 'windows-size'
    $assets = [IO.Directory]::CreateDirectory((Join-Path $root 'target\windows-assets')).FullName
    & "$PSScriptRoot\write-icon.ps1" -Path "$assets\SnapRust.ico"
    $resource = Join-Path $assets 'SnapRust.res'
    $numbers = $version.Replace('.', ',') + ',0'
    $rc = @"
1 ICON "SnapRust.ico"
1 VERSIONINFO
FILEVERSION $numbers
PRODUCTVERSION $numbers
FILEOS 0x40004L
FILETYPE 0x1L
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "FileDescription", "SnapRust"
      VALUE "FileVersion", "$version"
      VALUE "OriginalFilename", "snaprust.exe"
      VALUE "ProductName", "SnapRust"
      VALUE "ProductVersion", "$version"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0409, 1200
  END
END
"@
    Push-Location $assets
    try {
        Set-Content -LiteralPath SnapRust.rc -Value $rc -Encoding Ascii
        & rc.exe /nologo /fo SnapRust.res SnapRust.rc
        if ($LASTEXITCODE) { throw 'Windows resource compilation failed.' }
    } finally { Pop-Location }

    # Scope static linking to the application target. Keep private build
    # paths out of panic strings, including paths stored by dependencies.
    $flags = @('-Ctarget-feature=+crt-static')
    foreach ($path in @($root, $env:USERPROFILE)) {
        $alias = if ($path -eq $root) { '/snaprust' } else { '/builder' }
        $flags += "--remap-path-prefix=$path=$alias"
        $flags += "--remap-path-prefix=$($path.Replace('\','/'))=$alias"
    }
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
    # Cargo may use a custom target directory. Only package the binary
    # reported by this invocation, including on a cache hit.
    $artifacts = @(
        & cargo rustc --profile $buildProfile --locked --target $target -p snaprust --bin snaprust `
            --message-format=json-render-diagnostics -- "-Clink-arg=$resource" |
            ForEach-Object { ConvertFrom-Json -InputObject $_ } |
            Where-Object {
                $_.reason -eq 'compiler-artifact' -and $_.target.name -eq 'snaprust' -and
                $_.target.kind -contains 'bin' -and !$_.profile.test -and $_.executable
            }
    )
    if ($LASTEXITCODE) { throw 'SnapRust build failed.' }
    if ($artifacts.Count -ne 1) { throw 'Cargo did not report a unique SnapRust executable.' }

    $exe = (Get-Item -LiteralPath $artifacts[0].executable).FullName
    if ((Get-Item -LiteralPath $exe).VersionInfo.ProductVersion -ne $version) { throw 'Wrong application version.' }
    $bytes = [IO.File]::ReadAllBytes($exe)
    $strings = [Text.Encoding]::UTF8.GetString($bytes)
    foreach ($path in @($root, $env:USERPROFILE)) {
        if ($strings.Contains($path) -or $strings.Contains($path.Replace('\', '/'))) {
            throw 'A private build path remains in the application.'
        }
    }
    & "$PSScriptRoot\build-installers.ps1" -WixBin $wix -Executable $exe -Version $version -Destination "$root\dist"
    & "$PSScriptRoot\..\package-windows.ps1" -Portable -Executable $exe
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $previous
    Pop-Location
}
