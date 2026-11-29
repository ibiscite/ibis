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

Console.WriteLine($"Both transports displayed: {daemon}");
return 0;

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

    var empty = await engine.ActAsync(new { intent = "type", query = "zzznomatch" }, CancellationToken.None);
    if (empty.Rows.Length != 0 || empty.Preview is not null)
        throw new InvalidOperationException("The picker kept a result or citation after a search with no matches.");

    return (visible[0].Title!, visible[0].Text!, visible[1].Title!, visible[1].Text!);
}
