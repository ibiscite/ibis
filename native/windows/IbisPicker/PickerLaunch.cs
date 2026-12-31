using System.IO.Pipes;
using System.Text.Json;

namespace IbisPicker;

internal enum LaunchKind { Preview, Evidence, Reference, PickerLink, File, Writer, PreviewKey }

internal sealed record PickerLaunch(string Target, string? Page = null, string? Find = null,
    LaunchKind Kind = LaunchKind.Preview, string? LibraryFile = null)
{
    private const int MaxRequest = 64 * 1024;

    // A running ZIP or Store copy must never receive another installation's files.
    internal static string InstanceKey(string user, string directory, string? testProfile)
    {
        var scope = directory.ToUpperInvariant() + (testProfile is null ? "" : "\0" + testProfile);
        var hash = System.Security.Cryptography.SHA256.HashData(System.Text.Encoding.UTF8.GetBytes(scope));
        return $"org.ibiscite.IbisPicker.{user}.{Convert.ToHexString(hash)}";
    }

    internal static PickerLaunch? Parse(string[] arguments)
    {
        if (arguments is ["--writer", { Length: 32 } token] && token.All(Uri.IsHexDigit))
            return new PickerLaunch(token, Kind: LaunchKind.Writer);
        if (arguments is [var link] && link.StartsWith("ibis:", StringComparison.OrdinalIgnoreCase))
            return new PickerLaunch(link, Kind: LaunchKind.PickerLink);
        // Explorer passes an absolute path. Home supplies the manuscript extensions.
        if (arguments is [var path] && Path.IsPathFullyQualified(path))
            return new PickerLaunch(path, Kind: Path.GetExtension(path).Equals(".pdf", StringComparison.OrdinalIgnoreCase)
                ? LaunchKind.Preview : LaunchKind.File);
        // A single-use name. The row's words stay out of the command line.
        if (arguments is ["--evidence", { Length: > 0 } ticket])
            return new PickerLaunch(ticket, Kind: LaunchKind.Evidence);
        if (arguments is ["--reference", { Length: > 0 } id])
            return new PickerLaunch(id, Kind: LaunchKind.Reference);
        if (arguments.Length < 2 || arguments.Length % 2 != 0 || arguments[0] is not ("--preview" or "--preview-key") || string.IsNullOrWhiteSpace(arguments[1]))
            return null;
        string? page = null, find = null, library = null;
        for (int index = 2; index + 1 < arguments.Length; index += 2)
        {
            if (arguments[index] == "--page" && page is null)
                page = arguments[index + 1];
            else if (arguments[index] == "--find" && find is null)
                find = arguments[index + 1];
            else if (arguments[index] == "--file" && library is null)
                library = arguments[index + 1];
            else return null;
        }

        if (arguments[0] == "--preview-key")
            return new PickerLaunch(arguments[1], page, find, LaunchKind.PreviewKey, library);
        try { return new PickerLaunch(Path.GetFullPath(arguments[1]), page, find, LibraryFile: library); }
        catch (Exception error) when (error is ArgumentException or IOException or NotSupportedException) { return null; }
    }

    internal bool IsDocument(string[] extensions) => Kind == LaunchKind.File &&
        extensions.Contains(Path.GetExtension(Target).TrimStart('.'), StringComparer.OrdinalIgnoreCase);

    // A null request is an ordinary summon. Acknowledge only after UI dispatch accepts it.
    internal static bool Forward(string pipeName, PickerLaunch? request)
    {
        try
        {
            byte[] payload = JsonSerializer.SerializeToUtf8Bytes(request);
            if (payload.Length > MaxRequest)
                return false;
            using var pipe = new NamedPipeClientStream(".", pipeName, PipeDirection.InOut, PipeOptions.Asynchronous | PipeOptions.CurrentUserOnly);
            // The mutex may belong to a simultaneous cold launch still starting WinUI.
            pipe.Connect(15000);
            using var deadline = new CancellationTokenSource(TimeSpan.FromSeconds(3));
            pipe.WriteAsync(BitConverter.GetBytes(payload.Length), deadline.Token).AsTask().GetAwaiter().GetResult();
            pipe.WriteAsync(payload, deadline.Token).AsTask().GetAwaiter().GetResult();
            byte[] ack = new byte[1];
            pipe.ReadExactlyAsync(ack, deadline.Token).AsTask().GetAwaiter().GetResult();
            return ack[0] == 1;
        }
        catch (Exception error) when (error is IOException or OperationCanceledException or TimeoutException or UnauthorizedAccessException)
        {
            return false;
        }
    }

    internal static async Task Listen(string pipeName, Func<PickerLaunch?, bool> received, CancellationToken lifetime)
    {
        try
        {
            while (!lifetime.IsCancellationRequested)
            {
                await using var pipe = new NamedPipeServerStream(pipeName, PipeDirection.InOut, 1,
                    PipeTransmissionMode.Byte, PipeOptions.Asynchronous | PipeOptions.CurrentUserOnly);
                await pipe.WaitForConnectionAsync(lifetime);
                using var deadline = CancellationTokenSource.CreateLinkedTokenSource(lifetime);
                deadline.CancelAfter(TimeSpan.FromSeconds(2));
                try
                {
                    var length = new byte[sizeof(int)];
                    await pipe.ReadExactlyAsync(length, deadline.Token);
                    int size = BitConverter.ToInt32(length);
                    if (size is <= 0 or > MaxRequest)
                        continue;
                    var payload = new byte[size];
                    await pipe.ReadExactlyAsync(payload, deadline.Token);
                    var request = JsonSerializer.Deserialize<PickerLaunch>(payload);
                    if (request is null or { Target.Length: > 0 })
                        await pipe.WriteAsync(new byte[] { received(request) ? (byte)1 : (byte)0 }, deadline.Token);
                }
                catch (Exception error) when (error is IOException or JsonException or OperationCanceledException) { }
            }
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException or OperationCanceledException) { }
    }
}
