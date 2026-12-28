using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Data;
using Microsoft.UI.Xaml.Documents;
using Windows.UI.Text;

namespace IbisPicker;

public sealed partial class PickerWindow
{
    private CitationDetailsEditor? editor;
    private Flyout? citationFlyout;
    private bool showItemType;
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

    private void ShowCitation(PickerState? state)
    {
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
        Replaces.Text = state?.Screen.Replaces ?? "";
        Replaces.Visibility = Replaces.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        LeftOut.Text = state?.Screen.LeftOut ?? "";
        LeftOut.Visibility = LeftOut.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        LookupLine.Text = state?.Screen.LookupLine ?? "";
        LookupLine.Visibility = LookupLine.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        // Citation is what Enter sends. A search hit may join the added papers,
        // while the recent row highlighted after Add may have no part in it.
        int count = state?.Citation.Length ?? 0;
        bool allAdded = state is not null && count > 0 && state.Citation.All(entry => entry.Added);
        string? label = allAdded ? state?.Screen.ChosenLabel ?? state?.AddedLabel : null;
        if (count > 1)
            label ??= count.ToString(System.Globalization.CultureInfo.CurrentCulture);
        // Never pair the previous key with a new list of papers while formatting.
        var (text, display, warnings) = state?.Screen switch
        {
            { Preview: { Text.Length: > 0 } rendered } =>
                (rendered.Text, rendered.Display, string.Join("\n", rendered.Warnings.Select(warning => warning.Text))),
            { ShownPreview: { Text.Length: > 0 } shown, PreviewPending: var pending } when pending is not true || label is null =>
                (shown.Text, shown.Display, ""),
            _ => (null, null, ""),
        };
        ReferencesLabel.Text = label ?? "";
        ReferencesBadge.Visibility = label is not null && (text is not null || !allAdded)
            ? Visibility.Visible : Visibility.Collapsed;
        // A pending or refused preview must leave the chosen references reachable in their card.
        if (text is null && state is not null && label is not null)
        {
            string chosenText = allAdded ? label :
                string.Join(" / ", state.Citation.Select(entry => entry.Row.Title));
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
        if (state.Screen.Replaces is { } old)
            name = old + " " + name;
        if (state.Screen.LeftOut is { } loss)
            name += " " + loss;
        AutomationProperties.SetName(CitationPreviewButton, label is null ? name : $"{name}, {label}");
        ToolTipService.SetToolTip(CitationPreviewButton, warnings.Length == 0 ? text : $"{text}\n{warnings}");
        AutomationProperties.SetHelpText(CitationPreviewButton, warnings);
        ShowDisplay(Preview, display, text, singleLine: true);
        if (state.Screen.AddPage is { } missing)
            ShowMissingPage(missing);
    }

    /// <summary>The citation with a word to press where its page will stand. The word is never delivered.</summary>
    private void ShowMissingPage(PickerAddPage missing)
    {
        Preview.Inlines.Clear();
        AppendDisplayRuns(Preview.Inlines, missing.Before, singleLine: true);
        var word = new Hyperlink { UnderlineStyle = UnderlineStyle.Single };
        // The preview's theme brush can change after the first citation is drawn.
        BindingOperations.SetBinding(word, TextElement.ForegroundProperty, new Binding
        {
            Source = Preview,
            Path = new PropertyPath(nameof(Preview.Foreground)),
            Mode = BindingMode.OneWay,
        });
        word.Inlines.Add(new Run { Text = missing.Label });
        AutomationProperties.SetName(word, missing.Description);
        word.Click += (_, _) => EditDetails(missing.Target, CitationPreviewButton);
        Preview.Inlines.Add(word);
        AppendDisplayRuns(Preview.Inlines, missing.After, singleLine: true);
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
                EditDetails(edit.Target, CitationPreviewButton);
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
            OrderStatus.Text = SettingsDeclaration.Text(order.Checked is true ? "picker-order-kept" : "picker-order-style");
            OrderLabel.Text = order.Label;
            AutomationProperties.SetName(OrderButton, order.Label);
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
                    FontSize = CaptionText * TextFactor, TextWrapping = TextWrapping.Wrap });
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
            row.Click += (_, _) => EditDetails(entry.EditTarget, row);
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

    private bool CloseDetails()
    {
        bool open = citationFlyout is not null || detailsOpen;
        citationFlyout?.Hide();
        if (detailsOpen)
            SetMode(PickerMode.Results);
        return open;
    }

    private PickerEditTarget? FocusedCitation() =>
        mode == PickerMode.References &&
        Microsoft.UI.Xaml.Input.FocusManager.GetFocusedElement(Layout.XamlRoot) is Button { Tag: PickerEditTarget target }
            ? target : null;

    // A late result can change the revision and position while the draft is open.
    // Only a search suggestion lacks an occurrence and needs its original position.
    private static PickerEntry? CurrentCitationEntry(PickerEntry[] entries, PickerEditTarget target) =>
        entries.FirstOrDefault(row => row.Row.Id == target.Item &&
            (target.Occurrence is { } occurrence ? row.EditTarget.Occurrence == occurrence : row.EditTarget.Index == target.Index));

