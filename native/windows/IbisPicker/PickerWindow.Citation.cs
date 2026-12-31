using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Documents;
using Windows.UI.Text;

namespace IbisPicker;

// The citation as it will be delivered, on its own line, and the references it holds.
public sealed partial class PickerWindow
{
    // The list of references is folded out by the window. Everything in it comes from the scene.
    private bool referencesOpen;
    private Action? invokePage;
    private PickerAddPage? pageLink;
    private (Gesture? At, ulong From)? reorder;

    private void ShowCitation(PickerCitationLine? citation)
    {
        var addPage = Named(citation?.AddPage?.Button);
        Grid.SetColumn(CitationPreviewButton, addPage is null ? 1 : 2);
        CitationWriting.IsActive = citation?.Writing is true;
        CitationWriting.Visibility = Shown(CitationWriting.IsActive);
        CitationQuote.Visibility = Shown(!CitationWriting.IsActive && !accessibility.HighContrast);
        ContrastQuote.Visibility = Shown(!CitationWriting.IsActive && accessibility.HighContrast);
        PagePreview.Visibility = Shown(addPage is not null);
        Preview.Visibility = Shown(addPage is null);
        if (addPage is null) pageLink = null;
        Replaces.Text = citation?.Replaces ?? "";
        Replaces.Visibility = Shown(Replaces.Text.Length > 0);
        LeftOut.Text = citation?.LeftOut ?? "";
        LeftOut.Visibility = Shown(LeftOut.Text.Length > 0);
        ReferencesLabel.Text = citation?.Count ?? "";
        ReferencesBadge.Visibility = Shown(ReferencesLabel.Text.Length > 0);
        // While a citation is written or refused, its references stay in reach.
        string text = citation?.Text ?? string.Join(" / ", (citation?.References ?? []).Select(ReferenceWithLocator));
        CitationPreviewButton.Visibility = Shown(text.Length > 0);
        ShelfChevron.Visibility = Shown(citation?.References.Length > 0);
        if (citation is null || text.Length == 0)
        {
            Preview.Text = "";
            ExpandedCitation.Text = "";
            return;
        }
        if (addPage is not null && citation.AddPage is { } missing)
        {
            invokePage ??= TrackGesture(PagePreview, () => pageLink?.Button);
            if (pageLink is not { } previous || previous with { Before = missing.Before, After = missing.After } != missing ||
                !previous.Before.SequenceEqual(missing.Before) || !previous.After.SequenceEqual(missing.After))
            {
                pageLink = missing;
                PagePreview.Inlines.Clear();
                AppendDisplayRuns(PagePreview.Inlines, missing.Before, singleLine: true);
                var link = new Hyperlink { Inlines = { new Run { Text = missing.Label } } };
                AutomationProperties.SetName(link, missing.Description);
                link.Click += (_, _) => invokePage();
                PagePreview.Inlines.Add(link);
                AppendDisplayRuns(PagePreview.Inlines, missing.After, singleLine: true);
            }
        }
        else if (citation is { Text: not null, Display: { } display })
            ShowDisplay(Preview, display, text, singleLine: true);
        else
            Preview.Text = text;
        // The engine can keep the previous render while updating a locator, or omit it in this style.
        string[] locators = citation.Text is not null && (citation.Writing || citation.LeftOut is not null)
            ? citation.References.Where(reference => LocatorText(reference) is not null).Select(ReferenceWithLocator).ToArray()
            : [];
        string[] problems = citation.References.Select(reference => reference.Problem).OfType<string>().Distinct().ToArray();
        CitationProblems.Text = string.Join("\n", problems);
        AutomationProperties.SetName(CitationPreviewButton, string.Join(", ",
            new[] { citation.Replaces, SettingsDeclaration.Text("token", text), citation.LeftOut, citation.Count }
                .OfType<string>().Concat(locators)));
        AutomationProperties.SetHelpText(CitationPreviewButton, CitationProblems.Text);
        string tooltip = string.Join("\n", locators.Concat(problems).Prepend(text));
        ToolTipService.SetToolTip(CitationPreviewButton, tooltip);
        ToolTipService.SetToolTip(PagePreview, citation.AddPage is { } page ? $"{tooltip}\n{page.Description}" : tooltip);
    }

