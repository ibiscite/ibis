using System.Runtime.InteropServices.WindowsRuntime;
using Microsoft.UI.Xaml.Media.Imaging;

namespace IbisPicker;

internal sealed record WinPreviewTarget(string Kind, ItemRef? Item = null, string? Path = null, string? Key = null)
{
    internal static WinPreviewTarget Reference(ItemRef item) => new("item", Item: item);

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
    uint Pages, WinPreviewPage? First,
    string? RequestedMissing, ItemRef? Reference, PreviewWireAnchor Anchor, string? PeekOpenLabel, bool Zotero,
    string? LinkLabel, bool CiteEnabled)
{
    internal WinPreviewPlace OpenAt => PreviewEngine.Place(Anchor.Place);
}
internal sealed record WinPreviewShortcut(string Id, string Title, PickerKeyChord Key, string Label);
internal sealed record WinPreviewShortcuts(WinPreviewShortcut[] Shortcuts);
internal sealed record WinPreviewBookmark(string Title, uint Level, WinPreviewPlace Place);
internal sealed record WinPreviewOutline(WinPreviewBookmark[] Entries, bool Inferred);
internal sealed record WinPreviewHit(WinPreviewPlace Place, WinPreviewRect[] Rects, string Snippet);
internal sealed record WinPreviewFind(WinPreviewHit[] Hits, uint SearchedPages, bool Done);
internal sealed record WinPreviewRects(uint Page, WinPreviewRect[] Rects);
internal sealed record WinPreviewSelection(ulong Id, string Text, WinPreviewRects[] RectsByPage, string? From, string? To, uint? UnknownPage);
internal sealed class PreviewFailure(PreviewWireReplyFailure failure) : IOException(failure.Error)
{
    internal PreviewWireReplyFailure Failure { get; } = failure;
}

internal sealed class PreviewEngine(Func<Func<PickerEngine, Task>, Task> turn) : PreviewRequests
{
    protected override async Task<PreviewWireReply> Call<T>(EngineMethod<T, PreviewWireReply> method, T parameters,
        CancellationToken token)
    {
        PreviewWireReply? reply = null;
        PickerEngine? owner = null;
        await turn(async client =>
        {
            token.ThrowIfCancellationRequested();
            await client.EnsureSubscribedAsync(token);
            owner = client;
            reply = await client.CallAsync(method, parameters, CancellationToken.None);
        });
        if (reply is PreviewWireReplyStarted started && owner is { } connection)
        {
            var completion = connection.PreviewCompletion(started.Job);
            try
            {
                reply = await completion.WaitAsync(TimeSpan.FromSeconds(30), token);
            }
            catch (Exception error) when (error is OperationCanceledException or TimeoutException)
            {
                try
                {
                    // Cancel also retires an open or tile that crossed this request on the pipe.
                    await Empty(PreviewCancelAsync(new(started.Job), CancellationToken.None));
                    await completion.WaitAsync(TimeSpan.FromSeconds(5));
                }
                catch (Exception cleanup) when (PickerWindow.IsEngineError(cleanup) ||
                    cleanup is OperationCanceledException or TimeoutException) { }
                if (error is TimeoutException)
                    throw new IOException(SettingsDeclaration.Text("timedOut"), error);
                throw;
            }
            finally { connection.ForgetPreview(started.Job); }
        }
        static PreviewWireReply Keep(PreviewWireReply value) => value;
        return (reply ?? throw InvalidReply()).Match<PreviewWireReply>(
            onStarted: _ => throw InvalidReply(),
            onCancelled: _ => throw new OperationCanceledException(),
            onEmpty: Keep, onFailure: failure => throw new PreviewFailure(failure),
            onLink: Keep, onLinked: Keep, onOpen: Keep, onPage: Keep, onTile: Keep,
            onOutline: Keep, onHits: Keep, onText: Keep, onSelection: Keep,
            onEffect: Keep, onKeys: Keep, onWords: Keep);
    }

