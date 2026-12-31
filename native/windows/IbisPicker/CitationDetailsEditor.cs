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
    private readonly Grid pair = new()
    {
        ColumnSpacing = DesignTokens.GapGroup,
        ColumnDefinitions = { new ColumnDefinition(), new ColumnDefinition() },
        RowDefinitions = { new RowDefinition { Height = GridLength.Auto }, new RowDefinition { Height = GridLength.Auto } },
    };
    private double textScale = 1;
    private readonly Action<PickerDetailControl, LocatorTerm, PickerDetails> changed;
    private PickerDetails details;
    private bool showingForms;

    private readonly ulong place;
    private readonly string id;
    // What the fields showed at first and everything typed since.
    private readonly List<(PickerDetails Details, LocatorTerm Kind)> pending;
    private LocatorTerm kindTerm;
    internal bool Composing { get; private set; }
    private readonly TextBlock example = Themed.SecondaryText();
    internal StackPanel Content { get; } = new() { Spacing = DesignTokens.GapRelated };

    internal CitationDetailsEditor(ulong place, PickerReference reference, PickerRow? row, PickerLocator[] locators,
        bool showItemType, Action<FrameworkElement> trackText, Action<PickerDetailControl, LocatorTerm, PickerDetails> changed, Action composing)
    {
        this.place = place;
        id = reference.Id;
        details = reference.Details;
        kindTerm = reference.LocatorKind;
        pending = [(details, kindTerm)];
        this.changed = changed;

        var title = new TextBlock { Text = reference.Label, TextWrapping = TextWrapping.Wrap, MaxLines = 2,
            TextTrimming = TextTrimming.CharacterEllipsis,
            Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"] };
        AutomationProperties.SetHeadingLevel(title, AutomationHeadingLevel.Level2);
        ToolTipService.SetToolTip(title, reference.Label);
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
            trackText(type);
            kind.Children.Add(type);
            Content.Children.Add(kind);
        }

        locatorKind.ItemsSource = locators;
        locatorKind.SelectedItem = locators.FirstOrDefault(option => option.Term == reference.LocatorKind);
        AutomationProperties.SetName(locatorKind, SettingsDeclaration.Text("locatorType"));
        locatorValue.Text = details.Locator?.Value ?? "";
        SetLocatorName();
        var locator = new PickerFooter();
        locator.Children.Add(locatorKind);
        locator.Children.Add(locatorValue);
        Content.Children.Add(locator);

        before = TextField("before", "beforeExample", details.Prefix);
        after = TextField("after", "afterExample", details.Suffix);
        Grid.SetColumn(after, 1);
        pair.Children.Add(before);
        pair.Children.Add(after);
        Content.Children.Add(pair);
        form.Header = SettingsDeclaration.Text("showAs");
        AutomationProperties.SetName(form, (string)form.Header);
        example.TextWrapping = TextWrapping.Wrap;
        example.VerticalAlignment = VerticalAlignment.Bottom;
        example.Margin = new Thickness(0, 0, 0, DesignTokens.GapTight);
        Content.Children.Add(new PickerFooter { Children = { form, example } });
        foreach (var element in new FrameworkElement[] { title, locatorKind, locatorValue, before, after, form, example })
            trackText(element);
        before.Loaded += (_, _) => Reflow(textScale);
        pair.SizeChanged += (_, _) => Reflow(textScale);

        locatorKind.SelectionChanged += (_, _) =>
        {
            SetLocatorName();
            ChangeLocator(PickerDetailControl.LocatorKind);
        };
        Watch(locatorValue, () => ChangeLocator(PickerDetailControl.LocatorValue));
        Watch(before, () => Update(PickerDetailControl.Prefix, details with { Prefix = OptionalText(before.Text) }));
        Watch(after, () => Update(PickerDetailControl.Suffix, details with { Suffix = OptionalText(after.Text) }));

        void Watch(TextBox box, Action send)
        {
            box.TextCompositionStarted += (_, _) => { Composing = true; composing(); };
            box.TextCompositionEnded += (_, _) => { Composing = false; send(); };
            box.TextChanging += (_, _) => { if (!Composing) send(); };
        }
        form.SelectionChanged += (_, _) =>
        {
            if (!showingForms && form.SelectedItem is PickerForm choice)
                Update(PickerDetailControl.ShowAs, details with { Form = choice.Form == CitationForm.Normal ? null : choice.Form });
        };
    }

    /// <summary>Whether these fields still say what the scene says, or are ahead of it.</summary>
    internal bool Shows(ulong shown, PickerReference reference)
    {
        if (shown != place || reference.Id != id) return false;
        int at = pending.IndexOf((reference.Details, reference.LocatorKind));
        if (at < 0) return Composing;
        pending.RemoveRange(0, at);
        return true;
    }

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

    internal void FocusLocator()
    {
        // At the end of a long citation, reveal the other fields along with the caret.
        if (locatorValue.Focus(FocusState.Programmatic))
            Content.StartBringIntoView(new() { AnimationDesired = false });
    }

    internal void ShowForms(PickerForm[] choices, FormDetails? examples)
    {
        example.Text = examples?.Forms.FirstOrDefault(option => option.Form == (details.Form ?? CitationForm.Normal))?.Example ?? "";
        example.Visibility = example.Text.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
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

    internal void Reflow(double systemTextScale)
    {
        textScale = systemTextScale;
        if (pair.ActualWidth <= 0) return;
        // FontSize includes the picker preference. WinUI applies Windows text scaling at layout.
        const double fieldWidthInEms = 14;
        bool stack = pair.ActualWidth < 2 * fieldWidthInEms * before.FontSize * textScale + pair.ColumnSpacing;
        if (stack == (Grid.GetRow(after) == 1)) return;
        // Move the same editors to preserve caret, composition and engine tab order.
        pair.RowSpacing = stack ? DesignTokens.GapRelated : 0;
        Grid.SetColumnSpan(before, stack ? 2 : 1);
        Grid.SetColumnSpan(after, stack ? 2 : 1);
        Grid.SetColumn(after, stack ? 0 : 1);
        Grid.SetRow(after, stack ? 1 : 0);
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

    private void ChangeLocator(PickerDetailControl control)
    {
        if (locatorKind.SelectedItem is PickerLocator option)
            Update(control, details with { Locator = locatorValue.Text.Length == 0 ? null : new Locator(option.Term, locatorValue.Text) }, option.Term);
    }

    private void Update(PickerDetailControl control, PickerDetails next, LocatorTerm? term = null)
    {
        var kind = term ?? kindTerm;
        if (details == next && kind == kindTerm) return;
        details = next;
        kindTerm = kind;
        pending.Add((next, kind));
        changed(control, kind, next);
    }

    private static string? OptionalText(string text) => text.Length == 0 ? null : text;
}
