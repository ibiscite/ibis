namespace IbisPicker;

internal sealed record WinPreviewPoint(uint Page, int X, int Y);
internal sealed record WinPreviewRect(int Left, int Top, int Right, int Bottom);
internal sealed record WinPreviewPlace(uint Page, int Y = 0)
{
    internal static WinPreviewPlace From(PdfRenderPreviewPlace place) =>
        new(checked((uint)place.Page), checked((int)place.Y));
}

internal sealed record WinPreviewPage(uint Page, int Width, int Height, int Rotation,
    string Indicator, string Description, string CiteLabel);

internal sealed record WinPreviewDoc(object Connection, ulong Doc, string Identity, string HandleKey, string Title, string? Authors, string? Year,
    uint Pages, WinPreviewPage? First,
    PreviewWirePageChoices? Choose, ItemRef? Reference, PreviewWireAnchor Anchor,
    string? LinkLabel, string? Passage = null)
{
    internal WinPreviewPlace OpenAt => WinPreviewPlace.From(Anchor.Place);

    // Handles are scoped to a connection and survive reference metadata updates.
    internal bool SameHandle(WinPreviewDoc? other) =>
        other is not null && Doc == other.Doc && ReferenceEquals(Connection, other.Connection);

    internal WinPreviewDoc Linked(PreviewWireReplyLinked result) => this with
    {
        Title = result.Title, Authors = result.Authors, Year = result.Year,
        Reference = result.Reference,
        LinkLabel = null,
    };
}

public sealed partial record PreviewWireLinkDialog
{
    internal PreviewWireLinkRequest? Confirmation(string text, ulong turn, bool running, bool composing) =>
        !running && !composing && ConfirmEnabled && Query == text && Turn == turn
            ? new(new PreviewWireLinkCommandConfirm(), Doc, Turn) : null;
}
