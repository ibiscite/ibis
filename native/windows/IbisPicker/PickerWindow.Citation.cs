using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Documents;
using Windows.UI.Text;

namespace IbisPicker;

public sealed partial class PickerWindow
{
    private CitationDetailsEditor? editor;
    private PickerFormsRequest? requestedForms;
    /// <summary>The citation is open: its shelf under the search, its references or editor below.</summary>
    private bool detailsOpen;
    private bool referencesShown;

    private void ConfigureCitation()
    {
        Layout.ActualThemeChanged += (_, _) =>
        {
            if (shownState is { } state)
                ShowPreview(state);
        };
    }

    private string? chosenLabel;

    private void ShowCitation(PickerState? state)
    {
        int added = state?.Citation.Count(entry => entry.Added) ?? 0;
        ReferencesBadge.Visibility = added > 1 ? Visibility.Visible : Visibility.Collapsed;
        ReferencesLabel.Text = added > 1 ? added.ToString(System.Globalization.CultureInfo.CurrentCulture) : "";
        chosenLabel = added > 1 ? state?.AddedLabel : null;
        ShowPreview(state);
        if (state is not null)
            ShowDetailForms(state);
        // The open list follows the citation as it changes, such as after a move or removal.
        if (detailsOpen && referencesShown && !menuOpen && state is not null)
        {
            if (state.Citation.Length > 1)
                CitationDetailsContent.Children[0] = ReferenceList(state);
            else
                CloseDetails();
        }
    }

    private void ShowPreview(PickerState? state)
    {
        // While the engine formats the highlighted row's citation, the last one stays in place.
        var (text, display, warnings) = state?.Screen switch
        {
            { Preview: { Text.Length: > 0 } rendered } =>
                (rendered.Text, rendered.Display, string.Join("\n", rendered.Warnings.Select(warning => warning.Text))),
            { PreviewPending: true, ShownPreview: { Text.Length: > 0 } shown } => (shown.Text, shown.Display, ""),
            _ => (null, null, ""),
        };
        if (state is null || text is null || display is null)
        {
            CitationPreviewButton.Visibility = Visibility.Collapsed;
            CloseDetails();
            Preview.Text = "";
            ShowStatusLine();
            return;
        }

        CitationPreviewButton.Visibility = Visibility.Visible;
        ShowStatusLine();
        // The card says what it holds and, with several references, how many; the badge itself stays silent.
        string name = SettingsDeclaration.Text("token", text);
        AutomationProperties.SetName(CitationPreviewButton, chosenLabel is { } chosen ? $"{name}, {chosen}" : name);
        ToolTipService.SetToolTip(CitationPreviewButton, warnings.Length == 0 ? text : $"{text}\n{warnings}");
        AutomationProperties.SetHelpText(CitationPreviewButton, warnings);
        ShowDisplay(Preview, display, text, singleLine: true,
            quiet: index => index < (ulong)state.Citation.Length && !state.Citation[(int)index].Added, quietBrush: ReadsAs.Foreground);
    }

    /// <summary>
    /// The engine's rich runs as text, with italics, bold, small caps, underline and superscripts kept, as the
    /// Mac draws them. Runs of a reference not yet added take the quiet brush.
    /// </summary>
    internal static void ShowDisplay(TextBlock target, DisplayTree display, string fallback, bool singleLine,
        Func<ulong, bool>? quiet = null, Microsoft.UI.Xaml.Media.Brush? quietBrush = null) =>
        ShowDisplay(target.Inlines, display, fallback, singleLine, quiet, quietBrush);

    private static void ShowDisplay(InlineCollection inlines, DisplayTree display, string fallback, bool singleLine,
        Func<ulong, bool>? quiet = null, Microsoft.UI.Xaml.Media.Brush? quietBrush = null)
    {
        inlines.Clear();
        if (!display.Nodes.Any(node => node.Content.Length > 0))
        {
            inlines.Add(new Run { Text = singleLine ? fallback.Replace('\n', ' ') : fallback });
            return;
        }
        foreach (var node in display.Nodes)
        {
            bool provisional = quiet is not null && node.Item is { } index && quiet(index);
            AppendDisplayRuns(inlines, node.Content, singleLine, provisional ? quietBrush : null);
        }
    }

    private static void AppendDisplayRuns(InlineCollection inlines, IEnumerable<DisplayRun> parts, bool singleLine,
        Microsoft.UI.Xaml.Media.Brush? brush = null)
    {
        foreach (var part in parts)
        {
            string[] lines = singleLine ? [part.Text.Replace('\n', ' ')] : part.Text.Split('\n');
            for (int line = 0; line < lines.Length; line++)
            {
                if (line > 0)
                    inlines.Add(new LineBreak());
                var run = new Run { Text = lines[line] };
                if (brush is not null)
                    run.Foreground = brush;
                if (part.Bold == true)
                    run.FontWeight = Microsoft.UI.Text.FontWeights.Bold;
                if (part.Italic == true)
                    run.FontStyle = FontStyle.Italic;
                if (part.Underline == true)
                    run.TextDecorations = TextDecorations.Underline;
                if (part.SmallCaps == true)
                    Typography.SetCapitals(run, FontCapitals.SmallCaps);
                if (part.Script is Script.Superscript or Script.Subscript)
                    Typography.SetVariants(run, part.Script == Script.Superscript ? FontVariants.Superscript : FontVariants.Subscript);
                inlines.Add(run);
            }
        }
    }

