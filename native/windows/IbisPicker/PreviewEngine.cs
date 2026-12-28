using System.Runtime.InteropServices.WindowsRuntime;
using Microsoft.UI.Xaml.Media.Imaging;

namespace IbisPicker;

internal sealed record WinPreviewTarget(string Kind, ItemRef? Item = null, string? Path = null, string? Key = null,
    DesktopQuotes.Claim? Quote = null)
{
    internal static WinPreviewTarget Reference(ItemRef item) => new("item", Item: item);

    internal static WinPreviewTarget Argument(string value) =>
        PathIsAbsolute(value) ? new("file", Path: value) : new("key", Key: value);

    // Claimed once like a quotation offer, so it is never retried or listed as recent.
    internal static WinPreviewTarget Evidence(string ticket) => new("quote", Quote: new("", ticket));

    private static bool PathIsAbsolute(string value) => System.IO.Path.IsPathFullyQualified(value);
}

internal sealed record WinPreviewClip(uint X, uint Y, uint Width, uint Height);
internal sealed record WinPreviewShortcut(string Id, string Title, PickerKeyChord Key, string Label);
internal sealed record WinPreviewShortcuts(WinPreviewShortcut[] Shortcuts, PreviewWireCommand[] Commands);
internal sealed record WinPreviewBookmark(string Title, uint Level, WinPreviewPlace Place);
internal sealed record WinPreviewOutline(WinPreviewBookmark[] Entries, bool Inferred);
internal sealed record WinPreviewHit(WinPreviewPlace Place, WinPreviewRect[] Rects, string Snippet);
internal sealed record WinPreviewFind(WinPreviewHit[] Hits, uint SearchedPages, bool Done, bool Review, string? Notice);
internal sealed class PreviewFailure(PreviewWireReplyFailure failure) : IOException(failure.Message)
{
    internal PreviewWireReplyFailure Failure { get; } = failure;
}

