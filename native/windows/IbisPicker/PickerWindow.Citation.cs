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
        DetailsCopy.Click += (_, _) => Press(DeliveryVariant.Copy);
        AutomationProperties.SetName(CitationOptions, SettingsDeclaration.Text("settings-more"));
        CitationOptions.Flyout = citationMenu;
        OrderButton.Click += (_, _) => Run(PickerActionId.KeepOrder);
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
            if (mode == PickerMode.References)
                ShowReferences(state);
            else
                ShowCitationMenu();
        }
    }

    private void ShowPreview(PickerState? state)
    {
        LeftOut.Text = state?.Screen.LeftOut ?? "";
        LeftOut.Visibility = LeftOut.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        LookupLine.Text = state?.Screen.LookupLine ?? "";
        LookupLine.Visibility = LookupLine.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        // While the engine formats the highlighted row's citation, the last one stays in place.
        // A reviewed addition shows the key it will have.
        var (text, display, warnings) = state?.Screen switch
        {
            { Preview: { Text.Length: > 0 } rendered } =>
                (rendered.Text, rendered.Display, string.Join("\n", rendered.Warnings.Select(warning => warning.Text))),
            { ShownPreview: { Text.Length: > 0 } shown } => (shown.Text, shown.Display, ""),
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
        if (state.Screen.LeftOut is { } loss)
            name += " " + loss;
        AutomationProperties.SetName(CitationPreviewButton, chosenLabel is { } chosen ? $"{name}, {chosen}" : name);
        ToolTipService.SetToolTip(CitationPreviewButton, warnings.Length == 0 ? text : $"{text}\n{warnings}");
        AutomationProperties.SetHelpText(CitationPreviewButton, warnings);
        ShowDisplay(Preview, display, text, singleLine: true,
            quiet: index => index < (ulong)state.Citation.Length && !state.Citation[(int)index].Added, quietBrush: ReadsAs.Foreground);
        if (state.Screen.AddPage is { } missing)
            ShowMissingPage(missing);
    }

    /// <summary>The citation with a word to press where its page will stand. The word is never delivered.</summary>
    private void ShowMissingPage(PickerAddPage missing)
    {
        Preview.Inlines.Clear();
        AppendDisplayRuns(Preview.Inlines, missing.Before, singleLine: true, ReadsAs.Foreground);
        var word = new Hyperlink { UnderlineStyle = UnderlineStyle.None };
        word.Inlines.Add(new Run { Text = missing.Label });
        AutomationProperties.SetName(word, missing.Description);
        word.Click += (_, _) => EditDetails(missing.Target);
        Preview.Inlines.Add(word);
        AppendDisplayRuns(Preview.Inlines, missing.After, singleLine: true, ReadsAs.Foreground);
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
        if (InputPending || shownState is not { } state)
            return;
        switch (state.Screen.Shelf)
        {
            case PickerShelfEdit edit:
                EditDetails(edit.Target);
                break;
            case PickerShelfReferences:
                ShowReferences(state);
                break;
        }
    }

    private void ShowCitationMenu()
    {
        citationMenu.Items.Clear();
        var order = screen?.Actions.FirstOrDefault(action => action.Id == PickerActionId.KeepOrder && action.Enabled);
        OrderControls.Visibility = order is null ? Visibility.Collapsed : Visibility.Visible;
        if (order is not null)
        {
            OrderStatus.Text = SettingsDeclaration.Text(order.Checked == true ? "picker-order-kept" : "picker-order-style");
            OrderButton.Content = order.Label;
        }
        foreach (var action in screen?.Actions ?? [])
            if (action.CitationMenu && action.Enabled)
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
        int? focused = null;
        if (Microsoft.UI.Xaml.Input.FocusManager.GetFocusedElement(Layout.XamlRoot) is Button
            { Tag: PickerEditTarget selection, Parent: Grid { Parent: StackPanel previous } host })
        {
            int index = Array.FindIndex(entries, entry => entry.Row.Id == selection.Item &&
                entry.EditTarget.Occurrence == selection.Occurrence);
            focused = index >= 0 ? index : Math.Max(0, previous.Children.IndexOf(host));
        }
        var list = new StackPanel { Spacing = DesignTokens.GapTight };
        for (int index = 0; index < entries.Length; index++)
        {
            var entry = entries[index];
            string title = entry.Note is { } note ? $"{entry.Row.Title} · {note}" : entry.Row.Title;
            var menu = new MenuFlyout { Placement = FlyoutPlacementMode.BottomEdgeAlignedLeft };
            TrackFlyout(menu);
            var item = entry.Row.Id;
            menu.Items.Add(MenuItem(SettingsDeclaration.Text("editPage"), () => EditDetails(entry.EditTarget)));
            if (entry.EditTarget.Occurrence is { } occurrence)
            {
                if (state.Screen.RepeatReference is { } label)
                    menu.Items.Add(MenuItem(label, () => SubmitAct(new PickerIntentRepeat(occurrence))));
                if (index > 0 && entries[index - 1].Added)
                    menu.Items.Add(MenuItem(SettingsDeclaration.Text("moveEarlier"), () => SubmitAct(new PickerIntentReorder(item, -1, Occurrence: occurrence))));
                if (index < entries.Length - 1 && entries[index + 1].Added)
                    menu.Items.Add(MenuItem(SettingsDeclaration.Text("moveLater"), () => SubmitAct(new PickerIntentReorder(item, 1, Occurrence: occurrence))));
                menu.Items.Add(new MenuFlyoutSeparator());
                menu.Items.Add(MenuItem(SettingsDeclaration.Text("remove"), () => SubmitAct(new PickerIntentRemove(item, Occurrence: occurrence))));
            }

            var line = new Grid { ColumnSpacing = DesignTokens.GapGroup };
            line.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(16) });
            line.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            if (entry.Added)
                line.Children.Add(new FontIcon { Glyph = "\uE73E", FontSize = 14 });
            var text = new StackPanel();
            text.Children.Add(new TextBlock { Text = entry.Row.Title, TextWrapping = TextWrapping.Wrap,
                Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"] });
            var byline = PickerResult.ReferenceByline(entry.Row, entry.Note);
            if (byline.Length > 0)
                text.Children.Add(new TextBlock { Text = byline, Foreground = ReadsAs.Foreground,
                    FontSize = DesignTokens.BylineText * TextFactor, TextWrapping = TextWrapping.Wrap });
            Grid.SetColumn(text, 1);
            line.Children.Add(text);
            var row = new Button
            {
                Content = line, ContextFlyout = menu, Tag = entry.EditTarget,
                Style = (Style)Application.Current.Resources["SubtleButtonStyle"],
                HorizontalAlignment = HorizontalAlignment.Stretch,
                HorizontalContentAlignment = HorizontalAlignment.Stretch,
                Padding = new Thickness(DesignTokens.GapGroup, DesignTokens.GapTight, DesignTokens.GapGroup, DesignTokens.GapTight),
            };
            row.Click += (_, _) => EditDetails(entry.EditTarget);
            AutomationProperties.SetName(row, title);
            var place = new Grid();
            place.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            place.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            place.Children.Add(row);
            if (entry.EditTarget.Occurrence is { } added)
            {
                var remove = new Button
                {
                    Content = new FontIcon { Glyph = "\uE738", FontSize = 14 },
                    Style = (Style)Application.Current.Resources["SubtleButtonStyle"],
                    VerticalAlignment = VerticalAlignment.Center, Opacity = 0, Tag = entry.EditTarget,
                };
                string label = SettingsDeclaration.Text("remove");
                AutomationProperties.SetName(remove, $"{label} {title}");
                ToolTipService.SetToolTip(remove, label);
                remove.Click += (_, _) => SubmitAct(new PickerIntentRemove(item, Occurrence: added));
                Grid.SetColumn(remove, 1);
                place.Children.Add(remove);
                bool hovered = false;
                void UpdateRemove() => remove.Opacity = hovered || row.FocusState != FocusState.Unfocused ||
                    remove.FocusState != FocusState.Unfocused ? 1 : 0;
                place.PointerEntered += (_, _) => { hovered = true; UpdateRemove(); };
                place.PointerExited += (_, _) => { hovered = false; UpdateRemove(); };
                place.GotFocus += (_, _) => UpdateRemove();
                place.LostFocus += (_, _) => UpdateRemove();
            }
            list.Children.Add(place);
        }
        if (mode != PickerMode.References)
            focused = 0;
        OpenDetails(PickerMode.References, list);
        if (focused is { } selected && list.Children[Math.Min(selected, entries.Length - 1)] is Grid { Children: [Button target, ..] })
            target.Focus(FocusState.Programmatic);
    }

    private void OpenDetails(PickerMode next, UIElement content)
    {
        CitationDetailsContent.Children.Clear();
        CitationDetailsContent.Children.Add(content);
        SetMode(next);
        ShowCitationMenu();
    }

    private bool CloseDetails() => detailsOpen && SetMode(PickerMode.Results);

    private PickerEditTarget? FocusedCitation() =>
        mode == PickerMode.References &&
        Microsoft.UI.Xaml.Input.FocusManager.GetFocusedElement(Layout.XamlRoot) is Button { Tag: PickerEditTarget target }
            ? target : null;

    private void EditDetails(PickerEditTarget? target)
    {
        if (InputPending || shownState is not { } state || catalog is null || target is null ||
            state.Citation.FirstOrDefault(row => row.EditTarget == target) is not { } entry)
            return;
        var id = target.Item;
        var occurrence = target.Occurrence;
        requestedForms = null;
        editor = new CitationDetailsEditor(entry, catalog.Locators, details =>
        {
            SubmitAct(new PickerIntentDetails(details, target), clearSearch: occurrence is null);
        });
        if (state.Citation.Length == 1 && occurrence is { } added)
        {
            var actions = new StackPanel { Orientation = Orientation.Horizontal, Spacing = DesignTokens.GapRelated };
            if (state.Screen.RepeatReference is { } label)
            {
                var repeat = new Button { Content = label };
                repeat.Click += (_, _) =>
                {
                    CloseDetails();
                    SubmitAct(new PickerIntentRepeat(added));
                };
                actions.Children.Add(repeat);
            }
            var remove = new Button { Content = SettingsDeclaration.Text("remove") };
            remove.Click += (_, _) =>
            {
                CloseDetails();
                SubmitAct(new PickerIntentRemove(id, Occurrence: added));
            };
            actions.Children.Add(remove);
            editor.Content.Children.Add(actions);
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
        editor.Content.Margin = new Thickness(DesignTokens.GapGroup, DesignTokens.GapRelated, DesignTokens.GapGroup, 0);
        OpenDetails(PickerMode.Editor, editor.Content);
        var opened = editor;
        dispatcher.TryEnqueue(() =>
        {
            if (editor == opened)
                opened.FocusLocator();
        });
        ShowDetailForms(state);
    }

    private void ShowDetailForms(PickerState state)
    {
        if (editor is not { } editing || catalog is not { } choices)
            return;
        int index = Array.FindIndex(state.Citation, row => row.Row.Id == editing.Target.Item &&
            row.EditTarget.Index == editing.Target.Index &&
            (editing.Target.Occurrence is null || row.EditTarget.Occurrence == editing.Target.Occurrence));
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
                problem.Item == editing.Target.Item && (problem.Occurrence is null || problem.Occurrence == state.Citation[index].EditTarget.Occurrence) &&
                state.Forms.Contains(CitationForm.Normal)
                ? choices.Forms.Where(option => option.Form == current || option.Form == CitationForm.Normal).ToArray()
                : []);
            return;
        }

        var request = new PickerFormsRequest(rendered.ContentHash, editing.Target.Index, rendered.Ticket);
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
                examples = (await engine.PickerFormsAsync(request, closing.Token)).Forms;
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
