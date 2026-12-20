using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.Windows.AppLifecycle;
using Microsoft.Windows.AppNotifications;
using System.Security.Principal;

namespace IbisPicker;

public partial class App : Application
{
    private readonly bool startup;
    private readonly string? activationPipe;
    private readonly PreviewLaunch? preview;
    private AppNotificationManager? updateNotifications;

    internal void NotifyUpdate()
    {
        try
        {
            if (updateNotifications is { } manager)
                SettingsUpdates.Notify(manager);
        }
        catch (Exception error) when (SettingsUpdates.NotificationUnavailable(error))
        {
            // Settings and the tray retain the update offer.
        }
    }

    private bool RegisterUpdateNotifications(PickerWindow window)
    {
        void Invoked(AppNotificationManager sender, AppNotificationActivatedEventArgs args)
        {
            if (SettingsUpdates.OpensSettings(args.Argument))
                window.DispatcherQueue.TryEnqueue(window.ShowUpdateSettings);
        }

        try
        {
            var manager = AppNotificationManager.Default;
            manager.NotificationInvoked += Invoked;
            try
            {
                manager.Register();
            }
            catch
            {
                manager.NotificationInvoked -= Invoked;
                throw;
            }
            updateNotifications = manager;
            window.Closed += (_, _) =>
            {
                updateNotifications = null;
                manager.NotificationInvoked -= Invoked;
                try
                {
                    manager.Unregister();
                }
                catch (Exception error) when (SettingsUpdates.NotificationUnavailable(error))
                {
                }
            };
            var activation = AppInstance.GetCurrent().GetActivatedEventArgs();
            return activation.Kind == ExtendedActivationKind.AppNotification
                && activation.Data is AppNotificationActivatedEventArgs args
                && SettingsUpdates.OpensSettings(args.Argument);
        }
        catch (Exception error) when (SettingsUpdates.NotificationUnavailable(error))
        {
            return false;
        }
    }

    private App(bool startup, string? activationPipe = null, PreviewLaunch? preview = null)
    {
        this.startup = startup;
        this.activationPipe = activationPipe;
        this.preview = preview;
        InitializeComponent();
    }

    private static readonly (string Key, Windows.UI.ViewManagement.UIColorType System, uint Scarlet)[] AccentShades =
    [
        ("SystemAccentColorDark3", Windows.UI.ViewManagement.UIColorType.AccentDark3, 0x6E1C0C),
        ("SystemAccentColorDark2", Windows.UI.ViewManagement.UIColorType.AccentDark2, 0x8E2612),
        ("SystemAccentColorDark1", Windows.UI.ViewManagement.UIColorType.AccentDark1, 0xC23A1C),
        ("SystemAccentColor", Windows.UI.ViewManagement.UIColorType.Accent, 0xD9482A),
        ("SystemAccentColorLight1", Windows.UI.ViewManagement.UIColorType.AccentLight1, 0xE84E2C),
        ("SystemAccentColorLight2", Windows.UI.ViewManagement.UIColorType.AccentLight2, 0xF2552F),
        ("SystemAccentColorLight3", Windows.UI.ViewManagement.UIColorType.AccentLight3, 0xF6835F),
    ];

    private bool? scarlet;

    /// <summary>
    /// Settings > Accent: the system's accent, or Ibis's scarlet, the bird's colour. A grey system accent makes
    /// Paste, the selection and the switches look turned off, worst in dark mode, so it takes the scarlet too.
    /// Returns whether the colours changed, so open windows can redraw their brushes.
    /// </summary>
    internal bool UseAccent(Accent choice)
    {
        var colours = new Windows.UI.ViewManagement.UISettings();
        var accent = colours.GetColorValue(Windows.UI.ViewManagement.UIColorType.Accent);
        int chroma = Math.Max(accent.R, Math.Max(accent.G, accent.B)) - Math.Min(accent.R, Math.Min(accent.G, accent.B));
        bool wanted = choice == Accent.Ibis || chroma <= 40;
        if (scarlet == wanted)
            return false;
        bool first = scarlet is null;
        scarlet = wanted;
        if (first && !wanted)
            return false;
        foreach (var (key, system, rgb) in AccentShades)
            Resources[key] = wanted
                ? Windows.UI.Color.FromArgb(0xFF, (byte)(rgb >> 16), (byte)(rgb >> 8), (byte)rgb)
                : colours.GetColorValue(system);
        return !first;
    }

    /// <summary>Names the process a relaunch after an update waits for, so the new version takes over
    /// once the old one has quit.</summary>
    internal const string AfterArgument = "--after";

