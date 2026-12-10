using IbisPicker;

string? profile = Environment.GetEnvironmentVariable("IBIS_CONFIG_DIR");
bool firstCitation = args.Length == 3 && args[0] == "--first-citation";
if ((!firstCitation && args.Length != 2) || string.IsNullOrEmpty(profile))
{
    Console.Error.WriteLine("Set IBIS_CONFIG_DIR to a fresh temporary directory and pass [--first-citation] <ibis.exe> <sample.bib>.");
    return 2;
}

string cli = Path.GetFullPath(args[^2]);
string library = Path.GetFullPath(args[^1]);
if (firstCitation)
{
    await CheckFirstCitation();
    return 0;
}

// The first transport records a recent citation, which can change the order.
Environment.SetEnvironmentVariable("IBIS_CONFIG_DIR", Path.Combine(profile, "daemon"));
var daemon = await ReadPicker(useDaemon: true);
Environment.SetEnvironmentVariable("IBIS_CONFIG_DIR", Path.Combine(profile, "stdio"));
var stdio = await ReadPicker(useDaemon: false);
if (daemon != stdio)
    throw new InvalidOperationException($"The daemon and private engine displayed different results: {daemon} / {stdio}.");
await CheckInterfaceLanguage();
await CheckLibraryWarning();

Console.WriteLine($"Both transports displayed: {daemon}");
Console.WriteLine("Both transports refused a stale ticket and renewed the preview after a refused write.");
Console.WriteLine("The Settings Clear action removed the last citation from the active picker in both transports.");
Console.WriteLine("The first Settings reply used the requested interface language.");
Console.WriteLine("A citation problem blocks Copy and Return. In the copy-only picker, a library warning takes priority and the preview stays copyable.");
return 0;

async Task CheckFirstCitation()
{
    using var deadline = new CancellationTokenSource(TimeSpan.FromSeconds(30));
    var cancellation = deadline.Token;

    // Use the private transport so the package check leaves no daemon running.
    using (var welcome = new PickerEngine(cli, useDaemon: false))
    {
        var saved = await welcome.ChangeSettingsAsync(new SettingsChangeRequestChooseFile(library), cancellation);
        if (!saved.Libraries.Any(item => !item.Missing && string.Equals(item.File, library, StringComparison.OrdinalIgnoreCase)))
            throw new InvalidOperationException("The picker could not save the bundled sample library.");
    }

    using var picker = new PickerEngine(cli, useDaemon: false);
    var opened = await WhenRead(picker, await picker.OpenAsync(null, cancellation,
        presentation: new PickerPresentation(Copy: CopyReason.CopyOnly, PasteReady: false)), cancellation);
    if (!opened.Libraries.Any(item => item.Condition == PickerLibraryCondition.Ready &&
        string.Equals(item.File, library, StringComparison.OrdinalIgnoreCase)))
        throw new InvalidOperationException("The picker did not reopen the saved sample library.");

    await picker.ActAsync(new PickerIntentUseFormat("apa"), cancellation);
    await picker.ActAsync(new PickerIntentType("vale2024lanterns"), cancellation);
    var preview = (await picker.ReadPickerAsync(cancellation)).Screen.Preview;
    const string expected = "(Vale, 2024)";
    if (preview?.Text != expected)
        throw new InvalidOperationException($"Expected the first citation {expected}, got '{preview?.Text}'.");
    if (!await picker.CopyAsync(preview, text => text == expected, cancellation))
        throw new InvalidOperationException($"The picker did not prepare and acknowledge {expected} for copy.");

    Console.WriteLine($"The Windows picker client reopened the saved library and verified {expected} for copy.");
}

async Task CheckInterfaceLanguage()
{
    using var engine = new PickerEngine(cli, useDaemon: false, interfaceLanguage: Language.Es);
    var settings = await engine.SearchSettingsAsync("atajos", CancellationToken.None);
    if (settings.Hits.Length == 0)
        throw new InvalidOperationException("The first Settings search did not use Spanish.");
}

async Task CheckLibraryWarning()
{
    var directory = Directory.CreateTempSubdirectory("ibis-picker-warning-");
    try
    {
        string file = Path.Combine(directory.FullName, "warning.bib");
        await File.WriteAllTextAsync(file, """
            @misc{lantern,
              author = {Vale, Imani},
              title = {Invented Lantern},
              year = {2026},
            }

            @misc{unfinished,
              title = {Missing closing brace}
            """);

        using var engine = new PickerEngine(cli, useDaemon: false);
        var opened = await WhenRead(engine, await engine.OpenAsync(file, CancellationToken.None,
            presentation: new PickerPresentation(Copy: CopyReason.CopyOnly, PasteReady: false)));
        if (opened.Libraries.FirstOrDefault()?.Condition != PickerLibraryCondition.Ready)
            throw new InvalidOperationException("The library with a damaged entry did not open.");

        var state = await ReadPreviewAfter(engine, new PickerIntentType("lantern"));
        if (state.Rows.Length != 1 || state.Screen.Preview is null || !state.Screen.Action(PickerActionId.Copy).Enabled ||
            state.Screen.Notice is not { Kind: PickerNoticeKind.Problem, Text: "1 entry to check" })
            throw new InvalidOperationException("Expected the library warning to take priority with a copyable match.");
    }
    finally
    {
        directory.Delete(recursive: true);
    }
}

