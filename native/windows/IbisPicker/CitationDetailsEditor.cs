using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.System;

namespace IbisPicker;

/// <summary>The native fields for one entry, retaining text as typed while the engine replies.</summary>
internal sealed class CitationDetailsEditor
{
    private readonly ComboBox locatorKind = new() { DisplayMemberPath = nameof(PickerLocator.Name) };
    private readonly TextBox locatorValue = new() { MinWidth = 110 };
    private readonly ComboBox form = new() { DisplayMemberPath = nameof(PickerForm.Name), Visibility = Visibility.Collapsed };
    private readonly Action<PickerDetails> changed;
    private PickerDetails details;
    private bool showingForms;

    internal ItemRef Item { get; }
    internal ulong? Occurrence { get; }
    internal StackPanel Content { get; } = new() { Width = 300, Spacing = DesignTokens.GapRelated };

    internal CitationDetailsEditor(PickerEntry entry, PickerLocator[] locators, Action<PickerDetails> changed, Action close)
    {
        Item = entry.Row.Id;
        Occurrence = entry.Occurrence;
        details = entry.Details;
        this.changed = changed;

        var title = new TextBlock { Text = entry.Row.Title, TextWrapping = TextWrapping.Wrap, MaxLines = 2 };
        AutomationProperties.SetHeadingLevel(title, AutomationHeadingLevel.Level2);
        Content.Children.Add(title);

        locatorKind.ItemsSource = locators;
        locatorKind.SelectedItem = locators.FirstOrDefault(option => option.Term == (details.Locator?.Term ?? LocatorTerm.Page));
        AutomationProperties.SetName(locatorKind, SettingsDeclaration.Text("locatorType"));
        locatorValue.Text = details.Locator?.Value ?? "";
        SetLocatorName();
        var locator = new StackPanel { Orientation = Orientation.Horizontal, Spacing = DesignTokens.GapRelated };
        locator.Children.Add(locatorKind);
        locator.Children.Add(locatorValue);
        Content.Children.Add(locator);

        var before = TextField("before", "beforeExample", details.Prefix);
        var after = TextField("after", "afterExample", details.Suffix);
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
        Content.PreviewKeyDown += (_, args) =>
        {
            if (args.Key == VirtualKey.Enter && FocusManager.GetFocusedElement(Content.XamlRoot) is TextBox)
            {
                args.Handled = true;
                close();
            }
        };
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
        changed(next);
    }

    private static string? OptionalText(string text) => text.Length == 0 ? null : text;
}
