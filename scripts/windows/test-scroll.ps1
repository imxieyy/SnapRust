# Interactive opt-in test. The real Windows UI captures only the test document.
# Keep the test display unobstructed. Temporary PNGs are checked and removed.
# -Full presses Escape while the test document and a second test window own
# focus. Leave mouse and keyboard idle. W05 needs at least 1772x1156 pixels.
param(
    [string] $Executable = (Join-Path $PSScriptRoot '..\..\target\release\snaprust.exe'),
    [switch] $Full,
    [string] $Cases
)

$ErrorActionPreference = 'Stop'
$exe = (Get-Item -LiteralPath $Executable).FullName
$tests = (Resolve-Path "$PSScriptRoot\..\..\tests\windows\scroll").Path
$compiler = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
$driver = Join-Path ([IO.Path]::GetTempPath()) ("SnapRust-scroll-" + [guid]::NewGuid().ToString('N') + '.exe')
if (-not $Cases) {
    $Cases = 'icon,shortcut,continuous,reverse,cancel,trim,pin'
    if ($Full) {
        $Cases += ',still,tiny,last,restart,escape,focus,documentEsc,startEsc,missEsc,limitEsc,finishEsc,display'
        $Cases += ',table,short,separator,striped,fast,hover,periodic'
        $Cases += ',guard,undo,mark,markedPin,limit,overflow,idle'
    }
}
try {
    & $compiler /nologo /codepage:65001 /optimize+ "/out:$driver" `
        "$tests\Document.cs" "$tests\Win.cs" "$tests\ScrollTest.cs"
    if ($LASTEXITCODE) { throw 'Could not compile the Windows scroll test.' }
    & $driver $exe $Cases
    if ($LASTEXITCODE) { throw 'Windows scroll test failed.' }
} finally {
    if (Test-Path -LiteralPath $driver) { Remove-Item -LiteralPath $driver }
}