    [STAThread]
    private static void Main(string[] args)
    {
#if DEBUG
        if (args is ["--check-picker-commands"])
        {
            WinRT.ComWrappersSupport.InitializeComWrappers();
            Start(_ => new App(false) { checkPickerCommands = true });
            return;
        }
        if (args is ["--check-tray-menu"] or ["--check-updates"])
        {
            try
            {
                WinRT.ComWrappersSupport.InitializeComWrappers();
                if (args[0] == "--check-updates")
                    SettingsUpdatesTests.Check();
                else
                    NotificationArea.CheckMenu();
            }
            catch (Exception error)
            {
                Console.Error.WriteLine(error);
                Environment.ExitCode = 1;
            }
            return;
        }
#endif
        bool startup = args.Contains(WindowsLoginItem.StartupArgument, StringComparer.OrdinalIgnoreCase);
        int after = Array.FindIndex(args, argument => argument == AfterArgument);
        if (after >= 0 && after + 1 < args.Length && int.TryParse(args[after + 1], out int previous))
        {
            try
            {
                using var old = System.Diagnostics.Process.GetProcessById(previous);
                old.WaitForExit(TimeSpan.FromSeconds(15));
            }
            catch (ArgumentException)
            {
                // It has already quit.
            }
        }
        var preview = PreviewLaunch.Parse(args);
        using var identity = WindowsIdentity.GetCurrent();
        string name = $@"Local\org.ibiscite.IbisPicker.{identity.User!.Value}";
        string activationPipe = $"org.ibiscite.IbisPicker.{identity.User!.Value}.Activation";
        if (Environment.GetEnvironmentVariable("IBIS_TEST_PROFILE") == "1")
        {
            var profile = Environment.GetEnvironmentVariable("IBIS_CONFIG_DIR") ?? "";
            var suffix = Convert.ToHexString(System.Security.Cryptography.SHA256.HashData(System.Text.Encoding.UTF8.GetBytes(profile)));
            name += "." + suffix;
            activationPipe += "." + suffix;
        }
        using var instance = new Mutex(false, name);
        try
        {
            if (!instance.WaitOne(0))
            {
                if (!startup)
                {
                    // This launch came from the person, so it may hand the foreground on.
                    AllowSetForegroundWindow(AnyProcess);
                    if (!PreviewLaunch.Forward(activationPipe, preview))
                        Environment.ExitCode = 1;
                }
                return;
            }
        }
        catch (AbandonedMutexException)
        {
            // Windows transferred ownership from the previous instance.
        }

        try
        {
            WinRT.ComWrappersSupport.InitializeComWrappers();
            Start(_ =>
            {
                var dispatcher = DispatcherQueue.GetForCurrentThread();
                SynchronizationContext.SetSynchronizationContext(new DispatcherQueueSynchronizationContext(dispatcher));
                new App(startup, activationPipe, preview);
            });
        }
        finally
        {
            instance.ReleaseMutex();
        }
    }

    private const uint AnyProcess = uint.MaxValue; // ASFW_ANY

    [System.Runtime.InteropServices.DllImport("user32.dll", ExactSpelling = true)]
    [return: System.Runtime.InteropServices.MarshalAs(System.Runtime.InteropServices.UnmanagedType.Bool)]
    private static extern bool AllowSetForegroundWindow(uint process);

#if DEBUG
    private bool checkPickerCommands;
#endif

    protected override void OnLaunched(LaunchActivatedEventArgs args)
    {
#if DEBUG
        if (checkPickerCommands)
        {
            try
            {
                PickerWindow.CheckCommandHandlers();
            }
            catch (Exception error)
            {
                Console.Error.WriteLine(error);
                Environment.ExitCode = 1;
            }
            finally
            {
                Exit();
            }
            return;
        }
#endif
        UseAccent(Accent.System);
        WordPane.StartServer();
        var window = new PickerWindow();
        _ = GoogleDocs.ServeAsync();
        var dispatcher = window.DispatcherQueue;
        // Installed apps runs the CLI outside this process. Only the copy
        // being removed is asked to quit, including a hidden tray instance.
        using var identity = WindowsIdentity.GetCurrent();
        var remove = new EventWaitHandle(false, EventResetMode.AutoReset,
            $@"Local\org.ibiscite.Ibis.Remove.{identity.User!.Value}.{Environment.ProcessId}");
        var removal = ThreadPool.RegisterWaitForSingleObject(remove,
            (_, _) => dispatcher.TryEnqueue(() => Exit()), null, Timeout.Infinite, executeOnlyOnce: true);
        window.Closed += (_, _) => { removal.Unregister(null); remove.Dispose(); };
        if (activationPipe is not null)
        {
            var listening = new CancellationTokenSource();
            _ = PreviewLaunch.Listen(activationPipe,
                request => dispatcher.TryEnqueue(() =>
                {
                    if (request is null) window.Summon();
                    else window.OpenPreviewArgument(request);
                }), listening.Token);
            window.Closed += (_, _) => listening.Cancel();
        }
        bool openedFromUpdate = RegisterUpdateNotifications(window);
        if (openedFromUpdate)
            window.ShowUpdateSettings();
        else if (preview is not null)
            window.OpenPreviewArgument(preview);
        else if (!startup)
            window.Summon();
        if (Environment.GetEnvironmentVariable("IBIS_CONFIRM_START") == "1")
        {
            Environment.SetEnvironmentVariable("IBIS_CONFIRM_START", null);
            dispatcher.TryEnqueue(() => File.WriteAllText(Path.Combine(AppContext.BaseDirectory, ".ibis-started"), ""));
        }
    }
}
