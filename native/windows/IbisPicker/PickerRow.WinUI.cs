using Microsoft.UI.Xaml;

namespace IbisPicker;

public sealed partial record PickerRow
{
    public Visibility BylineVisibility => string.IsNullOrWhiteSpace(Byline) ? Visibility.Collapsed : Visibility.Visible;
    public Visibility SourceMarkVisibility => SourceMark is null ? Visibility.Collapsed : Visibility.Visible;
}
