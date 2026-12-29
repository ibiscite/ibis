namespace IbisPicker;

internal sealed record WinPreviewPoint(uint Page, int X, int Y);
internal sealed record WinPreviewRect(int Left, int Top, int Right, int Bottom);
internal sealed record WinPreviewRects(uint Page, WinPreviewRect[] Rects);
internal sealed record WinPreviewSelection(ulong Id, string Text, WinPreviewRects[] RectsByPage, string Pages);

internal sealed class ReaderSelection
{
    // Only a cleared selection lets Share send the document. Each read belongs to one gesture.
    internal int Turn { get; private set; }
    internal Task<WinPreviewSelection?>? Reading { get; private set; }
    private CancellationTokenSource? review;
    internal CancellationToken ReviewToken => (review ??= new()).Token;
    private uint first, last;
    private bool region;

    internal bool OnPage(uint page) => Reading is not null && first <= page && page <= last;

    internal PreviewWirePassage Kind => Reading switch
    {
        null => PreviewWirePassage.None,
        { IsCompleted: true } read when !read.IsCompletedSuccessfully || read.Result is null => PreviewWirePassage.Refused,
        { IsCompleted: true } read when string.IsNullOrWhiteSpace(read.Result!.Text) => PreviewWirePassage.Area,
        { IsCompleted: false } when region => PreviewWirePassage.Area,
        _ => PreviewWirePassage.Text,
    };

    internal void Clear()
    {
        Turn++;
        Reading = null;
        review?.Cancel();
        review?.Dispose();
        review = null;
    }

    internal void Start(WinPreviewPoint from, WinPreviewPoint to, PreviewWireSelectionMode mode,
        Func<Task<WinPreviewSelection?>> read)
    {
        Clear();
        if (mode is PreviewWireSelectionMode.Word or PreviewWireSelectionMode.Line ||
            from.Page != to.Page || Math.Abs(from.X - to.X) + Math.Abs(from.Y - to.Y) >= 3000)
        {
            first = Math.Min(from.Page, to.Page);
            last = Math.Max(from.Page, to.Page);
            region = mode == PreviewWireSelectionMode.Region;
            Reading = Read();
        }

        async Task<WinPreviewSelection?> Read()
        {
            var selected = await read();
            return mode == PreviewWireSelectionMode.Region || !string.IsNullOrWhiteSpace(selected?.Text)
                ? selected : null;
        }
    }

    internal async Task<(bool Ready, ulong? Id)> ForAction()
    {
        if (Reading is not { } reading) return (true, null);
        int turn = Turn;
        var selected = await reading;
        return (turn == Turn && selected is not null, selected?.Id);
    }
}

internal sealed record WinPreviewPlace(uint Page, int Y = 0)
{
    internal static WinPreviewPlace From(PdfRenderPreviewPlace place) =>
        new(checked((uint)place.Page), checked((int)place.Y));
}

internal sealed record WinPreviewPage(uint Page, int Width, int Height, int Rotation, string? Label, string? Through, string Short, string Indicator, string Description, string CiteLabel, PreviewWireCommand[] Menu, PickerReaderPage? Reader = null)
{
    internal PickerReaderPage? ForPicker(ItemRef? item, uint current) =>
        Reader is { } page && page.Item == item && page.Page == Page && Page == current ? page : null;
}
internal sealed record WinPreviewDoc(object Connection, ulong Doc, string Identity, string HandleKey, string Title, string? Authors, string? Year,
    uint Pages, WinPreviewPage? First,
    PreviewWirePageChoices? Choose, ItemRef? Reference, PreviewWireAnchor Anchor, PreviewWireCommand[] Menu,
    string? LinkLabel, string? Passage = null)
{
    internal WinPreviewPlace OpenAt => WinPreviewPlace.From(Anchor.Place);

    internal bool Offers(PreviewWireAction action) => Menu.Any(command => command.Action == action);

    // Handles are scoped to a connection and survive reference metadata updates.
    internal bool SameHandle(WinPreviewDoc? other) =>
        other is not null && Doc == other.Doc && ReferenceEquals(Connection, other.Connection);

    internal WinPreviewDoc Linked(PreviewWireReplyLinked result) => this with
    {
        Title = result.Title, Authors = result.Authors, Year = result.Year,
        Reference = result.Reference, Menu = result.Menu,
        LinkLabel = null,
    };
}

public sealed partial record PreviewWireLinkDialog
{
    internal PreviewWireLinkRequest? Confirmation(string text, ulong turn, bool running, bool composing) =>
        !running && !composing && ConfirmEnabled && Query == text && Turn == turn
            ? new(new PreviewWireLinkCommandConfirm(), Doc, Turn) : null;
}
