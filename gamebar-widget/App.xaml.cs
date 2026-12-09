// Activation follows microsoft/XboxGameBarSamples (WidgetSampleCS, MIT licence).
using System;
using Microsoft.Gaming.XboxGameBar;
using Windows.ApplicationModel;
using Windows.ApplicationModel.Activation;
using Windows.UI.Xaml;
using Windows.UI.Xaml.Controls;
using Windows.UI.Xaml.Navigation;

namespace FrameCulpritWidget
{
    sealed partial class App : Application
    {
        // Must be held for as long as the widget's window is open.
        private XboxGameBarWidget widget = null;

        public App()
        {
            InitializeComponent();
            Suspending += (s, e) => e.SuspendingOperation.GetDeferral().Complete();
        }

        /// <summary>Game Bar starts the widget through the ms-gamebarwidget protocol.</summary>
        protected override void OnActivated(IActivatedEventArgs args)
        {
            if (args.Kind != ActivationKind.Protocol) return;
            var protocolArgs = (IProtocolActivatedEventArgs)args;
            if (!protocolArgs.Uri.Scheme.Equals("ms-gamebarwidget")) return;
            var widgetArgs = args as XboxGameBarWidgetActivatedEventArgs;
            // Later activations reuse the widget created on the first one.
            if (widgetArgs == null || !widgetArgs.IsLaunchActivation) return;

            var rootFrame = new Frame();
            rootFrame.NavigationFailed += OnNavigationFailed;
            Window.Current.Content = rootFrame;
            widget = new XboxGameBarWidget(widgetArgs, Window.Current.CoreWindow, rootFrame);
            rootFrame.Navigate(typeof(WidgetPage), widget);
            Window.Current.Closed += (s, e) => widget = null;
            Window.Current.Activate();
        }

        /// <summary>Started from the Start menu instead of Game Bar: explain where the widget is.</summary>
        protected override void OnLaunched(LaunchActivatedEventArgs e)
        {
            if (!(Window.Current.Content is Frame rootFrame))
            {
                rootFrame = new Frame();
                rootFrame.NavigationFailed += OnNavigationFailed;
                Window.Current.Content = rootFrame;
            }
            if (!e.PrelaunchActivated)
            {
                if (rootFrame.Content == null) rootFrame.Navigate(typeof(MainPage), e.Arguments);
                Window.Current.Activate();
            }
        }

        private void OnNavigationFailed(object sender, NavigationFailedEventArgs e)
        {
            throw new Exception("Failed to load page " + e.SourcePageType.FullName);
        }
    }
}
