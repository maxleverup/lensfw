// D:\Codex Project\QuickLensTranslate\Core\ScreenCapture.cs
// C# / .NET 8 WPF / PerMonitorV2 physical multi-monitor capture & exact pixel PNG cropping

using System;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Interop;
using System.Windows.Media.Imaging;

namespace QuickLensTranslate;

public sealed class CapturedScreen : IDisposable
{
    public Rectangle PhysicalVirtualBounds { get; }
    public Bitmap Bitmap { get; }
    public BitmapSource FrozenImage { get; }

    private bool _disposed;

    internal CapturedScreen(Rectangle physicalVirtualBounds, Bitmap bitmap, BitmapSource frozenImage)
    {
        PhysicalVirtualBounds = physicalVirtualBounds;
        Bitmap = bitmap;
        FrozenImage = frozenImage;
    }

    public byte[] CropPhysicalToPng(Rectangle localPhysicalRect)
    {
        return CropPhysicalToPngWithBounds(localPhysicalRect, out _);
    }

    public byte[] CropPhysicalToPngWithBounds(Rectangle localPhysicalRect, out PhysicalRect screenPhysicalBounds)
    {
        ObjectDisposedException.ThrowIf(_disposed, this);

        int x = Math.Clamp(localPhysicalRect.X, 0, Math.Max(0, Bitmap.Width - 1));
        int y = Math.Clamp(localPhysicalRect.Y, 0, Math.Max(0, Bitmap.Height - 1));
        int w = Math.Clamp(localPhysicalRect.Width, 1, Bitmap.Width - x);
        int h = Math.Clamp(localPhysicalRect.Height, 1, Bitmap.Height - y);

        screenPhysicalBounds = new PhysicalRect(
            PhysicalVirtualBounds.X + x,
            PhysicalVirtualBounds.Y + y,
            w,
            h);

        var clamped = new Rectangle(x, y, w, h);
        using Bitmap cropped = Bitmap.Clone(clamped, PixelFormat.Format32bppArgb);
        using var ms = new MemoryStream();
        cropped.Save(ms, ImageFormat.Png);
        return ms.ToArray();
    }

    public Bitmap CloneCroppedBitmap(Rectangle localPhysicalRect, out PhysicalRect screenPhysicalBounds, out BitmapSource previewBitmap)
    {
        ObjectDisposedException.ThrowIf(_disposed, this);

        int x = Math.Clamp(localPhysicalRect.X, 0, Math.Max(0, Bitmap.Width - 1));
        int y = Math.Clamp(localPhysicalRect.Y, 0, Math.Max(0, Bitmap.Height - 1));
        int w = Math.Clamp(localPhysicalRect.Width, 1, Bitmap.Width - x);
        int h = Math.Clamp(localPhysicalRect.Height, 1, Bitmap.Height - y);

        screenPhysicalBounds = new PhysicalRect(
            PhysicalVirtualBounds.X + x,
            PhysicalVirtualBounds.Y + y,
            w,
            h);

        var clamped = new Rectangle(x, y, w, h);
        Bitmap cropped = Bitmap.Clone(clamped, PixelFormat.Format32bppArgb);
        try
        {
            try
            {
                var slice = new CroppedBitmap(FrozenImage, new Int32Rect(x, y, w, h));
                slice.Freeze();
                previewBitmap = slice;
            }
            catch
            {
                previewBitmap = ScreenCapture.CreateFrozenBitmapSource(cropped);
            }
            return cropped;
        }
        catch
        {
            cropped.Dispose();
            throw;
        }
    }

    public void Dispose()
    {
        if (_disposed) return;
        _disposed = true;
        Bitmap.Dispose();
    }
}

public static class ScreenCapture
{
    private const int SmXVirtualScreen = 76;
    private const int SmYVirtualScreen = 77;
    private const int SmCxVirtualScreen = 78;
    private const int SmCyVirtualScreen = 79;
    private const uint SrcCopy = 0x00CC0020;
    private const uint CaptureBlt = 0x40000000;

    public static Rectangle GetVirtualScreenPhysicalBounds()
    {
        int x = GetSystemMetrics(SmXVirtualScreen);
        int y = GetSystemMetrics(SmYVirtualScreen);
        int w = GetSystemMetrics(SmCxVirtualScreen);
        int h = GetSystemMetrics(SmCyVirtualScreen);
        return new Rectangle(x, y, Math.Max(1, w), Math.Max(1, h));
    }

