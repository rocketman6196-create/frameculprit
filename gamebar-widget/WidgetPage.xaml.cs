using System;
using System.IO;
using Microsoft.Gaming.XboxGameBar;
using Windows.Data.Json;
using Windows.Storage;
using Windows.UI.Xaml;
using Windows.UI.Xaml.Controls;
using Windows.UI.Xaml.Navigation;

namespace FrameCulpritWidget
{
    /// <summary>
    /// Shows what FrameCulprit writes to this package's LocalState\frameculprit.json (once a second while a game runs).
    /// The widget does no measuring of its own and has no capabilities: it only reads that file.
    /// </summary>
    public sealed partial class WidgetPage : Page
    {
        private const string FeedFile = "frameculprit.json";
        private const int FeedVersion = 1;
        /// <summary>Older than this, FrameCulprit isn't running (or its game ended long ago).</summary>
        private const double StaleMs = 6000;

        private readonly DispatcherTimer timer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(500) };
        private readonly string path = Path.Combine(ApplicationData.Current.LocalFolder.Path, FeedFile);
        private XboxGameBarWidget widget;

        public WidgetPage()
        {
            InitializeComponent();
            timer.Tick += (s, e) => Refresh();
        }

        protected override void OnNavigatedTo(NavigationEventArgs e)
        {
            widget = e.Parameter as XboxGameBarWidget;
            Refresh();
            timer.Start();
        }

        protected override void OnNavigatedFrom(NavigationEventArgs e) => timer.Stop();

        private void Refresh()
        {
            JsonObject feed = null;
            try
            {
                if (File.Exists(path)) JsonObject.TryParse(File.ReadAllText(path), out feed);
            }
            catch (IOException)
            {
                // FrameCulprit is replacing the file right now; the next tick reads the new one.
                return;
            }

            if (feed == null || (int)feed.GetNamedNumber("v", 0) != FeedVersion)
            {
                Show(null, "Install FrameCulprit on this PC and start it to see live numbers here.");
                return;
            }
            var ageMs = DateTimeOffset.UtcNow.ToUnixTimeMilliseconds() - feed.GetNamedNumber("tMs", 0);
            if (ageMs > StaleMs)
            {
                Show(null, "FrameCulprit isn't running. Start it to see live numbers here.");
                return;
            }
            Show(feed, Str(feed, "note"));
        }

        private void Show(JsonObject f, string note)
        {
            Fps.Text = Str(f, "fps") ?? "—";
            Low1.Text = Str(f, "low1") ?? "—";
            Low01.Text = Str(f, "low01") ?? "—";
            Cpu.Text = Str(f, "cpu") ?? "—";
            Gpu.Text = Str(f, "gpu") ?? "—";
            Ram.Text = Str(f, "ram") ?? "—";
            Ping.Text = Str(f, "ping") ?? "—";
            SetLine(Note, note);
            var alert = Str(f, "alert");
            Alert.Text = alert ?? "";
            AlertBox.Visibility = alert == null ? Visibility.Collapsed : Visibility.Visible;
        }

        private static void SetLine(TextBlock t, string text)
        {
            t.Text = text ?? "";
            t.Visibility = text == null ? Visibility.Collapsed : Visibility.Visible;
        }

        /// <summary>A string field, or null when it's missing or JSON null.</summary>
        private static string Str(JsonObject f, string key)
        {
            if (f == null || !f.TryGetValue(key, out var v) || v.ValueType != JsonValueType.String) return null;
            return v.GetString();
        }
    }
}
