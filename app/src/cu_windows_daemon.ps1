# Vouy Persistent Windows Computer Use Daemon (Win32 + UIAutomation + Layered Blue Overlay)
# Runs hidden via stdin/stdout JSON-lines with zero console windows.
$ErrorActionPreference = "SilentlyContinue"
[Console]::InputEncoding = [System.Text.Encoding]::UTF8
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes

Add-Type @"
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Windows.Forms;

public static class VouyWin32 {
    [StructLayout(LayoutKind.Sequential)]
    public struct RECT { public int Left, Top, Right, Bottom; }

    public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);

    [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr value);
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumWindowsProc lpEnumFunc, IntPtr lParam);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowText(IntPtr hWnd, StringBuilder sb, int maxCount);
    [DllImport("user32.dll")] public static extern int GetWindowTextLength(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);
    [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr hWnd, int X, int Y, int nWidth, int nHeight, bool bRepaint);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hWnd, uint Msg, IntPtr wParam, IntPtr lParam);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT rect);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint lpdwProcessId);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int X, int Y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint dwFlags, int dx, int dy, int dwData, UIntPtr dwExtraInfo);
    [DllImport("user32.dll")] public static extern void keybd_event(byte bVk, byte bScan, uint dwFlags, UIntPtr dwExtraInfo);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern short VkKeyScanW(char ch);

    public const uint MOUSEEVENTF_MOVE = 0x0001;
    public const uint MOUSEEVENTF_LEFTDOWN = 0x0002;
    public const uint MOUSEEVENTF_LEFTUP = 0x0004;
    public const uint MOUSEEVENTF_RIGHTDOWN = 0x0008;
    public const uint MOUSEEVENTF_RIGHTUP = 0x0010;
    public const uint MOUSEEVENTF_MIDDLEDOWN = 0x0020;
    public const uint MOUSEEVENTF_MIDDLEUP = 0x0040;
    public const uint MOUSEEVENTF_WHEEL = 0x0800;
    public const uint MOUSEEVENTF_HWHEEL = 0x1000;
    public const uint WM_CLOSE = 0x0010;

    [StructLayout(LayoutKind.Sequential)]
    public struct KEYBDINPUT { public ushort wVk; public ushort wScan; public uint dwFlags; public uint time; public IntPtr dwExtraInfo; }
    [StructLayout(LayoutKind.Sequential)]
    public struct MOUSEINPUT { public int dx; public int dy; public uint mouseData; public uint dwFlags; public uint time; public IntPtr dwExtraInfo; }
    [StructLayout(LayoutKind.Explicit)]
    public struct INPUTUNION { [FieldOffset(0)] public MOUSEINPUT mi; [FieldOffset(0)] public KEYBDINPUT ki; }
    [StructLayout(LayoutKind.Sequential)]
    public struct INPUT { public uint type; public INPUTUNION u; }
    [DllImport("user32.dll", SetLastError = true)] public static extern uint SendInput(uint nInputs, INPUT[] pInputs, int cbSize);

    private static readonly object _heldLock = new object();
    private static readonly HashSet<ushort> _heldVks = new HashSet<ushort>();
    private static readonly HashSet<string> _heldButtons = new HashSet<string>();

    public static void EnableDpiAwareness() {
        try {
            if (SetProcessDpiAwarenessContext(new IntPtr(-4))) return; // PER_MONITOR_AWARE_V2
        } catch {}
        try { SetProcessDPIAware(); } catch {}
    }

    private static INPUT Key(ushort vk, char ch, bool up) {
        var i = new INPUT();
        i.type = 1;
        i.u.ki.wVk = vk;
        i.u.ki.wScan = vk == 0 ? (ushort)ch : (ushort)0;
        i.u.ki.dwFlags = (vk == 0 ? 4u : 0u) | (up ? 2u : 0u);
        return i;
    }

    private static readonly Dictionary<string, ushort> _vkMap = new Dictionary<string, ushort>(StringComparer.OrdinalIgnoreCase) {
        { "return", 0x0D }, { "enter", 0x0D }, { "tab", 0x09 }, { "escape", 0x1B }, { "esc", 0x1B },
        { "backspace", 0x08 }, { "delete", 0x2E }, { "del", 0x2E }, { "forwarddelete", 0x2E },
        { "space", 0x20 }, { "left", 0x25 }, { "up", 0x26 }, { "right", 0x27 }, { "down", 0x28 },
        { "home", 0x24 }, { "end", 0x23 }, { "pageup", 0x21 }, { "page_up", 0x21 }, { "pagedown", 0x22 }, { "page_down", 0x22 },
        { "insert", 0x2D },
        { "ctrl", 0x11 }, { "control", 0x11 }, { "shift", 0x10 },
        { "alt", 0x12 }, { "option", 0x12 }, { "opt", 0x12 },
        { "win", 0x5B }, { "super", 0x5B }, { "meta", 0x5B }, { "cmd", 0x5B }, { "command", 0x5B },
        { "f1", 0x70 }, { "f2", 0x71 }, { "f3", 0x72 }, { "f4", 0x73 }, { "f5", 0x74 }, { "f6", 0x75 },
        { "f7", 0x76 }, { "f8", 0x77 }, { "f9", 0x78 }, { "f10", 0x79 }, { "f11", 0x7A }, { "f12", 0x7B },
        { "plus", 0xBB }, { "+", 0xBB }, { "equal", 0xBB }, { "=", 0xBB },
        { "minus", 0xBD }, { "-", 0xBD }, { "comma", 0xBC }, { "period", 0xBE }, { "slash", 0xBF }
    };

    private static List<string> SplitCombo(string combo) {
        var parts = new List<string>();
        if (string.IsNullOrWhiteSpace(combo)) return parts;
        string s = combo.Trim();
        while (s.Length > 0) {
            int idx = s.Length > 1 ? s.IndexOf('+', 1) : -1;
            if (idx < 0) {
                parts.Add(s.Trim());
                break;
            }
            string head = s.Substring(0, idx).Trim();
            if (head.Length > 0) parts.Add(head);
            s = s.Substring(idx + 1);
        }
        return parts;
    }

    private static ushort ToVk(string token) {
        ushort vk;
        if (_vkMap.TryGetValue(token, out vk)) return vk;
        if (token.Length == 1) {
            short scan = VkKeyScanW(token[0]);
            if (scan != -1) return (ushort)(scan & 0xFF);
        }
        return 0;
    }

    public static bool KeyState(string combo, bool down) {
        var parts = SplitCombo(combo);
        var vks = new List<ushort>();
        foreach (var p in parts) {
            ushort vk = ToVk(p);
            if (vk != 0) vks.Add(vk);
        }
        if (vks.Count == 0) return false;
        if (!down) vks.Reverse();
        var inputs = new List<INPUT>();
        lock (_heldLock) {
            foreach (var vk in vks) {
                if (down) _heldVks.Add(vk); else _heldVks.Remove(vk);
                inputs.Add(Key(vk, '\0', !down));
            }
        }
        var arr = inputs.ToArray();
        return SendInput((uint)arr.Length, arr, Marshal.SizeOf(typeof(INPUT))) == arr.Length;
    }

    public static bool SendKeyCombo(string combo, int holdMs) {
        var parts = SplitCombo(combo);
        var vks = new List<ushort>();
        foreach (var p in parts) {
            ushort vk = ToVk(p);
            if (vk != 0) vks.Add(vk);
        }
        if (vks.Count == 0) return false;
        var downArr = new INPUT[vks.Count];
        var upArr = new INPUT[vks.Count];
        for (int i = 0; i < vks.Count; i++) {
            downArr[i] = Key(vks[i], '\0', false);
            upArr[i] = Key(vks[vks.Count - 1 - i], '\0', true);
        }
        uint s1 = SendInput((uint)downArr.Length, downArr, Marshal.SizeOf(typeof(INPUT)));
        if (holdMs > 0) Thread.Sleep(Math.Min(250, holdMs));
        uint s2 = SendInput((uint)upArr.Length, upArr, Marshal.SizeOf(typeof(INPUT)));
        return s1 == downArr.Length && s2 == upArr.Length;
    }

    public static void MouseState(string button, bool down) {
        string b = string.IsNullOrEmpty(button) ? "left" : button.Trim().ToLowerInvariant();
        uint flag;
        if (b == "right") flag = down ? MOUSEEVENTF_RIGHTDOWN : MOUSEEVENTF_RIGHTUP;
        else if (b == "middle") flag = down ? MOUSEEVENTF_MIDDLEDOWN : MOUSEEVENTF_MIDDLEUP;
        else { b = "left"; flag = down ? MOUSEEVENTF_LEFTDOWN : MOUSEEVENTF_LEFTUP; }
        lock (_heldLock) {
            if (down) _heldButtons.Add(b); else _heldButtons.Remove(b);
        }
        mouse_event(flag, 0, 0, 0, UIntPtr.Zero);
    }

    public static void Nudge(int dx, int dy) {
        var inp = new INPUT[1];
        inp[0].type = 0;
        inp[0].u.mi.dx = dx;
        inp[0].u.mi.dy = dy;
        inp[0].u.mi.dwFlags = MOUSEEVENTF_MOVE;
        SendInput(1, inp, Marshal.SizeOf(typeof(INPUT)));
    }

    public static void ReleaseAll() {
        List<string> btns;
        List<ushort> vks;
        lock (_heldLock) {
            btns = new List<string>(_heldButtons);
            vks = new List<ushort>(_heldVks);
            _heldButtons.Clear();
            _heldVks.Clear();
        }
        foreach (var b in btns) {
            uint flag = b == "right" ? MOUSEEVENTF_RIGHTUP : (b == "middle" ? MOUSEEVENTF_MIDDLEUP : MOUSEEVENTF_LEFTUP);
            mouse_event(flag, 0, 0, 0, UIntPtr.Zero);
        }
        if (vks.Count > 0) {
            var arr = new INPUT[vks.Count];
            for (int i = 0; i < vks.Count; i++) arr[i] = Key(vks[i], '\0', true);
            SendInput((uint)arr.Length, arr, Marshal.SizeOf(typeof(INPUT)));
        }
    }

    // Types any text. The clipboard is not touched.
    public static bool TypeText(string text) {
        foreach (string part in Parts(text.Replace("\r\n", "\n"), 40)) {
            var keys = new List<INPUT>();
            foreach (char c in part) {
                ushort vk = c == '\n' ? (ushort)0x0D : c == '\t' ? (ushort)0x09 : (ushort)0;
                keys.Add(Key(vk, c, false));
                keys.Add(Key(vk, c, true));
            }
            var all = keys.ToArray();
            if (SendInput((uint)all.Length, all, Marshal.SizeOf(typeof(INPUT))) != all.Length) return false;
            Thread.Sleep(4);
        }
        return true;
    }

    private static IEnumerable<string> Parts(string text, int size) {
        for (int i = 0; i < text.Length; i += size) yield return text.Substring(i, Math.Min(size, text.Length - i));
    }

    private static string AppOf(IntPtr h) {
        uint pid;
        GetWindowThreadProcessId(h, out pid);
        if (pid == 0) return "";
        try { return System.Diagnostics.Process.GetProcessById((int)pid).ProcessName; } catch { return ""; }
    }

    private static bool IsVouy(IntPtr h) { return AppOf(h).StartsWith("vouy", StringComparison.OrdinalIgnoreCase); }

    // The window to work in: the one in front, or the one behind Vouy.
    public static IntPtr Target() {
        IntPtr fg = GetForegroundWindow();
        if (fg != IntPtr.Zero && !IsVouy(fg)) return fg;
        foreach (var w in ListWindows()) {
            var h = new IntPtr((long)w["hwnd"]);
            if (!IsVouy(h) && !IsIconic(h)) return h;
        }
        return fg;
    }

    // Keys and clicks must land in that window, not in Vouy.
    public static void MakeReady() {
        IntPtr fg = GetForegroundWindow();
        if (fg != IntPtr.Zero && !IsVouy(fg)) return;
        IntPtr to = Target();
        if (to == IntPtr.Zero || to == fg) return;
        keybd_event(0x12, 0, 0, UIntPtr.Zero);
        SetForegroundWindow(to);
        keybd_event(0x12, 0, 2, UIntPtr.Zero);
        for (int i = 0; i < 16 && GetForegroundWindow() != to; i++) Thread.Sleep(12);
    }

    public static List<Dictionary<string, object>> ListWindows() {
        var list = new List<Dictionary<string, object>>();
        IntPtr fg = GetForegroundWindow();
        EnumWindows((hWnd, lParam) => {
            if (!IsWindowVisible(hWnd)) return true;
            int len = GetWindowTextLength(hWnd);
            if (len <= 0) return true;
            var sb = new StringBuilder(len + 1);
            GetWindowText(hWnd, sb, sb.Capacity);
            string title = sb.ToString().Trim();
            if (string.IsNullOrEmpty(title) || title == "Vouy Computer Use Overlay") return true;
            RECT r;
            if (!GetWindowRect(hWnd, out r)) return true;
            if ((r.Right - r.Left) < 40 || (r.Bottom - r.Top) < 30) return true;
            uint pid;
            GetWindowThreadProcessId(hWnd, out pid);
            string app = "";
            if (pid != 0) {
                try { app = System.Diagnostics.Process.GetProcessById((int)pid).ProcessName; } catch {}
            }
            list.Add(new Dictionary<string, object> {
                { "hwnd", hWnd.ToInt64() },
                { "app", app },
                { "title", title },
                { "active", hWnd == fg },
                { "x", r.Left },
                { "y", r.Top },
                { "w", r.Right - r.Left },
                { "h", r.Bottom - r.Top }
            });
            return true;
        }, IntPtr.Zero);
        return list;
    }

    public static void SmoothMove(int x2, int y2, int steps) {
        Point p = Cursor.Position;
        int x1 = p.X, y1 = p.Y;
        if (steps < 1) { SetCursorPos(x2, y2); return; }
        for (int i = 1; i <= steps; i++) {
            double t = (double)i / steps;
            double e = 1.0 - Math.Pow(1.0 - t, 3.0);
            SetCursorPos((int)(x1 + (x2 - x1) * e), (int)(y1 + (y2 - y1) * e));
            Thread.Sleep(5);
        }
    }
}

