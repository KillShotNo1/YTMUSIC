using System.Drawing.Drawing2D;
using System.Runtime.InteropServices;

namespace App;

/// <summary>
/// Rounded, borderless loading screen. It is the only thing visible while the main
/// window and the private browser page are being prepared in the background.
/// </summary>
internal sealed class SplashForm : Form
{
    private const int CornerRadius = 18;

    private readonly Bitmap? logo;
    private readonly System.Windows.Forms.Timer animation;
    private float angle;
    private bool closing;

    [DllImport("dwmapi.dll")]
    private static extern int DwmSetWindowAttribute(IntPtr hwnd, int attr, ref int value, int size);

    public SplashForm(Bitmap? logo)
    {
        this.logo = logo;

        FormBorderStyle = FormBorderStyle.None;
        StartPosition = FormStartPosition.CenterScreen;
        ClientSize = new Size(380, 220);
        BackColor = Color.FromArgb(16, 16, 16);
        ForeColor = Color.FromArgb(240, 240, 240);
        Font = new Font("Segoe UI", 9f);
        TopMost = true;
        ShowInTaskbar = false;
        DoubleBuffered = true;

        SetStyle(ControlStyles.AllPaintingInWmPaint |
                 ControlStyles.OptimizedDoubleBuffer |
                 ControlStyles.UserPaint, true);

        animation = new System.Windows.Forms.Timer { Interval = 30 };
        animation.Tick += (_, _) =>
        {
            if (closing) return;
            angle = (angle + 5f) % 360f;
            Invalidate();
        };
        animation.Start();
    }

    protected override void OnHandleCreated(EventArgs e)
    {
        base.OnHandleCreated(e);
        ApplyRoundedCorners();
        try
        {
            int round = 2; // DWMWCP_ROUND - smoother corners where supported.
            DwmSetWindowAttribute(Handle, 33, ref round, sizeof(int));
        }
        catch { }
    }

    protected override void OnResize(EventArgs e)
    {
        base.OnResize(e);
        ApplyRoundedCorners();
    }

    private void ApplyRoundedCorners()
    {
        if (!IsHandleCreated) return;
        using var path = RoundedPath(new RectangleF(0, 0, Width, Height), CornerRadius);
        Region = new Region(path);
    }

    private static GraphicsPath RoundedPath(RectangleF r, float radius)
    {
        float d = radius * 2;
        var path = new GraphicsPath();
        path.AddArc(r.X, r.Y, d, d, 180, 90);
        path.AddArc(r.Right - d, r.Y, d, d, 270, 90);
        path.AddArc(r.Right - d, r.Bottom - d, d, d, 0, 90);
        path.AddArc(r.X, r.Bottom - d, d, d, 90, 90);
        path.CloseFigure();
        return path;
    }

    protected override void OnPaint(PaintEventArgs e)
    {
        base.OnPaint(e);
        Graphics g = e.Graphics;
        g.SmoothingMode = SmoothingMode.AntiAlias;

        var bounds = new RectangleF(0, 0, Width, Height);

        // Subtle vertical background instead of a flat rectangle.
        using (var background = new LinearGradientBrush(bounds,
            Color.FromArgb(26, 26, 26), Color.FromArgb(12, 12, 12), 90f))
            g.FillRectangle(background, ClientRectangle);

        using (var path = RoundedPath(bounds, CornerRadius))
        using (var border = new Pen(Color.FromArgb(72, 72, 72), 1.2f))
            g.DrawPath(border, path);

        // Short accent line at the top, matching the app colour.
        using (var accent = new Pen(Color.FromArgb(240, 50, 80), 2f)
        {
            StartCap = LineCap.Round,
            EndCap = LineCap.Round
        })
            g.DrawLine(accent, Width / 2f - 22, 1f, Width / 2f + 22, 1f);

        const int logoSize = 64;
        if (logo != null)
            g.DrawImage(logo, (Width - logoSize) / 2, 24, logoSize, logoSize);

        // Indeterminate ring with a fading tail.
        var ring = new RectangleF(Width / 2f - 15, 104, 30, 30);
        using (var track = new Pen(Color.FromArgb(64, 64, 64), 3))
            g.DrawArc(track, ring, 0, 360);
        for (int i = 3; i >= 0; i--)
        {
            using var tail = new Pen(Color.FromArgb(50 + i * 45, 240, 50, 80), 3)
            {
                StartCap = LineCap.Round,
                EndCap = LineCap.Round
            };
            g.DrawArc(tail, ring, angle - i * 18, 36);
        }

        TextRenderer.DrawText(g, "Loading YouTube Music...", Font,
            new Rectangle(0, 146, Width, 22), ForeColor,
            TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter |
            TextFormatFlags.SingleLine);

        // Thin moving progress bar at the bottom.
        var bar = new Rectangle(56, 190, Width - 112, 3);
        using (var barTrack = new SolidBrush(Color.FromArgb(52, 52, 52)))
            g.FillRectangle(barTrack, bar);
        float segment = 64;
        float x = bar.X + (angle / 360f) * (bar.Width - segment);
        using var barFill = new SolidBrush(Color.FromArgb(240, 50, 80));
        g.FillRectangle(barFill, x, bar.Y, segment, bar.Height);
    }

    public void FadeOutAndClose()
    {
        if (closing) return;
        closing = true;
        animation.Stop();

        var fade = new System.Windows.Forms.Timer { Interval = 25 };
        fade.Tick += (_, _) =>
        {
            Opacity -= 0.10;
            if (Opacity > 0) return;
            fade.Stop();
            fade.Dispose();
            Close();
        };
        fade.Start();
    }

    protected override void Dispose(bool disposing)
    {
        if (disposing) animation.Dispose();
        base.Dispose(disposing);
    }
}
