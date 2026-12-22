using System.IO.Pipes;
using System.Text.Json;

namespace IbisPicker;

internal sealed record PickerLaunch(string Target, string? Page = null, string? Find = null,
    bool Reference = false, bool PickerLink = false, string? LibraryFile = null)
{
    private const int MaxRequest = 64 * 1024;

    internal static PickerLaunch? Parse(string[] arguments)
    {
        if (arguments is [var link] && link.StartsWith("ibis:", StringComparison.OrdinalIgnoreCase))
            return new PickerLaunch(link, PickerLink: true);
        if (arguments is ["--reference", { Length: > 0 } id])
            return new PickerLaunch(id, Reference: true);
        if (arguments.Length < 2 || arguments[0] != "--preview" || string.IsNullOrWhiteSpace(arguments[1]))
            return null;
        string? page = null, find = null, library = null;
        for (int index = 2; index + 1 < arguments.Length; index += 2)
        {
            if (arguments[index] == "--page")
                page = arguments[index + 1];
            else if (arguments[index] == "--find")
                find = arguments[index + 1];
            else if (arguments[index] == "--file")
                library = arguments[index + 1];
        }

        string target = arguments[1];
        if (!Path.IsPathFullyQualified(target) && File.Exists(target))
            target = Path.GetFullPath(target);
        return new PickerLaunch(target, page, find, LibraryFile: library);
    }

    // A null request is an ordinary summon. Acknowledge only after UI dispatch accepts it.
    internal static bool Forward(string pipeName, PickerLaunch? request)
    {
        try
        {
            byte[] payload = JsonSerializer.SerializeToUtf8Bytes(request);
            if (payload.Length > MaxRequest)
                return false;
            using var pipe = new NamedPipeClientStream(".", pipeName, PipeDirection.InOut, PipeOptions.Asynchronous | PipeOptions.CurrentUserOnly);
            using var deadline = new CancellationTokenSource(TimeSpan.FromSeconds(3));
            pipe.Connect(2500);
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