internal class PreviewEngine(Func<Func<PickerEngine, Task>, Task> turn) : PreviewRequests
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
                reply = await completion.WaitAsync(TimeSpan.FromSeconds((double)(started.WaitSeconds ?? 30)), token);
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
            onOutline: Keep, onHits: Keep, onGoTo: Keep, onText: Keep, onHighlights: Keep, onSelection: Keep, onParallel: Keep,
            onCitation: Keep, onEffect: Keep, onKeys: Keep, onWords: Keep);
    }

    private static IOException InvalidReply() => new(SettingsDeclaration.Text("invalidFrame"));

    internal static WinPreviewPlace Place(PdfRenderPreviewPlace place) => WinPreviewPlace.From(place);
    internal static WinPreviewPage Page(PreviewWirePageReply page) => new(checked((uint)page.Page),
        checked((int)page.Width), checked((int)page.Height), checked((int)page.Rotation), page.Label, page.Through, page.Short, page.Indicator, page.Description, page.CiteLabel, page.Adds, page.Reader);
    internal static WinPreviewRect Rect(PdfRenderPreviewRect rect) => new(checked((int)rect.Left),
        checked((int)rect.Top), checked((int)rect.Right), checked((int)rect.Bottom));
    internal static WinPreviewHit Hit(PreviewWireHit hit) => new(Place(hit.Place), hit.Rects.Select(Rect).ToArray(), hit.Snippet);

    internal async Task<WinPreviewShortcuts> Keys(CancellationToken token) =>
        await PreviewKeysAsync(new(), token) is PreviewWireReplyKeys keys
            ? new(keys.Shortcuts.Select(key => new WinPreviewShortcut(key.Id, key.Title, key.Key, key.Label)).ToArray(),
                keys.Commands)
            : throw InvalidReply();

    internal async Task<PreviewWireReplyWords> Words(CancellationToken token) =>
        await PreviewWordsAsync(new(), token) is PreviewWireReplyWords words
            ? words
            : throw InvalidReply();

    internal async Task<WinPreviewDoc> Open(WinPreviewTarget target, string? printed, string? libraryFile,
        CancellationToken token, ulong? peek = null, PreviewWireAnchor? handoff = null,
        string? words = null)
    {
        PreviewWireOpenRequest request;
        if (target.Quote is { } quote)
        {
            request = quote.TakeRequest() ?? throw InvalidReply();
        }
        else
        {
            PreviewWireTargetRequest source = target switch
            {
                { Item: { } item } => new PreviewWireTargetRequestItem(new ItemSelectorId(item)),
                { Path: { } path } => new PreviewWireTargetRequestFile(path),
                { Key: { } key } => new PreviewWireTargetRequestKey(key),
                _ => throw InvalidReply(),
            };
            request = new(source, LibraryFile: libraryFile, Printed: printed, Peek: peek, Handoff: handoff, Words: words);
        }
        if (await PreviewOpenAsync(request, token) is not PreviewWireReplyOpen { Value: not null } opened)
            throw InvalidReply();
        var doc = opened.Value;
        try
        {
            token.ThrowIfCancellationRequested();
            if (doc.Doc == 0 || doc.Pages == 0 || doc.Anchor is null || doc.Anchor.Place is null ||
                doc.Anchor.Place.Page == 0 || doc.Anchor.Place.Page > doc.Pages || doc.Pages > uint.MaxValue ||
                doc.Anchor.Hit is { } hit && hit.Place != doc.Anchor.Place)
                throw InvalidReply();
            return new(this, doc.Doc, doc.Identity, doc.HandleKey, doc.Title, doc.Authors, doc.Year, checked((uint)doc.Pages),
                doc.First is { } first ? Page(first) : null, doc.Choose,
                doc.Reference, doc.Anchor, doc.PeekOpenLabel, doc.Zotero, doc.LinkLabel, doc.CiteEnabled, doc.Passage);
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

    /// Where to draw what was marked in Zotero. Ibis only shows it.
    internal async Task<PreviewWireHighlight[]> Highlights(ulong doc, CancellationToken token) =>
        await PreviewHighlightsAsync(new(doc), token) is PreviewWireReplyHighlights { Value: not null } result
            ? result.Value.Highlights : throw InvalidReply();

    internal async Task<PdfRenderPageText> Text(ulong doc, uint page, CancellationToken token) =>
        await PreviewTextAsync(new(doc, page), token) is PreviewWireReplyText { Value: not null } result
            ? result.Value : throw InvalidReply();

    internal async Task<WinPreviewFind> Find(ulong doc, string query, uint from, CancellationToken token) =>
        await PreviewFindAsync(new(doc, query, from), token) is PreviewWireReplyHits { Value: not null } result
            ? new(result.Value.Hits.Select(Hit).ToArray(), checked((uint)result.Value.SearchedPages), result.Value.Done,
                result.Value.Review, result.Value.Notice ?? result.Value.Incomplete)
            : throw InvalidReply();

    internal async Task<PreviewWireGoTo> GoTo(ulong doc, string printed, CancellationToken token) =>
        await PreviewGoToAsync(new(doc, printed), token) is PreviewWireReplyGoTo { Value: not null } result
            ? result.Value : throw InvalidReply();

    /// Null means the requested selection couldn't be read.
    internal async Task<WinPreviewSelection?> Select(ulong doc, WinPreviewPoint from, WinPreviewPoint to,
        PreviewWireSelectionMode mode, CancellationToken token) =>
        await PreviewSelectAsync(new(doc, new(from.Page, from.X, from.Y), mode, new(to.Page, to.X, to.Y)), token) switch
        {
            PreviewWireReplySelection { Value: { } value } => new(value.Id, value.Text, value.RectsByPage.Select(rects =>
                new WinPreviewRects(checked((uint)rects.Page), rects.Rects.Select(Rect).ToArray())).ToArray(),
                value.Pages),
            PreviewWireReplyEmpty => null,
            _ => throw InvalidReply(),
        };

    internal async Task<PreviewWireEffect> Act(ulong doc, string action, uint? page, PreviewWirePageField? pages, ulong? selection,
        CancellationToken token) =>
        await ActionReply(doc, action, page, pages, selection, token) is PreviewWireReplyEffect result
            ? result.Value : throw InvalidReply();

    internal Task<PreviewWireReply> ActionReply(ulong doc, string action, uint? page, PreviewWirePageField? pages, ulong? selection,
        CancellationToken token, bool? preview = null, string? revision = null, string? original = null) =>
        PreviewActAsync(new(PreviewWireActionConverter.Parse(action) ?? throw InvalidReply(),
            doc, Original: original, Page: page, Pages: pages, Preview: preview, Revision: revision, Selection: selection), token);

    internal Task<PreviewWireReply> Link(PreviewWireLinkRequest request) =>
        PreviewLinkAsync(request, CancellationToken.None);

    private static async Task Empty(Task<PreviewWireReply> reply)
    {
        if (await reply is not PreviewWireReplyEmpty)
            throw InvalidReply();
    }

    internal Task Place(ulong doc, WinPreviewPlace place, CancellationToken token) =>
        Empty(PreviewPlaceAsync(new(doc, place.Page, place.Y), token));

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
    private readonly PickerEngine client = SettingsDeclaration.OpenEngine();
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
