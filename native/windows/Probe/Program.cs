using IbisPicker;

if (args.Length != 2 || string.IsNullOrEmpty(Environment.GetEnvironmentVariable("IBIS_CONFIG_DIR")))
{
    Console.Error.WriteLine("Set IBIS_CONFIG_DIR to a fresh temporary directory and pass the Ibis CLI and sample library paths.");
    return 2;
}

string cli = Path.GetFullPath(args[0]);
string library = Path.GetFullPath(args[1]);
var daemon = await ReadPicker(useDaemon: true);
var stdio = await ReadPicker(useDaemon: false);
if (daemon != stdio)
    throw new InvalidOperationException("The daemon and private engine displayed different results.");
await CheckLibraryWarning();

Console.WriteLine($"Both transports displayed: {daemon}");
Console.WriteLine("Both transports refused a stale ticket and renewed the preview after a refused write.");
Console.WriteLine("A citation problem blocks Copy and Return. In the copy-only picker, a library warning takes priority and the preview stays copyable.");
return 0;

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

        var state = await engine.ActAsync(new PickerIntentType("lantern"), CancellationToken.None);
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

    var found = await engine.ActAsync(new PickerIntentType("vale"), CancellationToken.None);
    var moved = await engine.ActAsync(new PickerIntentMove(1), CancellationToken.None);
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

        var refreshed = await engine.ActAsync(new PickerIntentMove(0), CancellationToken.None);
        bool copied = await engine.CopyAsync(refreshed.Screen.Preview!, text => text == moved.Screen.Preview!.Text, CancellationToken.None);
        if (!copied)
            throw new InvalidOperationException("The search could not copy after a refused write.");
    }

    var empty = await engine.ActAsync(new PickerIntentType("zzznomatch"), CancellationToken.None);
    if (empty.Rows.Length != 0 || empty.Screen.Preview is not null)
        throw new InvalidOperationException("The picker kept a result or citation after a search with no matches.");

    return (visible[0].Title!, visible[0].Text!, visible[1].Title!, visible[1].Text!);
}

// A library still loading after the opening's grace arrives through wait-library.
async Task<PickerOpenResult> WhenRead(PickerEngine engine, PickerOpenResult opened)
{
    while (opened.Libraries.FirstOrDefault()?.Condition == PickerLibraryCondition.Loading)
        opened = await engine.WaitLibraryAsync(opened.State.Revision, CancellationToken.None);
    return opened;
}