    private void EditDetails(PickerEditTarget? target, FrameworkElement? anchor = null)
    {
        if (InputPending || shownState is not { } state || catalog is null || target is null ||
            state.Citation.FirstOrDefault(row => row.EditTarget == target) is not { } entry)
            return;
        var id = target.Item;
        var occurrence = target.Occurrence;
        requestedForms = null;
        // A click on a staged occurrence edits a local draft. The page shortcut still edits live.
        bool inContext = anchor is not null && occurrence is not null;
        PickerDetails draft = entry.Details;
        editor = new CitationDetailsEditor(entry, catalog.Locators, showItemType, details =>
        {
            if (inContext)
                draft = details;
            else
                SubmitAct(new PickerIntentDetails(details, target), clearSearch: occurrence is null);
        });
        bool Commit()
        {
            if (!inContext)
                return true;
            if (shownState is not { } latest || CurrentCitationEntry(latest.Citation, target) is not { } current)
                return false;
            if (entry.Details != draft)
                SubmitAct(new PickerIntentDetails(draft, current.EditTarget));
            return true;
        }

        if (state.Citation.Length == 1 && occurrence is { } added)
        {
            var actions = new StackPanel { Orientation = Orientation.Horizontal, Spacing = DesignTokens.GapRelated };
            if (state.Screen.RepeatReference is { } label)
            {
                var repeat = new Button { Content = label };
                repeat.Click += (_, _) =>
                {
                    CloseDetails();
                    if (Commit())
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
        if (inContext)
        {
            ShowCitationFlyout(anchor!, editor, catalog.DetailsTabOrder, Commit);
            ShowDetailForms(state);
            return;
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

    private void ShowCitationFlyout(FrameworkElement anchor, CitationDetailsEditor opened,
        PickerDetailControl[] order, Func<bool> commit)
    {
        var content = opened.Content;
        var flyout = new Flyout { Content = new ScrollViewer { Content = content, MaxHeight = 420 } };
        citationFlyout = flyout;
        TrackFlyout(flyout);
        AutomationProperties.SetName(content, SettingsDeclaration.Text("editCitationLabel"));
        var actions = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Right,
            Spacing = DesignTokens.GapRelated };
        var cancel = new Button { Content = SettingsDeclaration.Text("cancel") };
        var done = new Button { Content = SettingsDeclaration.Text("done") };
        AutomationProperties.SetAutomationId(done, "ApplyDetails");
        cancel.Click += (_, _) => flyout.Hide();
        done.Click += (_, _) => Apply();
        actions.Children.Add(cancel);
        actions.Children.Add(done);
        content.Children.Add(actions);

        bool Apply()
        {
            if (editor != opened || citationFlyout != flyout)
                return false;
            CloseDetails();
            return commit();
        }

        content.PreviewKeyDown += (_, args) =>
        {
            if (PickerKeys.Pressed(args.Key, args.KeyStatus.ScanCode) is not { } key ||
                Microsoft.UI.Xaml.Input.FocusManager.GetFocusedElement(content.XamlRoot) is not Control origin ||
                origin is ComboBox { IsDropDownOpen: true })
                return;
            if (key is "Tab" or "Shift+Tab")
                args.Handled = opened.Tab(origin, order, key == "Shift+Tab", Apply);
            else if (PickerKeys.Has(Action(PickerActionId.Page)?.Keys, key))
                args.Handled = args.KeyStatus.WasKeyDown || Apply();
            else if (addKey is { } add && PickerKeys.Has([add], key))
            {
                args.Handled = true;
                if (!args.KeyStatus.WasKeyDown && commit())
                    AddAndSearch();
            }
            else if (key == "Return" && origin is TextBox)
            {
                args.Handled = true;
                if (!args.KeyStatus.WasKeyDown && Apply())
                    Press(runAction: true);
            }
        };
        flyout.Opened += (_, _) => opened.FocusLocator();
        // Escape and light dismissal leave the engine untouched and return focus to the anchor.
        flyout.Closing += (_, _) =>
        {
            if (citationFlyout != flyout)
                return;
            citationFlyout = null;
            if (editor == opened)
            {
                editor = null;
                requestedForms = null;
            }
        };
        flyout.Closed += (_, _) =>
        {
            // Rows kept their old click targets while the flyout owned focus.
            if (mode == PickerMode.References && !menuOpen && shownState is { } latest &&
                latest.Revision != opened.Target.Revision)
                ShowReferences(latest);
        };
        flyout.ShowAt(anchor);
    }

    private void ShowDetailForms(PickerState state)
    {
        if (editor is not { } editing || catalog is not { } choices)
            return;
        if (CurrentCitationEntry(state.Citation, editing.Target) is not { } entry)
        {
            CloseDetails();
            return;
        }

        var current = entry.Details.Form ?? CitationForm.Normal;
        if (state.Screen.Preview is not { Ticket.Length: > 0 } rendered || state.Forms.Length < 2)
        {
            requestedForms = null;
            // An invalid form can prevent the engine from issuing a ticket for examples.
            // Its edit fix can still return this reference to the format's default form.
            editing.ShowForms(state.Screen.Notice?.Status is { Cause: PickerProblemKind.InvalidCitation, Fix: PickerFix.EditCitation } problem &&
                problem.Item == editing.Target.Item && (problem.Occurrence is null || problem.Occurrence == entry.EditTarget.Occurrence) &&
                state.Forms.Contains(CitationForm.Normal)
                ? choices.Forms.Where(option => option.Form == current || option.Form == CitationForm.Normal).ToArray()
                : []);
            return;
        }

        var request = new PickerFormsRequest(rendered.ContentHash, entry.EditTarget.Index, rendered.Ticket);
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
