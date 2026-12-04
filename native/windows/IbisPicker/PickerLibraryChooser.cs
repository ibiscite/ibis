namespace IbisPicker;

internal sealed record PickerLibraryChooser(LibraryChoice Choice, bool FinishDelivery)
{
    internal static LibraryChoice[] Choices(PickerPreviewResult? preview) =>
        preview?.Alternative is { Outcome: CitationAlternativeKind.ChooseLibrary } alternative
            ? alternative.Choices
            : [];

    internal int Move(int selected, int step)
    {
        int count = Choice.Candidates.Length;
        int start = selected < 0 && step < 0 ? count : selected;
        for (int index = start + step; index >= 0 && index < count; index += step)
            if (Selection(index) is not null)
                return index;
        return selected;
    }

    internal PickerIntentSelectSource? Selection(int index)
    {
        if (index < 0 || index >= Choice.Candidates.Length)
            return null;

        var output = Choice.Candidates[index];
        return CanSelect(output)
            ? new PickerIntentSelectSource(Choice.Item, new RowSelection(output.Candidate.RecordId, Choice.Revision))
            : null;
    }

    internal static bool CanSelect(CandidateOutput output) => output is { Text.Length: > 0, Refusal: null };

    internal PickerIntentCancelSource Cancel() => new();
}
