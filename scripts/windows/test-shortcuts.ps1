# Interactive regression with a private LOCALAPPDATA and a real tray process.
# Keep mouse and keyboard idle. Two picker overlays are cancelled by Esc
# before a region is chosen. No desktop pixels or clipboard data are read.
param([string] $Executable = (Join-Path $PSScriptRoot '..\..\target\release\snaprust.exe'))

$ErrorActionPreference = 'Stop'
$exe = (Get-Item -LiteralPath $Executable).FullName
$test = Join-Path $PSScriptRoot '..\..\tests\windows\shortcuts\ShortcutsTest.cs'
$compiler = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
$driver = Join-Path ([IO.Path]::GetTempPath()) ("SnapRust-shortcuts-" + [guid]::NewGuid().ToString('N') + '.exe')
try {
    & $compiler /nologo /codepage:65001 /optimize+ "/out:$driver" $test
    if ($LASTEXITCODE) { throw 'Could not compile the Windows shortcut test.' }
    & $driver $exe
    if ($LASTEXITCODE) { throw 'Windows shortcut test failed.' }
} finally {
    if (Test-Path -LiteralPath $driver) { Remove-Item -LiteralPath $driver }
}
