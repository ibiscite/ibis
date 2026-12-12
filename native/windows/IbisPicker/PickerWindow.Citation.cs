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
    private readonly MenuFlyout citationMenu = new();

    private void ConfigureCitation()
    {
        DetailsAdd.Content = SettingsDeclaration.Text("detailsAdd");
        DetailsAdd.Click += (_, _) =>
        {
            CloseDetails();
            Search.Select(Search.Text.Length, 0);
        };
        DetailsCopy.Content = SettingsDeclaration.Text("editCopy");
        DetailsCopy.Click += (_, _) => SubmitCopy(copyOnly: true);
        AutomationProperties.SetName(CitationOptions, SettingsDeclaration.Text("settings-more"));
        CitationOptions.Flyout = citationMenu;
        TrackFlyout(citationMenu);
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
        if (detailsOpen && !menuOpen && state is not null)
        {
            ShowCitationMenu();
            if (referencesShown)
                ShowReferences(state);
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
        // A pending or refused preview must leave the chosen references reachable in their card.
        if (text is null && state?.Screen.ChosenLabel is { } chosenText)
        {
            Preview.Text = chosenText;
            CitationPreviewButton.Visibility = Visibility.Visible;
            AutomationProperties.SetName(CitationPreviewButton, chosenText);
            AutomationProperties.SetHelpText(CitationPreviewButton, "");
            ToolTipService.SetToolTip(CitationPreviewButton, chosenText);
            ShowStatusLine();
            return;
        }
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
        if (!InputPending && !Practicing && shownState is { Citation.Length: > 0 } state)
            ShowReferences(state);
    }

    private void ShowCitationMenu()
    {
        citationMenu.Items.Clear();
        foreach (var id in new[] { PickerActionId.KeepOrder, PickerActionId.Undo, PickerActionId.Redo })
            if (CanRun(id) && Action(id) is { } action)
                citationMenu.Items.Add(CommandItem(action));
        CitationOptions.Visibility = citationMenu.Items.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
    }

    private void ShowReferences(PickerState state)
    {
        if (state.Citation.Length == 0)
        {
            CloseDetails();
            return;
        }
        var entries = state.Citation;
        int? focused = (Microsoft.UI.Xaml.Input.FocusManager.GetFocusedElement(Layout.XamlRoot) as Button)?.Tag as int?;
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
            if (entry.Added)
                line.Children.Add(new FontIcon { Glyph = "\uE73E", FontSize = 14 });
            var text = new StackPanel();
            text.Children.Add(new TextBlock { Text = entry.Row.Title, TextTrimming = TextTrimming.CharacterEllipsis,
                Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"] });
            var bylines = PickerResult.ReferenceBylines(entry.Row, entry.Note);
            if (bylines.Length > 0)
                text.Children.Add(new RowByline { Options = bylines, Foreground = ReadsAs.Foreground });
            Grid.SetColumn(text, 1);
            line.Children.Add(text);
            var row = new Button
            {
                Content = line, ContextFlyout = menu, Tag = index,
                Style = (Style)Application.Current.Resources["SubtleButtonStyle"],
                HorizontalAlignment = HorizontalAlignment.Stretch,
                HorizontalContentAlignment = HorizontalAlignment.Stretch,
                Padding = new Thickness(12, 4, 12, 4),
            };
            row.Click += (_, _) => EditDetails(item, entry.Occurrence);
            AutomationProperties.SetName(row, title);
            var host = new Grid();
            host.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            host.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            host.Children.Add(row);
            if (entry.Occurrence is { } added)
            {
                var remove = new Button
                {
                    Content = new FontIcon { Glyph = "\uE738", FontSize = 14 },
                    Style = (Style)Application.Current.Resources["SubtleButtonStyle"],
                    VerticalAlignment = VerticalAlignment.Center, Opacity = 0, Tag = index,
                };
                string label = SettingsDeclaration.Text("remove");
                AutomationProperties.SetName(remove, $"{label} {title}");
                ToolTipService.SetToolTip(remove, label);
                remove.Click += (_, _) => SubmitAct(new PickerIntentRemove(item, Occurrence: added));
                Grid.SetColumn(remove, 1);
                host.Children.Add(remove);
                bool hovered = false;
                void UpdateRemove() => remove.Opacity = hovered || row.FocusState != FocusState.Unfocused ||
                    remove.FocusState != FocusState.Unfocused ? 1 : 0;
                host.PointerEntered += (_, _) => { hovered = true; UpdateRemove(); };
                host.PointerExited += (_, _) => { hovered = false; UpdateRemove(); };
                host.GotFocus += (_, _) => UpdateRemove();
                host.LostFocus += (_, _) => UpdateRemove();
            }
            list.Children.Add(host);
        }
        if (!referencesShown)
            focused = 0;
        OpenDetails(list);
        referencesShown = true;
        if (focused is { } selected && list.Children[Math.Min(selected, entries.Length - 1)] is Grid { Children: [Button target, ..] })
            target.Focus(FocusState.Programmatic);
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
        ShowFooter();
        ShowCitationMenu();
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
        CitationOptions.Visibility = Visibility.Collapsed;
        ShowFooter();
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
