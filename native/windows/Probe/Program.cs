using System.Text.Json;
using IbisPicker;

if (args.Length != 2 || string.IsNullOrEmpty(Environment.GetEnvironmentVariable("IBIS_CONFIG_DIR")))
{
    Console.Error.WriteLine("Set IBIS_CONFIG_DIR to a fresh temporary directory and pass the Ibis CLI and sample library paths.");
    return 2;
}

string cli = Path.GetFullPath(args[0]);
string library = Path.GetFullPath(args[1]);
CheckPreviewReadiness();
var daemon = await ReadPicker(useDaemon: true);
var stdio = await ReadPicker(useDaemon: false);
if (daemon != stdio)
    throw new InvalidOperationException("The daemon and private engine displayed different results.");
await CheckLibraryWarning();

Console.WriteLine($"Both transports displayed: {daemon}");
Console.WriteLine("The private engine refused a stale ticket and renewed the preview after a refused write.");
Console.WriteLine("A citation problem blocks Copy and Return. A library warning can appear with a copy-only notice and a ready preview.");
return 0;

static void CheckPreviewReadiness()
{
    var wire = new JsonSerializerOptions { PropertyNamingPolicy = JsonNamingPolicy.SnakeCaseLower };
    var ready = JsonSerializer.Deserialize<PickerPreview>("""
        {"ticket":"test-ticket","content_hash":"test-hash","text":"(Vale, 2026)","problem":null}
        """, wire);
    var refused = JsonSerializer.Deserialize<PickerPreview>("""
        {
            "ticket":"test-ticket","content_hash":"test-hash","text":"(Vale, 2026)",
            "problem":{"kind":"citation","text":"This format cannot write the selected citation form."}
        }
        """, wire);
    if (ready is not { IsReady: true } || refused is not { IsReady: false })
        throw new InvalidOperationException("A preview is ready for Copy and Return only if it has no citation problem.");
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
        var opened = await engine.OpenAsync(file, CancellationToken.None);
        if (opened.Library?.Condition != "ready")
            throw new InvalidOperationException("The library with a damaged entry did not open.");

        await engine.SetCopyNoticeContextAsync(PickerNoticeCopyReason.CopyOnly, CancellationToken.None);
        var state = await engine.ActAsync(new { intent = "type", query = "lantern" }, CancellationToken.None);
        if (state.Rows.Length != 1 || state.Preview is not { IsReady: true } ||
            state.Notice is not { Kind: "copy" } || state.Status.FirstOrDefault()?.Text != "1 entry to check")
            throw new InvalidOperationException("Expected a ready match, copy-only notice, and library warning together.");
    }
    finally
    {
        directory.Delete(recursive: true);
    }
}

async Task<(string First, string FirstCitation, string Second, string SecondCitation)> ReadPicker(bool useDaemon)
{
    using var engine = new PickerEngine(cli, useDaemon);
    var opened = await engine.OpenAsync(library, CancellationToken.None);
    if (opened.Library?.Condition != "ready")
        throw new InvalidOperationException("The sample library did not open.");

    try
    {
        await engine.ActAsync(new { intent = "type", query = new string('x', 65_537) }, CancellationToken.None);
        throw new InvalidOperationException("The engine accepted an oversized query.");
    }
    catch (PickerRequestException)
    {
        // The next query uses the same connection after the rejected turn.
    }

    var found = await engine.ActAsync(new { intent = "type", query = "vale" }, CancellationToken.None);
    var moved = await engine.ActAsync(new { intent = "move", step = 1 }, CancellationToken.None);
    var first = found.Rows.Single(row => row.Matches(found.Highlight));
    var second = moved.Rows.Single(row => row.Matches(moved.Highlight));
    var visible = new[] { (first.Title, found.Preview?.Text), (second.Title, moved.Preview?.Text) };
    if (!visible.ToHashSet().SetEquals(
        [("Maps of islands that drift", "(Reed & Vale, 2025)"),
         ("Lantern gardens and the rhythm of imaginary cities", "(Vale, 2024)")]))
        throw new InvalidOperationException($"Unexpected picker results: {visible[0]} / {visible[1]}");

    if (!useDaemon)
    {
        try
        {
            await engine.CopyAsync(found.Preview!, _ => throw new InvalidOperationException("The stale ticket reached the writer."),
                CancellationToken.None);
            throw new InvalidOperationException("The engine accepted the previous selection's ticket.");
        }
        catch (PickerRequestException)
        {
            // Delivery rejected the superseded preview before any clipboard writer could run.
        }

        bool writerCalled = false;
        bool refused = await engine.CopyAsync(moved.Preview!, text =>
        {
            if (text != moved.Preview!.Text)
                throw new InvalidOperationException("The checked copy differed from the displayed citation.");
            writerCalled = true;
            return false;
        }, CancellationToken.None);
        if (!writerCalled || refused)
            throw new InvalidOperationException("The client did not acknowledge the refused write.");

        var refreshed = await engine.ActAsync(new { intent = "move", step = 0 }, CancellationToken.None);
        bool copied = await engine.CopyAsync(refreshed.Preview!, text => text == moved.Preview!.Text, CancellationToken.None);
        if (!copied)
            throw new InvalidOperationException("The search could not copy after a refused write.");
    }

    var empty = await engine.ActAsync(new { intent = "type", query = "zzznomatch" }, CancellationToken.None);
    if (empty.Rows.Length != 0 || empty.Preview is not null)
        throw new InvalidOperationException("The picker kept a result or citation after a search with no matches.");

    return (visible[0].Title!, visible[0].Text!, visible[1].Title!, visible[1].Text!);
}
