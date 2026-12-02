using System.Runtime.InteropServices;
using System.Runtime.InteropServices.WindowsRuntime;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Ven4Docking.Editor.Services;
using Windows.Devices.Enumeration;
using Windows.Graphics.Imaging;
using Windows.Media.Capture;
using Windows.Media.Capture.Frames;
using Windows.Media.MediaProperties;

namespace Ven4Docking.Editor.Views;

/// <summary>
/// «Проверить» on Windows 11: a few seconds of the «Ven4Docking» virtual camera through MediaCapture, read-only and shared
/// (a meeting app may keep using the camera). Nothing is recorded or saved.
/// </summary>
public sealed class CameraPreviewWindow : Window
{
    public const string DeviceName = "Ven4Docking";

    private readonly Image _image = new() { Stretch = Stretch.Uniform };
    private readonly TextBlock _waiting = new()
    {
        HorizontalAlignment = HorizontalAlignment.Center,
        VerticalAlignment = VerticalAlignment.Center,
        FontSize = 14,
    };
    private WriteableBitmap? _bitmap;
    private int _pending;

    private CameraPreviewWindow()
    {
        Title = Loc.T("Camera_PreviewTitle");
        Width = 680;
        Height = 420;
        WindowStartupLocation = WindowStartupLocation.CenterOwner;
        ResizeMode = ResizeMode.NoResize;
        ShowInTaskbar = false;
        SetResourceReference(BackgroundProperty, "WindowBackground");
        _waiting.Text = Loc.T("Camera_PreviewWaiting");
        _waiting.SetResourceReference(TextBlock.ForegroundProperty, "TextSecondary");
        var grid = new Grid { Margin = new Thickness(8) };
        grid.Children.Add(_waiting);
        grid.Children.Add(_image);
        Content = grid;
    }

    /// <summary>False when Windows has no «Ven4Docking» camera or it cannot be opened (the caller opens the Camera app).</summary>
    public static async Task<bool> TryShowAsync(Window? owner, TimeSpan duration)
    {
        DeviceInformation? device;
        try
        {
            var all = await DeviceInformation.FindAllAsync(DeviceClass.VideoCapture);
            device = all.FirstOrDefault(d => string.Equals(d.Name, DeviceName, StringComparison.OrdinalIgnoreCase))
                ?? all.FirstOrDefault(d => d.Name.Contains(DeviceName, StringComparison.OrdinalIgnoreCase));
        }
        catch (Exception e) when (e is COMException or UnauthorizedAccessException) { return false; }
        if (device is null) return false;

        var capture = new MediaCapture();
        MediaFrameReader? reader = null;
        var window = new CameraPreviewWindow { Owner = owner };
        try
        {
            await capture.InitializeAsync(new MediaCaptureInitializationSettings
            {
                VideoDeviceId = device.Id,
                StreamingCaptureMode = StreamingCaptureMode.Video,
                MemoryPreference = MediaCaptureMemoryPreference.Cpu,
                SharingMode = MediaCaptureSharingMode.SharedReadOnly,
            });
            var source = capture.FrameSources.Values.FirstOrDefault(s => s.Info.SourceKind == MediaFrameSourceKind.Color);
            if (source is null) return false;
            reader = await capture.CreateFrameReaderAsync(source, MediaEncodingSubtypes.Bgra8);
            reader.FrameArrived += window.OnFrameArrived;
            if (await reader.StartAsync() != MediaFrameReaderStartStatus.Success) return false;

            window.Show();
            await Task.Delay(duration);
            return true;
        }
        catch (Exception e) when (e is COMException or UnauthorizedAccessException or InvalidOperationException)
        {
            return false;
        }
        finally
        {
            if (reader is not null)
            {
                reader.FrameArrived -= window.OnFrameArrived;
                try { await reader.StopAsync(); } catch (COMException) { }
                reader.Dispose();
            }
            capture.Dispose();
            window.Close();
        }
    }

    // Runs on a MediaCapture thread: convert to BGRA, copy, and draw on the UI thread (one frame in flight at most).
    private void OnFrameArrived(MediaFrameReader sender, MediaFrameArrivedEventArgs args)
    {
        if (Interlocked.CompareExchange(ref _pending, 1, 0) != 0) return;
        try
        {
            using var frame = sender.TryAcquireLatestFrame();
            var source = frame?.VideoMediaFrame?.SoftwareBitmap;
            if (source is null)
            {
                _pending = 0;
                return;
            }
            using var bgra = SoftwareBitmap.Convert(source, BitmapPixelFormat.Bgra8, BitmapAlphaMode.Premultiplied);
            int w = bgra.PixelWidth, h = bgra.PixelHeight;
            var data = new byte[w * h * 4];
            bgra.CopyToBuffer(data.AsBuffer());
            Dispatcher.BeginInvoke(() =>
            {
                try { Draw(data, w, h); }
                finally { _pending = 0; }
            });
        }
        catch (Exception e) when (e is COMException or ObjectDisposedException)
        {
            _pending = 0;
        }
    }

    private void Draw(byte[] data, int w, int h)
    {
        if (!IsVisible) return;
        if (_bitmap is null || _bitmap.PixelWidth != w || _bitmap.PixelHeight != h)
        {
            _bitmap = new WriteableBitmap(w, h, 96, 96, PixelFormats.Pbgra32, null);
            _image.Source = _bitmap;
            _waiting.Visibility = Visibility.Collapsed;
        }
        _bitmap.WritePixels(new Int32Rect(0, 0, w, h), data, w * 4, 0);
    }
}