    // Only repeat the preview inside the scroll area when the shelf clipped it.
    private void UpdateExpandedCitation()
    {
        bool trimmed = referencesOpen && Preview.Visibility == Visibility.Visible && Preview.IsTextTrimmed;
        ExpandedCitation.Visibility = Shown(trimmed);
        if (!trimmed || scene?.Citation is not { } citation) return;
        if (citation is { Text: { } text, Display: { } display })
            ShowDisplay(ExpandedCitation, display, text, singleLine: false);
        else
            ExpandedCitation.Text = citation.Text ?? Preview.Text;
    }

    private static string? LocatorText(PickerReference reference) => reference.Note ?? reference.Details.Locator?.Value;

    private static string ReferenceWithLocator(PickerReference reference) =>
        LocatorText(reference) is { Length: > 0 } locator ? $"{reference.Label} · {locator}" : reference.Label;

    /// <summary>Preserve the engine's typography, inheriting the foreground of the whole citation.</summary>
    internal static void ShowDisplay(TextBlock target, DisplayTree display, string fallback, bool singleLine) =>
        ShowDisplay(target.Inlines, display, fallback, singleLine);

    private static void ShowDisplay(InlineCollection inlines, DisplayTree display, string fallback, bool singleLine)
    {
        inlines.Clear();
        if (!display.Nodes.Any(node => node.Content.Length > 0))
        {
            inlines.Add(new Run { Text = singleLine ? fallback.Replace('\n', ' ') : fallback });
            return;
        }
        foreach (var node in display.Nodes)
            AppendDisplayRuns(inlines, node.Content, singleLine);
    }

    internal static void AppendDisplayRuns(InlineCollection inlines, IEnumerable<DisplayRun> parts, bool singleLine)
    {
        foreach (var part in parts)
        {
            string[] lines = singleLine ? [part.Text.Replace('\n', ' ')] : part.Text.Split('\n');
            for (int line = 0; line < lines.Length; line++)
            {
                if (line > 0)
                    inlines.Add(new LineBreak());
                var run = new Run { Text = lines[line] };
                if (part.Bold is true)
                    run.FontWeight = Microsoft.UI.Text.FontWeights.Bold;
                if (part.Italic is true)
                    run.FontStyle = FontStyle.Italic;
                if (part.Underline is true)
                    run.TextDecorations = TextDecorations.Underline;
                if (part.SmallCaps is true)
                    Typography.SetCapitals(run, FontCapitals.SmallCaps);
                if (part.Script is Script.Superscript or Script.Subscript)
                    Typography.SetVariants(run, part.Script == Script.Superscript ? FontVariants.Superscript : FontVariants.Subscript);
                inlines.Add(run);
            }
        }
    }

    private void CitationPreviewClicked(object sender, RoutedEventArgs args)
    {
        if (scene is not { Panel: null, Citation.References.Length: > 0 }) return;
        ToggleReferences();
        CitationPreviewButton.Focus(FocusState.Programmatic);
    }

    private void ToggleReferences()
    {
        referencesOpen = !referencesOpen && scene is { Panel: null, Citation.References.Length: > 0 };
        ShowPanel(scene);
        ShowBands();
        if (!referencesOpen)
            Search.Focus(FocusState.Programmatic);
    }

    /// <summary>Left at the start of the search goes to the part added last.</summary>
    private bool FocusLastPart()
    {
        if (scene is not { Panel: null, Citation.References: { } references } ||
            Array.FindLastIndex(references, reference => reference.Added) is not (>= 0 and var last))
            return false;
        if (!referencesOpen) ToggleReferences();
        return (PanelContent.Children.ElementAtOrDefault(last) as Control)?.Focus(FocusState.Keyboard) is true;
    }

    /// <summary>Left and Right go from part to part, past the last one to the search. Up and Down move the part.</summary>
    private bool MovePart(int place, string pressed, bool repeat)
    {
        if (!referencesOpen || scene?.Citation?.References is not { } references || place >= references.Length)
            return false;
        switch (pressed)
        {
            case "Left" or "Right":
                int next = place + (pressed == "Left" ? -1 : 1);
                if (next >= references.Length)
                    ToggleReferences();
                else if (next >= 0)
                    (PanelContent.Children[next] as Control)?.Focus(FocusState.Keyboard);
                return true;
            case "Up" or "Down":
                if (!repeat && references[place].Added)
                    Press(new PickerTouchReorder((ulong)place, pressed == "Up" ? -1 : 1));
                return true;
            default:
                return false;
        }
    }