    private void CitationPreviewClicked(object sender, RoutedEventArgs args)
    {
        // The shelf is a disclosure: a second click folds the citation away again.
        if (CloseDetails())
            return;
        if (shownState?.Citation.Length > 1)
            OpenReferences(CitationPreviewButton);
        else
            EditDetails();
    }

    private void OpenReferences(FrameworkElement anchor)
    {
        if (InputPending || shownState is not { Citation: { Length: > 1 } } state)
            return;
        OpenDetails(ReferenceList(state));
        referencesShown = true;
        if (CitationDetailsContent.Children[0] is StackPanel { Children: [Button first, ..] })
            first.Focus(FocusState.Programmatic);
    }

    /// <summary>
    /// The citation's references, one row each with its own menu (page, repeat, move, remove), then the
    /// citation's order and undo commands, as GNOME lists them.
    /// </summary>
    private StackPanel ReferenceList(PickerState state)
    {
        var entries = state.Citation;
        var list = new StackPanel { Spacing = 2 };
        for (int index = 0; index < entries.Length; index++)
        {
            var entry = entries[index];
            string title = entry.Note is { } note ? $"{entry.Row.Title} · {note}" : entry.Row.Title;
            var menu = new MenuFlyout { Placement = FlyoutPlacementMode.BottomEdgeAlignedLeft };
            TrackFlyout(menu);
            var item = entry.Row.Id;
            menu.Items.Add(MenuItem(SettingsDeclaration.Text("editPage"), () => EditDetails(item, entry.Occurrence)));
            if (entry.Occurrence is { } occurrence)
            {
                if (state.Screen.RepeatReference is { } label)
                    menu.Items.Add(MenuItem(label, () => SubmitAct(new PickerIntentRepeat(occurrence))));
                if (index > 0)
                    menu.Items.Add(MenuItem(SettingsDeclaration.Text("moveEarlier"), () => SubmitAct(new PickerIntentReorder(item, -1, Occurrence: occurrence))));
                if (index < entries.Length - 1 && entries[index + 1].Added)
                    menu.Items.Add(MenuItem(SettingsDeclaration.Text("moveLater"), () => SubmitAct(new PickerIntentReorder(item, 1, Occurrence: occurrence))));
                menu.Items.Add(new MenuFlyoutSeparator());
                menu.Items.Add(MenuItem(SettingsDeclaration.Text("remove"), () => SubmitAct(new PickerIntentRemove(item, Occurrence: occurrence))));
            }

            var line = new Grid { ColumnSpacing = 12 };
            line.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(16) });
            line.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            line.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            if (entry.Added)
                line.Children.Add(new FontIcon { Glyph = "\uE73E", FontSize = 14 });
            var name = new TextBlock { Text = title, TextTrimming = TextTrimming.CharacterEllipsis, VerticalAlignment = VerticalAlignment.Center };
            Grid.SetColumn(name, 1);
            line.Children.Add(name);
            var more = new FontIcon { Glyph = "\uE712", FontSize = 14, Foreground = ReadsAs.Foreground };
            Grid.SetColumn(more, 2);
            line.Children.Add(more);
            var row = new Button
            {
                Content = line,
                Flyout = menu,
                HorizontalAlignment = HorizontalAlignment.Stretch,
                HorizontalContentAlignment = HorizontalAlignment.Stretch,
                Padding = new Thickness(12, 8, 12, 8),
                Background = new Microsoft.UI.Xaml.Media.SolidColorBrush(Microsoft.UI.Colors.Transparent),
                BorderThickness = new Thickness(0),
            };
            AutomationProperties.SetName(row, title);
            list.Children.Add(row);
        }

        var commands = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Margin = new Thickness(12, 8, 0, 0) };
        foreach (var id in new[] { PickerActionId.KeepOrder, PickerActionId.Undo, PickerActionId.Redo }.Where(CanRun))
        {
            if (Action(id) is not { } action)
                continue;
            ButtonBase button = id == PickerActionId.KeepOrder
                ? new ToggleButton { Content = action.Label, IsChecked = state.KeepOrder }
                : new Button { Content = action.Label };
            button.Click += (_, _) =>
            {
                if (CanRun(id))
                    Run(id);
            };
            commands.Children.Add(button);
        }
        if (commands.Children.Count > 0)
            list.Children.Add(commands);
        return list;
    }

    private void OpenDetails(UIElement content)
    {
        ClosePeek();
        CitationDetailsContent.Children.Clear();
        CitationDetailsContent.Children.Add(content);
        referencesShown = false;
        if (detailsOpen)
            return;
        detailsOpen = true;
        Grid.SetRow(PreviewStrip, 1);
        SuggestionArea.Visibility = Visibility.Collapsed;
        CitationDetailsArea.Visibility = Visibility.Visible;
        ShowResultsArea();
        ShelfChevron.Glyph = "\uE70E";
    }

    /// <summary>Folds the open citation back under the results. False when it was not open.</summary>
    private bool CloseDetails()
    {
        if (!detailsOpen)
            return false;
        detailsOpen = false;
        referencesShown = false;
        editor = null;
        requestedForms = null;
        CitationDetailsContent.Children.Clear();
        CitationDetailsArea.Visibility = Visibility.Collapsed;
        Grid.SetRow(PreviewStrip, 3);
        SuggestionArea.Visibility = Visibility.Visible;
        ShowResultsArea();
        ShelfChevron.Glyph = "\uE70D";
        if (active && Search.IsEnabled)
            Search.Focus(FocusState.Programmatic);
        return true;
    }

    private void EditDetails(ItemRef? item = null, ulong? occurrence = null)
    {
        if (InputPending || shownState is not { } state || catalog is null)
            return;
        ClosePeek();
        var entry = item is null ? state.Citation.LastOrDefault() : state.Citation.FirstOrDefault(
            entry => entry.Row.Id == item && (occurrence is null || entry.Occurrence == occurrence));
        if (entry is null)
            return;

        var id = entry.Row.Id;
        occurrence = entry.Occurrence;
        editor = new CitationDetailsEditor(entry, catalog.Locators, details =>
        {
            bool provisional = occurrence is null && shownState?.Citation.Any(entry => entry.Row.Id == id && !entry.Added) == true;
            SubmitAct(new PickerIntentDetails(details, id, Occurrence: occurrence), clearSearch: provisional);
        }, () => CloseDetails());
        if (state.Citation.Length == 1 && occurrence is { } added && state.Screen.RepeatReference is { } label)
        {
            var repeat = new Button { Content = label };
            repeat.Click += (_, _) =>
            {
                CloseDetails();
                SubmitAct(new PickerIntentRepeat(added));
            };
            editor.Content.Children.Add(repeat);
        }
        editor.Content.PreviewKeyDown += (_, args) =>
        {
            if (PickerKeys.Pressed(args.Key, args.KeyStatus.ScanCode) is { } key &&
                PickerKeys.Has(Action(PickerActionId.Page)?.Keys, key))
            {
                args.Handled = true;
                CloseDetails();
            }
        };
        // Inline, the editor takes the picker's width.
        editor.Content.Width = double.NaN;
        editor.Content.Margin = new Thickness(12, 8, 12, 0);
        OpenDetails(editor.Content);
        var opened = editor;
        dispatcher.TryEnqueue(() => opened.FocusLocator());
        ShowDetailForms(state);
    }

    private void ShowDetailForms(PickerState state)
    {
        if (editor is not { } editing || catalog is not { } choices)
            return;
        int index = Array.FindIndex(state.Citation, entry => entry.Row.Id == editing.Item &&
            (editing.Occurrence is null || entry.Occurrence == editing.Occurrence));
        if (index < 0)
        {
            CloseDetails();
            return;
        }

        var current = state.Citation[index].Details.Form ?? CitationForm.Normal;
        if (state.Screen.Preview is not { Ticket.Length: > 0 } rendered || state.Forms.Length < 2)
        {
            requestedForms = null;
            // An invalid form can prevent the engine from issuing a ticket for examples.
            // Its edit fix can still return this reference to the format's default form.
            editing.ShowForms(state.Screen.Notice?.Status is { Cause: PickerProblemKind.InvalidCitation, Fix: PickerFix.EditCitation } problem &&
                problem.Item == editing.Item && (problem.Occurrence is null || problem.Occurrence == state.Citation[index].Occurrence) &&
                state.Forms.Contains(CitationForm.Normal)
                ? choices.Forms.Where(option => option.Form == current || option.Form == CitationForm.Normal).ToArray()
                : []);
            return;
        }

        var request = new PickerFormsRequest(rendered.ContentHash, (ulong)index, rendered.Ticket);
        if (requestedForms == request)
            return;
        requestedForms = request;
        Enqueue(async engine =>
        {
            if (editor != editing || requestedForms != request)
                return;

            FormOption[] examples;
            try
            {
                examples = (await engine.FormsAsync(request, closing.Token)).Forms;
            }
            catch (PickerRequestException)
            {
                // The form menu depends on an example for this entry in this preview.
                examples = [];
            }
            if (editor != editing || requestedForms != request || closing.IsCancellationRequested)
                return;

            editing.ShowForms(choices.Forms.Where(option => state.Forms.Contains(option.Form) &&
                (option.Form == current || examples.Any(example => example.Form == option.Form &&
                    example.Reason is null && !string.IsNullOrEmpty(example.Example)))).ToArray());
        });
    }
}
