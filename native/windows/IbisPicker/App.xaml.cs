using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using System.Security.Principal;

namespace IbisPicker;

public partial class App : Application
{
    private readonly bool startup;
    private readonly EventWaitHandle summon;

    private App(bool startup, EventWaitHandle summon)
    {
        this.startup = startup;
        this.summon = summon;
        InitializeComponent();
    }

    [STAThread]
    private static void Main(string[] args)
    {
        bool startup = args.Contains(WindowsLoginItem.StartupArgument, StringComparer.OrdinalIgnoreCase);
        using var identity = WindowsIdentity.GetCurrent();
        string name = $@"Local\org.ibiscite.IbisPicker.{identity.User!.Value}";
        // Create the event first so a second launch can signal during window construction.
        using var summon = new EventWaitHandle(false, EventResetMode.AutoReset, name + ".Summon");
        using var instance = new Mutex(false, name);
        try
        {
            if (!instance.WaitOne(0))
            {
                if (!startup)
                {
                    // This launch came from the person, so it may hand the foreground on.
                    AllowSetForegroundWindow(AnyProcess);
                    summon.Set();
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
                new App(startup, summon);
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

    protected override void OnLaunched(LaunchActivatedEventArgs args)
    {
        WordPane.StartServer();
        var window = new PickerWindow();
        var dispatcher = window.DispatcherQueue;
        var listener = ThreadPool.RegisterWaitForSingleObject(summon,
            (_, _) => dispatcher.TryEnqueue(() => window.Summon()), null, Timeout.Infinite, executeOnlyOnce: false);
        window.Closed += (_, _) => listener.Unregister(null);
        if (!startup)
            window.Summon();
    }
}
