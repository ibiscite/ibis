using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;

namespace IbisPicker;

/// <summary>The native fields for one entry, retaining text as typed while the engine replies.</summary>
internal sealed class CitationDetailsEditor
{
    private readonly ComboBox locatorKind = new() { DisplayMemberPath = nameof(PickerLocator.Name) };
    private readonly TextBox locatorValue = new() { MinWidth = 110 };
    private readonly ComboBox form = new() { DisplayMemberPath = nameof(PickerForm.Name), Visibility = Visibility.Collapsed };
    private readonly TextBox before;
    private readonly TextBox after;
    private readonly Action<PickerDetails> changed;
    private PickerDetails details;
    private bool showingForms;

    private readonly ulong place;
    private readonly string id;
    // What the fields showed at first and everything typed since.
    private readonly HashSet<PickerDetails> known;
    internal StackPanel Content { get; } = new() { Width = 300, Spacing = DesignTokens.GapRelated };

    internal CitationDetailsEditor(ulong place, PickerReference reference, PickerRow? row, PickerLocator[] locators,
        bool showItemType, Action<PickerDetails> changed)
    {
        this.place = place;
        id = reference.Id;
        details = reference.Details;
        known = [details];
        this.changed = changed;

        var title = new TextBlock { Text = reference.Label, TextWrapping = TextWrapping.Wrap, MaxLines = 2 };
        AutomationProperties.SetHeadingLevel(title, AutomationHeadingLevel.Level2);
        Content.Children.Add(title);
        if (row is not null)
        {
            var kind = new StackPanel { Orientation = Orientation.Horizontal, Spacing = DesignTokens.GapTight };
            if (showItemType)
            {
                var icon = new FontIcon { Glyph = CommandGlyphs.ForType(row.Kind, row.ItemType), FontSize = DesignTokens.IconControl };
                AutomationProperties.SetAccessibilityView(icon, AccessibilityView.Raw);
                kind.Children.Add(icon);
            }
            var type = Themed.SecondaryText("CaptionTextBlockStyle");
            type.Text = row.KindLabel;
            kind.Children.Add(type);
            Content.Children.Add(kind);
        }

        locatorKind.ItemsSource = locators;
        locatorKind.SelectedItem = locators.FirstOrDefault(option => option.Term == reference.LocatorKind);
        AutomationProperties.SetName(locatorKind, SettingsDeclaration.Text("locatorType"));
        locatorValue.Text = details.Locator?.Value ?? "";
        SetLocatorName();
        var locator = new StackPanel { Orientation = Orientation.Horizontal, Spacing = DesignTokens.GapRelated };
        locator.Children.Add(locatorKind);
        locator.Children.Add(locatorValue);
        Content.Children.Add(locator);

        before = TextField("before", "beforeExample", details.Prefix);
        after = TextField("after", "afterExample", details.Suffix);
        Content.Children.Add(before);
        Content.Children.Add(after);
        form.Header = SettingsDeclaration.Text("showAs");
        AutomationProperties.SetName(form, (string)form.Header);
        Content.Children.Add(form);

        locatorKind.SelectionChanged += (_, _) =>
        {
            SetLocatorName();
            ChangeLocator();
        };
        locatorValue.TextChanged += (_, _) => ChangeLocator();
        before.TextChanged += (_, _) => Update(details with { Prefix = OptionalText(before.Text) });
        after.TextChanged += (_, _) => Update(details with { Suffix = OptionalText(after.Text) });
        form.SelectionChanged += (_, _) =>
        {
            if (!showingForms && form.SelectedItem is PickerForm choice)
                Update(details with { Form = choice.Form == CitationForm.Normal ? null : choice.Form });
        };
    }

    /// <summary>Whether these fields still say what the scene says, or are ahead of it.</summary>
    internal bool Shows(ulong shown, PickerReference reference) =>
        shown == place && reference.Id == id && known.Contains(reference.Details);

    internal bool Tab(Control origin, PickerDetailControl[] order, bool backwards, Func<bool> close)
    {
        Control Field(PickerDetailControl field) => field switch
        {
            PickerDetailControl.LocatorKind => locatorKind,
            PickerDetailControl.LocatorValue => locatorValue,
            PickerDetailControl.Prefix => before,
            PickerDetailControl.Suffix => after,
            PickerDetailControl.ShowAs => form,
            _ => throw new ArgumentOutOfRangeException(nameof(field)),
        };
        var fields = order.Select(Field).Where(field => field.Visibility == Visibility.Visible).ToArray();
        int current = Array.IndexOf(fields, origin);
        if (current < 0 || origin is ComboBox { IsDropDownOpen: true })
            return false;
        int next = current + (backwards ? -1 : 1);
        return next < 0 || next >= fields.Length ? close() : fields[next].Focus(FocusState.Keyboard);
    }

    internal void FocusLocator() => locatorValue.Focus(FocusState.Programmatic);

    internal void ShowForms(PickerForm[] choices)
    {
        if (form.ItemsSource is PickerForm[] shown && shown.SequenceEqual(choices))
            return;

        showingForms = true;
        form.ItemsSource = choices;
        form.SelectedItem = choices.FirstOrDefault(choice => choice.Form == (details.Form ?? CitationForm.Normal));
        if (choices.Length <= 1 && form.FocusState != FocusState.Unfocused)
            FocusLocator();
        form.Visibility = choices.Length > 1 ? Visibility.Visible : Visibility.Collapsed;
        showingForms = false;
    }

    private static TextBox TextField(string label, string example, string? text)
    {
        var field = new TextBox
        {
            Header = SettingsDeclaration.Text(label),
            PlaceholderText = SettingsDeclaration.Text(example),
            Text = text ?? "",
        };
        AutomationProperties.SetName(field, (string)field.Header);
        return field;
    }

    private void SetLocatorName()
    {
        if (locatorKind.SelectedItem is PickerLocator option)
        {
            locatorValue.PlaceholderText = option.Name;
            AutomationProperties.SetName(locatorValue, option.Name);
        }
    }

    private void ChangeLocator()
    {
        if (locatorKind.SelectedItem is PickerLocator option)
            Update(details with { Locator = locatorValue.Text.Length == 0 ? null : new Locator(option.Term, locatorValue.Text) });
    }

    private void Update(PickerDetails next)
    {
        if (details == next)
            return;
        details = next;
        known.Add(next);
        changed(next);
    }

    private static string? OptionalText(string text) => text.Length == 0 ? null : text;
}
