param(
    [Parameter(Mandatory, Position = 0)]
    [ValidateSet('install', 'uninstall')]
    [string] $Action
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

# Only use fixed names below local, absolute user directories. Never follow
# a junction or a symlink to another application or an unrelated folder.
function Get-UserFolder([string] $Base, [string] $Relative) {
    if ($Base -notmatch '^[A-Za-z]:\\' -or $Base.Substring(2).Contains(':')) {
        throw '无法定位当前用户的应用数据目录。请使用解压后的便携版。'
    }
    $basePath = [IO.Path]::GetFullPath($Base)
    if ($basePath -eq [IO.Path]::GetPathRoot($basePath) -or ![IO.Directory]::Exists($basePath)) {
        throw "用户目录不可用，请检查 $basePath"
    }
    $path = [IO.Path]::Combine($basePath, $Relative)
    for ($dir = [IO.DirectoryInfo]::new($path); $dir; $dir = $dir.Parent) {
        if ($dir.Exists -and ($dir.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw "路径含有目录链接，请改用便携版。$($dir.FullName)"
        }
    }
    return $path
}

function Assert-RegularFile([string] $Path) {
    $attributes = [IO.File]::GetAttributes($Path)
    if ($attributes -band ([IO.FileAttributes]::ReparsePoint -bor [IO.FileAttributes]::Directory)) {
        throw "请移走同名链接或目录后重试。$Path"
    }
}

function Get-FileDigest([string] $Path) {
    Assert-RegularFile $Path
    return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash
}

$app = Get-UserFolder $env:LOCALAPPDATA 'Programs\SnapRust'
$menu = Get-UserFolder $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'
$shortcut = Join-Path $menu 'SnapRust.lnk'
$receipt = Join-Path $app '.snaprust-install.json'
$notices = @('LICENSE', 'THIRD_PARTY_NOTICES.txt')
$payload = @('snaprust.exe', '使用说明.txt', '卸载.cmd', 'setup.ps1') + $notices

function Install-SnapRust {
    foreach ($name in $payload) {
        Assert-RegularFile (Join-Path $PSScriptRoot $name)
    }
    if ((Test-Path -LiteralPath $app) -or (Test-Path -LiteralPath $shortcut)) {
        throw "请先卸载旧版或移走同名文件。安装目录为 $app ，快捷方式为 $shortcut"
    }

    # Claim a new directory without merging with an existing installation.
    [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($app))
    [void][IO.Directory]::CreateDirectory($menu)
    [void](New-Item -Path $app -ItemType Directory)
    $created = [Collections.Generic.List[string]]::new()
    try {
        $hashes = @{}
        foreach ($name in $payload) {
            $destination = Join-Path $app $name
            [IO.File]::Copy((Join-Path $PSScriptRoot $name), $destination, $false)
            $created.Add($destination)
            $hashes[$name] = Get-FileDigest $destination
        }

        # WScript.Shell.Save can overwrite an existing link. Create privately
        # first, then copy with overwrite disabled just like the payload.
        $tempLink = Join-Path $app ([guid]::NewGuid().ToString('N') + '.lnk')
        $shell = New-Object -ComObject WScript.Shell
        $link = $shell.CreateShortcut($tempLink)
        $link.TargetPath = Join-Path $app 'snaprust.exe'
        $link.WorkingDirectory = $app
        $link.Save()
        $created.Add($tempLink)
        $hashes['SnapRust.lnk'] = Get-FileDigest $tempLink
        $json = @{ product = 'SnapRust-v1'; hashes = $hashes } | ConvertTo-Json
        $writer = [IO.StreamWriter]::new([IO.File]::Open($receipt, 'CreateNew', 'Write'))
        $created.Add($receipt)
        try { $writer.Write($json) } finally { $writer.Dispose() }
        [IO.File]::Copy($tempLink, $shortcut, $false)
        $created.Add($shortcut)
        [IO.File]::Delete($tempLink)
    } catch {
        foreach ($path in $created) { [IO.File]::Delete($path) }
        if (![IO.Directory]::GetFileSystemEntries($app).Length) { [IO.Directory]::Delete($app) }
        throw
    }
    Write-Output '安装完成。请从开始菜单打开 SnapRust。'
}

function Uninstall-SnapRust {
    if (![IO.File]::Exists($receipt)) {
        throw "找不到安装记录，请检查 $app 。便携版退出后直接删除解压的文件即可。"
    }
    Assert-RegularFile $receipt
    $record = [IO.File]::ReadAllText($receipt) | ConvertFrom-Json
    if ($record.product -cne 'SnapRust-v1') { throw '安装记录无效，已停止卸载。' }

    # Never derive deletion paths from the receipt. Check every remaining file
    # before removing any, and leave user-added files and folders in place.
    $owned = [Collections.Generic.List[string]]::new()
    foreach ($name in $payload + 'SnapRust.lnk') {
        # Earlier receipts do not own any license files added by the user.
        if ($name -in $notices -and !$record.hashes.PSObject.Properties[$name]) { continue }
        $path = if ($name -eq 'SnapRust.lnk') { $shortcut } else { Join-Path $app $name }
        if (Test-Path -LiteralPath $path) {
            if ((Get-FileDigest $path) -cne $record.hashes.$name) {
                throw "文件已变更，请移到其他位置后重新卸载。$path"
            }
            $owned.Add($path)
        }
    }
    foreach ($path in $owned) { [IO.File]::Delete($path) }
    [IO.File]::Delete($receipt)
    if (![IO.Directory]::GetFileSystemEntries($app).Length) { [IO.Directory]::Delete($app) }
    Write-Output '已卸载 SnapRust。'
}

if ($Action -eq 'install') { Install-SnapRust } else { Uninstall-SnapRust }
