using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Documents;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Markup;
using Microsoft.UI.Xaml.Media;
using Windows.System;
using Windows.UI.Text;

namespace IbisPicker;

// The format chooser draws the engine's grouped search results inline, where the results were, as on the
// Mac and GNOME: the list on the leading side, this citation's preview beside it. Highlighting previews;
// accepting applies the format once, or remembers it when allowed and requested.
public sealed partial class PickerWindow
{
    private bool changingFormat;
    /// <summary>The format chooser holds the picker's middle, in place of the results and the citation.</summary>
    private bool formatOpen;
    private readonly TextBox formatSearch = new() { IsSpellCheckEnabled = false, IsTextPredictionEnabled = false };
    private readonly CheckBox formatRemember = new() { MinWidth = 0 };
    private readonly ListView formatList = new() { SelectionMode = ListViewSelectionMode.Single, Padding = new Thickness(0) };
    // The live preview sits under a divider; its ink follows the picker's theme.
    private readonly Border formatPreviewBand = Themed.Divided();
    private readonly DropDownButton formatProject = new() { Visibility = Visibility.Collapsed };
    private readonly StackPanel formatMore = new() { Orientation = Orientation.Horizontal, Spacing = 4 };
    private const int FormatHeadingHeight = 28;
    private PickerFormatMenuRequest? formatMenuRequest;
    private string? formatHighlight;
    private long formatPreviewRequest;

    private void ConfigureFormats()
    {
        formatPreviewBand.Visibility = Visibility.Collapsed;
        AutomationProperties.SetAutomationId(formatSearch, "FormatSearch");
        // The list on the leading side, the preview page beside it, as the Mac lays the chooser out.
        var content = new Grid { RowSpacing = 8, ColumnSpacing = 16 };
        content.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        content.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        for (int row = 0; row < 4; row++)
            content.RowDefinitions.Add(new RowDefinition { Height = row == 2 ? new GridLength(1, GridUnitType.Star) : GridLength.Auto });
        Grid.SetRow(formatRemember, 1);
        Grid.SetRow(formatList, 2);
        Grid.SetRow(formatMore, 3);
        Grid.SetColumn(formatPreviewBand, 1);
        Grid.SetRowSpan(formatPreviewBand, 3);
        Grid.SetColumn(formatProject, 1);
        Grid.SetRow(formatProject, 3);
        content.Children.Add(formatProject);
        formatPreviewBand.VerticalAlignment = VerticalAlignment.Stretch;
        content.Children.Add(formatSearch);
        content.Children.Add(formatRemember);
        content.Children.Add(formatList);
        content.Children.Add(formatPreviewBand);
        content.Children.Add(formatMore);
        FormatArea.Children.Add(content);
        FormatChooser.Click += (_, _) =>
        {
            if (!CloseFormats())
                OpenFormats();
        };
        formatSearch.TextChanged += (_, _) => LoadFormats();
        formatSearch.KeyDown += FormatSearchKey;
        formatList.SelectionChanged += (_, _) =>
        {
            ClearFormatPreview();
            if (formatList.SelectedItem is FormatRow { Tag: PickerFormatOption format })
            {
                formatHighlight = format.Id;
                PreviewFormat(format.Id);
            }
        };
        formatList.SizeChanged += (_, args) =>
        {
            if (args.NewSize.Height < args.PreviousSize.Height && formatList.SelectedItem is FormatRow row)
                formatList.ScrollIntoView(row);
        };
        formatList.IsItemClickEnabled = true;
        formatList.ItemClick += (_, args) =>
        {
            // An item that is its own container reports either itself or its content.
            var clicked = formatList.Items.OfType<FormatRow>()
                .FirstOrDefault(item => ReferenceEquals(item, args.ClickedItem) || ReferenceEquals(item.Content, args.ClickedItem));
            if (clicked is not null)
                PickFormat(clicked);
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
        if (formatOpen)
        {
            if (FormatChooser.IsEnabled)
                LoadFormats();
            else
                CloseFormats();
        }
    }

    /// <summary>Opens the chooser in the picker's middle; the citation and results return when it closes.</summary>
    private void OpenFormats()
    {
        if (formatOpen || !FormatChooser.IsEnabled)
            return;
        CloseDetails();
        ClosePeek();
        formatOpen = true;
        FormatArea.Visibility = Visibility.Visible;
        SuggestionArea.Visibility = Visibility.Collapsed;
        ShowResultsArea();
        ShowPreviewStrip();
        BuildFormatMenu();
        dispatcher.TryEnqueue(() => formatSearch.Focus(FocusState.Programmatic));
    }

    /// <summary>Closes the chooser. False when it was not open.</summary>
    private bool CloseFormats()
    {
        if (!formatOpen)
            return false;
        formatOpen = false;
        formatMenuRequest = null;
        formatHighlight = null;
        ClearFormatPreview();
        FormatArea.Visibility = Visibility.Collapsed;
        SuggestionArea.Visibility = Visibility.Visible;
        ShowResultsArea();
        ShowPreviewStrip();
        if (active && Search.IsEnabled)
            Search.Focus(FocusState.Programmatic);
        return true;
    }

    private void BuildFormatMenu()
    {
        formatSearch.PlaceholderText = SettingsDeclaration.Text("searchFormats");
        AutomationProperties.SetName(formatSearch, formatSearch.PlaceholderText);
        formatMore.Children.Clear();
        formatProject.Visibility = Visibility.Collapsed;
        if (shownState is not { FormatScope: { } scope } state)
            return;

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
            string usual = catalog?.Formats.FirstOrDefault(format => format.Id == scope.Format)?.Name ?? SettingsDeclaration.Text("formatDefault");
            formatMore.Children.Add(MoreButton(SettingsDeclaration.Text("formatLibraryUsual", usual), () => SubmitAct(new PickerIntentUseFormat())));
        }
        if (state.Screen.RememberedFormatOwner is { } remembered)
            formatMore.Children.Add(MoreButton(SettingsDeclaration.Text("formatForget", remembered),
                () => ChangeSavedFormat(new PickerChangeFormatRequestForget(scope))));
        formatMore.Visibility = formatMore.Children.Count == 0 ? Visibility.Collapsed : Visibility.Visible;
        formatSearch.Text = "";
        LoadFormats();
    }