public class VouyBlueOverlay : Form {
    private float _alpha = 0f;
    private float _targetAlpha = 0f;
    private float _cx = 300f, _cy = 180f, _tx = 300f, _ty = 180f;
    private string _status = "Vouy";
    private string _pill = "";
    private DateTime _pillUntil = DateTime.MinValue;
    private RectangleF _callout = RectangleF.Empty;
    private string _calloutLabel = "";
    private DateTime _calloutUntil = DateTime.MinValue;
    private DateTime _lastAction = DateTime.MinValue;
    private double _pulse = 0.0;
    private System.Windows.Forms.Timer _timer;

    protected override CreateParams CreateParams {
        get {
            CreateParams cp = base.CreateParams;
            cp.ExStyle |= 0x80000 | 0x20 | 0x80 | 0x08000000; // LAYERED | TRANSPARENT | TOOLWINDOW | NOACTIVATE
            return cp;
        }
    }

    private static Rectangle SafePrimaryBounds() {
        try {
            var s = Screen.PrimaryScreen;
            if (s != null && s.Bounds.Width > 0 && s.Bounds.Height > 0) return s.Bounds;
        } catch {}
        return new Rectangle(0, 0, 1920, 1080);
    }

    public VouyBlueOverlay() {
        this.Text = "Vouy Computer Use Overlay";
        this.FormBorderStyle = FormBorderStyle.None;
        this.ShowInTaskbar = false;
        this.TopMost = true;
        this.DoubleBuffered = true;
        this.BackColor = Color.Magenta;
        this.TransparencyKey = Color.Magenta;
        this.Bounds = SafePrimaryBounds();
        _timer = new System.Windows.Forms.Timer();
        _timer.Interval = 16;
        _timer.Tick += (s, e) => TickAnim();
    }

