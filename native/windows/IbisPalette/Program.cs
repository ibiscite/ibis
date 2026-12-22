using System.Diagnostics;
using System.Runtime.InteropServices;
using IbisPicker;
using Microsoft.CommandPalette.Extensions;
using Microsoft.CommandPalette.Extensions.Toolkit;
using Shmuelie.WinRTServer;
using Shmuelie.WinRTServer.CsWinRT;
using Windows.ApplicationModel;
using Windows.ApplicationModel.AppExtensions;
using static IbisPicker.SettingsDeclaration;

namespace IbisPalette;

[Guid("BC9D1746-8D3B-4B7C-924E-F2C00D93FB8C")]
public sealed partial class Extension(ManualResetEvent stopped) : IExtension, IDisposable
{
    private readonly Provider provider = new();
    public object? GetProvider(ProviderType type) => type == ProviderType.Commands ? provider : null;
    public void Dispose() => stopped.Set();

    [MTAThread]
    public static void Main(string[] args)
    {
        if (args is not ["-RegisterProcessAsComServer", ..])
            return;
        using var done = new ManualResetEvent(false);
        var extension = new Extension(done);
        var server = new ComServer();
        server.RegisterClass<Extension, IExtension>(() => extension);
        server.Start();
        done.WaitOne();
        server.Stop();
        server.UnsafeDispose();
    }
}

internal sealed partial class Provider : CommandProvider
{
    public Provider()
    {
        DisplayName = Text("app");
        Icon = IconHelpers.FromRelativePath(@"Assets\PickerMark.png");
    }

    // Only searches typed inside Ibis reach the engine. No global fallback command.
    public override ICommandItem[] TopLevelCommands() =>
        [new CommandItem(new References()) { Title = DisplayName, Subtitle = Text("searchReferences"), Icon = Icon }];
}

internal sealed partial class References : DynamicListPage
{
    private readonly object gate = new();
    private CancellationTokenSource? pending;
    private volatile IListItem[] items = [];

    public References()
    {
        Name = Text("searchReferences");
        Title = Text("app");
    }

    public override IListItem[] GetItems() => items;

    public override async void UpdateSearchText(string oldSearch, string newSearch)
    {
        using var turn = new CancellationTokenSource();
        lock (gate)
        {
            pending?.Cancel();
            pending = turn;
            items = [];
        }
        try
        {
            RaiseItemsChanged();
            if (string.IsNullOrWhiteSpace(newSearch))
                return;
            await Task.Delay(150, turn.Token);
            if (!await Registered() || turn.IsCancellationRequested)
                return;
            using var engine = new PickerEngine(Path.Combine(AppContext.BaseDirectory, "ibis.exe"),
                useDaemon: true, interfaceLanguage: SettingsDeclaration.Language);
            var reply = await engine.SystemActionAsync(new SystemActionDesktopSearch(newSearch), turn.Token);
            if (reply is not SystemActionResultReferences hits)
                return;
            IListItem[] results = hits.References.Select(hit => new ListItem(
                new AnonymousCommand(() => Open(hit.Id)) { Name = Text("openReference") })
            {
                Title = hit.Title,
                Subtitle = string.Join(" \u00b7 ", hit.Authors.Append(hit.Year).Where(value => !string.IsNullOrEmpty(value)))
            }).ToArray();
            lock (gate)
            {
                if (pending != turn)
                    return;
                items = results;
            }
            RaiseItemsChanged();
        }
        catch (Exception error) when (Unavailable(error)) { }
        finally
        {
            lock (gate)
                if (pending == turn) pending = null;
        }
    }

    // The host can retain commands after removal. Only use this package's adjacent binaries.
    private static async Task<bool> Registered()
    {
        var package = Package.Current.Id;
        if (package.Publisher != "CN=Ibiscite" || package.Name is not
            ("Ibiscite.Ibis" or "Ibiscite.IbisNightly" or "Ibiscite.Ibis.Palette"))
            return false;
        var catalog = AppExtensionCatalog.Open("com.microsoft.commandpalette");
        return (await catalog.FindAllAsync()).Any(entry => entry.Id == "IbisPalette" &&
            entry.Package.Id.FullName == package.FullName && entry.Package.Status.VerifyIsOK());
    }

    private static async void Open(string id)
    {
        try
        {
            if (await Registered())
                Process.Start(new ProcessStartInfo(Path.Combine(AppContext.BaseDirectory, "IbisPicker.exe"))
                {
                    UseShellExecute = false,
                    ArgumentList = { "--reference", id }
                })?.Dispose();
        }
        catch (Exception error) when (Unavailable(error)) { }
    }

    private static bool Unavailable(Exception error) =>
        error is IOException or System.ComponentModel.Win32Exception or InvalidOperationException
            or UnauthorizedAccessException or OperationCanceledException or COMException or System.Text.Json.JsonException;
}
