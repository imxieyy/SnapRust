using namespace System.Drawing
using namespace System.Drawing.Drawing2D
using namespace System.IO

param([Parameter(Mandatory)] [string] $Path)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

# Keep the 1024-unit outline from scripts/icon.swift independent of system fonts.
function Draw-SnapRustMark([Bitmap] $Image) {
    $canvas = [Graphics]::FromImage($Image)
    $tile = [GraphicsPath]::new()
    $finder = [GraphicsPath]::new()
    $letter = [GraphicsPath]::new()
    $turn = [Matrix]::new()
    $dark = [LinearGradientBrush]::new([Rectangle]::new(100,100,824,824),
        [Color]::FromArgb(64,66,76), [Color]::FromArgb(11,12,19), 76.0)
    $orange = [LinearGradientBrush]::new([Rectangle]::new(375,332,300,358),
        [Color]::FromArgb(255,172,98), [Color]::FromArgb(255,66,27), 70.0)
    $white = [Pen]::new([Color]::FromArgb(245,245,248), 61)
    try {
        $canvas.SmoothingMode = [SmoothingMode]::AntiAlias
        $turn.RotateAt(-90, [PointF]::new(512,512))
        foreach ($corner in 1..4) {
            $tile.AddLine(396,100,628,100)
            $tile.AddBezier(628,100,750,100,812,114,861,163)
            $tile.AddBezier(861,163,910,212,924,274,924,396)
            $tile.Transform($turn)
            $finder.StartFigure()
            $finder.AddLine(242,378,242,320)
            $finder.AddArc(242,242,156,156,180,90)
            $finder.AddLine(320,242,378,242)
            $finder.Transform($turn)
        }
        $tile.CloseFigure()
        $white.StartCap = $white.EndCap = [LineCap]::Round
        $canvas.FillPath($dark, $tile)
        $canvas.DrawPath($white, $finder)

        # AddBezier joins consecutive segments with a straight line.
        $letter.AddBezier(375,370,375,345,388,332,413,332)
        $letter.AddBezier(530,332,615,332,665,379,665,456)
        $letter.AddBezier(665,456,665,509,639,550,594,566)
        $letter.AddBezier(670,667,679,678,673,690,658,690)
        $letter.AddBezier(598,690,584,690,576,685,568,673)
        $letter.AddLine(505,578,462,578)
        $letter.AddBezier(462,665,462,682,454,690,437,690)
        $letter.AddBezier(400,690,383,690,375,682,375,665)
        $letter.CloseFigure()
        $letter.AddLine(462,406,462,507)
        $letter.AddBezier(527,507,597,507,597,406,527,406)
        $letter.CloseFigure()
        $canvas.FillPath($orange, $letter)
    } finally {
        foreach ($item in $white, $orange, $dark, $turn, $letter, $finder, $tile, $canvas) {
            $item.Dispose()
        }
    }
}

function Draw-SnapRustSize([Bitmap] $Image, [Bitmap] $Source) {
    if ($Image.Width -eq 16) {
        # Preserve the pixel-hinted tray.rs mark at the smallest size.
        $rows = @(
            '   ..........   ', ' .####....####. ', '.#####....#####.', '.##..........##.',
            '.##..RRRRR...##.', '.##..RRRRRR..##.', '.....RR..RR.....', '.....RR..RR.....',
            '.....RRRRR......', '.....RR.RR......', '.##..RR..RR..##.', '.##..RR...RR.##.',
            '.##..........##.', '.#####....#####.', ' .####....####. ', '   ..........   '
        )
        $colors = @{ '.' = 0xff22242e; '#' = 0xfff5f5f8; 'R' = 0xffff783b; ' ' = 0 }
        for ($y = 0; $y -lt 16; $y++) {
            for ($x = 0; $x -lt 16; $x++) {
                $Image.SetPixel($x, $y, [Color]::FromArgb($colors[[string]$rows[$y][$x]]))
            }
        }
        return
    }
    $canvas = [Graphics]::FromImage($Image)
    try {
        $canvas.InterpolationMode = [InterpolationMode]::HighQualityBicubic
        $canvas.PixelOffsetMode = [PixelOffsetMode]::HighQuality
        # Crop the macOS optical padding, retaining a narrow transparent border.
        $canvas.DrawImage($Source, [Rectangle]::new(0,0,$Image.Width,$Image.Height),
            80,80,864,864, [GraphicsUnit]::Pixel)
    } finally { $canvas.Dispose() }
}

function Write-SnapRustFrame([BinaryWriter] $Writer, [Bitmap] $Image) {
    $size = $Image.Width
    if ($size -ge 64) {
        $png = [MemoryStream]::new()
        try {
            $Image.Save($png, [Imaging.ImageFormat]::Png)
            $Writer.Write($png.ToArray())
        } finally { $png.Dispose() }
        return
    }
    # Small shell icons use a bottom-up 32-bit DIB and DWORD-aligned AND mask.
    $stride = (($size + 31) -shr 5) * 4
    $mask = [byte[]]::new($stride * $size)
    foreach ($field in 40, $size, (2 * $size), 0x00200001, 0, (4 * $size * $size), 0, 0, 0, 0) {
        $Writer.Write([int]$field)
    }
    for ($row = 0; $row -lt $size; $row++) {
        for ($x = 0; $x -lt $size; $x++) {
            $pixel = $Image.GetPixel($x, $size - 1 - $row)
            $Writer.Write($pixel.ToArgb())
            if (!$pixel.A) {
                $mask[$row * $stride + ($x -shr 3)] += 128 -shr ($x % 8)
            }
        }
    }
    $Writer.Write($mask)
}

$sizes = 16, 20, 24, 32, 40, 48, 64, 96, 128, 256
$source = [Bitmap]::new(1024, 1024)
$stream = [MemoryStream]::new()
$writer = [BinaryWriter]::new($stream)
try {
    $source.SetResolution(96, 96)
    Draw-SnapRustMark $source
    $writer.Write([byte[]]@(0, 0, 1, 0, $sizes.Count, 0))
    # Reserve one 16-byte ICONDIRENTRY per frame, then fill in its byte range.
    $stream.Position = 6 + 16 * $sizes.Count
    for ($i = 0; $i -lt $sizes.Count; $i++) {
        $size = $sizes[$i]
        $start = $stream.Position
        $image = [Bitmap]::new($size, $size)
        try {
            # Keep PNG density metadata independent of the build host's DPI.
            $image.SetResolution(96, 96)
            Draw-SnapRustSize $image $source
            Write-SnapRustFrame $writer $image
        } finally { $image.Dispose() }
        $end = $stream.Position
        $stream.Position = 6 + 16 * $i
        $side = $size % 256
        $writer.Write([byte[]]@($side, $side, 0, 0, 1, 0, 32, 0))
        $writer.Write([int]($end - $start))
        $writer.Write([int]$start)
        $stream.Position = $end
    }
    $output = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Path)
    [File]::WriteAllBytes($output, $stream.ToArray())
} finally {
    $writer.Dispose()
    $source.Dispose()
}