    public void Send(string op, double x, double y, string status, string text, double w, double h) {
        if (this.IsDisposed) return;
        if (this.InvokeRequired) {
            try { this.BeginInvoke((Action)(() => Send(op, x, y, status, text, w, h))); } catch {}
            return;
        }
        if (op == "hide") {
            _targetAlpha = 0f;
            _pill = "";
            _callout = RectangleF.Empty;
            _calloutUntil = DateTime.MinValue;
            _timer.Interval = 16;
            if (!_timer.Enabled) _timer.Start();
            return;
        }
        _targetAlpha = 1f;
        _lastAction = DateTime.UtcNow;
        _pulse = 1.0;
        if (!string.IsNullOrEmpty(status)) _status = status.Length > 44 ? status.Substring(0, 44) : status;
        if (!double.IsNaN(x) && !double.IsInfinity(x) && !double.IsNaN(y) && !double.IsInfinity(y) && x >= 0 && y >= 0) {
            _tx = (float)x; _ty = (float)y;
        }
        if (op == "pill" && !string.IsNullOrEmpty(text)) {
            _pill = text; _pillUntil = DateTime.UtcNow.AddSeconds(5.5);
        }
        if ((op == "callout" || op == "highlight" || op == "point") && !double.IsNaN(x) && !double.IsNaN(y) && x >= 0 && y >= 0) {
            float fw = (!double.IsNaN(w) && !double.IsInfinity(w) && w > 0) ? (float)w : 0f;
            float fh = (!double.IsNaN(h) && !double.IsInfinity(h) && h > 0) ? (float)h : 0f;
            _callout = new RectangleF((float)x, (float)y, fw, fh);
            _calloutLabel = !string.IsNullOrEmpty(text) ? text : _status;
            _calloutUntil = DateTime.UtcNow.AddSeconds(6.0);
        }
        if (!this.Visible) {
            this.Bounds = SafePrimaryBounds();
            this.Show();
        }
        _timer.Interval = 16;
        if (!_timer.Enabled) _timer.Start();
        this.Invalidate();
    }

    private static GraphicsPath Pill(float x, float y, float w, float h) {
        var p = new GraphicsPath();
        float d = Math.Max(2f, Math.Min(h, w));
        if (w <= d + 0.5f) {
            p.AddEllipse(x, y, d, d);
        } else {
            p.AddArc(x, y, d, d, 90, 180);
            p.AddArc(x + w - d, y, d, d, 270, 180);
            p.CloseFigure();
        }
        return p;
    }

    public void SetCapturing(bool on) {
        if (this.IsDisposed || !this.IsHandleCreated) return;
        if (this.InvokeRequired) {
            try { this.Invoke((Action)(() => SetCapturing(on))); } catch {}
            return;
        }
        if (on) this.Hide();
        else if (_targetAlpha > 0f) this.Show();
    }

    public string RunStaClipboard(bool write, string text) {
        if (this.IsDisposed || !this.IsHandleCreated) return "";
        if (this.InvokeRequired) {
            try { return (string)this.Invoke((Func<string>)(() => RunStaClipboard(write, text))); } catch { return ""; }
        }
        try {
            if (write) {
                if (string.IsNullOrEmpty(text)) Clipboard.Clear();
                else Clipboard.SetText(text);
                return "";
            }
            return Clipboard.ContainsText() ? Clipboard.GetText() : "";
        } catch { return ""; }
    }

    private void TickAnim() {
        if (this.IsDisposed) { _timer.Stop(); return; }
        if (_targetAlpha > 0f && (DateTime.UtcNow - _lastAction).TotalSeconds > 11.0) _targetAlpha = 0f;
        float prevA = _alpha, prevX = _cx, prevY = _cy;
        double prevP = _pulse;
        _alpha += (_targetAlpha - _alpha) * 0.18f;
        this.Opacity = Math.Max(0.0, Math.Min(1.0, _alpha * 0.92));
        _cx += (_tx - _cx) * 0.26f;
        _cy += (_ty - _cy) * 0.26f;
        _pulse = Math.Max(0.0, _pulse - 0.05);
        if (_alpha < 0.02f && _targetAlpha == 0f) {
            _timer.Stop();
            this.Hide();
            return;
        }
        bool moved = Math.Abs(_alpha - prevA) > 0.004f || Math.Abs(_cx - prevX) > 0.4f || Math.Abs(_cy - prevY) > 0.4f || Math.Abs(_pulse - prevP) > 0.005;
        if (moved) {
            _timer.Interval = 16;
            this.Invalidate();
        } else {
            // Stationary: throttle timer to 250ms while waiting for idle fade-out (saves CPU/GPU).
            _timer.Interval = 250;
        }
    }

