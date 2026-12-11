using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Windows.System;

namespace IbisPicker;

// The format popover: anchored to Format, opening upward, searchable. The engine's suggested and recent formats
// come first, then the grouped catalogue. One "Remember for this app" choice at the top decides whether a pick is
// remembered; otherwise it applies to this citation. Highlighting a style previews how it writes this citation.
public sealed partial class PickerWindow
{
    private bool changingFormat;
    private readonly Flyout formatFlyout = new()
    {
        Placement = FlyoutPlacementMode.TopEdgeAlignedLeft,
        ShouldConstrainToRootBounds = true,
    };
    private readonly TextBox formatSearch = new() { IsSpellCheckEnabled = false, IsTextPredictionEnabled = false };
    private readonly CheckBox formatRemember = new() { MinWidth = 0 };
    private readonly ListView formatList = new() { SelectionMode = ListViewSelectionMode.Single, Padding = new Thickness(0) };
    // The live preview sits under a divider; its ink follows the picker's theme.
    private readonly Border formatPreviewBand = Themed.Divided();
    private readonly TextBlock formatPreview = Themed.SecondaryText();
    private readonly StackPanel formatMore = new() { Orientation = Orientation.Horizontal, Spacing = 4 };
    private long formatPreviewRequest;

    private void ConfigureFormats()
    {
        formatPreview.MaxLines = 3;
        formatPreview.TextWrapping = TextWrapping.Wrap;
        formatPreview.TextTrimming = TextTrimming.CharacterEllipsis;
        formatPreview.IsTextSelectionEnabled = true;
        formatPreviewBand.Child = formatPreview;
        formatPreviewBand.Visibility = Visibility.Collapsed;
        AutomationProperties.SetLiveSetting(formatPreview, Microsoft.UI.Xaml.Automation.Peers.AutomationLiveSetting.Polite);
        var content = new Grid { RowSpacing = 8, Width = LayoutTokens.PickerFormatPopover };
        for (int row = 0; row < 5; row++)
            content.RowDefinitions.Add(new RowDefinition { Height = row == 2 ? new GridLength(1, GridUnitType.Star) : GridLength.Auto });
        Grid.SetRow(formatRemember, 1);
        Grid.SetRow(formatList, 2);
        Grid.SetRow(formatPreviewBand, 3);
        Grid.SetRow(formatMore, 4);
        content.Children.Add(formatSearch);
        content.Children.Add(formatRemember);
        content.Children.Add(formatList);
        content.Children.Add(formatPreviewBand);
        content.Children.Add(formatMore);
        formatFlyout.Content = content;
        formatFlyout.FlyoutPresenterStyle = new Style(typeof(FlyoutPresenter))
        {
            Setters = { new Setter(FrameworkElement.MaxWidthProperty, 360), new Setter(Control.PaddingProperty, new Thickness(12)) },
        };
        FormatChooser.Flyout = formatFlyout;
        TrackFlyout(formatFlyout);
        formatFlyout.Opening += (_, _) => BuildFormatMenu();
        formatFlyout.Opened += (_, _) => formatSearch.Focus(FocusState.Programmatic);
        formatFlyout.Closing += (_, _) => ClearFormatPreview();
        formatSearch.TextChanged += (_, _) => FillFormats();
        formatSearch.KeyDown += FormatSearchKey;
        formatList.SelectionChanged += (_, _) =>
        {
            ClearFormatPreview();
            if (formatList.SelectedItem is ListViewItem { Tag: PickerFormat format })
                PreviewFormat(format.Id);
        };
        formatList.IsItemClickEnabled = true;
        formatList.ItemClick += (_, args) =>
        {
            // An item that is its own container reports either itself or its content.
            var clicked = formatList.Items.OfType<ListViewItem>()
                .FirstOrDefault(item => ReferenceEquals(item, args.ClickedItem) || ReferenceEquals(item.Content, args.ClickedItem));
            if (clicked?.Tag is PickerFormat format)
                PickFormat(format);
        };
    }

    private void ShowFormat(PickerState state)
    {
        FormatLabel.Text = state.Screen.FormatName;
        FormatChooser.IsEnabled = !changingFormat && state.FormatScope is not null && state.Screen.Action(PickerActionId.Format).Enabled;
        ToolTipService.SetToolTip(FormatChooser, state.Screen.FormatContext);
        AutomationProperties.SetName(FormatChooser, state.Screen.FormatAccessibilityLabel);
        AutomationProperties.SetHelpText(FormatChooser, state.Screen.FormatContext ?? "");
        AutomationProperties.SetAcceleratorKey(FormatChooser, PickerKeys.Shown(state.Screen.Action(PickerActionId.Format)) ?? "");
    }