async Task<(string First, string FirstCitation, string Second, string SecondCitation)> ReadPicker(bool useDaemon)
{
    using var engine = new PickerEngine(cli, useDaemon);
    var opened = await WhenRead(engine, await engine.OpenAsync(library, CancellationToken.None));
    if (opened.Libraries.FirstOrDefault()?.Condition != PickerLibraryCondition.Ready)
        throw new InvalidOperationException("The sample library did not open.");

    try
    {
        await engine.ActAsync(new PickerIntentType(new string('x', 65_537)), CancellationToken.None);
        throw new InvalidOperationException("The engine accepted an oversized query.");
    }
    catch (PickerRequestException)
    {
        // The next query uses the same connection after the rejected turn.
    }

    var found = await ReadPreviewAfter(engine, new PickerIntentType("vale"));
    var moved = await ReadPreviewAfter(engine, new PickerIntentMove(1));
    var first = found.Rows.Single(row => row.Id == found.Highlight);
    var second = moved.Rows.Single(row => row.Id == moved.Highlight);
    var visible = new[] { (first.Title, found.Screen.Preview?.Text), (second.Title, moved.Screen.Preview?.Text) };
    if (!visible.ToHashSet().SetEquals(
        [("Maps of islands that drift", "(Reed & Vale, 2025)"),
         ("Lantern gardens and the rhythm of imaginary cities", "(Vale, 2024)")]))
        throw new InvalidOperationException($"Unexpected picker results: {visible[0]} / {visible[1]}");

    {
        try
        {
            await engine.CopyAsync(found.Screen.Preview!, _ => throw new InvalidOperationException("The stale ticket reached the writer."),
                CancellationToken.None);
            throw new InvalidOperationException("The engine accepted the previous selection's ticket.");
        }
        catch (PickerRequestException)
        {
            // Delivery rejected the superseded preview before any clipboard writer could run.
        }

        bool writerCalled = false;
        bool refused = await engine.CopyAsync(moved.Screen.Preview!, text =>
        {
            if (text != moved.Screen.Preview!.Text)
                throw new InvalidOperationException("The checked copy differed from the displayed citation.");
            writerCalled = true;
            return false;
        }, CancellationToken.None);
        if (!writerCalled || refused)
            throw new InvalidOperationException("The client did not acknowledge the refused write.");

        var refreshed = await engine.ReadPickerAsync(CancellationToken.None);
        bool copied = await engine.CopyAsync(refreshed.Screen.Preview!, text => text == moved.Screen.Preview!.Text, CancellationToken.None);
        if (!copied)
            throw new InvalidOperationException("The search could not copy after a refused write.");
    }

    var empty = await engine.ActAsync(new PickerIntentType("zzznomatch"), CancellationToken.None);
    if (empty.Rows.Length != 0 || empty.Screen.Preview is not null)
        throw new InvalidOperationException("The picker kept a result or citation after a search with no matches.");

    await CheckClearCitationHistory(engine, useDaemon);
    return (visible[0].Title!, visible[0].Text!, visible[1].Title!, visible[1].Text!);
}

async Task CheckClearCitationHistory(PickerEngine picker, bool useDaemon)
{
    var before = await picker.ReadSettingsAsync(CancellationToken.None);
    var beforeState = await picker.ReadPickerAsync(CancellationToken.None);
    if (before.RecentPickerCitations is not { Length: > 0 } || !beforeState.Screen.Action(PickerActionId.ReopenLast).Enabled)
        throw new InvalidOperationException("The confirmed copy did not appear in citation history.");

    // Load the generated Settings detail on a separate connection, as WinUI does.
    using var details = new PickerEngine(cli, useDaemon);
    var detail = await details.SettingsDetailAsync(new SettingsDetailRequest(new SettingsDetailTargetClearHistory(), null),
        CancellationToken.None);
    var clear = detail.Groups.SelectMany(group => group.Rows).SelectMany(row => row.Controls)
        .OfType<SettingsDetailControlButton>().Select(button => button.Action).OfType<SettingsDetailActionChange>().Single();
    if (clear.Request is not SettingsChangeRequestClearHistory)
        throw new InvalidOperationException("The citation history detail did not offer Clear history.");

    var saved = await picker.ChangeSettingsAsync(clear.Request, CancellationToken.None);
    var after = await picker.ReadSettingsAsync(CancellationToken.None);
    var state = await picker.ReadPickerAsync(CancellationToken.None);
    if (saved.RecentPickerCitations is { Length: > 0 } || after.RecentPickerCitations is { Length: > 0 } ||
        !after.Preferences.RecentCitations || state.Screen.Action(PickerActionId.ReopenLast).Enabled)
        throw new InvalidOperationException("Clear history left a last citation in the picker or turned history off.");
}

// Typing and moving return rows first. Read the citation on the next turn, as the picker does.
static async Task<PickerState> ReadPreviewAfter(PickerEngine engine, PickerIntent intent)
{
    await engine.ActAsync(intent, CancellationToken.None);
    return await engine.ReadPickerAsync(CancellationToken.None);
}

// A library still loading after the opening's grace arrives through wait-library.
static async Task<PickerOpenResult> WhenRead(PickerEngine engine, PickerOpenResult opened, CancellationToken cancellation = default)
{
    while (opened.Libraries.FirstOrDefault()?.Condition == PickerLibraryCondition.Loading)
        opened = await engine.WaitLibraryAsync(opened.State.Revision, cancellation);
    return opened;
}