    private HyperlinkButton MoreButton(string label, System.Action run)
    {
        var button = new HyperlinkButton { Content = label, Padding = new Thickness(4, 2, 4, 2), FontSize = 12 };
        button.Click += (_, _) =>
        {
            CloseFormats();
            dispatcher.TryEnqueue(() => run());
        };
        return button;
    }

    private bool IsCurrentFormatMenu(PickerFormatMenuRequest request) =>
        formatOpen && ReferenceEquals(formatMenuRequest, request) &&
        shownState?.Revision == request.Revision && formatSearch.Text == request.Query;

    private void LoadFormats()
    {
        if (!formatOpen || shownState is not { FormatScope: not null } state)
            return;
        var request = new PickerFormatMenuRequest(formatSearch.Text, state.Revision);
        if (formatMenuRequest == request)
            return;

        if (formatMenuRequest?.Query != request.Query)
            formatHighlight = null;
        formatMenuRequest = request;
        ClearFormatPreview();
        formatList.Items.Clear();
        Enqueue(async engine =>
        {
            if (!IsCurrentFormatMenu(request))
                return;

            try
            {
                var menu = await engine.FormatMenuAsync(request, closing.Token);
                if (IsCurrentFormatMenu(request))
                    FillFormats(menu, state);
            }
            catch (PickerRequestException refusal)
            {
                if (IsCurrentFormatMenu(request))
                {
                    var error = FormatHeading(refusal.Error.Text);
                    AutomationProperties.SetAutomationId(error, "FormatSearchError");
                    formatList.Items.Add(error);
                }
            }
        });
    }

    private void FillFormats(PickerFormatMenu menu, PickerState state)
    {
        // A project selected for this writing app can append citations to its bibliography.
        if (state.FormatScope is { } scope && menu.Projects.Length > 0)
        {
            var projects = new MenuFlyout();
            TrackFlyout(projects);
            void Select(string? project)
            {
                if (CloseFormats())
                    ChangeSavedFormat(new PickerChangeFormatRequestSelectProject(scope, project));
            }
            projects.Items.Add(MenuItem(menu.NoProjectLabel, () => Select(null)));
            foreach (string project in menu.Projects)
                projects.Items.Add(MenuItem(project, () => Select(project)));
            formatProject.Content = scope.Project ?? menu.ProjectLabel;
            AutomationProperties.SetName(formatProject, menu.ProjectLabel);
            formatProject.Flyout = projects;
            formatProject.Visibility = Visibility.Visible;
        }
        else
            formatProject.Visibility = Visibility.Collapsed;

        foreach (var group in menu.Groups)
        {
            formatList.Items.Add(FormatHeading(group.Label));
            foreach (var format in group.Formats)
                formatList.Items.Add(FormatItem(format, state));
        }
        if (formatList.Items.Count == 0)
        {
            var empty = FormatHeading(SettingsDeclaration.Text("noFormats"));
            AutomationProperties.SetAutomationId(empty, "FormatNoMatches");
            formatList.Items.Add(empty);
        }
        var highlight = formatList.Items.OfType<FormatRow>()
            .FirstOrDefault(row => row.Tag is PickerFormatOption option && option.Id == formatHighlight);
        if (highlight is null)
            MoveFormat(0);
        else
        {
            formatList.SelectedItem = highlight;
            formatList.ScrollIntoView(highlight);
        }
    }

