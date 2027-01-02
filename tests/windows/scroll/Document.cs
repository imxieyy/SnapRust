// A single, opaque document with a moving body and a fixed header/footer.
// All measurements are in physical pixels.
using System;
using System.Drawing;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;
using System.Windows.Forms;

sealed class ScrollDocument : Form
{
    const int Header = 46, Footer = 34;
    public Rectangle Crop { get; private set; }
    readonly Rectangle standard;
    readonly Bitmap body;
    Bitmap table;
    public bool IsTable { get { return table != null; } }
    int offset;

    public ScrollDocument(Rectangle monitor)
    {
        var width = Math.Min(1764, monitor.Width - 120);
        var height = Math.Min(1148, monitor.Height - 260);
        if (width < 800 || height < 420) throw new Exception("Display too small");
        standard = Crop = new Rectangle((monitor.Width - width) / 2, 60, width, height);
        StartPosition = FormStartPosition.Manual;
        FormBorderStyle = FormBorderStyle.None;
        ShowInTaskbar = false;
        Bounds = monitor;
        TopMost = true;
        DoubleBuffered = true;
        BackColor = Color.FromArgb(33, 54, 79);
        body = new Bitmap(width, 17000);
        using (var g = Graphics.FromImage(body))
        using (var font = new Font("Segoe UI", 19, GraphicsUnit.Pixel))
        {
            g.Clear(Color.White);
            var rnd = new Random(37);
            for (int y = 0; y < body.Height; y += 37)
            {
                if ((y / 37) % 2 == 0) g.FillRectangle(Brushes.AliceBlue, 0, y, width, 37);
                var line = String.Format("Row {0:000}    SnapRust    Document {1}    {2}", y / 37, rnd.Next(), rnd.Next());
                g.DrawString(line, font, Brushes.MidnightBlue, 20, y + 4);
                g.FillRectangle(Brushes.SteelBlue, width - 218, y + 10, rnd.Next(32, 190), 16);
            }
        }
    }

    // The exact W05/W06 viewports have no fixed chrome. Distinct row numbers
    // must survive repeated borders, and in the sparse case just one line
    // of text may remain in the overlap after a step.
    public void Configure(string mode)
    {
        if (table != null) { table.Dispose(); table = null; }
        Crop = standard;
        if (mode != "table" && mode != "short" && mode != "separator" &&
            mode != "striped" && mode != "fast" && mode != "hover" && mode != "periodic") return;
        bool large = mode == "table";
        int width = large ? 1764 : 1000;
        int height = large ? 1148 : 280;
        if (Width < width + 8 || Height < height + 8)
            throw new Exception("Display too small for exact " + width + "x" + height + " fixture");
        Crop = new Rectangle((Width - width) / 2, (Height - height) / 2, width, height);
        table = new Bitmap(width, large ? 9468 : 1560);
        using (var g = Graphics.FromImage(table))
        using (var font = new Font("Segoe UI", 19, GraphicsUnit.Pixel))
        {
            g.Clear(Color.White);
            var rnd = new Random(51);
            int row = large ? 40 : 32;
            for (int y = 0; y < table.Height; y += row)
            {
                if (mode == "hover" && y != 128) continue;
                if (mode != "hover" && (y / row) % 2 == 0) g.FillRectangle(Brushes.AliceBlue, 0, y, width, row);
                if (mode == "periodic") continue;
                if (large || mode == "separator")
                {
                    g.FillRectangle(Brushes.SteelBlue, 0, y, width, 2);
                    if ((y / row) % 4 == 0)
                    {
                        g.DrawString("Section    Description    Quantity", font, Brushes.Navy, 70, y + 3);
                        continue;
                    }
                }
                if (mode == "striped" && (y / row) % 6 != 3) continue;
                string text = String.Format("Row {0:000}    {1}    {2}", y / row, rnd.Next(), rnd.Next());
                g.DrawString(text, font, Brushes.MidnightBlue, 70, y + 3);
            }
        }
    }

