# Optional companion to the explicitly armed live clipboard test.
# Only the Rust parent writes and cleans up the test data.
param(
    [Parameter(Mandatory)][long]$Owner,
    [Parameter(Mandatory)][uint32]$Version,
    [Parameter(Mandatory)][ValidateSet('text','image')]$Kind,
    [Parameter(Mandatory)][string]$Directory
)
$ErrorActionPreference = 'Stop'
trap {
    # Do not print exception messages or the text being verified.
    [Console]::Error.WriteLine("line=$($_.InvocationInfo.ScriptLineNumber) code=$($_.Exception.HResult)")
    exit 1
}
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class SnapPaste {
    [DllImport("user32.dll")] public static extern IntPtr GetClipboardOwner();
    [DllImport("user32.dll")] public static extern uint GetClipboardSequenceNumber();
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint process);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string cls, string title);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr SendMessageTimeout(IntPtr hwnd, uint msg, IntPtr w, StringBuilder l, uint flags, uint ms, out IntPtr result);
    public static IntPtr FindNotepad(int id) {
        IntPtr win = IntPtr.Zero;
        uint found;
        while ((win = FindWindowEx(IntPtr.Zero, win, "Notepad", null)) != IntPtr.Zero) {
            if (GetWindowThreadProcessId(win, out found) != 0 && found == id) return win;
        }
        return IntPtr.Zero;
    }
    public static long Message(IntPtr hwnd, int pid, uint msg, int value=0, StringBuilder buffer=null) {
        uint found;
        IntPtr ret;
        if (hwnd==IntPtr.Zero || GetWindowThreadProcessId(hwnd, out found)==0 || found!=pid ||
            SendMessageTimeout(hwnd,msg,(IntPtr)value,buffer,2,3000,out ret)==IntPtr.Zero)
            throw new InvalidOperationException("Notepad command failed.");
        return ret.ToInt64();
    }
}
'@

function Confirm-SnapRustOwner {
    if ($env:SNAPRUST_TEST_PASTE_APPS -ne '1' -or $Owner -eq 0 -or
        [SnapPaste]::GetClipboardOwner().ToInt64() -ne $Owner -or
        [SnapPaste]::GetClipboardSequenceNumber() -ne $Version) {
        throw 'Clipboard changed'
    }
}

function Test-SnapRustNotepad {
    $window = $edit = [IntPtr]::Zero
    $verified = $false
    $note = Start-Process -FilePath "$env:windir\System32\notepad.exe" -PassThru -WindowStyle Hidden
    try {
        [void]$note.WaitForInputIdle(4000)
        $window = [SnapPaste]::FindNotepad($note.Id)
        if ($window -eq [IntPtr]::Zero) { throw 'Classic Notepad unavailable' }
        $edit = [SnapPaste]::FindWindowEx($window,[IntPtr]::Zero,'Edit',$null)
        if ([SnapPaste]::IsWindowVisible($window) -or [SnapPaste]::Message($edit,$note.Id,14) -ne 0) {
            throw 'Expected hidden blank Notepad'
        }
        Confirm-SnapRustOwner
        [void][SnapPaste]::Message($edit,$note.Id,0x302) # WM_PASTE
        Confirm-SnapRustOwner
        $text = [Text.StringBuilder]::new(256)
        [void][SnapPaste]::Message($edit,$note.Id,13,$text.Capacity,$text)
        if ($text.ToString() -cne $expected) { throw 'Notepad Unicode mismatch' }
        $verified = $true
        Write-Output 'Notepad Unicode verified'
    } finally {
        # Do not dismiss a modified document if the window was taken over.
        if ($verified -and !$note.HasExited -and ![SnapPaste]::IsWindowVisible($window)) {
            [void][SnapPaste]::Message($edit,$note.Id,0xB9) # EM_SETMODIFY(FALSE)
            [void][SnapPaste]::Message($window,$note.Id,16)
            if (!$note.WaitForExit(3000)) { throw 'Notepad did not exit' }
        }
        $note.Dispose()
    }
}

function Test-SnapRustWriter {
    $previous = @(Get-Process -Name wps -ErrorAction SilentlyContinue | ForEach-Object Id)
    $app = New-Object -ComObject KWPS.Application
    $doc = $null
    $verified = $false
    [uint32]$writer = 0
    try {
        if ($app.Visible -or $app.UserControl -or $app.Documents.Count -ne 0) { throw 'Expected empty WPS instance' }
        $doc = $app.Documents.Add()
        $window = [IntPtr][long]$doc.Windows.Item(1).Hwnd
        [void][SnapPaste]::GetWindowThreadProcessId($window,[ref]$writer)
        if (!$writer -or $writer -in $previous -or $doc.Path -or $app.Visible -or $app.Documents.Count -ne 1) {
            throw 'WPS instance not isolated'
        }
        $range = $doc.Range(0,0)
        Confirm-SnapRustOwner
        $range.Paste()
        Confirm-SnapRustOwner
        if ($app.Visible -or $app.UserControl -or $app.Documents.Count -ne 1 -or $doc.Path) {
            throw 'WPS instance changed'
        }
        if ($Kind -eq 'text') {
            $content = $doc.Content.Text.TrimEnd([char]13).Replace("`r`n","`n").Replace("`r","`n")
            if ($content -cne $expected.Replace("`r`n","`n")) { throw 'WPS Unicode mismatch' }
            Write-Output 'WPS Unicode verified'
        } else {
            if ($doc.InlineShapes.Count -ne 1) { throw 'WPS expected one inline picture' }
            $shape = $doc.InlineShapes.Item(1)
            if ($shape.Height -le 0 -or [Math]::Abs($shape.Width / $shape.Height - 16.0/9.0) -gt 0.01) {
                throw 'WPS aspect ratio mismatch'
            }
            Write-Output 'WPS inline image verified'
            # DOCX, no recent-files entry. The test parent owns this temp directory.
            $doc.SaveAs((Join-Path $Directory 'sample.docx'),12,$false,'',$false)
        }
        $verified = $true
    } finally {
        if ($verified -and !$app.Visible -and !$app.UserControl -and $app.Documents.Count -eq 1) {
            $doc.Close(0)
        }
        if ($writer -and $writer -notin $previous -and !$app.Visible -and !$app.UserControl -and $app.Documents.Count -eq 0) {
            $app.Quit(0)
        }
        [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($app)
    }
}

Confirm-SnapRustOwner
if (!(Test-Path -LiteralPath $Directory -PathType Container) -or
    @(Get-ChildItem -LiteralPath $Directory -Force).Count -ne 0) {
    throw 'Expected empty test directory'
}
$expected = "SnapRust 中文`r`n第二行 📌"
if ($Kind -eq 'text') { Test-SnapRustNotepad }
Test-SnapRustWriter
Confirm-SnapRustOwner
if ($Kind -eq 'image') {
    $zip = [IO.Compression.ZipFile]::OpenRead((Join-Path $Directory 'sample.docx'))
    try {
        $media = @($zip.Entries | Where-Object FullName -Like 'word/media/*.*')
        if ($media.Count -ne 1 -or $media[0].Length -gt 16MB) { throw 'Unexpected WPS media' }
        [IO.Compression.ZipFileExtensions]::ExtractToFile($media[0],(Join-Path $Directory 'media.bin'))
    } finally { $zip.Dispose() }
}
Write-Output 'passed'
