# Integration test with a private copy of the release and a fake user profile.
# Does not run the application or install anything into the actual profile.
param([string] $Executable = (Join-Path $PSScriptRoot '..\..\target\release\snaprust.exe'))

$ErrorActionPreference = 'Stop'
$binary = (Get-Item -LiteralPath $Executable).FullName
$source = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$notices = @('LICENSE', 'THIRD_PARTY_NOTICES.txt')
$temp = [IO.Path]::GetFullPath([IO.Path]::GetTempPath())
$name = 'SnapRust 测试 ' + [guid]::NewGuid().ToString('N')
$sandbox = Join-Path $temp $name
$localRoot = $env:LOCALAPPDATA
$roamingRoot = $env:APPDATA

function Assert-Refused([scriptblock] $Action, [string] $Reason) {
    try { & $Action } catch {
        if ($_.Exception.Message.Contains($Reason)) { return }
        throw
    }
    throw "Expected a refusal for $Reason"
}

function Assert-Package([string] $Path, [string[]] $Expected) {
    $archive = [IO.Compression.ZipFile]::OpenRead($Path)
    try {
        if (Compare-Object $Expected @($archive.Entries.FullName) -CaseSensitive) {
            throw "Unexpected archive contents in $Path"
        }
        foreach ($entry in $archive.Entries) {
            $original = if ($entry.FullName -ceq 'snaprust.exe') {
                "$sandbox\target\release\snaprust.exe"
            } elseif ($entry.FullName -cin $notices) {
                Join-Path $source $entry.FullName
            } else {
                Join-Path "$sandbox\scripts\windows" $entry.FullName
            }
            $stream = $entry.Open()
            try {
                $actual = (Get-FileHash -InputStream $stream -Algorithm SHA256).Hash
            } finally {
                $stream.Dispose()
            }
            if ($actual -cne (Get-FileHash -LiteralPath $original -Algorithm SHA256).Hash) {
                throw "Archive bytes changed for $($entry.FullName) in $Path"
            }
        }
    } finally {
        $archive.Dispose()
    }
}