    protected override void OnPaint(PaintEventArgs e) {
        if (_alpha < 0.02f) return;
        Graphics g = e.Graphics;
        g.SmoothingMode = SmoothingMode.AntiAlias;
        int w = this.Width, h = this.Height;
        if (w <= 0 || h <= 0) return;

        Color blueSky = Color.FromArgb(255, 125, 211, 252);

        if (DateTime.UtcNow < _calloutUntil) {
            using (var pen = new Pen(Color.FromArgb(255, 47, 110, 245), 3f)) {
                if (_callout.Width > 4 && _callout.Height > 4)
                    g.DrawRectangle(pen, _callout.X, _callout.Y, _callout.Width, _callout.Height);
                else
                    g.DrawEllipse(pen, _callout.X - 18, _callout.Y - 18, 36, 36);
            }
        }

        if (!string.IsNullOrEmpty(_pill) && DateTime.UtcNow < _pillUntil) {
            using (var font = new Font("Segoe UI", 10f, FontStyle.Bold)) {
                SizeF sz = g.MeasureString(_pill, font);
                float bw = Math.Max(40f, sz.Width + 36f), bh = Math.Max(24f, sz.Height + 14f);
                float px = (w - bw) / 2f, py = 20f;
                using (var bg = new SolidBrush(Color.FromArgb(255, 248, 252, 255)))
                using (var rim = new Pen(blueSky, 1.6f))
                using (var dot = new SolidBrush(Color.FromArgb(255, 47, 110, 245)))
                using (var fg = new SolidBrush(Color.FromArgb(255, 15, 23, 42))) {
                    g.FillRectangle(bg, px, py, bw, bh);
                    g.DrawRectangle(rim, px, py, bw, bh);
                    g.FillEllipse(dot, px + 11f, py + bh / 2f - 4f, 8f, 8f);
                    g.DrawString(_pill, font, fg, px + 24f, py + 6f);
                }
            }
        }

        Color blue = Color.FromArgb(255, 47, 110, 245);
        g.TranslateTransform(_cx, _cy);
        PointF[] arrow = { new PointF(5.5f, 5.5f), new PointF(22f, 11.5f), new PointF(14.5f, 14.5f), new PointF(11.5f, 22f) };
        using (var white = new Pen(Color.White, 13f) { LineJoin = LineJoin.Round })
        using (var inner = new Pen(blue, 7.5f) { LineJoin = LineJoin.Round })
        using (var brush = new SolidBrush(blue)) {
            g.SmoothingMode = SmoothingMode.None;
            g.DrawPolygon(white, arrow);
            g.SmoothingMode = SmoothingMode.AntiAlias;
            g.DrawPolygon(inner, arrow);
            g.FillPolygon(brush, arrow);
        }
        if (string.IsNullOrEmpty(_status)) return;
        using (var font = new Font("Segoe UI", 12f, FontStyle.Bold, GraphicsUnit.Pixel)) {
            float bh = 24f, bw = Math.Max(bh, 22f + g.MeasureString(_status, font).Width);
            float bx = _cx + 26f + bw > w - 8 ? -bw - 6f : 26f;
            float by = _cy + 24f + bh > h - 8 ? -bh - 8f : 24f;
            using (var pill = Pill(bx, by, bw, bh))
            using (var bg = new SolidBrush(blue))
            using (var fg = new SolidBrush(Color.White)) {
                g.SmoothingMode = SmoothingMode.None;
                g.FillPath(bg, pill);
                g.SmoothingMode = SmoothingMode.AntiAlias;
                g.DrawString(_status, font, fg, bx + 11f, by + 4f);
            }
        }
    }
}
"@ -ReferencedAssemblies System.Windows.Forms, System.Drawing -ErrorAction Stop

# Enable Per-Monitor V2 DPI awareness so Win32, UIA, screenshots, and overlay share physical coordinates
[VouyWin32]::EnableDpiAwareness()

function Get-PrimaryBounds {
    try {
        $s = [System.Windows.Forms.Screen]::PrimaryScreen
        if ($null -ne $s -and $s.Bounds.Width -gt 0 -and $s.Bounds.Height -gt 0) {
            return $s.Bounds
        }
    } catch {}
    return New-Object System.Drawing.Rectangle(0, 0, 1920, 1080)
}

function Test-SafeHttpUrl($u) {
    if ([string]::IsNullOrWhiteSpace($u)) { return $false }
    if ($u -match "[\r\n\t\s]") { return $false }
    return ($u.StartsWith("http://", [System.StringComparison]::OrdinalIgnoreCase) -or $u.StartsWith("https://", [System.StringComparison]::OrdinalIgnoreCase))
}

$script:overlay = $null
$script:overlayReady = New-Object System.Threading.ManualResetEventSlim($false)
$overlayThread = New-Object System.Threading.Thread([System.Threading.ThreadStart]{
    try {
        $script:overlay = New-Object VouyBlueOverlay
        $null = $script:overlay.Handle
        $script:overlayReady.Set()
        [System.Windows.Forms.Application]::Run()
    } catch {
        $script:overlayReady.Set()
    }
})
$overlayThread.SetApartmentState([System.Threading.ApartmentState]::STA)
$overlayThread.IsBackground = $true
$overlayThread.Start()
$script:overlayReady.Wait(2000) | Out-Null

function Resolve-XY($rx, $ry) {
    $b = Get-PrimaryBounds
    $x = 0.5; $y = 0.5
    try { if ($null -ne $rx) { $x = [double]$rx } } catch {}
    try { if ($null -ne $ry) { $y = [double]$ry } } catch {}
    if ([double]::IsNaN($x) -or [double]::IsInfinity($x)) { $x = 0.5 }
    if ([double]::IsNaN($y) -or [double]::IsInfinity($y)) { $y = 0.5 }
    if ($x -ge 0.0 -and $x -le 1.0 -and $y -ge 0.0 -and $y -le 1.0) {
        return @([int]($b.Left + $x * $b.Width), [int]($b.Top + $y * $b.Height))
    }
    return @([int][Math]::Max($b.Left, [Math]::Min($b.Right - 1, $x)), [int][Math]::Max($b.Top, [Math]::Min($b.Bottom - 1, $y)))
}

function Send-Overlay($op, $x, $y, $status, $text, $w, $h) {
    if ($script:doing -and $op -notin @("hide", "pill", "callout", "highlight", "point")) { $status = $script:doing }
    if ($null -ne $script:overlay -and -not $script:overlay.IsDisposed) {
        try { $script:overlay.Send($op, $x, $y, $status, $text, $w, $h) } catch {}
    }
}

function Send-Combo($combo, $holdMs = 12) {
    $c = ("" + $combo).Trim()
    if (-not $c) { return }
    if ([VouyWin32]::SendKeyCombo($c, [int]$holdMs)) { return }
    # Fallback to SendKeys for exotic Unicode symbols
    try {
        [System.Windows.Forms.SendKeys]::SendWait($c)
    } catch {}
}