    private void BuildFormatMenu()
    {
        formatSearch.Text = "";
        formatSearch.PlaceholderText = SettingsDeclaration.Text("searchFormats");
        AutomationProperties.SetName(formatSearch, formatSearch.PlaceholderText);
        formatMore.Children.Clear();
        if (shownState is not { FormatScope: { } scope } state || catalog is null)
            return;

        // Capped at the space between search and the action row (320 at 432), so it never covers search.
        double room = Layout.ActualHeight - SearchArea.ActualHeight - CitationFooter.ActualHeight - LayoutTokens.PickerFormatPopoverGap;
        ((Grid)formatFlyout.Content).MaxHeight = Math.Max(0, Math.Min(LayoutTokens.PickerFormatPopover, room) - 24);

        // One choice decides whether a pick is remembered; it starts off, so a pick applies to this citation.
        bool canRemember = scope.Project is null && state.Screen.FormatOwner is not null;
        formatRemember.Visibility = canRemember ? Visibility.Visible : Visibility.Collapsed;
        formatRemember.IsChecked = false;
        if (state.Screen.FormatOwner is { } owner)
            formatRemember.Content = SettingsDeclaration.Text("formatRememberFor", owner);

        // The rest of the old menu stays one click away: why this format, the usual one, and forgetting.
        if (CanRun(PickerActionId.WhyFormat))
            formatMore.Children.Add(MoreButton(state.Screen.Action(PickerActionId.WhyFormat).Label, ExplainFormat));
        if (state.FormatHeld)
        {
            string usual = catalog.Formats.FirstOrDefault(format => format.Id == scope.Format)?.Name ?? SettingsDeclaration.Text("formatDefault");
            formatMore.Children.Add(MoreButton(SettingsDeclaration.Text("formatLibraryUsual", usual), () => SubmitAct(new PickerIntentUseFormat())));
        }
        if (state.Screen.RememberedFormatOwner is { } remembered)
            formatMore.Children.Add(MoreButton(SettingsDeclaration.Text("formatForget", remembered),
                () => ChangeSavedFormat(new PickerChangeFormatRequestForget(scope))));
        formatMore.Visibility = formatMore.Children.Count == 0 ? Visibility.Collapsed : Visibility.Visible;
        FillFormats();
    }

    private HyperlinkButton MoreButton(string label, System.Action run)
    {
        var button = new HyperlinkButton { Content = label, Padding = new Thickness(4, 2, 4, 2), FontSize = 12 };
        button.Click += (_, _) =>
        {
            formatFlyout.Hide();
            dispatcher.TryEnqueue(() => run());
        };
        return button;
    }

    /// <summary>The engine's suggested and recent formats, then the catalogue in its groups, filtered by the search.</summary>
    private void FillFormats()
    {
        ClearFormatPreview();
        formatList.Items.Clear();
        if (shownState is not { FormatScope: not null } state || catalog is not { } choices)
            return;
        string query = formatSearch.Text.Trim();
        bool Matches(PickerFormat format) => query.Length == 0 ||
            format.Name.Contains(query, StringComparison.CurrentCultureIgnoreCase) ||
            format.Group.Contains(query, StringComparison.CurrentCultureIgnoreCase);
        var shown = choices.Formats.Where(Matches).ToArray();
        var placed = new HashSet<string>();
        if (state.FormatChoices is { } ranked)
        {
            Section(ranked.SuggestedLabel, [ranked.Suggested]);
            Section(ranked.RecentLabel, ranked.Recent);
            Section(ranked.PinnedLabel, ranked.Pinned);
        }
        string? group = null;
        foreach (var format in shown.Where(format => !placed.Contains(format.Id)))
        {
            if (format.Group != group)
            {
                group = format.Group;
                formatList.Items.Add(FormatHeading(group));
            }
            formatList.Items.Add(FormatItem(format, state));
        }
        if (formatList.Items.Count == 0)
            formatList.Items.Add(FormatHeading(SettingsDeclaration.Text("noFormats")));
        MoveFormat(0);

        void Section(string label, IEnumerable<string?> ids)
        {
            var rows = ids.Select(id => shown.FirstOrDefault(format => format.Id == id))
                .OfType<PickerFormat>().Where(format => placed.Add(format.Id)).ToArray();
            if (rows.Length == 0)
                return;
            formatList.Items.Add(FormatHeading(label));
            foreach (var format in rows)
                formatList.Items.Add(FormatItem(format, state));
        }
    }