[void](New-Item -Path $sandbox -ItemType Directory)
try {
    $env:LOCALAPPDATA = Join-Path $sandbox '本地 数据'
    $env:APPDATA = Join-Path $sandbox '漫游 数据'
    $app = Join-Path $env:LOCALAPPDATA 'Programs\SnapRust'
    $menu = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'
    $link = Join-Path $menu 'SnapRust.lnk'
    $exe = Join-Path $app 'snaprust.exe'
    $unpack = Join-Path $sandbox '解压 文件'
    foreach ($path in $env:LOCALAPPDATA, $menu, "$sandbox\scripts\windows", "$sandbox\target\release") {
        [void][IO.Directory]::CreateDirectory($path)
    }
    $portableEntries = @('snaprust.exe', '使用说明.txt') + $notices
    $scripts = @('安装.cmd', '卸载.cmd', 'setup.ps1')
    $sources = @('Cargo.toml', 'scripts\package-windows.ps1', 'scripts\windows\使用说明.txt') + $notices
    foreach ($item in $sources) { [IO.File]::Copy("$source\$item", "$sandbox\$item") }
    $script = Join-Path $sandbox 'scripts\package-windows.ps1'
    # A custom build must work without the default target or any installer files.
    $custom = Join-Path $sandbox '自定义 构建.exe'
    [IO.File]::Copy($binary, $custom)
    $portable = & $script -Portable -Executable $custom
    [IO.File]::Copy($custom, "$sandbox\target\release\snaprust.exe")
    Assert-Package $portable $portableEntries
    foreach ($item in $scripts) {
        [IO.File]::Copy("$source\scripts\windows\$item", "$sandbox\scripts\windows\$item")
    }
    $zip = & $script
    $stem = [IO.Path]::GetFileNameWithoutExtension($zip)
    if ($stem -cnotlike 'SnapRust-*-Windows-x64' -or $portable -cne "$sandbox\dist\$stem-Portable.zip") {
        throw 'Unexpected package name.'
    }
    if ((& $script) -ne $zip) { throw 'Inconsistent repeated packaging.' }
    if ((& $script -Portable) -ne $portable) { throw 'Inconsistent repeated portable packaging.' }
    [IO.File]::WriteAllBytes($custom, [byte[]]::new(256))
    Assert-Refused { & $script -Executable $custom } 'Expected a Windows x64 executable.'
    Assert-Package $portable $portableEntries
    Assert-Package $zip ($portableEntries + $scripts)
    [IO.Compression.ZipFile]::ExtractToDirectory($zip, $unpack)

    $setup = Join-Path $unpack 'setup.ps1'
    [IO.File]::WriteAllText($link, 'foreign')
    Assert-Refused { & $setup install } '同名文件'
    if ([IO.File]::ReadAllText($link) -ne 'foreign') { throw 'Overwrote a foreign shortcut.' }
    [IO.File]::Delete($link)
    & $setup install
    Assert-Refused { & $setup install } '同名文件'
    $shell = New-Object -ComObject WScript.Shell
    if ($shell.CreateShortcut($link).TargetPath -ne $exe) { throw 'Unexpected shortcut target.' }
    if ((Get-FileHash -LiteralPath $exe).Hash -ne (Get-FileHash -LiteralPath "$sandbox\target\release\snaprust.exe").Hash) {
        throw 'Release bytes changed.'
    }
    foreach ($item in $notices) {
        if ((Get-FileHash -LiteralPath "$app\$item").Hash -ne (Get-FileHash -LiteralPath "$source\$item").Hash) {
            throw "Installed notice differs from $item."
        }
    }
    & "$app\setup.ps1" uninstall
    if ([IO.Directory]::Exists($app) -or [IO.File]::Exists($link)) { throw 'Incomplete uninstall.' }

    & $setup install
    $userFile = Join-Path $app '保留.txt'
    [IO.File]::WriteAllText($userFile, 'user')
    [IO.File]::WriteAllText($link, 'changed')
    Assert-Refused { & $setup uninstall } '文件已变更'
    if (![IO.File]::Exists($exe) -or [IO.File]::ReadAllText($link) -ne 'changed') {
        throw 'Removed files before verifying ownership.'
    }
    [IO.File]::Delete($link)
    # Simulate a legacy receipt and an unrelated LICENSE in the app folder.
    $receipt = Join-Path $app '.snaprust-install.json'
    $record = [IO.File]::ReadAllText($receipt) | ConvertFrom-Json
    foreach ($item in $notices) { $record.hashes.PSObject.Properties.Remove($item) }
    [IO.File]::WriteAllText($receipt, ($record | ConvertTo-Json))
    [IO.File]::Delete("$app\THIRD_PARTY_NOTICES.txt")
    [IO.File]::WriteAllText("$app\LICENSE", 'user')
    & $setup uninstall
    if ([IO.File]::Exists($exe) -or [IO.File]::ReadAllText($userFile) -ne 'user' -or
        [IO.File]::ReadAllText("$app\LICENSE") -ne 'user') {
        throw 'Selective uninstall failed.'
    }
    Assert-Refused { & $setup uninstall } '找不到安装记录'
    Write-Output 'Portable and installer ZIP contents, SHA-256, licenses, install, uninstall and ownership checks passed.'
} finally {
    $env:LOCALAPPDATA = $localRoot
    $env:APPDATA = $roamingRoot
    $resolved = (Resolve-Path -LiteralPath $sandbox).ProviderPath
    if ($resolved -ne [IO.Path]::Combine($temp, $name) -or
        ([IO.File]::GetAttributes($resolved) -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'Unexpected temporary path. Cleanup aborted.'
    }
    Remove-Item -LiteralPath $resolved -Recurse -Force
}
