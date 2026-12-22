namespace IbisPicker;

internal static class CommandGlyphs
{
    /// <summary>What a reference is, in Segoe Fluent glyphs, matching the Mac's SF Symbols for the same kinds.</summary>
    internal static string ForType(PickerRowKind kind, string? itemType) => (kind, itemType) switch
    {
        (PickerRowKind.Article, _) => "\uE8A5",
        (PickerRowKind.Book, _) => "\uE82D",
        (PickerRowKind.Chapter, _) => "\uE736",
        (PickerRowKind.Thesis, _) => "\uE7BE",
        (PickerRowKind.Web, _) => "\uE774",
        (PickerRowKind.Report, _) => "\uE9F9",
        (_, "motion_picture" or "broadcast") => "\uE714",
        (_, "song") => "\uE8D6",
        (_, "software") => "\uE943",
        _ => "\uE7C3",
    };
}
