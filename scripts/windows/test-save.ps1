# Run on an interactive desktop. Uses a temporary PNG and shortcut profile.
# No desktop capture, clipboard access or global keyboard input.
param([string] $Executable = (Join-Path $PSScriptRoot '..\..\target\release\snaprust.exe'))

$ErrorActionPreference = 'Stop'
$exe = (Get-Item -LiteralPath $Executable).FullName
$tests = (Resolve-Path "$PSScriptRoot\..\..\tests\windows").Path
$compiler = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
$driver = Join-Path ([IO.Path]::GetTempPath()) ("SnapRust-save-" + [guid]::NewGuid().ToString('N') + '.exe')
try {
    & $compiler /nologo /codepage:65001 /optimize+ "/out:$driver" "$tests\scroll\Win.cs" "$tests\save\SaveTest.cs"
    if ($LASTEXITCODE) { throw 'Could not compile the Windows save test.' }
    & $driver $exe
    if ($LASTEXITCODE) { throw 'Windows save test failed.' }
} finally {
    if (Test-Path -LiteralPath $driver) { Remove-Item -LiteralPath $driver }
}