    /// <summary>One line for each reference; a click opens what can be done with it.</summary>
    private void ShowReferences(PickerReference[] references)
    {
        string? focused = PanelContent.Children.OfType<Button>().FirstOrDefault(child => child.FocusState != FocusState.Unfocused)?.Tag as string;
        PanelContent.Children.Clear();
        for (int index = 0; index < references.Length; index++)
        {
            var reference = references[index];
            ulong place = (ulong)index;
            var line = new Grid { ColumnSpacing = DesignTokens.GapGroup };
            line.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(16) });
            line.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            line.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            var mark = new FontIcon { Glyph = reference.Added ? "\uE73E" : "\uE8A5", FontSize = 14 };
            AutomationProperties.SetAccessibilityView(mark, AccessibilityView.Raw);
            line.Children.Add(mark);
            if (reference.Menu.Any(group => group.Buttons.Length > 0))
            {
                var more = new FontIcon { Glyph = "\uE712", FontSize = 16 };
                AutomationProperties.SetAccessibilityView(more, AccessibilityView.Raw);
                Grid.SetColumn(more, 2);
                line.Children.Add(more);
            }
            var text = new StackPanel();
            text.Children.Add(PanelText(reference.Label, "BodyStrongTextBlockStyle"));
            if (LocatorText(reference) is { } note)
                text.Children.Add(PanelText(note, "SecondaryCaptionTextBlockStyle"));
            if (reference.Problem is { } problem)
                text.Children.Add(PanelText(problem, "CitationProblemStyle"));
            Grid.SetColumn(text, 1);
            line.Children.Add(text);
            var row = new Button
            {
                Content = line, Tag = reference.Id,
                Style = (Style)Application.Current.Resources["SubtleButtonStyle"],
                HorizontalAlignment = HorizontalAlignment.Stretch,
                HorizontalContentAlignment = HorizontalAlignment.Stretch,
                Padding = new Thickness(DesignTokens.GapGroup, DesignTokens.GapTight, DesignTokens.GapGroup, DesignTokens.GapTight),
            };
            AutomationProperties.SetName(row, string.Join(", ",
                new[] { reference.Label, LocatorText(reference), reference.Problem }.OfType<string>()));
            if (reference.Added) AutomationProperties.SetItemStatus(row, SettingsDeclaration.Text("cited"));
            var menu = new MenuFlyout { Placement = FlyoutPlacementMode.BottomEdgeAlignedLeft };
            TrackFlyout(menu);
            void OpenMenu()
            {
                if (scene?.Citation?.References.ElementAtOrDefault((int)place)?.Id != reference.Id) return;
                FillMenu(menu, reference.Menu, new PickerSpotReference(place), Drawn());
                if (menu.Items.Count > 0) menu.ShowAt(row);
            }
            row.GotFocus += (_, _) =>
            {
                if (scene?.Citation?.References.ElementAtOrDefault((int)place)?.Id == reference.Id)
                    Press(new PickerTouchButton("focus-reference", new PickerSpotReference(place)));
            };
            row.Click += (_, _) => OpenMenu();
            row.ContextRequested += (_, args) => { args.Handled = true; OpenMenu(); };
            if (reference.Added)
            {
                row.CanDrag = row.AllowDrop = true;
                row.DragStarting += (_, args) =>
                {
                    args.Data.RequestedOperation = Windows.ApplicationModel.DataTransfer.DataPackageOperation.Move;
                    reorder = (Drawn(), place);
                };
                row.DropCompleted += (_, _) => reorder = null;
                row.DragOver += (_, args) =>
                {
                    if (reorder is not null)
                    {
                        args.AcceptedOperation = Windows.ApplicationModel.DataTransfer.DataPackageOperation.Move;
                        args.Handled = true;
                    }
                };
                row.Drop += (_, args) =>
                {
                    if (reorder is { } move)
                    {
                        reorder = null;
                        args.Handled = true;
                        if (move.At?.Scene == scene?.Number && move.From != place)
                            Press(move.At, new PickerTouchReorder(move.From, (long)place - (long)move.From));
                    }
                };
            }
            PanelContent.Children.Add(row);
        }
        if (focused is not null)
            PanelContent.Children.OfType<Button>().FirstOrDefault(row => row.Tag as string == focused)?.Focus(FocusState.Programmatic);
    }

    private TextBlock PanelText(string text, string style = "BodyTextBlockStyle")
    {
        var made = new TextBlock
        {
            Text = text, TextWrapping = TextWrapping.Wrap,
            Style = (Style)Application.Current.Resources[style],
        };
        TrackPickerText(made);
        return made;
    }
}
