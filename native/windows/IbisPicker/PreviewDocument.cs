namespace IbisPicker;

/// A result belongs only to the drag that started it.
internal sealed class SelectionRead
{
    private int turn;
    internal bool Blocked { get; private set; }

    internal void Clear()
    {
        turn++;
        Blocked = false;
    }

    internal int Begin()
    {
        Blocked = true;
        return ++turn;
    }

    internal bool Finish(int started, bool failed = false)
    {
        if (started != turn) return false;
        Blocked = failed;
        return true;
    }
}

internal sealed record WinPreviewPlace(uint Page, int Y = 0)
{
    internal static WinPreviewPlace From(PdfRenderPreviewPlace place) =>
        new(checked((uint)place.Page), checked((int)place.Y));
}

internal sealed record WinPreviewPage(uint Page, int Width, int Height, int Rotation, string? Label, string? Through, string Short, string Indicator, string Description, string CiteLabel);
internal sealed record WinPreviewDoc(object Connection, ulong Doc, string Identity, string HandleKey, string Title, string? Authors, string? Year,
    uint Pages, WinPreviewPage? First,
    PreviewWirePageChoices? Choose, ItemRef? Reference, PreviewWireAnchor Anchor, string? PeekOpenLabel, bool Zotero,
    string? LinkLabel, bool CiteEnabled, string? Passage = null)
{
    internal WinPreviewPlace OpenAt => WinPreviewPlace.From(Anchor.Place);

    // Handles are scoped to a connection and survive reference metadata updates.
    internal bool SameHandle(WinPreviewDoc? other) =>
        other is not null && Doc == other.Doc && ReferenceEquals(Connection, other.Connection);

    internal WinPreviewDoc Linked(PreviewWireReplyLinked result) => this with
    {
        Title = result.Title, Authors = result.Authors, Year = result.Year,
        Reference = result.Reference, Zotero = result.Zotero,
        LinkLabel = null,
    };
}

public sealed partial record PreviewWireLinkDialog
{
    internal PreviewWireLinkRequest? Confirmation(string text, ulong turn, bool running, bool composing) =>
        !running && !composing && ConfirmEnabled && Query == text && Turn == turn
            ? new(new PreviewWireLinkCommandConfirm(), Doc, Turn) : null;
}