    private static ListViewItem FormatHeading(string label)
    {
        var text = Themed.SecondaryText("CaptionTextBlockStyle");
        text.Text = label;
        var heading = new ListViewItem
        {
            Content = text,
            IsHitTestVisible = false,
            IsTabStop = false,
            MinHeight = 28,
            Padding = new Thickness(12, 8, 12, 2),
        };
        AutomationProperties.SetHeadingLevel(heading, Microsoft.UI.Xaml.Automation.Peers.AutomationHeadingLevel.Level2);
        return heading;
    }

    private ListViewItem FormatItem(PickerFormat format, PickerState state)
    {
        bool current = format.Id == state.Format;
        var row = new Grid { ColumnSpacing = 8 };
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        row.Children.Add(new TextBlock { Text = format.Name, TextTrimming = TextTrimming.CharacterEllipsis, VerticalAlignment = VerticalAlignment.Center });
        if (current)
        {
            var check = new FontIcon { Glyph = "", FontSize = 12, VerticalAlignment = VerticalAlignment.Center };
            Grid.SetColumn(check, 1);
            row.Children.Add(check);
        }
        var item = new FormatRow(() => PickFormat(format)) { Content = row, Tag = format,
            MinHeight = LayoutTokens.PickerFormatRow, Height = LayoutTokens.PickerFormatRow,
            HorizontalContentAlignment = HorizontalAlignment.Stretch };
        AutomationProperties.SetName(item, format.Name);
        if (current)
            AutomationProperties.SetItemStatus(item, SettingsDeclaration.Text("cited"));
        return item;
    }

    private void FormatSearchKey(object sender, KeyRoutedEventArgs args)
    {
        switch (args.Key)
        {
            case VirtualKey.Down:
                MoveFormat(+1);
                break;
            case VirtualKey.Up:
                MoveFormat(-1);
                break;
            case VirtualKey.Enter when formatList.SelectedItem is ListViewItem { Tag: PickerFormat format }:
                PickFormat(format);
                break;
            default:
                return;
        }
        args.Handled = true;
    }

    /// <summary>Move the highlight to the next format, skipping headings; 0 picks the first.</summary>
    private void MoveFormat(int step)
    {
        var rows = formatList.Items.OfType<ListViewItem>().Where(item => item.Tag is PickerFormat).ToList();
        if (rows.Count == 0)
            return;
        int here = formatList.SelectedItem is ListViewItem selected ? rows.IndexOf(selected) : -1;
        int next = step == 0 || here < 0 ? 0 : Math.Clamp(here + step, 0, rows.Count - 1);
        formatList.SelectedItem = rows[next];
        formatList.ScrollIntoView(rows[next]);
    }

    private void PickFormat(PickerFormat format)
    {
        if (shownState is not { FormatScope: { } scope })
            return;
        bool remember = formatRemember.Visibility == Visibility.Visible && formatRemember.IsChecked == true && !format.OnceOnly;
        formatFlyout.Hide();
        dispatcher.TryEnqueue(() =>
        {
            if (remember)
                ChangeSavedFormat(new PickerChangeFormatRequestRemember(scope, format.Id));
            else
                SubmitAct(new PickerIntentUseFormat(format.Id));
        });
    }

    private void ClearFormatPreview()
    {
        formatPreviewRequest++;
        formatPreviewBand.Visibility = Visibility.Collapsed;
        formatPreview.Text = "";
        ToolTipService.SetToolTip(formatPreview, null);
    }