    void Render(Graphics g, int height, int scroll)
    {
        if (table != null)
        {
            g.DrawImage(table, new Rectangle(0, 0, Crop.Width, height),
                new Rectangle(0, scroll, Crop.Width, height), GraphicsUnit.Pixel);
            return;
        }
        g.FillRectangle(Brushes.Navy, 0, 0, Crop.Width, Header);
        g.FillRectangle(Brushes.Teal, 0, height - Footer, Crop.Width, Footer);
        int rows = height - Header - Footer;
        g.DrawImage(body, new Rectangle(0, Header, Crop.Width, rows),
            new Rectangle(0, scroll, Crop.Width, rows), GraphicsUnit.Pixel);
    }

    protected override void OnPaint(PaintEventArgs e)
    {
        e.Graphics.TranslateTransform(Crop.X, Crop.Y);
        Render(e.Graphics, Crop.Height, offset);
    }

    protected override void OnMouseWheel(MouseEventArgs e)
    {
        if (table != null)
            ScrollTo(Math.Max(0, Math.Min(table.Height - Crop.Height, offset - 32 * e.Delta / 120)));
    }

    public void ScrollTo(int pixels)
    {
        offset = pixels;
        Refresh();
    }

    public void Verify(string path, int added, bool mark, bool trim, int tile)
    {
        using (var actual = new Bitmap(path))
        {
            int height = Crop.Height + added;
            int w = Crop.Width - (trim ? 100 : 0);
            int h = height - (trim ? 70 : 0);
            if (actual.Width != w || actual.Height != h)
                throw new Exception(String.Format("Unexpected PNG size {0}x{1}, expected {2}x{3}",
                    actual.Width, actual.Height, w, h));
            using (var expected = new Bitmap(actual.Width, actual.Height))
            {
                using (var g = Graphics.FromImage(expected))
                {
                    Render(g, height, 0);
                    if (mark)
                    {
                        using (var brush = new SolidBrush(Color.FromArgb(20, 25, 38)))
                            g.FillRectangle(brush, 130, height - 210, 240, 62);
                    }
                }
                if (tile > 0) Mosaic(expected, height, tile);
                Compare(expected, actual);
            }
        }
    }

    // The editor defaults to 3 logical points, i.e. a 12-point mosaic tile.
    static void Mosaic(Bitmap image, int height, int tile)
    {
        for (int top = height - 210; top < height - 148; top += tile)
        for (int left = 390; left < 550; left += tile)
        {
            int end = Math.Min(left + tile, 550), bottom = Math.Min(top + tile, height - 148);
            int n = (bottom - top) * (end - left), r = 0, g = 0, b = 0;
            for (int y = top; y < bottom; y++)
            for (int x = left; x < end; x++)
            {
                var p = image.GetPixel(x, y);
                r += p.R;
                g += p.G;
                b += p.B;
            }
            var color = Color.FromArgb((r + n/2)/n, (g + n/2)/n, (b + n/2)/n);
            for (int y = top; y < bottom; y++)
            for (int x = left; x < end; x++) image.SetPixel(x, y, color);
        }
    }

    static void Compare(Bitmap a, Bitmap b)
    {
        var rect = new Rectangle(Point.Empty, a.Size);
        var format = PixelFormat.Format32bppArgb;
        var x = a.LockBits(rect, ImageLockMode.ReadOnly, format);
        var y = b.LockBits(rect, ImageLockMode.ReadOnly, format);
        try
        {
            var left = new int[a.Width];
            var right = new int[a.Width];
            for (int row = 0; row < a.Height; row++)
            {
                Marshal.Copy(x.Scan0 + row * x.Stride, left, 0, left.Length);
                Marshal.Copy(y.Scan0 + row * y.Stride, right, 0, right.Length);
                for (int col = 0; col < a.Width; col++)
                    if (left[col] != right[col])
                        throw new Exception("PNG mismatch at " + col + "," + row);
            }
        }
        finally { a.UnlockBits(x); b.UnlockBits(y); }
    }

    protected override void Dispose(bool disposing)
    {
        if (disposing && table != null) table.Dispose();
        if (disposing && body != null) body.Dispose();
        base.Dispose(disposing);
    }
}
