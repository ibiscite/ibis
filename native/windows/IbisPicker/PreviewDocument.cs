namespace IbisPicker;

internal sealed record WinPreviewPlace(uint Page, int Y = 0)
{
    internal static WinPreviewPlace From(PdfRenderPreviewPlace place) =>
        new(checked((uint)place.Page), checked((int)place.Y));
}

internal sealed record WinPreviewPage(uint Page, int Width, int Height, int Rotation, string? Label, string Indicator, string Description);
internal sealed record WinPreviewDoc(object Connection, ulong Doc, string Identity, string HandleKey, string Title, string? Authors, string? Year,
    uint Pages, WinPreviewPage? First,
    string? RequestedMissing, ItemRef? Reference, PreviewWireAnchor Anchor, string? PeekOpenLabel, bool Zotero,
    string? LinkLabel, bool CiteEnabled)
{
    internal WinPreviewPlace OpenAt => WinPreviewPlace.From(Anchor.Place);

    // Handles are scoped to a connection and survive reference metadata updates.
    internal bool SameHandle(WinPreviewDoc? other) =>
        other is not null && Doc == other.Doc && ReferenceEquals(Connection, other.Connection);

    internal WinPreviewDoc Linked(PreviewWireReplyLinked result) => this with
    {
        HandleKey = result.HandleKey,
        Title = result.Title, Authors = result.Authors, Year = result.Year,
        Reference = result.Reference, Zotero = result.Zotero,
        CiteEnabled = result.CiteEnabled, LinkLabel = null,
    };
}

public sealed partial record PreviewWireLinkDialog
{
    internal PreviewWireLinkRequest? Confirmation(string text, ulong turn, bool running, bool composing) =>
        !running && !composing && ConfirmEnabled && Query == text && Turn == turn
            ? new(new PreviewWireLinkCommandConfirm(), Doc, Turn) : null;
}