    public static CapturedScreen CaptureVirtualScreen()
    {
        Rectangle bounds = GetVirtualScreenPhysicalBounds();
        var bmp = new Bitmap(bounds.Width, bounds.Height, PixelFormat.Format32bppArgb);
        try
        {
            using (Graphics g = Graphics.FromImage(bmp))
            {
                IntPtr hdcDest = g.GetHdc();
                IntPtr hdcSrc = GetDC(IntPtr.Zero);
                try
                {
                    if (hdcSrc == IntPtr.Zero)
                    {
                        throw new InvalidOperationException("GetDC(NULL) failed while capturing screen.");
                    }

                    bool ok = BitBlt(
                        hdcDest,
                        0,
                        0,
                        bounds.Width,
                        bounds.Height,
                        hdcSrc,
                        bounds.X,
                        bounds.Y,
                        SrcCopy | CaptureBlt);

                    if (!ok)
                    {
                        int err = Marshal.GetLastWin32Error();
                        throw new InvalidOperationException($"BitBlt screen capture failed with Win32 error {err}.");
                    }
                }
                finally
                {
                    if (hdcSrc != IntPtr.Zero)
                    {
                        ReleaseDC(IntPtr.Zero, hdcSrc);
                    }
                    g.ReleaseHdc(hdcDest);
                }
            }

            BitmapSource frozen = CreateFrozenBitmapSource(bmp);
            return new CapturedScreen(bounds, bmp, frozen);
        }
        catch
        {
            bmp.Dispose();
            throw;
        }
    }

    public static bool TryGetPngDimensions(byte[]? pngBytes, out int width, out int height)
    {
        width = 0;
        height = 0;
        if (pngBytes == null || pngBytes.Length < 24)
        {
            return false;
        }

        // Standard PNG signature (8 bytes) + IHDR length/type (8 bytes) + big-endian width (4) + height (4)
        if (pngBytes[0] == 0x89 && pngBytes[1] == 0x50 && pngBytes[2] == 0x4E && pngBytes[3] == 0x47 &&
            pngBytes[4] == 0x0D && pngBytes[5] == 0x0A && pngBytes[6] == 0x1A && pngBytes[7] == 0x0A &&
            pngBytes[12] == (byte)'I' && pngBytes[13] == (byte)'H' && pngBytes[14] == (byte)'D' && pngBytes[15] == (byte)'R')
        {
            width = (pngBytes[16] << 24) | (pngBytes[17] << 16) | (pngBytes[18] << 8) | pngBytes[19];
            height = (pngBytes[20] << 24) | (pngBytes[21] << 16) | (pngBytes[22] << 8) | pngBytes[23];
            return width > 0 && height > 0;
        }

        try
        {
            using var ms = new MemoryStream(pngBytes, writable: false);
            using var img = Image.FromStream(ms, useEmbeddedColorManagement: false, validateImageData: false);
            width = img.Width;
            height = img.Height;
            return width > 0 && height > 0;
        }
        catch
        {
            return false;
        }
    }

    internal static BitmapSource CreateFrozenBitmapSource(Bitmap bmp)
    {
        IntPtr hBitmap = bmp.GetHbitmap();
        try
        {
            BitmapSource src = Imaging.CreateBitmapSourceFromHBitmap(
                hBitmap,
                IntPtr.Zero,
                Int32Rect.Empty,
                BitmapSizeOptions.FromEmptyOptions());
            src.Freeze();
            return src;
        }
        finally
        {
            DeleteObject(hBitmap);
        }
    }

    public static byte[] EncodeBitmapToPngAndDispose(Bitmap bmp)
    {
        using (bmp)
        {
            using var ms = new MemoryStream();
            bmp.Save(ms, ImageFormat.Png);
            return ms.ToArray();
        }
    }

    [DllImport("user32.dll")]
    private static extern int GetSystemMetrics(int nIndex);

    [DllImport("user32.dll")]
    private static extern IntPtr GetDC(IntPtr hWnd);

    [DllImport("user32.dll")]
    private static extern int ReleaseDC(IntPtr hWnd, IntPtr hDC);

    [DllImport("gdi32.dll", SetLastError = true)]
    private static extern bool BitBlt(
        IntPtr hdcDest,
        int nXDest,
        int nYDest,
        int nWidth,
        int nHeight,
        IntPtr hdcSrc,
        int nXSrc,
        int nYSrc,
        uint dwRop);

    [DllImport("gdi32.dll")]
    private static extern bool DeleteObject(IntPtr hObject);
}
