using System.Runtime.InteropServices.WindowsRuntime;
using System.Text.Json;
using System.Text.Json.Serialization;
using System.Text.Json.Serialization.Metadata;
using Microsoft.UI.Xaml.Media.Imaging;

namespace IbisPicker;

internal sealed record WinPreviewItem(string By, ItemRef Value);
internal sealed record WinPreviewTarget(string Kind, WinPreviewItem? Item = null, string? Path = null, string? Key = null)
{
    internal static WinPreviewTarget Reference(ItemRef item) => new("item", Item: new("id", item));

    internal static WinPreviewTarget Argument(string value) =>
        PathIsAbsolute(value) ? new("file", Path: value) : new("key", Key: value);

    private static bool PathIsAbsolute(string value) => System.IO.Path.IsPathFullyQualified(value);
}

internal sealed record WinPreviewPlace(uint Page, int Y = 0);
internal sealed record WinPreviewRect(int Left, int Top, int Right, int Bottom);
internal sealed record WinPreviewClip(uint X, uint Y, uint Width, uint Height);
internal sealed record WinPreviewPoint(uint Page, int X, int Y);
internal sealed record WinPreviewPage(uint Page, int Width, int Height, int Rotation, string? Label, string Indicator, string Description);
internal sealed record WinPreviewDoc(ulong Doc, string Identity, string Title, string? Authors, string? Year,
    uint Pages, WinPreviewPage? First, WinPreviewPlace OpenAt, string? Error,
    string? RequestedMissing, string? RecoveryUri, ItemRef? Reference);
internal sealed record WinPreviewTile(string Path, uint X, uint Y, uint Width, uint Height, ulong Lease);
internal sealed record WinPreviewText(string Text);
internal sealed record WinPreviewShortcut(string Id, string Title, PickerKeyChord Key, string Label);
internal sealed record WinPreviewShortcuts(WinPreviewShortcut[] Shortcuts);
internal sealed record WinPreviewWord(string Id, string Text);
internal sealed record WinPreviewWords(WinPreviewWord[] Words);
internal sealed record WinPreviewBookmark(string Title, uint Level, WinPreviewPlace Place);
internal sealed record WinPreviewOutline(WinPreviewBookmark[] Entries, bool Inferred);
internal sealed record WinPreviewHit(WinPreviewPlace Place, WinPreviewRect[] Rects, string Snippet);
internal sealed record WinPreviewFind(WinPreviewHit[] Hits, uint SearchedPages, bool Done);
internal sealed record WinPreviewRects(uint Page, WinPreviewRect[] Rects);
internal sealed record WinPreviewSelection(ulong Id, string Text, WinPreviewRects[] RectsByPage, string? From, string? To, uint? UnknownPage);
internal sealed record WinPreviewEffect(string Kind, string? Text, string? Html, string? Rtf, string? Path,
    string? Uri, uint? Page, string? Name);

