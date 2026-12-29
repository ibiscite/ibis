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

    private void ShowCitation(PickerCitationLine? citation)
    {
        Replaces.Text = citation?.Replaces ?? "";
        Replaces.Visibility = Shown(Replaces.Text.Length > 0);
        LeftOut.Text = citation?.LeftOut ?? "";
        LeftOut.Visibility = Shown(LeftOut.Text.Length > 0);
        ReferencesLabel.Text = citation?.Count ?? "";
        ReferencesBadge.Visibility = Shown(ReferencesLabel.Text.Length > 0);
        // While a citation is written or refused, its references stay in reach.
        string text = citation?.Text ?? string.Join(" / ", (citation?.References ?? []).Select(reference => reference.Label));
        CitationPreviewButton.Visibility = Shown(text.Length > 0);
        ShelfChevron.Visibility = Shown(citation?.References.Length > 0);
        if (citation is null || text.Length == 0)
        {
            Preview.Text = "";
            return;
        }
        if (citation.AddPage is { } missing)
        {
            // The word where the page will stand is never delivered. It gets its button once the scene names one.
            Preview.Inlines.Clear();
            AppendDisplayRuns(Preview.Inlines, missing.Before, singleLine: true);
            Preview.Inlines.Add(new Run { Text = missing.Label, TextDecorations = TextDecorations.Underline });
            AppendDisplayRuns(Preview.Inlines, missing.After, singleLine: true);
        }
        else if (citation is { Text: not null, Display: { } display })
            ShowDisplay(Preview, display, text, singleLine: true);
        else
            Preview.Text = text;
        Preview.Opacity = citation.Writing ? 0.6 : 1;
        string[] problems = citation.References.Select(reference => reference.Problem).OfType<string>().ToArray();
        AutomationProperties.SetName(CitationPreviewButton, string.Join(", ",
            new[] { citation.Replaces, SettingsDeclaration.Text("token", text), citation.LeftOut, citation.Count }.OfType<string>()));
        AutomationProperties.SetHelpText(CitationPreviewButton, string.Join("\n", problems));
        ToolTipService.SetToolTip(CitationPreviewButton, string.Join("\n", problems.Prepend(text)));
    }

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

    private void CitationPreviewClicked(object sender, RoutedEventArgs args) => ToggleReferences();

    private void ToggleReferences()
    {
        referencesOpen = !referencesOpen && scene is { Panel: null or PickerPanelPaper, Citation.References.Length: > 0 };
        ShowPanel(scene);
        ShowBands();
        if (referencesOpen)
            (PanelContent.Children.FirstOrDefault() as Control)?.Focus(FocusState.Programmatic);
        else
            Search.Focus(FocusState.Programmatic);
    }

    /// <summary>One line for each reference; a click opens what can be done with it.</summary>
    private void ShowReferences(PickerReference[] references)
    {
        int focused = PanelContent.Children.ToList().FindIndex(child => child is Button { FocusState: not FocusState.Unfocused });
        PanelContent.Children.Clear();
        for (int index = 0; index < references.Length; index++)
        {
            var reference = references[index];
            ulong place = (ulong)index;
            var line = new Grid { ColumnSpacing = DesignTokens.GapGroup };
            line.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(16) });
            line.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            if (reference.Added)
                line.Children.Add(new FontIcon { Glyph = "\uE73E", FontSize = 14 });
            var text = new StackPanel();
            text.Children.Add(PanelText(reference.Label, "BodyStrongTextBlockStyle"));
            foreach (string more in new[] { reference.Note, reference.Problem }.OfType<string>())
                text.Children.Add(PanelText(more, "SecondaryCaptionTextBlockStyle"));
            Grid.SetColumn(text, 1);
            line.Children.Add(text);
            var row = new Button
            {
                Content = line,
                Style = (Style)Application.Current.Resources["SubtleButtonStyle"],
                HorizontalAlignment = HorizontalAlignment.Stretch,
                HorizontalContentAlignment = HorizontalAlignment.Stretch,
                Padding = new Thickness(DesignTokens.GapGroup, DesignTokens.GapTight, DesignTokens.GapGroup, DesignTokens.GapTight),
            };
            AutomationProperties.SetName(row, string.Join(", ",
                new[] { reference.Label, reference.Note, reference.Problem }.OfType<string>()));
            var menu = new MenuFlyout { Placement = FlyoutPlacementMode.BottomEdgeAlignedLeft };
            TrackFlyout(menu);
            FillMenu(menu, reference.Menu, new PickerSpotReference(place));
            row.Click += (_, _) => menu.ShowAt(row);
            row.ContextFlyout = menu;
            PanelContent.Children.Add(row);
        }
        if (focused >= 0 && references.Length > 0)
            ((Button)PanelContent.Children[Math.Min(focused, references.Length - 1)]).Focus(FocusState.Programmatic);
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
