using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Media;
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
    private PickerWindow? picker;

    internal void Quit() => Quit(null);

    internal void Quit(Func<bool>? last, bool replaced = false) => picker?.Quit(last, replaced);

    internal void Notify()
    {
        try
        {
            if (notifications is { } manager)
                SettingsUpdates.Notify(manager);
        }
        catch (Exception error) when (SettingsUpdates.NotificationUnavailable(error))
        {
            // Settings still shows the update if alerts are denied.
        }
    }

    internal static Action? Destination(string argument, Action updates) => argument switch
    {
        "action=updates" => updates,
        _ => null,
    };

    private Action? RegisterNotifications(PickerWindow window, DispatcherQueue dispatcher)
    {
        void Invoked(AppNotificationManager sender, AppNotificationActivatedEventArgs args)
        {
            if (Destination(args.Argument, window.ShowUpdateSettings) is { } open)
                dispatcher.TryEnqueue(() => { if (picker is not null) open(); });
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
            window.Lifetime.Register(() =>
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
            });
            var activation = AppInstance.GetCurrent().GetActivatedEventArgs();
            return activation.Kind == ExtendedActivationKind.AppNotification
                && activation.Data is AppNotificationActivatedEventArgs args
                ? Destination(args.Argument, window.ShowUpdateSettings) : null;
        }
        catch (Exception error) when (SettingsUpdates.NotificationUnavailable(error))
        {
            return null;
        }
    }

    private App(bool startup, string? activationPipe = null, PickerLaunch? launch = null, Appearance appearance = Appearance.System)
    {
        this.startup = startup;
        this.activationPipe = activationPipe;
        this.launch = launch;
        // Demo runs in its own process and reads theme brushes when it builds the tour.
        if (appearance == Appearance.Light) RequestedTheme = ApplicationTheme.Light;
        if (appearance == Appearance.Dark) RequestedTheme = ApplicationTheme.Dark;
        if (WindowsLoginItem.TestProfile)
            UnhandledException += (_, args) => File.AppendAllText(
                Path.Combine(Path.GetTempPath(), $"ibis-crash-{Environment.ProcessId}.txt"), $"{args.Message}\n{args.Exception}\n");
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
        ShadeBrushes(Resources);
        return !first;
    }

    // The accent brush, and the shade it has on light and on dark. A brush already drawn with keeps the
    // shade it was made with, so the main button would stay in the old colour.
    private static readonly (string Brush, string Light, string Dark)[] AccentBrushes =
    [
        ("AccentFillColorDefaultBrush", "SystemAccentColorDark1", "SystemAccentColorLight2"),
        ("AccentFillColorSecondaryBrush", "SystemAccentColorDark1", "SystemAccentColorLight2"),
        ("AccentFillColorTertiaryBrush", "SystemAccentColorDark1", "SystemAccentColorLight2"),
        ("AccentTextFillColorPrimaryBrush", "SystemAccentColorDark2", "SystemAccentColorLight3"),
        ("AccentTextFillColorSecondaryBrush", "SystemAccentColorDark3", "SystemAccentColorLight3"),
        ("AccentTextFillColorTertiaryBrush", "SystemAccentColorDark1", "SystemAccentColorLight2"),
    ];

    private void ShadeBrushes(ResourceDictionary from)
    {
        foreach (var inner in from.MergedDictionaries)
            ShadeBrushes(inner);
        foreach (var (theme, dark) in new[] { ("Light", false), ("Default", true), ("Dark", true) })
            if (from.ThemeDictionaries.TryGetValue(theme, out var found) && found is ResourceDictionary colours)
            {
                foreach (var brush in AccentBrushes)
                    if (colours.TryGetValue(brush.Brush, out var value) && value is SolidColorBrush solid)
                        solid.Color = (Windows.UI.Color)Resources[dark ? brush.Dark : brush.Light];
                // The line under a field being typed in.
                if (colours.TryGetValue("TextControlElevationBorderFocusedBrush", out var line) &&
                    line is LinearGradientBrush { GradientStops: [var stop, ..] })
                    stop.Color = (Windows.UI.Color)Resources[dark ? "SystemAccentColorLight2" : "SystemAccentColorDark1"];
            }
    }

    /// <summary>Names the process a relaunch after an update waits for, so the new version takes over
    /// once the old one has quit.</summary>
    internal const string AfterArgument = "--after";

    private static void RunApp(Action create)
    {
        WinRT.ComWrappersSupport.InitializeComWrappers();
        Start(_ =>
        {
            var dispatcher = DispatcherQueue.GetForCurrentThread();
            SynchronizationContext.SetSynchronizationContext(new DispatcherQueueSynchronizationContext(dispatcher));
            create();
        });
    }

    [STAThread]
    private static void Main(string[] args)
    {
#if DEBUG
        if (args is ["--check-picker-commands"])
        {
            RunApp(() => new App(false) { CheckingPickerCommands = true });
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
        if (NativeLanguage.Refusal() is { } refusal)
        {
            MessageBoxW(0, refusal, "Ibis", 0);
            Environment.ExitCode = 1;
            return;
        }
        // The Demo is a second Ibis on its own settings folder, so it never answers for the running one.
        if (args is [DemoHost.Argument, var shortcut, var theme] && Enum.TryParse<Appearance>(theme, out var appearance))
        {
            RunApp(() => new App(false, appearance: appearance) { DemoShortcut = shortcut });
            return;
        }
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
        string? profile = null;
        // A test build never hands its launch to the person's own running Ibis, nor takes theirs.
        if (WindowsLoginItem.TestProfile || !NativeLanguage.MayTouchOwn)
        {
            profile = Environment.GetEnvironmentVariable("IBIS_CONFIG_DIR") ?? "";
            if (Environment.GetEnvironmentVariable("IBIS_TEST_ROOT") is { } root)
            {
                if (!Path.IsPathFullyQualified(root) || Path.GetFullPath(root) != root ||
                    profile != Path.Combine(root, "config") || !Directory.Exists(profile))
                    throw new InvalidOperationException();
                for (var dir = new DirectoryInfo(profile); dir is not null; dir = dir.Parent)
                    if (dir.Attributes.HasFlag(FileAttributes.ReparsePoint))
                        throw new InvalidOperationException();
            }
        }
        var key = PickerLaunch.InstanceKey(identity.User!.Value, AppContext.BaseDirectory, profile);
        string activationPipe = key + ".Activation";
        using var instance = new Mutex(false, @"Local\" + key);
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
            RunApp(() => new App(startup, activationPipe, launch));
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

    [System.Runtime.InteropServices.DllImport("user32.dll", ExactSpelling = true,
        CharSet = System.Runtime.InteropServices.CharSet.Unicode)]
    private static extern int MessageBoxW(nint owner, string text, string caption, uint type);

    private string? DemoShortcut { get; init; }

#if DEBUG
    internal bool CheckingPickerCommands { get; private init; }
#endif

    protected override void OnLaunched(LaunchActivatedEventArgs args)
    {
#if DEBUG
        if (CheckingPickerCommands)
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
        if (DemoShortcut is not null)
        {
            new DemoWindow(DemoShortcut).Activate();
            return;
        }
        picker = new PickerWindow();
        WordPane.StartServer();  // Where Word was never set up, it says so and ends.
        _ = GoogleDocs.ServeAsync();
        void Dispatch(PickerLaunch? request)
        {
            if (picker is not { } window) return;
            switch (request?.Kind)
            {
                case null: window.Summon(); break;
                case LaunchKind.Writer: window.Summon(fromShortcut: true, writerToken: request.Target); break;
                case LaunchKind.Reference: window.OpenDesktopReference(request.Target); break;
                case LaunchKind.PickerLink: window.Summon(pickerLink: request.Target); break;
                case LaunchKind.File: window.OpenManuscript(request); break;
                case LaunchKind.Preview or LaunchKind.PreviewKey or LaunchKind.Evidence: window.OpenPreviewArgument(request); break;
            }
        }
        var dispatcher = picker.DispatcherQueue;
        var lifetime = picker.Lifetime;
        // Installed apps runs the CLI outside this process. Only the copy
        // being removed is asked to quit, including a hidden tray instance.
        using var identity = WindowsIdentity.GetCurrent();
        var remove = new EventWaitHandle(false, EventResetMode.AutoReset,
            $@"Local\org.ibiscite.Ibis.Remove.{identity.User!.Value}.{Environment.ProcessId}");
        var removal = ThreadPool.RegisterWaitForSingleObject(remove,
            // Ibis stays open over a form or after a failed save, and hears the next try too.
            (_, _) => dispatcher.TryEnqueue(() => Quit(null, replaced: true)), null, Timeout.Infinite, executeOnlyOnce: false);
        lifetime.Register(() => { picker = null; removal.Unregister(null); remove.Dispose(); });
        if (activationPipe is not null)
            _ = Task.Run(() => PickerLaunch.Listen(activationPipe, request =>
            {
                if (request is null or { Kind: LaunchKind.PickerLink or LaunchKind.Writer })
                    picker?.CancelDelivery();
                return dispatcher.TryEnqueue(() => Dispatch(request));
            }, lifetime));
        if (!WindowsLoginItem.TestProfile && RegisterNotifications(picker, dispatcher) is { } open)
            open();
        else if (launch is not null || !startup)
            Dispatch(launch);
        if (Environment.GetEnvironmentVariable("IBIS_CONFIRM_START") == "1")
        {
            Environment.SetEnvironmentVariable("IBIS_CONFIRM_START", null);
            dispatcher.TryEnqueue(() => _ = ConfirmStartup(lifetime));
        }
    }

    private async Task ConfirmStartup(CancellationToken lifetime)
    {
        // Only a live dispatcher confirms startup. The updater waits up to 60 seconds.
        for (int attempt = 0; !lifetime.IsCancellationRequested; attempt++)
        {
            try
            {
                File.WriteAllText(Path.Combine(AppContext.BaseDirectory, ".ibis-started"), "");
                return;
            }
            catch (Exception error) when (PickerWindow.IsShellError(error))
            {
                if (attempt == 10)
                {
                    picker?.ReportRequestFailure();
                    return;
                }
            }
            await Task.Delay(500);
        }
    }
}
