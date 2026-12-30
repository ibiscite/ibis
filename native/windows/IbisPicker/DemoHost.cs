using System.ComponentModel;
using System.Diagnostics;
using System.Text;

namespace IbisPicker;

/// <summary>
/// The Demo as the person's own Ibis sees it: a second process on a settings folder of its own, so nothing it
/// does reaches their library. Each side says one line at a time over the other's standard input, and either
/// one ending ends the Demo. <c>ibis __demo_profile</c> keeps the folder and removes it once its input closes.
/// </summary>
internal sealed class DemoHost(Func<string?> shortcut, Func<Appearance> appearance, Action<string> notify)
{
    internal const string Argument = "--demo";
    internal const string InFront = "in-front";
    internal const string Behind = "behind";
    internal const string Library = "library";

    private static readonly UTF8Encoding Wire = new(encoderShouldEmitUTF8Identifier: false);
    private Process? running;
    private bool starting;
    private bool front;

    internal static string Engine => Path.Combine(AppContext.BaseDirectory, "ibis.exe");

    internal static Process? Start(string program, string[] arguments, string? profile = null)
    {
        var start = new ProcessStartInfo(program, arguments)
        {
            RedirectStandardInput = true,
            RedirectStandardOutput = true,
            StandardInputEncoding = Wire,
            StandardOutputEncoding = Wire,
            UseShellExecute = false,
            CreateNoWindow = true,
        };
        if (profile is not null)
            start.Environment["IBIS_CONFIG_DIR"] = profile;
        try { return Process.Start(start); }
        catch (Exception error) when (error is Win32Exception or IOException) { return null; }
    }

    /// <summary>One line to the other side. A side that has ended is noticed where its output is read.</summary>
    private static void Say(Process? process, string line)
    {
        try
        {
            process?.StandardInput.WriteLine(line);
            process?.StandardInput.Flush();
        }
        catch (Exception error) when (error is IOException or InvalidOperationException) { }
    }

    private static void End(Process process)
    {
        try { process.StandardInput.Close(); }
        catch (Exception error) when (error is IOException or InvalidOperationException) { }
    }

    /// <summary>Opens the Demo, or brings the open one forward.</summary>
    internal void Open()
    {
        if (running is null)
            _ = Run(null);
        else
        {
            PickerWindow.LetComeForward(running);
            Say(running, "present");
        }
    }

    /// <summary>The Demo takes the opening shortcut while it is in front.</summary>
    internal bool Summon()
    {
        if (!front || running is null)
            return false;
        PickerWindow.LetComeForward(running);
        Say(running, "cite");
        return true;
    }

    internal void Close()
    {
        if (running is { } demo)
            End(demo);
    }

    private async Task Run(string? library)
    {
        if (starting)
            return;
        starting = true;
        using var keeper = Start(Engine, library is null ? ["__demo_profile"] : ["__demo_profile", library]);
        try
        {
            var folder = keeper is null ? null : await keeper.StandardOutput.ReadLineAsync();
            using var demo = folder is null ? null
                : Start(Environment.ProcessPath!, [Argument, shortcut() ?? "", appearance().ToString()], folder);
            starting = false;
            if (demo is null)
            {
                if (running is null) notify(SettingsDeclaration.Text("requestFailed"));
                else Say(running, "import-failed");
                return;
            }
            // Another library opens a Demo of its own; the one it was chosen in ends.
            if (running is { } previous)
                End(previous);
            running = demo;
            front = false;
            PickerWindow.LetComeForward(demo);
            while (await demo.StandardOutput.ReadLineAsync() is { } line)
            {
                var (said, path) = line.IndexOf(' ') is > 0 and var at ? (line[..at], line[(at + 1)..]) : (line, null);
                if (said == Library)
                    _ = Run(path);
                else if (running == demo)
                    front = said == InFront;
            }
            if (running == demo)
                (running, front) = (null, false);
            await demo.WaitForExitAsync();
        }
        finally
        {
            starting = false;
            if (keeper is not null)
                End(keeper);
        }
    }
}
