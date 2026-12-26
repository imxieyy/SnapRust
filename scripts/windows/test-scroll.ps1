# Interactive opt-in test. The real Windows UI captures only the test document.
# Keep the test display unobstructed. Temporary PNGs are checked and removed.
param(
    [string] $Executable = (Join-Path $PSScriptRoot '..\..\target\release\snaprust.exe'),
    [switch] $Full
)

$ErrorActionPreference = 'Stop'
$exe = (Get-Item -LiteralPath $Executable).FullName
$tests = (Resolve-Path "$PSScriptRoot\..\..\tests\windows\scroll").Path
$compiler = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
$driver = Join-Path ([IO.Path]::GetTempPath()) ("SnapRust-scroll-" + [guid]::NewGuid().ToString('N') + '.exe')
$cases = 'icon,shortcut,continuous,reverse,cancel,trim,pin'
if ($Full) {
    $cases += ',still,last,restart,escape,focus,display,guard,undo,mark,markedPin,limit,overflow,idle'
}
try {
    & $compiler /nologo /codepage:65001 /optimize+ "/out:$driver" `
        "$tests\Document.cs" "$tests\Win.cs" "$tests\ScrollTest.cs"
    if ($LASTEXITCODE) { throw 'Could not compile the Windows scroll test.' }
    & $driver $exe $cases
    if ($LASTEXITCODE) { throw 'Windows scroll test failed.' }
} finally {
    if (Test-Path -LiteralPath $driver) { Remove-Item -LiteralPath $driver }
}