function Read-UIElements($maxItems) {
    $els = @()
    try {
        $fg = [VouyWin32]::Target()
        if ($fg -eq [IntPtr]::Zero) { return $els }
        $root = [System.Windows.Automation.AutomationElement]::FromHandle($fg)
        if ($null -eq $root) { return $els }
        $walker = [System.Windows.Automation.TreeWalker]::ControlViewWalker
        $queue = New-Object System.Collections.Generic.Queue[object]
        $queue.Enqueue(@($root, 0))
        $sw = [System.Diagnostics.Stopwatch]::StartNew()
        while ($queue.Count -gt 0 -and $els.Count -lt $maxItems -and $sw.ElapsedMilliseconds -lt 450) {
            $pair = $queue.Dequeue()
            $el = $pair[0]; $depth = $pair[1]
            if ($depth -gt 14) { continue }
            try {
                if ($depth -gt 0) {
                    $name = ("" + $el.Current.Name).Trim()
                    $rect = $el.Current.BoundingRectangle
                    if (-not [string]::IsNullOrWhiteSpace($name) -and -not $rect.IsEmpty -and -not [double]::IsNaN($rect.Left) -and -not [double]::IsInfinity($rect.Width) -and $rect.Width -ge 4 -and $rect.Height -ge 4) {
                        $els += @{
                            role = $el.Current.ControlType.ProgrammaticName -replace "^ControlType\.", ""
                            name = $name.Substring(0, [Math]::Min(80, $name.Length))
                            cx = [int]($rect.Left + $rect.Width / 2)
                            cy = [int]($rect.Top + $rect.Height / 2)
                            w = [int]$rect.Width
                            h = [int]$rect.Height
                        }
                    }
                }
                if ($depth -lt 14) {
                    $child = $walker.GetFirstChild($el)
                    $n = 0
                    while ($null -ne $child -and $n -lt 60 -and $sw.ElapsedMilliseconds -lt 450) {
                        $queue.Enqueue(@($child, $depth + 1))
                        $child = $walker.GetNextSibling($child)
                        $n++
                    }
                }
            } catch {}
        }
    } catch {}
    return $els
}

$script:handles = @{}
$script:nextHandle = 1

# The window in front with what can be used in it, bounded to 450ms so huge UI trees never hang.
function Read-Scene {
    $h = [VouyWin32]::Target()
    if ($h -eq [IntPtr]::Zero) { return @{ ok = $true; app = ""; title = ""; window = @(0, 0, 0, 0); elements = @() } }
    $win = [VouyWin32]::ListWindows() | Where-Object { $_["hwnd"] -eq $h.ToInt64() } | Select-Object -First 1
    $appName = if ($null -ne $win) { "" + $win["app"] } else { "" }
    $winTitle = if ($null -ne $win) { "" + $win["title"] } else { "" }
    $winRect = if ($null -ne $win) { @([double]$win["x"], [double]$win["y"], [double]$win["w"], [double]$win["h"]) } else { @(0, 0, 0, 0) }
    $list = New-Object System.Collections.ArrayList
    try {
        $E = [System.Windows.Automation.AutomationElement]
        $root = $E::FromHandle($h)
        if ($null -eq $root) { return @{ ok = $true; app = $appName; title = $winTitle; window = $winRect; elements = @() } }
        if ($script:handles.Count -gt 1500) { $script:handles = @{} }
        $allowed = @{
            "Button"=$true; "Edit"=$true; "Document"=$true; "Hyperlink"=$true; "CheckBox"=$true;
            "RadioButton"=$true; "ComboBox"=$true; "MenuItem"=$true; "TabItem"=$true; "ListItem"=$true;
            "TreeItem"=$true; "DataItem"=$true; "SplitButton"=$true; "Slider"=$true; "Text"=$true
        }
        $walker = [System.Windows.Automation.TreeWalker]::ControlViewWalker
        $queue = New-Object System.Collections.Generic.Queue[object]
        $queue.Enqueue(@($root, 0))
        $sw = [System.Diagnostics.Stopwatch]::StartNew()
        $texts = 0
        while ($queue.Count -gt 0 -and $list.Count -lt 220 -and $sw.ElapsedMilliseconds -lt 450) {
            $pair = $queue.Dequeue()
            $el = $pair[0]; $depth = $pair[1]
            if ($depth -gt 14) { continue }
            try {
                if ($depth -gt 0) {
                    $cur = $el.Current
                    if ($cur.IsOffscreen) { continue }
                    $role = $cur.ControlType.ProgrammaticName -replace "^ControlType\.", ""
                    if ($allowed.ContainsKey($role)) {
                        $r = $cur.BoundingRectangle
                        if (-not $r.IsEmpty -and -not [double]::IsNaN($r.Left) -and -not [double]::IsInfinity($r.Width) -and $r.Width -ge 4 -and $r.Height -ge 4) {
                            $skip = $false
                            if ($role -eq "Text") { $texts++; if ($texts -gt 45) { $skip = $true } }
                            if (-not $skip) {
                                if ($cur.IsPassword) { $role = "Password" }
                                $name = ("" + $cur.Name).Trim()
                                if ($name -or $role -in @("Edit", "Document", "Password")) {
                                    $value = ""
                                    if ($role -in @("Edit", "Document", "ComboBox")) {
                                        try {
                                            $vp = $null
                                            if ($el.TryGetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern, [ref]$vp)) {
                                                $value = ("" + $vp.Current.Value)
                                            }
                                        } catch {}
                                    }
                                    $id = $script:nextHandle; $script:nextHandle++
                                    $script:handles[$id] = $el
                                    [void]$list.Add(@{
                                        role = $role
                                        name = $name.Substring(0, [Math]::Min(90, $name.Length))
                                        value = $value.Substring(0, [Math]::Min(90, $value.Length))
                                        focused = [bool]$cur.HasKeyboardFocus
                                        cx = [int]($r.Left + $r.Width / 2)
                                        cy = [int]($r.Top + $r.Height / 2)
                                        w = [int]$r.Width
                                        h = [int]$r.Height
                                        handle = $id
                                    })
                                }
                            }
                        }
                    }
                }
                if ($depth -lt 14) {
                    $child = $walker.GetFirstChild($el)
                    $n = 0
                    while ($null -ne $child -and $n -lt 70 -and $sw.ElapsedMilliseconds -lt 450) {
                        $queue.Enqueue(@($child, $depth + 1))
                        $child = $walker.GetNextSibling($child)
                        $n++
                    }
                }
            } catch {}
        }
    } catch {}
    return @{ ok = $true; app = $appName; title = $winTitle; window = $winRect; elements = @($list) }
}

# Presses a control without the mouse. False when it has to be a real click.
function Press-Handle($id) {
    $el = $script:handles[[int]$id]
    if ($null -eq $el) { return $false }
    try {
        $p = $null
        if ($el.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern, [ref]$p)) { $p.Invoke(); return $true }
    } catch {}
    return $false
}

$script:startApps = $null
function Find-App($name) {
    if ($null -eq $script:startApps) {
        try { $script:startApps = @(Get-StartApps) } catch { $script:startApps = @() }
    }
    $hit = $script:startApps | Where-Object { $_.Name -eq $name } | Select-Object -First 1
    if ($null -eq $hit) { $hit = $script:startApps | Where-Object { $_.Name -like ([System.Management.Automation.WildcardPattern]::Escape($name) + "*") } | Select-Object -First 1 }
    return $hit
}