internal sealed class PreviewEngine(Func<Func<PickerEngine, Task>, Task> turn)
{
    private static readonly JsonSerializerOptions Wire = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.SnakeCaseLower,
        DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull,
        TypeInfoResolver = new DefaultJsonTypeInfoResolver(),
    };

    private static readonly JsonTypeInfo<JsonElement> FrameType = (JsonTypeInfo<JsonElement>)Wire.GetTypeInfo(typeof(JsonElement));

    private async Task<JsonElement> Frame(string method, object parameters, CancellationToken token, int deadline)
    {
        JsonElement reply = default;
        await turn(async client =>
        {
            // A cancelled view must not interrupt a frame on the picker's ordered connection.
            token.ThrowIfCancellationRequested();
            var rpc = new EngineMethod<JsonElement, JsonElement>($"preview/{method}", false, deadline, FrameType, FrameType);
            reply = await client.CallAsync(rpc, JsonSerializer.SerializeToElement(parameters, Wire), CancellationToken.None);
        });
        return reply;
    }

    private async Task<TReply> Call<TReply>(string method, object parameters, CancellationToken token, int deadline = 10000)
    {
        ulong? job = null;
        try
        {
            var reply = await Frame(method, parameters, token, deadline);
            while (reply.ValueKind == JsonValueKind.Object && reply.TryGetProperty("pending", out var pending) && pending.ValueKind == JsonValueKind.Number)
            {
                job = pending.GetUInt64();
                await Task.Delay(20, token);
                reply = await Frame("poll", new { job }, token, 10000);
            }
            return reply.Deserialize<TReply>(Wire) ?? throw new IOException(SettingsDeclaration.Text("requestFailed"));
        }
        catch (OperationCanceledException) when (job is not null)
        {
            try { await Frame("cancel", new { job }, CancellationToken.None, 10000); }
            catch (Exception error) when (PickerWindow.IsEngineError(error)) { }
            throw;
        }
    }

    internal Task<WinPreviewShortcuts> Keys(CancellationToken token) =>
        Call<WinPreviewShortcuts>("keys", new { }, token);

    internal Task<WinPreviewWords> Words(CancellationToken token) =>
        Call<WinPreviewWords>("words", new { }, token);

    internal Task<WinPreviewDoc> Open(WinPreviewTarget target, string? printed, string? libraryFile, CancellationToken token) =>
        Call<WinPreviewDoc>("open", new { target, printed, libraryFile }, token, 20000);

    internal Task<WinPreviewPage> Page(ulong doc, uint page, CancellationToken token) =>
        Call<WinPreviewPage>("page", new { doc, page }, token);

    internal Task<WinPreviewOutline> Outline(ulong doc, CancellationToken token) =>
        Call<WinPreviewOutline>("outline", new { doc }, token);

    internal Task<WinPreviewText> Text(ulong doc, uint page, CancellationToken token) =>
        Call<WinPreviewText>("text", new { doc, page }, token);

    internal Task<WinPreviewFind> Find(ulong doc, string query, uint from, CancellationToken token) =>
        Call<WinPreviewFind>("find", new { doc, query, from }, token);

    internal Task<WinPreviewSelection> Select(ulong doc, WinPreviewPoint from, WinPreviewPoint to, bool region, CancellationToken token) =>
        Call<WinPreviewSelection>("select", new { doc, from, to, mode = region ? "region" : "text" }, token);

    internal Task<WinPreviewEffect> Act(ulong doc, string action, uint? page, uint? fromPage, ulong? selection,
        CancellationToken token) =>
        Call<WinPreviewEffect>("act", new { doc, action, page, fromPage, selection }, token);

    internal Task Place(ulong doc, WinPreviewPlace place, string? printed, CancellationToken token) =>
        Call<JsonElement>("place", new { doc, place.Page, place.Y, printed }, token);

    internal Task Close(ulong doc, CancellationToken token) =>
        Call<JsonElement>("close", new { doc }, token);

    internal async Task<WriteableBitmap> Tile(ulong doc, uint page, uint scale, WinPreviewClip? clip, CancellationToken token, bool prefetch = false)
    {
        var tile = await Call<WinPreviewTile>("tile", new { doc, page, scale, clip, prefetch }, token);
        try
        {
            if (tile.Width is 0 or > 4096 || tile.Height is 0 or > 4096 || tile.Width * tile.Height > 4 * 1024 * 1024
                || clip is not null && (tile.X != clip.X || tile.Y != clip.Y || tile.Width != clip.Width || tile.Height != clip.Height))
                throw new IOException();
            int length = checked((int)(tile.Width * tile.Height * 4));
            await using var file = File.OpenRead(tile.Path);
            if (file.Length != length)
                throw new IOException();
            var buffer = new byte[length];
            await file.ReadExactlyAsync(buffer, token);
            var bitmap = new WriteableBitmap((int)tile.Width, (int)tile.Height);
            using var pixels = bitmap.PixelBuffer.AsStream();
            pixels.Write(buffer);
            bitmap.Invalidate();
            return bitmap;
        }
        finally
        {
            await Call<JsonElement>("release", new { doc, tile.Lease }, CancellationToken.None);
        }
    }
}

/// <summary>A reader opened outside the picker owns its ordered connection.</summary>
internal sealed class PreviewConnection : IDisposable
{
    private readonly PickerEngine client = new(Path.Combine(AppContext.BaseDirectory, "ibis.exe"), useDaemon: true,
        interfaceLanguage: SettingsDeclaration.Language);
    private readonly SemaphoreSlim frames = new(1);
    private bool closed;

    internal async Task Turn(Func<PickerEngine, Task> frame)
    {
        await frames.WaitAsync();
        try
        {
            if (closed)
                throw new OperationCanceledException();
            await frame(client);
        }
        finally { frames.Release(); }
    }

    public void Dispose()
    {
        closed = true;
        client.Dispose();
    }
}
