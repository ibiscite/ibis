using System.IO.Pipes;
using System.Text.Json;

namespace IbisPicker;

internal sealed record PreviewLaunch(string Target, string? Page = null, string? Find = null)
{
    private const int MaxRequest = 64 * 1024;

    internal static PreviewLaunch? Parse(string[] arguments)
    {
        if (arguments.Length < 2 || arguments[0] != "--preview" || string.IsNullOrWhiteSpace(arguments[1]))
            return null;
        string? page = null, find = null;
        for (int index = 2; index + 1 < arguments.Length; index += 2)
        {
            if (arguments[index] == "--page")
                page = arguments[index + 1];
            else if (arguments[index] == "--find")
                find = arguments[index + 1];
        }

        string target = arguments[1];
        if (!Path.IsPathFullyQualified(target) && File.Exists(target))
            target = Path.GetFullPath(target);
        return new PreviewLaunch(target, page, find);
    }

    internal bool Forward(string pipeName)
    {
        try
        {
            byte[] payload = JsonSerializer.SerializeToUtf8Bytes(this);
            if (payload.Length > MaxRequest)
                return false;
            using var pipe = new NamedPipeClientStream(".", pipeName, PipeDirection.Out, PipeOptions.CurrentUserOnly);
            pipe.Connect(2500);
            pipe.Write(BitConverter.GetBytes(payload.Length));
            pipe.Write(payload);
            return true;
        }
        catch (Exception error) when (error is IOException or TimeoutException or UnauthorizedAccessException)
        {
            return false;
        }
    }

    internal static async Task Listen(string pipeName, Action<PreviewLaunch> received, CancellationToken lifetime)
    {
        try
        {
            while (!lifetime.IsCancellationRequested)
            {
                await using var pipe = new NamedPipeServerStream(pipeName, PipeDirection.In, 1,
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
                    if (JsonSerializer.Deserialize<PreviewLaunch>(payload) is { Target.Length: > 0 } request)
                        received(request);
                }
                catch (Exception error) when (error is IOException or JsonException or OperationCanceledException) { }
            }
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException or OperationCanceledException) { }
    }
}