function Handle-Request($req) {
    $script:doing = "" + $req.label
    $action = ("" + $req.action).ToLower().Trim()
    $b = Get-PrimaryBounds

    if ($action -eq "screen") {
        return @{ ok = $true; x = $b.Left; y = $b.Top; w = $b.Width; h = $b.Height }
    }
    if ($action -eq "release_all") {
        [VouyWin32]::ReleaseAll()
        return @{ ok = $true }
    }
    if ($action -eq "scene") { return Read-Scene }
    if ($action -eq "mouse") {
        $at = [System.Windows.Forms.Cursor]::Position
        return @{ ok = $true; x = $at.X; y = $at.Y }
    }
    if ($action -eq "has_app") {
        $name = ("" + $req.app).Trim()
        return @{ ok = [bool]($name -and ($null -ne (Find-App $name))) }
    }
    if ($action -in @("click", "double_click", "right_click", "middle_click", "drag", "type", "key", "scroll", "mouse_down", "key_down")) { [VouyWin32]::MakeReady() }
    if ($action -eq "hide_overlay") {
        Send-Overlay "hide" -1 -1 "" "" 0 0
        return @{ ok = $true }
    }
    if ($action -eq "pill") {
        Send-Overlay "pill" -1 -1 "Vouy" ("" + $req.text) 0 0
        return @{ ok = $true; shown = "pill" }
    }
    if ($action -in @("callout", "highlight", "point")) {
        $xy = Resolve-XY $req.x $req.y
        $bw = if ($null -ne $req.w) { [double]$req.w } else { 0 }
        $bh = if ($null -ne $req.h) { [double]$req.h } else { 0 }
        if ($bw -gt 0 -and $bw -le 1) { $bw *= $b.Width }
        if ($bh -gt 0 -and $bh -le 1) { $bh *= $b.Height }
        Send-Overlay $action $xy[0] $xy[1] "Look here" ("" + $req.text) $bw $bh
        return @{ ok = $true; shown = $action; x = $xy[0]; y = $xy[1] }
    }
    if ($action -in @("mouse_down", "mouse_up")) {
        if ($null -ne $req.x -and $null -ne $req.y) {
            $xy = Resolve-XY $req.x $req.y
            [VouyWin32]::SetCursorPos($xy[0], $xy[1]) | Out-Null
        }
        $btn = if ($req.button) { "" + $req.button } else { "left" }
        [VouyWin32]::MouseState($btn, ($action -eq "mouse_down"))
        return @{ ok = $true }
    }
    if ($action -in @("key_down", "key_up")) {
        $combo = "" + $(if ($req.combo) { $req.combo } else { $req.text })
        $ok = [VouyWin32]::KeyState($combo, ($action -eq "key_down"))
        return @{ ok = $ok }
    }
    if ($action -eq "nudge") {
        $dx = 0; $dy = 0
        try { if ($null -ne $req.dx) { $dx = [int][Math]::Round([double]$req.dx) } } catch {}
        try { if ($null -ne $req.dy) { $dy = [int][Math]::Round([double]$req.dy) } } catch {}
        [VouyWin32]::Nudge($dx, $dy)
        return @{ ok = $true }
    }
    if ($action -in @("inspect_state", "state", "desktop_state")) {
        Send-Overlay "read" -1 -1 "Inspecting" "" 0 0
        $wins = [VouyWin32]::ListWindows()
        $active = $wins | Where-Object { $_["active"] -eq $true } | Select-Object -First 1
        $maxUi = if ($req.max_items) { [int]$req.max_items } else { 30 }
        $ui = Read-UIElements $maxUi
        return @{ ok = $true; screen_width = $b.Width; screen_height = $b.Height; active_window = $active; windows = @($wins | Select-Object -First 18); ui_elements = $ui }
    }
    if ($action -in @("list_windows", "list_apps")) {
        Send-Overlay "read" -1 -1 "Scanning apps" "" 0 0
        $wins = [VouyWin32]::ListWindows()
        $apps = @($wins | ForEach-Object { "$($_['app']): $($_['title'])" })
        return @{ ok = $true; apps = $apps; windows = $wins; screen_width = $b.Width; screen_height = $b.Height }
    }
    if ($action -in @("focus_window", "window_action")) {
        $qApp = ("" + $req.app).Trim().ToLower()
        $qTitle = ("" + $req.title).Trim().ToLower()
        if (-not $qApp -and -not $qTitle) { return @{ ok = $false; error = "Missing app or title" } }
        $op = if ($req.window_op) { ("" + $req.window_op).ToLower() } else { "focus" }
        $label = if ($qApp) { $qApp } else { $qTitle }
        Send-Overlay "focus" -1 -1 "Focus $label" "" 0 0
        $wins = [VouyWin32]::ListWindows()
        $hit = $wins | Where-Object {
            $a = ("" + $_["app"]).ToLower()
            $t = ("" + $_["title"]).ToLower()
            $mApp = (-not $qApp) -or $a.Contains($qApp) -or $t.Contains($qApp)
            $mTitle = (-not $qTitle) -or $t.Contains($qTitle)
            $mApp -and $mTitle
        } | Select-Object -First 1
        if ($null -eq $hit) { return @{ ok = $false; error = "No window matching '$label'" } }
        $hwnd = [IntPtr]([long]$hit["hwnd"])
        switch ($op) {
            "maximize" { [VouyWin32]::ShowWindow($hwnd, 3) | Out-Null }
            "minimize" { [VouyWin32]::ShowWindow($hwnd, 6) | Out-Null }
            "close" { [VouyWin32]::PostMessage($hwnd, [VouyWin32]::WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null }
            "move_resize" {
                $bnd = $req.bounds
                if ($null -eq $bnd) { return @{ ok = $false; error = "Missing bounds for move_resize" } }
                [VouyWin32]::MoveWindow($hwnd, [int]$bnd.x, [int]$bnd.y, [Math]::Max(80, [int]$bnd.width), [Math]::Max(60, [int]$bnd.height), $true) | Out-Null
            }
            default {
                [VouyWin32]::ShowWindow($hwnd, 9) | Out-Null
                [VouyWin32]::SetForegroundWindow($hwnd) | Out-Null
            }
        }
        return @{ ok = $true; window = $hit }
    }
    if ($action -in @("read_ui", "read_screen")) {
        Send-Overlay "read" -1 -1 "Reading UI" "" 0 0
        $maxUi = if ($req.max_items) { [int]$req.max_items } else { 60 }
        $els = Read-UIElements $maxUi
        return @{ ok = $true; count = $els.Count; elements = $els }
    }
    if ($action -eq "click_text") {
        $needle = ("" + $req.text).Trim().ToLower()
        if (-not $needle) { return @{ ok = $false; error = "Missing text" } }
        $els = Read-UIElements 100
        foreach ($el in $els) {
            if (("" + $el.name).ToLower().Contains($needle)) {
                Send-Overlay "click" $el.cx $el.cy $el.name "" 0 0
                [VouyWin32]::SmoothMove($el.cx, $el.cy, 6)
                [VouyWin32]::mouse_event([VouyWin32]::MOUSEEVENTF_LEFTDOWN, 0, 0, 0, [UIntPtr]::Zero)
                [VouyWin32]::mouse_event([VouyWin32]::MOUSEEVENTF_LEFTUP, 0, 0, 0, [UIntPtr]::Zero)
                return @{ ok = $true; clicked = $el; x = $el.cx; y = $el.cy }
            }
        }
        return @{ ok = $false; error = "Could not find UI element matching '$needle'" }
    }
    if ($action -eq "screenshot") {
        Send-Overlay "screenshot" -1 -1 "Looking" "" 0 0
        $rawW = if ($req.max_width) { [int]$req.max_width } else { 1280 }
        $maxW = [Math]::Max(320, [Math]::Min(3840, $rawW))
        $dir = Join-Path $env:USERPROFILE ".vouy\cache\screen"
        New-Item -ItemType Directory -Force -Path $dir | Out-Null
        $ts = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
        $path = Join-Path $dir "screen-$ts.jpg"
        if ($b.Width -le 0 -or $b.Height -le 0) { return @{ ok = $false; error = "Invalid display bounds" } }
        $bmp = $null; $g = $null; $resized = $null; $rg = $null
        try {
            $bmp = New-Object System.Drawing.Bitmap($b.Width, $b.Height)
            $g = [System.Drawing.Graphics]::FromImage($bmp)
            if ($null -ne $script:overlay -and -not $script:overlay.IsDisposed -and $script:overlay.IsHandleCreated) { $script:overlay.SetCapturing($true); Start-Sleep -Milliseconds 40 }
            try { $g.CopyFromScreen($b.Left, $b.Top, 0, 0, $bmp.Size) }
            finally { if ($null -ne $script:overlay -and -not $script:overlay.IsDisposed -and $script:overlay.IsHandleCreated) { $script:overlay.SetCapturing($false) } }
            $g.Dispose(); $g = $null
            $outW = $b.Width; $outH = $b.Height
            if ($b.Width -gt $maxW) {
                $outW = $maxW
                $outH = [Math]::Max(1, [int]([double]$b.Height * $maxW / $b.Width))
                $resized = New-Object System.Drawing.Bitmap($outW, $outH)
                $rg = [System.Drawing.Graphics]::FromImage($resized)
                $rg.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBilinear
                $rg.DrawImage($bmp, 0, 0, $outW, $outH)
                $rg.Dispose(); $rg = $null
                $bmp.Dispose(); $bmp = $resized; $resized = $null
            }
            $bmp.Save($path, [System.Drawing.Imaging.ImageFormat]::Jpeg)
        } finally {
            if ($null -ne $rg) { $rg.Dispose() }
            if ($null -ne $resized) { $resized.Dispose() }
            if ($null -ne $g) { $g.Dispose() }
            if ($null -ne $bmp) { $bmp.Dispose() }
        }
        Get-ChildItem -Path $dir -Filter "screen-*.jpg" | Sort-Object LastWriteTime -Descending | Select-Object -Skip 10 | Remove-Item -Force -ErrorAction SilentlyContinue
        return @{ ok = $true; path = $path; image_width = $outW; image_height = $outH; screen_width = $b.Width; screen_height = $b.Height }
    }
    if ($action -eq "open_app") {
        $app = ("" + $req.app).Trim()
        if (-not $app) { return @{ ok = $false; error = "Missing app name" } }
        Send-Overlay "open_app" -1 -1 "Open $app" "" 0 0
        $hit = Find-App $app
        if ($null -ne $hit) {
            Start-Process ("shell:AppsFolder\" + $hit.AppID)
            return @{ ok = $true; opened = $hit.Name }
        }
        try { Start-Process -FilePath $app -ErrorAction Stop } catch { return @{ ok = $false; error = "There is no app called '$app'" } }
        return @{ ok = $true; opened = $app }
    }
    if ($action -eq "open_url") {
        $url = ("" + $req.url).Trim()
        if (-not (Test-SafeHttpUrl $url)) { return @{ ok = $false; error = "URL must start with http:// or https://" } }
        Send-Overlay "browser" -1 -1 "Opening URL" "" 0 0
        Start-Process $url
        return @{ ok = $true; opened = $url }
    }
    if ($action -eq "browser") {
        $bop = ("" + $req.browser_action).ToLower().Trim()
        Send-Overlay "browser" -1 -1 "Browser $bop" "" 0 0
        if ($req.browser) {
            $null = Handle-Request @{ action = "focus_window"; app = $req.browser }
            Start-Sleep -Milliseconds 70
        }
        switch ($bop) {
            "open_url" {
                $u = ("" + $req.url).Trim()
                if (-not (Test-SafeHttpUrl $u)) { return @{ ok = $false; error = "URL must start with http:// or https://" } }
                Start-Process $u; return @{ ok = $true; url = $u }
            }
            "new_tab" { Send-Combo "ctrl+t"; return @{ ok = $true } }
            "close_tab" { Send-Combo "ctrl+w"; return @{ ok = $true } }
            "next_tab" { Send-Combo "ctrl+tab"; return @{ ok = $true } }
            "prev_tab" { Send-Combo "ctrl+shift+tab"; return @{ ok = $true } }
            "back" { Send-Combo "alt+left"; return @{ ok = $true } }
            "forward" { Send-Combo "alt+right"; return @{ ok = $true } }
            "refresh" { Send-Combo "ctrl+r"; return @{ ok = $true } }
            "reload" { Send-Combo "ctrl+r"; return @{ ok = $true } }
            "address_bar" {
                Send-Combo "ctrl+l"
                if ($req.url) { Start-Sleep -Milliseconds 50; [void][VouyWin32]::TypeText("" + $req.url); Start-Sleep -Milliseconds 30; Send-Combo "return" }
                return @{ ok = $true; url = $req.url }
            }
            "navigate" {
                Send-Combo "ctrl+l"
                if ($req.url) { Start-Sleep -Milliseconds 50; [void][VouyWin32]::TypeText("" + $req.url); Start-Sleep -Milliseconds 30; Send-Combo "return" }
                return @{ ok = $true; url = $req.url }
            }
            "find" {
                Send-Combo "ctrl+f"
                if ($req.text) { Start-Sleep -Milliseconds 50; [void][VouyWin32]::TypeText("" + $req.text); Send-Combo "return" }
                return @{ ok = $true }
            }
            "scroll_down" { [VouyWin32]::mouse_event([VouyWin32]::MOUSEEVENTF_WHEEL, 0, 0, -480, [UIntPtr]::Zero); return @{ ok = $true } }
            "scroll_up" { [VouyWin32]::mouse_event([VouyWin32]::MOUSEEVENTF_WHEEL, 0, 0, 480, [UIntPtr]::Zero); return @{ ok = $true } }
            default { return @{ ok = $false; error = "Unknown browser_action: $bop" } }
        }
    }
    if ($action -in @("move", "click", "double_click", "right_click", "middle_click")) {
        $xy = Resolve-XY $req.x $req.y
        Send-Overlay $action $xy[0] $xy[1] $action "" 0 0
        if ($action -eq "click" -and $req.handle -and (Press-Handle $req.handle)) { return @{ ok = $true; x = $xy[0]; y = $xy[1] } }
        $holdMs = if ($req.ms) { [Math]::Max(0, [Math]::Min(250, [int]$req.ms)) } else { 0 }
        [VouyWin32]::SmoothMove($xy[0], $xy[1], 6)
        switch ($action) {
            "click" {
                [VouyWin32]::mouse_event([VouyWin32]::MOUSEEVENTF_LEFTDOWN, 0, 0, 0, [UIntPtr]::Zero)
                if ($holdMs -gt 0) { Start-Sleep -Milliseconds $holdMs }
                [VouyWin32]::mouse_event([VouyWin32]::MOUSEEVENTF_LEFTUP, 0, 0, 0, [UIntPtr]::Zero)
            }
            "double_click" {
                [VouyWin32]::mouse_event([VouyWin32]::MOUSEEVENTF_LEFTDOWN, 0, 0, 0, [UIntPtr]::Zero)
                [VouyWin32]::mouse_event([VouyWin32]::MOUSEEVENTF_LEFTUP, 0, 0, 0, [UIntPtr]::Zero)
                Start-Sleep -Milliseconds 45
                [VouyWin32]::mouse_event([VouyWin32]::MOUSEEVENTF_LEFTDOWN, 0, 0, 0, [UIntPtr]::Zero)
                [VouyWin32]::mouse_event([VouyWin32]::MOUSEEVENTF_LEFTUP, 0, 0, 0, [UIntPtr]::Zero)
            }
            "right_click" {
                [VouyWin32]::mouse_event([VouyWin32]::MOUSEEVENTF_RIGHTDOWN, 0, 0, 0, [UIntPtr]::Zero)
                if ($holdMs -gt 0) { Start-Sleep -Milliseconds $holdMs }
                [VouyWin32]::mouse_event([VouyWin32]::MOUSEEVENTF_RIGHTUP, 0, 0, 0, [UIntPtr]::Zero)
            }
            "middle_click" {
                [VouyWin32]::mouse_event([VouyWin32]::MOUSEEVENTF_MIDDLEDOWN, 0, 0, 0, [UIntPtr]::Zero)
                if ($holdMs -gt 0) { Start-Sleep -Milliseconds $holdMs }
                [VouyWin32]::mouse_event([VouyWin32]::MOUSEEVENTF_MIDDLEUP, 0, 0, 0, [UIntPtr]::Zero)
            }
        }
        return @{ ok = $true; x = $xy[0]; y = $xy[1] }
    }
    if ($action -eq "drag") {
        $p1 = Resolve-XY $req.x $req.y
        $p2 = Resolve-XY $req.to_x $req.to_y
        Send-Overlay "drag" $p1[0] $p1[1] "Dragging" "" 0 0
        [VouyWin32]::SmoothMove($p1[0], $p1[1], 6)
        [VouyWin32]::MouseState("left", $true)
        try {
            [VouyWin32]::SmoothMove($p2[0], $p2[1], 14)
        } finally {
            [VouyWin32]::MouseState("left", $false)
        }
        Send-Overlay "move" $p2[0] $p2[1] "Dropped" "" 0 0
        return @{ ok = $true; from = $p1; to = $p2 }
    }
    if ($action -eq "type") {
        $txt = "" + $req.text
        Send-Overlay "type" -1 -1 "Typing" "" 0 0
        if ($txt.Length -gt 0 -and -not [VouyWin32]::TypeText($txt)) { return @{ ok = $false; error = "Windows did not let Vouy type here" } }
        return @{ ok = $true }
    }
    if ($action -eq "key") {
        $combo = "" + $(if ($req.combo) { $req.combo } else { $req.text })
        $holdMs = if ($req.ms) { [Math]::Max(8, [Math]::Min(250, [int]$req.ms)) } else { 12 }
        Send-Overlay "key" -1 -1 "Key $combo" "" 0 0
        Send-Combo $combo $holdMs
        return @{ ok = $true }
    }
    if ($action -eq "scroll") {
        $dy = if ($null -ne $req.dy) { [int]$req.dy } else { -360 }
        $dx = if ($null -ne $req.dx) { [int]$req.dx } else { 0 }
        Send-Overlay "scroll" -1 -1 "Scrolling" "" 0 0
        if ($null -ne $req.x -and $null -ne $req.y) {
            $xy = Resolve-XY $req.x $req.y
            [VouyWin32]::SmoothMove($xy[0], $xy[1], 4)
        }
        if ($dy -ne 0) { [VouyWin32]::mouse_event([VouyWin32]::MOUSEEVENTF_WHEEL, 0, 0, $dy, [UIntPtr]::Zero) }
        if ($dx -ne 0) { [VouyWin32]::mouse_event([VouyWin32]::MOUSEEVENTF_HWHEEL, 0, 0, $dx, [UIntPtr]::Zero) }
        return @{ ok = $true }
    }
    if ($action -eq "clipboard_get") {
        $txt = if ($null -ne $script:overlay -and -not $script:overlay.IsDisposed) { $script:overlay.RunStaClipboard($false, "") } else { "" }
        return @{ ok = $true; text = $txt }
    }
    if ($action -eq "clipboard_set") {
        $txt = "" + $req.text
        if ($null -ne $script:overlay -and -not $script:overlay.IsDisposed) { [void]$script:overlay.RunStaClipboard($true, $txt) }
        return @{ ok = $true }
    }
    if ($action -eq "wait") {
        $ms = [Math]::Max(10, [Math]::Min(10000, [int]$(if ($req.ms) { $req.ms } else { 300 })))
        Start-Sleep -Milliseconds $ms
        return @{ ok = $true; waited_ms = $ms }
    }
    return @{ ok = $false; error = "Unknown Windows computer_use action: $action" }
}

try {
    while ($null -ne ($line = [Console]::In.ReadLine())) {
        if ([string]::IsNullOrWhiteSpace($line)) { continue }
        try {
            $req = $line | ConvertFrom-Json
            if ($null -eq $req) {
                $res = @{ ok = $false; error = "Empty JSON request" }
            } else {
                $res = Handle-Request $req
            }
        } catch {
            $res = @{ ok = $false; error = $_.Exception.Message }
        }
        [Console]::Out.WriteLine(($res | ConvertTo-Json -Compress -Depth 6))
        [Console]::Out.Flush()
    }
} finally {
    [VouyWin32]::ReleaseAll()
    try {
        if ($null -ne $script:overlay -and -not $script:overlay.IsDisposed) {
            $script:overlay.BeginInvoke([Action]{ [System.Windows.Forms.Application]::ExitThread() }) | Out-Null
        }
    } catch {}
}
