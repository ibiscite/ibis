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
    private readonly PickerLaunch? launch;
    private AppNotificationManager? notifications;

    internal void Notify(bool sync)
    {
        try
        {
            if (notifications is { } manager)
                SettingsUpdates.Notify(manager, sync);
        }
        catch (Exception error) when (SettingsUpdates.NotificationUnavailable(error))
        {
            // The in-app review remains available if alerts are denied.
        }
    }

    internal async Task ClearSyncAlert()
    {
        try
        {
            if (notifications is { } manager)
                await manager.RemoveByTagAsync("sync");
        }
        catch (Exception error) when (SettingsUpdates.NotificationUnavailable(error))
        {
        }
    }

    internal static Action? Destination(string argument, Action updates, Action sync) => argument switch
    {
        "action=updates" => updates,
        "action=sync" => sync,
        _ => null,
    };

    private Action? RegisterNotifications(PickerWindow window)
    {

        void Invoked(AppNotificationManager sender, AppNotificationActivatedEventArgs args)
        {
            if (Destination(args.Argument, window.ShowUpdateSettings, window.ShowSyncSettings) is { } open)
                window.DispatcherQueue.TryEnqueue(() => open());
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
            notifications = manager;
            window.Closed += (_, _) =>
            {
                notifications = null;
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
                ? Destination(args.Argument, window.ShowUpdateSettings, window.ShowSyncSettings) : null;
        }
        catch (Exception error) when (SettingsUpdates.NotificationUnavailable(error))
        {
            return null;
        }
    }

    private App(bool startup, string? activationPipe = null, PickerLaunch? launch = null)
    {
        this.startup = startup;
        this.activationPipe = activationPipe;
        this.launch = launch;
        InitializeComponent();
    }

    private static readonly (string Key, uint Scarlet)[] AccentShades =
    [
        ("SystemAccentColorDark3", 0x6E1C0C),
        ("SystemAccentColorDark2", 0x8E2612),
        ("SystemAccentColorDark1", 0xC23A1C),
        ("SystemAccentColor", 0xD9482A),
        ("SystemAccentColorLight1", 0xE84E2C),
        ("SystemAccentColorLight2", 0xF2552F),
        ("SystemAccentColorLight3", 0xF6835F),
    ];

    private bool? scarlet;

    /// <summary>
    /// Settings > Accent uses either the system accent or Ibis's scarlet.
    /// Returns whether the colours changed, so open windows can redraw their brushes.
    /// </summary>
    internal bool UseAccent(Accent choice)
    {
        bool wanted = choice == Accent.Ibis;
        if (scarlet == wanted)
            return false;
        bool first = scarlet is null;
        scarlet = wanted;
        if (first && !wanted)
            return false;
        foreach (var (key, rgb) in AccentShades)
        {
            if (wanted)
                Resources[key] = Windows.UI.Color.FromArgb(0xFF, (byte)(rgb >> 16), (byte)(rgb >> 8), (byte)rgb);
            else
                Resources.Remove(key);
        }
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
        var launch = PickerLaunch.Parse(args);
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
                    if (!PickerLaunch.Forward(activationPipe, launch))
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
                new App(startup, activationPipe, launch);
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
        void Dispatch(PickerLaunch? request)
        {
            if (request is null) window.Summon();
            else if (request.Reference) window.OpenDesktopReference(request.Target);
            else if (request.PickerLink) window.Summon(pickerLink: request.Target);
            else window.OpenPreviewArgument(request);
        }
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
            _ = PickerLaunch.Listen(activationPipe,
                request => dispatcher.TryEnqueue(() => Dispatch(request)), listening.Token);
            window.Closed += (_, _) => listening.Cancel();
        }
        if (RegisterNotifications(window) is { } open)
            open();
        else if (launch is not null || !startup)
            Dispatch(launch);
        if (Environment.GetEnvironmentVariable("IBIS_CONFIRM_START") == "1")
        {
            Environment.SetEnvironmentVariable("IBIS_CONFIRM_START", null);
            dispatcher.TryEnqueue(() => File.WriteAllText(Path.Combine(AppContext.BaseDirectory, ".ibis-started"), ""));
        }
    }
}
