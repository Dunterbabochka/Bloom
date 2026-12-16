using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using PixelPoint = System.Drawing.Point;

namespace Bloom;

internal partial class SettingsWindow
{
    [DllImport("user32.dll")]
    private static extern bool SetWindowPos(nint hwnd, nint after, int x, int y, int width, int height, uint flags);

    [DllImport("user32.dll")]
    private static extern bool GetCursorPos(out PixelPoint point);

    private nint dragHandle;
    private Point grabOffset, filtered;
    private PixelPoint dragStart, lastPosition, target;
    private bool awaitingFrame, smooth;
    private long lastFrame, released;
    private TimeSpan lastRender;

    private void DragHeader(object sender, MouseButtonEventArgs e)
    {
        if (leaving || e.LeftButton != MouseButtonState.Pressed) return;
        EndDrag();
        if (e.ClickCount == 2)
        {
            WindowState = WindowState == WindowState.Maximized ? WindowState.Normal : WindowState.Maximized;
            return;
        }
        if (WindowState != WindowState.Normal || !SystemParameters.DragFullWindows)
        {
            DragMove();
            return;
        }

        // Keep the grab point in logical units across monitor DPI changes.
        // The native window itself always moves in physical screen pixels.
        grabOffset = e.GetPosition(this);
        var origin = PointToScreen(default);
        if (!Header.CaptureMouse()) return;
        dragStart = lastPosition = target = new((int)Math.Round(origin.X), (int)Math.Round(origin.Y));
        filtered = origin;
        released = 0;
        smooth = SystemParameters.ClientAreaAnimation;
        dragHandle = new WindowInteropHelper(this).Handle;
        PreviewKeyDown += CancelDrag;
        RequestFrame();
        e.Handled = true;
    }

    private void HeaderMove(object sender, MouseEventArgs e) => RequestFrame();

    private void RequestFrame()
    {
        if (dragHandle == 0 || awaitingFrame) return;
        // Coalesce mouse reports. A stationary mouse, even while held down,
        // needs no frame subscription or recurring timer.
        awaitingFrame = true;
        lastFrame = Stopwatch.GetTimestamp();
        lastRender = TimeSpan.MinValue;
        CompositionTarget.Rendering += DragFrame;
    }

    private void DragFrame(object? sender, EventArgs e)
    {
        long now = Stopwatch.GetTimestamp();
        double elapsed = Stopwatch.GetElapsedTime(lastFrame, now).TotalMilliseconds;
        // Moving a layered HWND can trigger another render notification in the
        // very same frame. Avoid feeding that notification back into SetWindowPos.
        var renderTime = ((RenderingEventArgs)e).RenderingTime;
        if (renderTime == lastRender || elapsed < 4) return;
        lastRender = renderTime;
        lastFrame = now;
        if (released == 0) ReadPointer();
        // A short time-based filter suppresses uneven input without queuing
        // positions. Snap exactly to the release point within a few frames.
        bool finish = released != 0 && Stopwatch.GetElapsedTime(released, now).TotalMilliseconds >= 35;
        double amount = smooth && !finish ? 1 - Math.Exp(-Math.Min(elapsed, 17) / 7) : 1;
        filtered.X += (target.X - filtered.X) * amount;
        filtered.Y += (target.Y - filtered.Y) * amount;
        MoveTo(new((int)Math.Round(filtered.X), (int)Math.Round(filtered.Y)));
        if (lastPosition != target) return;
        filtered = new Point(target.X, target.Y);
        if (released != 0) EndDrag();
        else StopFrame();
    }

    private void ReadPointer()
    {
        if (!GetCursorPos(out var cursor)) return;
        var dpi = VisualTreeHelper.GetDpi(this);
        target = new(cursor.X - (int)Math.Round(grabOffset.X * dpi.DpiScaleX),
                     cursor.Y - (int)Math.Round(grabOffset.Y * dpi.DpiScaleY));
    }

    private void MoveTo(PixelPoint position)
    {
        if (position == lastPosition) return;
        // Move the existing layered surface in one operation. No layout or
        // independent movement of the cards, even for diagonal drags.
        const uint noSize = 1, noZOrder = 4, noActivate = 0x10;
        if (SetWindowPos(dragHandle, 0, position.X, position.Y, 0, 0, noSize | noZOrder | noActivate))
            lastPosition = position;
        else EndDrag();
    }

    private void HeaderUp(object sender, MouseButtonEventArgs e)
    {
        if (dragHandle == 0 || released != 0) return;
        ReadPointer();
        if (!smooth || (Math.Abs(target.X-lastPosition.X) <= 2 && Math.Abs(target.Y-lastPosition.Y) <= 2))
        {
            MoveTo(target);
            EndDrag();
            return;
        }
        released = Stopwatch.GetTimestamp();
        RequestFrame();
        Header.ReleaseMouseCapture();
    }

    private void CancelDrag(object sender, KeyEventArgs e)
    {
        if (e.Key != Key.Escape) return;
        MoveTo(dragStart);
        EndDrag();
        e.Handled = true;
    }

    private void HeaderCaptureLost(object sender, MouseEventArgs e)
    {
        if (released == 0) EndDrag();
    }

    private void StopFrame()
    {
        if (!awaitingFrame) return;
        CompositionTarget.Rendering -= DragFrame;
        awaitingFrame = false;
    }

    private void EndDrag()
    {
        if (dragHandle == 0) return;
        dragHandle = 0;
        StopFrame();
        PreviewKeyDown -= CancelDrag;
        if (Header.IsMouseCaptured) Header.ReleaseMouseCapture();
    }
}
