# Build and exercise two disposable per-user packages. Do not pass production
# installers to this test. Each run generates a private upgrade family.
param(
    [Parameter(Mandatory)] [string] $WixBin,
    [Parameter(Mandatory)] [string] $Executable
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if ($env:OS -ne 'Windows_NT') { throw 'Run this test on Windows.' }

$build = Join-Path $PSScriptRoot 'build-installers.ps1'
$source = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$notices = @('LICENSE', 'THIRD_PARTY_NOTICES.txt')
$WixBin = (Get-Item -LiteralPath $WixBin).FullName
$Executable = (Get-Item -LiteralPath $Executable).FullName
$expectedHash = (Get-FileHash -LiteralPath $Executable -Algorithm SHA256).Hash
$testId = [guid]::NewGuid().ToString('D')
$temp = [IO.Path]::GetFullPath([IO.Path]::GetTempPath())
$folder = [IO.Path]::Combine($temp, "SnapRust Packages $testId")
$appName = "SnapRust-Test-$testId"
$app = [IO.Path]::Combine($temp, $appName)
$exe = Join-Path $app 'snaprust.exe'
$link = Join-Path $app 'SnapRust.lnk'
$userFile = Join-Path $app 'keep.txt'
$msiexec = Join-Path $env:SystemRoot 'System32\msiexec.exe'

# Use IDispatch explicitly for Windows Installer's indexed COM properties.
function Get-MsiTable($Database, [string] $Table, [string[]] $Columns) {
    $query = 'SELECT `' + ($Columns -join '`,`') + '` FROM `' + $Table + '`'
    $view = $Database.OpenView($query)
    try {
        [void]$view.Execute()
        while ($null -ne ($record = $view.Fetch())) {
            try {
                $row = @{}
                for ($i = 0; $i -lt $Columns.Length; $i++) {
                    $row[$Columns[$i]] = $record.GetType().InvokeMember(
                        'StringData', 'GetProperty', $null, $record, @($i + 1))
                }
                [pscustomobject] $row
            } finally {
                [void][Runtime.InteropServices.Marshal]::ReleaseComObject($record)
            }
        }
    } finally {
        [void]$view.Close()
        [void][Runtime.InteropServices.Marshal]::ReleaseComObject($view)
    }
}

function Get-ProductState([string] $Code) {
    return $installer.GetType().InvokeMember('ProductState', 'GetProperty', $null, $installer, @($Code))
}

function New-TestPackage([string] $Version) {
    & $build -WixBin $WixBin -Executable $Executable -Version $Version -Destination $folder -TestId $testId | Out-Host
    $stem = Join-Path $folder "SnapRust-$Version-Windows-x64"
    $setup = Get-Item -LiteralPath "$stem-Setup.exe"
    $msi = Get-Item -LiteralPath "$stem.msi"
    $db = $installer.OpenDatabase($msi.FullName, 0)
    try {
        $properties = @{}
        foreach ($item in (Get-MsiTable $db Property @('Property', 'Value'))) {
            $properties[$item.Property] = $item.Value
        }
        $directories = @{}
        foreach ($item in (Get-MsiTable $db Directory @('Directory', 'Directory_Parent', 'DefaultDir'))) {
            $directories[$item.Directory] = $item
        }
        # The Upgrade table controls which installed products FindRelatedProducts
        # can select. Check it separately from the package's own UpgradeCode.
        $upgrades = @(Get-MsiTable $db Upgrade @('UpgradeCode'))
        if (!$upgrades.Count -or ($upgrades | Where-Object { [guid]$_.UpgradeCode -ne [guid]$testId })) {
            throw 'A test package may only upgrade the generated test family.'
        }
        $components = @(Get-MsiTable $db Component @('Directory_'))
        $keys = @(Get-MsiTable $db Registry @('Key', 'Name'))
        $shortcuts = @(Get-MsiTable $db Shortcut @('Directory_', 'Name'))
        $product = [guid]::ParseExact($properties.ProductCode, 'B').ToString('B').ToUpperInvariant()
        # MSI DefaultDir may contain a short name before the long name.
        $target = $directories.INSTALLDIR.DefaultDir.Split(':')[0].Split('|')[-1]
        if ([guid]$properties.UpgradeCode -ne [guid]$testId -or
            $properties.ProductName -ne $appName -or $properties.ProductVersion -ne $Version -or
            (Get-ProductState $product) -ne -1 -or
            $directories.TempFolder.Directory_Parent -ne 'TARGETDIR' -or
            $directories.INSTALLDIR.Directory_Parent -ne 'TempFolder' -or $target -ne $appName -or
            $components.Count -ne 2 -or ($components | Where-Object Directory_ -ne 'INSTALLDIR') -or
            $keys.Count -ne 2 -or ($keys | Where-Object Key -ne "Software\$appName\Installer") -or
            (Compare-Object @('Version', 'License') $keys.Name) -or
            $shortcuts.Count -ne 1 -or $shortcuts[0].Directory_ -ne 'INSTALLDIR' -or
            $shortcuts[0].Name.Split('|')[-1] -ne 'SnapRust') {
            throw "Refusing to install a package outside the test family or directory ($Version)."
        }
        return [pscustomobject]@{ Product = $product; Msi = $msi.FullName; Setup = $setup.FullName }
    } finally {
        [void][Runtime.InteropServices.Marshal]::ReleaseComObject($db)
    }
}

function Invoke-TestInstaller([string] $File, [string] $Arguments, [int[]] $Expected = @(0)) {
    $process = Start-Process -FilePath $File -ArgumentList $Arguments -WindowStyle Hidden -Wait -PassThru
    if ($Expected -notcontains $process.ExitCode) {
        throw "Unexpected installer exit code $($process.ExitCode) for $File $Arguments"
    }
}

function Assert-Installation($Current, $Other) {
    if ((Get-ProductState $Current.Product) -ne 5 -or (Get-ProductState $Other.Product) -ne -1) {
        throw 'Unexpected Windows Installer registration after setup or upgrade.'
    }
    if ((Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash -ne $expectedHash) {
        throw 'The installed executable differs from the release binary.'
    }
    foreach ($name in $notices) {
        if ((Get-FileHash -LiteralPath "$app\$name").Hash -ne (Get-FileHash -LiteralPath "$source\$name").Hash) {
            throw "Installed notice differs from $name."
        }
    }
    if (![IO.File]::Exists($link) -or $shell.CreateShortcut($link).TargetPath -ne $exe) {
        throw 'Missing or misdirected test shortcut.'
    }
}

function Remove-TestDirectory([string] $Path) {
    if (!(Test-Path -LiteralPath $Path)) { return }
    $resolved = (Resolve-Path -LiteralPath $Path).ProviderPath
    if ($resolved -ne $Path -or $resolved -notin @($folder, $app) -or
        ([IO.File]::GetAttributes($resolved) -band [IO.FileAttributes]::ReparsePoint)) {
        throw "Unsafe test cleanup path $Path"
    }
    Remove-Item -LiteralPath $resolved -Recurse -Force
}

$installer = New-Object -ComObject WindowsInstaller.Installer
$shell = New-Object -ComObject WScript.Shell
$packages = @()
if (Test-Path -LiteralPath $app) { throw 'The generated test installation path already exists.' }
[void](New-Item -Path $folder -ItemType Directory)
try {
    $old = New-TestPackage '0.9.0'
    $new = New-TestPackage '1.0.0'
    if ($old.Product -eq $new.Product) { throw 'Major upgrade must change ProductCode.' }
    $packages = @($new, $old)
    Invoke-TestInstaller $old.Setup '/quiet'
    Assert-Installation $old $new
    [IO.File]::WriteAllText($userFile, $testId)

    Invoke-TestInstaller $msiexec ('/i "{0}" /qn /norestart' -f $new.Msi)
    Assert-Installation $new $old
    # Accept the major-upgrade launch condition or ERROR_PRODUCT_VERSION.
    Invoke-TestInstaller $msiexec ('/i "{0}" /qn /norestart' -f $old.Msi) @(1603, 1638)
    Assert-Installation $new $old

    # A refreshed download can keep the same public version. The previous
    # MSI registration must disappear even when switching from MSI to EXE.
    $refresh = New-TestPackage '1.0.0'
    $packages += $refresh
    Invoke-TestInstaller $refresh.Setup '/quiet'
    Assert-Installation $refresh $new

    Invoke-TestInstaller $msiexec "/x $($refresh.Product) /qn /norestart"
    if ((Get-ProductState $refresh.Product) -ne -1 -or (Test-Path -LiteralPath $exe) -or
        ($notices | Where-Object { Test-Path -LiteralPath "$app\$_" }) -or
        (Test-Path -LiteralPath $link) -or [IO.File]::ReadAllText($userFile) -ne $testId) {
        throw 'Uninstall left registered files or removed the user file.'
    }
} finally {
    # Products were absent and independently validated before the first install.
    foreach ($package in $packages) {
        if ((Get-ProductState $package.Product) -eq 5) {
            Invoke-TestInstaller $msiexec "/x $($package.Product) /qn /norestart"
        }
    }
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($installer)
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($shell)
    if ($packages.Count) { Remove-TestDirectory $app }
    Remove-TestDirectory $folder
}
Write-Output 'EXE install, MSI upgrade, same-version refresh, downgrade refusal, SHA-256, licenses, shortcut and uninstall checks passed.'
