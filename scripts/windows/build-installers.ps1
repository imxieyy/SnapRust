# Use the same embedded MSI for interactive setup and managed deployment.
param(
    [Parameter(Mandatory)] [string] $WixBin,
    [Parameter(Mandatory)] [string] $Executable,
    [Parameter(Mandatory)] [ValidatePattern('^\d+\.\d+\.\d+$')] [string] $Version,
    [Parameter(Mandatory)] [string] $Destination,
    [guid] $TestId = [guid]::Empty
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$exe = (Get-Item -LiteralPath $Executable).FullName
$candle = (Get-Item -LiteralPath (Join-Path $WixBin 'candle.exe')).FullName
$light = (Get-Item -LiteralPath (Join-Path $WixBin 'light.exe')).FullName
$compiler = Join-Path $env:SystemRoot 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
$output = [IO.Directory]::CreateDirectory($Destination)
if ($output.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Unsafe installer directory.' }
$stem = "SnapRust-$Version-Windows-x64"
$dir = Join-Path $output.FullName ([guid]::NewGuid().ToString('N'))
[void](New-Item -ItemType Directory -Path $dir)
try {
    $icon = Join-Path $dir 'SnapRust.ico'
    & "$PSScriptRoot\write-icon.ps1" -Path $icon
    $defines = @("-dVersion=$Version", "-dExecutable=$exe", "-dIcon=$icon")
    if ($TestId -eq [guid]::Empty) {
        # Keep these identities stable for all production upgrades.
        $defines += @('-dProductName=SnapRust', '-dMenuDirectory=ProgramMenuFolder',
            '-dUpgradeCode=e0796326-10e0-4d25-b84e-ee301049dd9e',
            '-dComponentCode=e46ca412-f2f4-49f6-a74d-ca669c4010d7',
            '-dLicenseCode=02ca1712-bbf2-4bdd-9308-92e2957c3201')
    } else {
        # The second component needs a distinct, stable GUID for this test family.
        $licenseBytes = $TestId.ToByteArray()
        $licenseBytes[0] = $licenseBytes[0] -bxor 1
        $defines += @("-dTestId=$TestId", "-dProductName=SnapRust-Test-$TestId",
            "-dUpgradeCode=$TestId", "-dComponentCode=$TestId", '-dMenuDirectory=INSTALLDIR',
            "-dLicenseCode=$([guid]::new($licenseBytes))")
    }
    $obj = Join-Path $dir 'package.wixobj'
    $msi = Join-Path $dir "$stem.msi"
    $setup = Join-Path $dir "$stem-Setup.exe"
    & $candle -nologo -arch x64 @defines -out $obj "$PSScriptRoot\SnapRust.wxs"
    if ($LASTEXITCODE) { throw 'WiX compilation failed.' }
    & $light -nologo -spdb -out $msi $obj
    if ($LASTEXITCODE) { throw 'WiX linking failed.' }

    $attributes = Join-Path $dir 'Version.cs'
    [IO.File]::WriteAllLines($attributes, [string[]]@(
        "[assembly: System.Reflection.AssemblyVersion(""$Version.0"")]",
        "[assembly: System.Reflection.AssemblyInformationalVersion(""$Version"")]"
    ))
    & $compiler /nologo /target:winexe /platform:x64 /optimize+ /codepage:65001 /debug- /r:System.Windows.Forms.dll "/win32icon:$icon" "/resource:$msi,SnapRust.msi" "/out:$setup" $attributes "$PSScriptRoot\Setup.cs"
    if ($LASTEXITCODE) { throw 'Setup launcher compilation failed.' }
    foreach ($file in $msi, $setup) {
        $dest = Join-Path $output.FullName ([IO.Path]::GetFileName($file))
        if ([IO.File]::Exists($dest)) {
            if ([IO.File]::GetAttributes($dest) -band [IO.FileAttributes]::ReparsePoint) { throw 'Unsafe destination.' }
            [IO.File]::Replace($file, $dest, [NullString]::Value)
        } else {
            [IO.File]::Move($file, $dest)
        }
        Write-Output $dest
    }
} finally {
    $resolved = (Resolve-Path -LiteralPath $dir).ProviderPath
    if ($resolved -ne $dir -or [IO.Path]::GetDirectoryName($resolved) -ne $output.FullName -or
        ([IO.File]::GetAttributes($resolved) -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'Unsafe installer staging path.'
    }
    Remove-Item -LiteralPath $resolved -Recurse -Force
}