    private static IOException InvalidReply() => new(SettingsDeclaration.Text("invalidFrame"));

    internal static WinPreviewPlace Place(PdfRenderPreviewPlace place) => new(checked((uint)place.Page), checked((int)place.Y));
    private static WinPreviewPage Page(PreviewWirePageReply page) => new(checked((uint)page.Page),
        checked((int)page.Width), checked((int)page.Height), checked((int)page.Rotation), page.Label, page.Indicator, page.Description);
    internal static WinPreviewRect Rect(PdfRenderPreviewRect rect) => new(checked((int)rect.Left),
        checked((int)rect.Top), checked((int)rect.Right), checked((int)rect.Bottom));
    internal static WinPreviewHit Hit(PreviewWireHit hit) => new(Place(hit.Place), hit.Rects.Select(Rect).ToArray(), hit.Snippet);

    internal async Task<WinPreviewShortcuts> Keys(CancellationToken token) =>
        await PreviewKeysAsync(new(), token) is PreviewWireReplyKeys keys
            ? new(keys.Shortcuts.Select(key => new WinPreviewShortcut(key.Id, key.Title, key.Key, key.Label)).ToArray())
            : throw InvalidReply();

    internal async Task<PreviewWireReplyWords> Words(CancellationToken token) =>
        await PreviewWordsAsync(new(), token) is PreviewWireReplyWords words
            ? words
            : throw InvalidReply();

    internal async Task<WinPreviewDoc> Open(WinPreviewTarget target, string? printed, string? libraryFile,
        CancellationToken token, ulong? peek = null, PreviewWireAnchor? handoff = null)
    {
        PreviewWireTargetRequest source = target switch
        {
            { Item: { } item } => new PreviewWireTargetRequestItem(new ItemSelectorId(item)),
            { Path: { } path } => new PreviewWireTargetRequestFile(path),
            { Key: { } key } => new PreviewWireTargetRequestKey(key),
            _ => throw InvalidReply(),
        };
        if (await PreviewOpenAsync(new(source, LibraryFile: libraryFile, Printed: printed,
            Peek: peek, Handoff: handoff), token) is not PreviewWireReplyOpen { Value: not null } opened)
            throw InvalidReply();
        var doc = opened.Value;
        try
        {
            token.ThrowIfCancellationRequested();
            if (doc.Doc == 0 || doc.Pages == 0 || doc.Anchor is null || doc.Anchor.Place is null ||
                doc.Anchor.Place.Page == 0 || doc.Anchor.Place.Page > doc.Pages || doc.Pages > uint.MaxValue ||
                doc.Anchor.Hit is { } hit && hit.Place != doc.Anchor.Place)
                throw InvalidReply();
            return new(doc.Doc, doc.Identity, doc.Title, doc.Authors, doc.Year, checked((uint)doc.Pages),
                doc.First is { } first ? Page(first) : null, doc.RequestedMissing,
                doc.Reference, doc.Anchor, doc.PeekOpenLabel, doc.Zotero, doc.LinkLabel, doc.CiteEnabled);
        }
        catch
        {
            await Close(doc.Doc, CancellationToken.None);
            throw;
        }
    }

    internal async Task<WinPreviewPage> Page(ulong doc, uint page, CancellationToken token) =>
        await PreviewPageAsync(new(doc, page), token) is PreviewWireReplyPage { Value: not null } result
            ? Page(result.Value) : throw InvalidReply();

    internal async Task<WinPreviewOutline> Outline(ulong doc, CancellationToken token) =>
        await PreviewOutlineAsync(new(doc), token) is PreviewWireReplyOutline { Value: not null } result
            ? new(result.Value.Entries.Select(entry => new WinPreviewBookmark(entry.Title,
                checked((uint)entry.Level), Place(entry.Place))).ToArray(), result.Value.Inferred) : throw InvalidReply();

