# Interactive opt-in. Run only with permission to capture the synthetic test
# document. Keep the pointer on the test display and leave the desktop idle.
param([string] $Executable = (Join-Path $PSScriptRoot '..\..\target\release\snaprust.exe'))

$ErrorActionPreference = 'Stop'
$exe = (Get-Item -LiteralPath $Executable).FullName
$tests = (Resolve-Path "$PSScriptRoot\..\..\tests\windows").Path
$compiler = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
$driver = Join-Path ([IO.Path]::GetTempPath()) ("SnapRust-pin-" + [guid]::NewGuid().ToString('N') + '.exe')
try {
    & $compiler /nologo /codepage:65001 /optimize+ "/out:$driver" "$tests\scroll\Win.cs" "$tests\pin\PinTest.cs"
    if ($LASTEXITCODE) { throw 'Could not compile the Windows pin test.' }
    & $driver $exe
    if ($LASTEXITCODE) { throw 'Windows pin test failed.' }
} finally {
    if (Test-Path -LiteralPath $driver) { Remove-Item -LiteralPath $driver }
}