    private static ListViewItem FormatHeading(string label)
    {
        var text = Themed.SecondaryText("CaptionTextBlockStyle");
        text.Text = label;
        text.TextWrapping = TextWrapping.Wrap;
        var heading = new ListViewItem
        {
            Content = text,
            IsHitTestVisible = false,
            IsTabStop = false,
            MinHeight = FormatHeadingHeight,
            Padding = new Thickness(12, 8, 12, 2),
        };
        AutomationProperties.SetHeadingLevel(heading, Microsoft.UI.Xaml.Automation.Peers.AutomationHeadingLevel.Level2);
        return heading;
    }

    private FormatRow FormatItem(PickerFormatOption format, PickerState state)
    {
        bool current = format.Id == state.Format;
        var row = new Grid { ColumnSpacing = 8 };
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        row.Children.Add(new TextBlock { Text = format.Name, TextWrapping = TextWrapping.Wrap, VerticalAlignment = VerticalAlignment.Center });
        if (current)
        {
            var check = new FontIcon { Glyph = "", FontSize = 12, VerticalAlignment = VerticalAlignment.Center };
            Grid.SetColumn(check, 1);
            row.Children.Add(check);
        }
        var item = new FormatRow(PickFormat) { Content = row, Tag = format,
            MinHeight = LayoutTokens.PickerFormatRow,
            HorizontalContentAlignment = HorizontalAlignment.Stretch };
        AutomationProperties.SetName(item, format.Name);
        AutomationProperties.SetAutomationId(item, $"FormatChoice-{format.Id}");
        ToolTipService.SetToolTip(item, format.Name);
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
            case VirtualKey.Enter when formatList.SelectedItem is FormatRow row:
                PickFormat(row);
                break;
            default:
                return;
        }
        args.Handled = true;
    }

    /// <summary>Move the highlight to the next format, skipping headings; 0 picks the first.</summary>
    private void MoveFormat(int step)
    {
        var rows = formatList.Items.OfType<FormatRow>().ToList();
        if (rows.Count == 0)
            return;
        int here = formatList.SelectedItem is FormatRow selected ? rows.IndexOf(selected) : -1;
        int next = step == 0 || here < 0 ? 0 : Math.Clamp(here + step, 0, rows.Count - 1);
        formatList.SelectedItem = rows[next];
        formatList.ScrollIntoView(rows[next]);
    }

    private void PickFormat(FormatRow row)
    {
        if (formatMenuRequest is not { } request || !IsCurrentFormatMenu(request) || !formatList.Items.Contains(row)
            || row.Tag is not PickerFormatOption format || shownState is not { FormatScope: { } scope })
            return;
        bool remember = formatRemember.Visibility == Visibility.Visible && formatRemember.IsChecked == true && format.CanRemember;
        long source = libraryRevision;
        long input = shownInputRevision;
        CloseFormats();
        dispatcher.TryEnqueue(() =>
        {
            if (!IsCurrent(source, input) || shownState?.Revision != request.Revision)
                return;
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
        formatPreviewBand.Child = null;
    }

    private void PreviewFormat(string id)
    {
        if (formatMenuRequest is not { } menu || !IsCurrentFormatMenu(menu))
            return;
        long request = formatPreviewRequest;
        bool Current() => formatPreviewRequest == request && IsCurrentFormatMenu(menu);
        Enqueue(async engine =>
        {
            if (!Current())
                return;

            PickerFormatPreviewResult? result;
            try
            {
                result = await engine.PreviewFormatAsync(new PickerFormatPreviewRequest(id, menu.Revision), closing.Token);
            }
            catch (PickerRequestException)
            {
                result = null;
            }
            if (Current())
                ShowFormatPreview(result);
        });
    }

    private static readonly FontFamily SampleFont = new("Cambria");

    private void ShowFormatPreview(PickerFormatPreviewResult? result)
    {
        if (result?.Citation is { } citation)
        {
            var sample = result.Sample;
            var page = new StackPanel { Spacing = 4 };
            var sentence = new Paragraph();
            if (sample?.NoteMark is { } mark)
            {
                sentence.Inlines.Add(new Run { Text = sample.Before });
                var marker = new Run { Text = mark };
                Typography.SetVariants(marker, FontVariants.Superscript);
                sentence.Inlines.Add(marker);
            }
            else
            {
                ShowDisplay(sentence.Inlines, citation.Display, citation.Text, singleLine: false);
                if (sample is not null)
                    sentence.Inlines.Insert(0, new Run { Text = sample.Before + " " });
            }
            if (sample is not null)
                sentence.Inlines.Add(new Run { Text = sample.After });
            var sentenceText = SampleText("FormatPreviewSentence", sentence);
            AutomationProperties.SetLiveSetting(sentenceText, Microsoft.UI.Xaml.Automation.Peers.AutomationLiveSetting.Polite);
            page.Children.Add(sentenceText);

            if (result.Entry is { } entry)
            {
                if (sample?.Heading is { } title)
                {
                    var heading = new TextBlock
                    {
                        Text = title, FontFamily = SampleFont, FontWeight = Microsoft.UI.Text.FontWeights.Bold,
                        Margin = new Thickness(0, 4, 0, 0), TextWrapping = TextWrapping.Wrap,
                    };
                    AutomationProperties.SetAutomationId(heading, "FormatPreviewHeading");
                    AutomationProperties.SetHeadingLevel(heading, Microsoft.UI.Xaml.Automation.Peers.AutomationHeadingLevel.Level2);
                    page.Children.Add(heading);
                }
                page.Children.Add(SampleBibliography(entry, sample?.HangingIndent == true));
            }
            if (sample?.NoteMark is { } noteMark)
            {
                var note = new Paragraph();
                ShowDisplay(note.Inlines, citation.Display, citation.Text, singleLine: false);
                note.Inlines.Insert(0, new Run { Text = noteMark + " " });
                var separator = Themed.Divided();
                separator.Child = SampleText("FormatPreviewNote", note);
                page.Children.Add(separator);
            }

            var paper = (Border)XamlReader.Load("""
                <Border xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
                        Background="{ThemeResource CardBackgroundFillColorDefaultBrush}"
                        CornerRadius="6" Padding="10,8" />
                """);
            paper.Child = page;
            var scroll = new ScrollViewer
            {
                Content = paper, IsTabStop = true,
                VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
                HorizontalScrollMode = ScrollMode.Disabled, HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
            };
            AutomationProperties.SetAutomationId(scroll, "FormatPreviewPage");
            formatPreviewBand.Child = scroll;
        }
        else
        {
            var unavailable = Themed.SecondaryText();
            unavailable.Text = SettingsDeclaration.Text("formatPreviewUnavailable");
            unavailable.TextWrapping = TextWrapping.Wrap;
            AutomationProperties.SetAutomationId(unavailable, "FormatPreviewUnavailable");
            formatPreviewBand.Child = unavailable;
        }
        formatPreviewBand.Visibility = Visibility.Visible;
    }

    private static RichTextBlock SampleBibliography(PickerPeekText entry, bool hanging)
    {
        var text = SampleText("FormatPreviewBibliography");
        foreach (var node in entry.Display.Nodes)
        {
            var entries = node.Blocks.Where(block => block.Kind == DisplayBlockKind.Entry).ToArray();
            foreach (var block in entries)
                AddParagraph(node.Content[(int)block.Start..(int)block.End]);
            // A bounded preview can end partway through an entry, which removes its block.
            if (entries.Length == 0 && node.Content.Any(run => !string.IsNullOrWhiteSpace(run.Text)))
                AddParagraph(node.Content);
        }
        if (text.Blocks.Count == 0)
            AddParagraph([new DisplayRun(entry.Text)]);
        return text;

        void AddParagraph(DisplayRun[] runs)
        {
            var paragraph = new Paragraph();
            if (hanging)
            {
                const double indent = 24;
                paragraph.Margin = new Thickness(indent, 0, 0, 0);
                paragraph.TextIndent = -indent;
            }
            AppendDisplayRuns(paragraph.Inlines, runs, singleLine: false);
            text.Blocks.Add(paragraph);
        }
    }

    private static RichTextBlock SampleText(string id, Paragraph? paragraph = null)
    {
        var text = new RichTextBlock
        {
            FontFamily = SampleFont, TextWrapping = TextWrapping.Wrap, IsTextSelectionEnabled = true,
        };
        if (paragraph is not null)
            text.Blocks.Add(paragraph);
        AutomationProperties.SetAutomationId(text, id);
        return text;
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
            CloseFormats();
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
internal sealed partial class FormatRow(System.Action<FormatRow> pick) : ListViewItem
{
    protected override Microsoft.UI.Xaml.Automation.Peers.AutomationPeer OnCreateAutomationPeer() => new Peer(this, pick);

    private sealed partial class Peer(FormatRow row, System.Action<FormatRow> pick)
        : Microsoft.UI.Xaml.Automation.Peers.ListViewItemAutomationPeer(row), Microsoft.UI.Xaml.Automation.Provider.IInvokeProvider
    {
        protected override object GetPatternCore(Microsoft.UI.Xaml.Automation.Peers.PatternInterface pattern) =>
            pattern == Microsoft.UI.Xaml.Automation.Peers.PatternInterface.Invoke ? this : base.GetPatternCore(pattern);

        public void Invoke() => pick(row);
    }
}