    internal async Task<PdfRenderPageText> Text(ulong doc, uint page, CancellationToken token) =>
        await PreviewTextAsync(new(doc, page), token) is PreviewWireReplyText { Value: not null } result
            ? result.Value : throw InvalidReply();

    internal async Task<WinPreviewFind> Find(ulong doc, string query, uint from, CancellationToken token,
        PreviewWireFindMode mode = PreviewWireFindMode.Text) =>
        await PreviewFindAsync(new(doc, mode, query, from), token) is PreviewWireReplyHits { Value: not null } result
            ? new(result.Value.Hits.Select(Hit).ToArray(), checked((uint)result.Value.SearchedPages), result.Value.Done)
            : throw InvalidReply();

    internal async Task<WinPreviewSelection> Select(ulong doc, WinPreviewPoint from, WinPreviewPoint to, bool region,
        CancellationToken token) =>
        await PreviewSelectAsync(new(doc, new(from.Page, from.X, from.Y),
            region ? PreviewWireSelectionMode.Region : PreviewWireSelectionMode.Text, new(to.Page, to.X, to.Y)),
            token) is PreviewWireReplySelection { Value: not null } result
            ? new(result.Value.Id, result.Value.Text, result.Value.RectsByPage.Select(rects =>
                new WinPreviewRects(checked((uint)rects.Page), rects.Rects.Select(Rect).ToArray())).ToArray(),
                result.Value.From, result.Value.To, checked((uint?)result.Value.UnknownPage)) : throw InvalidReply();

    internal async Task<PreviewWireEffect> Act(ulong doc, string action, uint? page, uint? fromPage, ulong? selection,
        CancellationToken token, string? note = null, PreviewWireReview? review = null) =>
        await ActionReply(doc, action, page, fromPage, selection, token, note, review) is PreviewWireReplyEffect result
            ? result.Value : throw InvalidReply();

    internal Task<PreviewWireReply> ActionReply(ulong doc, string action, uint? page, uint? fromPage, ulong? selection,
        CancellationToken token, string? note = null, PreviewWireReview? review = null) =>
        PreviewActAsync(new(PreviewWireActionConverter.Parse(action) ?? throw InvalidReply(),
            doc, FromPage: fromPage, Page: page, Selection: selection, Note: note, Review: review), token);

    internal Task<PreviewWireReply> Link(PreviewWireLinkRequest request) =>
        PreviewLinkAsync(request, CancellationToken.None);

    private static async Task Empty(Task<PreviewWireReply> reply)
    {
        if (await reply is not PreviewWireReplyEmpty)
            throw InvalidReply();
    }

    internal Task Place(ulong doc, WinPreviewPlace place, string? printed, CancellationToken token) =>
        Empty(PreviewPlaceAsync(new(doc, place.Page, printed, place.Y), token));

    internal Task Release(ulong doc, ulong lease) =>
        Empty(PreviewReleaseAsync(new(doc, lease), CancellationToken.None));

    internal Task Close(ulong doc, CancellationToken token) =>
        Empty(PreviewCloseAsync(new(doc), token));

    internal async Task<WriteableBitmap> Tile(ulong doc, uint page, uint scale, WinPreviewClip? clip, CancellationToken token, bool prefetch = false)
    {
        var region = clip is null ? null : new PdfRenderPixelRect(clip.Height, clip.Width, clip.X, clip.Y);
        if (await PreviewTileAsync(new(doc, page, scale, region, prefetch), token) is not PreviewWireReplyTile { Value: not null } result)
            throw InvalidReply();
        var tile = result.Value;
        try
        {
            token.ThrowIfCancellationRequested();
            if (string.IsNullOrEmpty(tile.Path) || tile.Lease == 0 || tile.Width is 0 or > 4096 || tile.Height is 0 or > 4096 || tile.Width * tile.Height > 4 * 1024 * 1024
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
            await Release(doc, tile.Lease);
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