    private void PreviewFormat(string id)
    {
        if (shownState is not { } state)
            return;
        long request = formatPreviewRequest;
        ulong revision = state.Revision;
        bool Current() => formatPreviewRequest == request && shownState?.Revision == revision;
        Enqueue(async engine =>
        {
            if (!Current())
                return;

            string? text;
            try
            {
                var result = await engine.PreviewFormatAsync(new PickerFormatPreviewRequest(id, revision), closing.Token);
                text = result.Entry is { } entry && result.Citation is { } citation
                    ? $"{citation.Text}\n{entry.Text}"
                    : result.Citation?.Text;
            }
            catch (PickerRequestException)
            {
                text = null;
            }
            if (Current())
            {
                formatPreview.Text = text ?? SettingsDeclaration.Text("formatPreviewUnavailable");
                formatPreviewBand.Visibility = Visibility.Visible;
                ToolTipService.SetToolTip(formatPreview, formatPreview.Text);
            }
        });
    }

    private void ExplainFormat()
    {
        if (shownState is not { } state || !CanRun(PickerActionId.WhyFormat))
            return;
        long source = libraryRevision;
        long input = inputRevision;
        bool Current() => IsCurrent(source, input) && shownState?.Revision == state.Revision && AppWindow.IsVisible;
        Enqueue(async engine =>
        {
            if (!Current())
                return;
            var reply = await engine.WhyFormatAsync(state.Revision, closing.Token);
            if (!Current() || !active || menuOpen)
                return;

            var content = new StackPanel { Spacing = 8, Width = 320 };
            var flyout = new Flyout { Content = new ScrollViewer { Content = content, MaxHeight = 420 } };
            AddText(reply.Title, "SubtitleTextBlockStyle");
            AddText(reply.Reason);
            foreach (var option in reply.Options)
            {
                var name = AddText(option.Name, "BodyStrongTextBlockStyle");
                name.Margin = new Thickness(0, 8, 0, 0);
                AddText(option.Label, "CaptionTextBlockStyle");
                AddText(option.Text ?? SettingsDeclaration.Text("formatPreviewUnavailable")).IsTextSelectionEnabled = true;
                if (option.UseOnce is { } once)
                    AddAction(reply.UseOnceLabel, option.Name, () => SubmitAct(new PickerIntentUseFormat(once.Id)));
                if (option.MakeDefault is { } save)
                    AddAction(reply.MakeDefaultLabel, option.Name, () => ChangeSavedFormat(save));
            }
            TrackFlyout(flyout);
            flyout.ShowAt(FormatChooser);

            TextBlock AddText(string text, string style = "BodyTextBlockStyle")
            {
                var label = new TextBlock
                {
                    Text = text,
                    TextWrapping = TextWrapping.WrapWholeWords,
                    Style = (Style)Application.Current.Resources[style],
                };
                content.Children.Add(label);
                return label;
            }

            void AddAction(string label, string format, System.Action run)
            {
                var button = new Button { Content = label };
                AutomationProperties.SetName(button, $"{label} · {format}");
                button.Click += (_, _) =>
                {
                    flyout.Hide();
                    if (Current())
                        run();
                };
                content.Children.Add(button);
            }
        });
    }

    private void ChangeSavedFormat(PickerChangeFormatRequest request)
    {
        if (changingFormat || !Search.IsEnabled)
            return;

        changingFormat = true;
        FormatChooser.IsEnabled = false;
        long input = BeginInput();
        long source = libraryRevision;
        Enqueue(async engine =>
        {
            try
            {
                var state = await engine.ChangeFormatAsync(request, closing.Token);
                ApplyReply(state, source, input);
            }
            catch (PickerRequestException refusal)
            {
                await RecoverPicker(engine, source, input, refusal);
            }
            finally
            {
                changingFormat = false;
                if (shownState is { } state && !closing.IsCancellationRequested)
                    ShowFormat(state);
            }
        });
    }
}

/// <summary>A format in the popover; assistive technology can invoke it to pick, as a click does.</summary>
internal sealed partial class FormatRow(System.Action pick) : ListViewItem
{
    protected override Microsoft.UI.Xaml.Automation.Peers.AutomationPeer OnCreateAutomationPeer() => new Peer(this, pick);

    private sealed partial class Peer(FormatRow row, System.Action pick)
        : Microsoft.UI.Xaml.Automation.Peers.ListViewItemAutomationPeer(row), Microsoft.UI.Xaml.Automation.Provider.IInvokeProvider
    {
        protected override object GetPatternCore(Microsoft.UI.Xaml.Automation.Peers.PatternInterface pattern) =>
            pattern == Microsoft.UI.Xaml.Automation.Peers.PatternInterface.Invoke ? this : base.GetPatternCore(pattern);

        public void Invoke() => pick();
    }
}
