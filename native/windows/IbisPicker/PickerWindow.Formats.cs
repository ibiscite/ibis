using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Documents;
using Microsoft.UI.Xaml.Media;
using Windows.Foundation;
using Windows.UI.Text;

namespace IbisPicker;

// The format chooser draws the engine's grouped search results inline, where the results were, as on the
// Mac and GNOME: the list first, followed by the citation preview. Highlighting previews;
// accepting applies the format once, or remembers it when allowed and requested.
public sealed partial class PickerWindow
{
    private bool changingFormat;
    private readonly MenuFlyout formatMore = new();
    private readonly ListView formatList = new() { SelectionMode = ListViewSelectionMode.Single, Padding = new Thickness(0) };
    private IEnumerable<ListViewItem> FormatRows => formatList.Items.OfType<ListViewItem>().Where(row => row.Tag is PickerFormatOption);
    private readonly Border formatPreviewBand = new();
    private const int FormatHeadingHeight = 28;
    private PickerFormatMenuRequest? formatMenuRequest;
    private long formatPreviewRequest;
    private bool formatSampleStacked;

    private void ConfigureFormats()
    {
        formatPreviewBand.Visibility = Visibility.Collapsed;
        FormatMark.Text = SettingsRows.TypeSample;
        FormatBack.Content = SettingsDeclaration.Text("formatBackToReferences");
        FormatOptions.Content = SettingsDeclaration.Text("formatOptions");
        FormatOptions.Flyout = formatMore;
        TrackFlyout(formatMore);
        FormatOnce.Content = SettingsDeclaration.Text("useOnce");
        FormatBack.Click += (_, _) => CloseFormats();
        FormatRemember.Click += (_, _) => AcceptFormat(remember: true);
        FormatOnce.Click += (_, _) => AcceptFormat();
        FormatChooser.Click += (_, _) => OpenFormats();
        // TextChanged can arrive after a clipboard retry.
        Search.TextChanging += (_, _) =>
        {
            if (formatOpen)
                CancelDelivery();
        };
        FormatArea.ColumnSpacing = DesignTokens.GapSection;
        FormatArea.SizeChanged += (_, _) => ReflowFormatSample();
        FormatArea.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        FormatArea.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        Grid.SetColumn(formatPreviewBand, 1);
        FormatArea.Children.Add(formatList);
        FormatArea.Children.Add(formatPreviewBand);
        formatList.SelectionChanged += (_, _) =>
        {
            ClearFormatPreview();
            var format = (formatList.SelectedItem as ListViewItem)?.Tag as PickerFormatOption;
            ReflowFormatSample();
            FormatOnce.IsEnabled = !changingFormat && format is not null;
            FormatRemember.IsEnabled = FormatOnce.IsEnabled && format?.CanRemember == true;
            if (format is not null)
            {
                PreviewFormat(format.Id);
            }
        };
        formatList.SizeChanged += (_, args) =>
        {
            if (args.NewSize.Height < args.PreviousSize.Height && formatList.SelectedItem is ListViewItem row)
                formatList.ScrollIntoView(row);
        };
    }

    private void ReflowFormatSample()
    {
        if (FormatArea.ActualWidth <= 0 || formatList.SelectedItem is not ListViewItem { Content: Grid choice })
            return;
        choice.Measure(new Size(double.PositiveInfinity, double.PositiveInfinity));
        var padding = FormatArea.Padding;
        double column = (FormatArea.ActualWidth - padding.Left - padding.Right - DesignTokens.GapSection) / 2;
        // A stacked sample comes after the trailing tools in the shared order.
        bool stack = choice.DesiredSize.Width + 2 * DesignTokens.GapGroup > column
            || Collapses(CollapseRole.Sample);
        if (stack == formatSampleStacked)
            return;
        formatSampleStacked = stack;
        FormatArea.ColumnDefinitions.Clear();
        FormatArea.RowDefinitions.Clear();
        FormatArea.RowSpacing = stack ? DesignTokens.GapSection : 0;
        var tracks = new GridLength(1, GridUnitType.Star);
        if (stack)
        {
            FormatArea.RowDefinitions.Add(new RowDefinition { Height = tracks });
            FormatArea.RowDefinitions.Add(new RowDefinition { Height = tracks });
        }
        else
        {
            FormatArea.ColumnDefinitions.Add(new ColumnDefinition { Width = tracks });
            FormatArea.ColumnDefinitions.Add(new ColumnDefinition { Width = tracks });
        }
        Grid.SetColumn(formatPreviewBand, stack ? 0 : 1);
        Grid.SetRow(formatPreviewBand, stack ? 1 : 0);
    }

    private void ShowFormat(PickerState state)
    {
        FormatLabel.Text = state.Screen.FormatName;
        FormatChooser.IsEnabled = !changingFormat && state.FormatScope is not null && state.Screen.Action(PickerActionId.Format).Enabled;
        ToolTipService.SetToolTip(FormatChooser, state.Screen.FormatContext);
        AutomationProperties.SetName(FormatChooser, state.Screen.FormatAccessibilityLabel);
        AutomationProperties.SetHelpText(FormatChooser, state.Screen.FormatContext ?? "");
        AutomationProperties.SetAcceleratorKey(FormatChooser, PickerKeys.Shown(state.Screen.Action(PickerActionId.Format)) ?? "");
        if (formatOpen && !changingFormat)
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
        if (formatOpen || !FormatChooser.IsEnabled || palette is not null)
            return;
        CancelDelivery();
        CancelResultAnnouncement();
        SetMode(PickerMode.Formats);
        LoadFormats();
    }

    private bool CloseFormats() => formatOpen && SetMode(PickerMode.Results);

    private void BuildFormatMenu(PickerFormatMenu menu, PickerState state)
    {
        FormatRemember.Content = menu.RememberLabel;
        FormatRemember.Visibility = menu.RememberLabel is null ? Visibility.Collapsed : Visibility.Visible;
        formatMore.Items.Clear();
        if (state.FormatScope is not { } scope)
            return;

        if (menu.Projects.Length > 0)
        {
            var projects = new MenuFlyoutSubItem { Text = menu.ProjectLabel };
            projects.Items.Add(Choice(menu.NoProjectLabel, new PickerChangeFormatRequestSelectProject(scope)));
            foreach (var project in menu.Projects)
                projects.Items.Add(Choice(project, new PickerChangeFormatRequestSelectProject(scope, project)));
            formatMore.Items.Add(projects);
        }
        if (menu.Locales.Length > 0)
        {
            var locales = new MenuFlyoutSubItem { Text = menu.LocaleLabel };
            locales.Items.Add(Choice(menu.DefaultLocaleLabel, new PickerChangeFormatRequestCitationLocale()));
            foreach (var locale in menu.Locales)
                locales.Items.Add(Choice(locale.Label, new PickerChangeFormatRequestCitationLocale(locale.Id)));
            formatMore.Items.Add(locales);
        }
        if (CanRun(PickerActionId.WhyFormat))
            formatMore.Items.Add(Option(state.Screen.Action(PickerActionId.WhyFormat).Label, ExplainFormat));
        if (state.FormatHeld)
        {
            string usual = catalog?.Formats.FirstOrDefault(format => format.Id == scope.Format)?.Name ?? SettingsDeclaration.Text("formatDefault");
            formatMore.Items.Add(Option(SettingsDeclaration.Text("formatLibraryUsual", usual), () => SubmitAct(new PickerIntentUseFormat())));
        }
        if (state.Screen.RememberedFormatOwner is { } remembered)
            formatMore.Items.Add(Choice(SettingsDeclaration.Text("formatForget", remembered), new PickerChangeFormatRequestForget(scope)));
        FormatOptions.IsEnabled = formatMore.Items.Count > 0;

        MenuFlyoutItem Choice(string label, PickerChangeFormatRequest request) =>
            Option(label, () => ChangeSavedFormat(request));

        MenuFlyoutItem Option(string label, System.Action run) => MenuItem(label, () =>
        {
            if (CloseFormats())
                run();
        });
    }

    private bool IsCurrentFormatMenu(PickerFormatMenuRequest request) =>
        formatOpen && ReferenceEquals(formatMenuRequest, request) &&
        shownState?.Revision == request.Revision && Search.Text == request.Query;

    private void LoadFormats()
    {
        if (!formatOpen || changingFormat || shownState is not { FormatScope: not null } state)
            return;
        if (formatMenuRequest is { } previous && previous.Query == Search.Text && previous.Revision == state.Revision)
            return;
        var selected = (formatList.SelectedItem as ListViewItem)?.Tag as PickerFormatOption;
        var request = new PickerFormatMenuRequest(Search.Text, state.Revision, selected?.Id ?? formatMenuRequest?.Selection);
        formatMenuRequest = request;
        ClearFormatPreview();
        FormatOptions.IsEnabled = FormatOnce.IsEnabled = FormatRemember.IsEnabled = false;
        formatList.Items.Clear();
        Enqueue(async engine =>
        {
            if (!IsCurrentFormatMenu(request))
                return;

            try
            {
                var menu = await engine.PickerFormatMenuAsync(request, closing.Token);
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
        BuildFormatMenu(menu, state);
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
        var highlight = FormatRows
            .FirstOrDefault(row => row.Tag is PickerFormatOption option && option.Id == menu.PreferredSelection);
        if (highlight is not null)
        {
            formatList.SelectedItem = highlight;
            formatList.ScrollIntoView(highlight);
        }
    }

    private ListViewItem FormatHeading(string label)
    {
        var text = Themed.SecondaryText("CaptionTextBlockStyle");
        text.Text = label;
        text.TextWrapping = TextWrapping.Wrap;
        TrackPickerText(text);
        var heading = new ListViewItem
        {
            Content = text,
            IsHitTestVisible = false,
            IsEnabled = false,
            IsTabStop = false,
            MinHeight = FormatHeadingHeight,
            Padding = new Thickness(DesignTokens.GapGroup, DesignTokens.GapRelated, DesignTokens.GapGroup, DesignTokens.GapTight),
        };
        AutomationProperties.SetHeadingLevel(heading, Microsoft.UI.Xaml.Automation.Peers.AutomationHeadingLevel.Level2);
        return heading;
    }

    private ListViewItem FormatItem(PickerFormatOption format, PickerState state)
    {
        bool current = format.Id == state.Format;
        var row = new Grid { ColumnSpacing = DesignTokens.GapRelated };
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var name = new TextBlock { Text = format.Name, TextWrapping = TextWrapping.Wrap,
            VerticalAlignment = VerticalAlignment.Center };
        TrackPickerText(name);
        row.Children.Add(name);
        var pin = new Button
        {
            Content = new FontIcon { Glyph = format.Pinned ? "\uE735" : "\uE734", FontSize = 14 },
            Style = (Style)Application.Current.Resources["SubtleButtonStyle"],
            Padding = new Thickness(DesignTokens.GapTight),
        };
        string label = SettingsDeclaration.Text(format.Pinned ? "unpinFormat" : "pinFormat");
        AutomationProperties.SetName(pin, label);
        ToolTipService.SetToolTip(pin, label);
        pin.Click += (_, _) =>
        {
            ChangeSavedFormat(new PickerChangeFormatRequestPin(format.Id, !format.Pinned));
        };
        Grid.SetColumn(pin, 2);
        row.Children.Add(pin);
        if (current)
        {
            var check = new FontIcon { Glyph = "", FontSize = 12, VerticalAlignment = VerticalAlignment.Center };
            Grid.SetColumn(check, 1);
            row.Children.Add(check);
        }
        var item = new ListViewItem { Content = row, Tag = format,
            MinHeight = LayoutTokens.PickerFormatRow,
            HorizontalContentAlignment = HorizontalAlignment.Stretch };
        AutomationProperties.SetName(item, format.Name);
        AutomationProperties.SetAutomationId(item, $"FormatChoice-{format.Id}");
        ToolTipService.SetToolTip(item, format.Name);
        if (current)
            AutomationProperties.SetItemStatus(item, SettingsDeclaration.Text("currentFormat"));
        return item;
    }

    private bool FormatSearchKey(string pressed)
    {
        switch (pressed)
        {
            case "Down": MoveFormat(+1); break;
            case "Up": MoveFormat(-1); break;
            case "Return": AcceptFormat(); break;
            default: return false;
        }
        return true;
    }

    /// <summary>Move the highlight to the next format, skipping headings.</summary>
    private void MoveFormat(int step)
    {
        var rows = FormatRows.ToList();
        if (rows.Count == 0)
            return;
        int here = formatList.SelectedItem is ListViewItem selected ? rows.IndexOf(selected) : -1;
        if (here < 0)
            return;
        int next = Math.Clamp(here + step, 0, rows.Count - 1);
        formatList.SelectedItem = rows[next];
        formatList.ScrollIntoView(rows[next]);
    }

    private void AcceptFormat(bool remember = false)
    {
        if (changingFormat || formatMenuRequest is not { } request || !IsCurrentFormatMenu(request)
            || formatList.SelectedItem is not ListViewItem { Tag: PickerFormatOption format } || shownState is not { FormatScope: { } scope }
            || (remember && (FormatRemember.Visibility != Visibility.Visible || !format.CanRemember)))
            return;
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
                result = await engine.PickerFormatPreviewAsync(new PickerFormatPreviewRequest(id, menu.Revision), closing.Token);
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
            var page = new StackPanel { Spacing = DesignTokens.GapTight };
            if (formatList.SelectedItem is ListViewItem { Tag: PickerFormatOption selected })
            {
                var name = new TextBlock { Text = selected.Name, TextWrapping = TextWrapping.Wrap };
                AutomationProperties.SetHeadingLevel(name, Microsoft.UI.Xaml.Automation.Peers.AutomationHeadingLevel.Level2);
                TrackPickerText(name);
                page.Children.Add(name);
            }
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

            if (sample?.NoteMark is { } noteMark)
            {
                var note = new Paragraph();
                ShowDisplay(note.Inlines, citation.Display, citation.Text, singleLine: false);
                note.Inlines.Insert(0, new Run { Text = noteMark + " " });
                var separator = Themed.Divided();
                separator.Child = SampleText("FormatPreviewNote", note);
                page.Children.Add(separator);
            }
            if (result.Entry is { } entry)
            {
                if (sample?.Heading is { } title)
                {
                    var heading = new TextBlock
                    {
                        Text = title, FontFamily = SampleFont, FontWeight = Microsoft.UI.Text.FontWeights.Bold,
                        Margin = new Thickness(0, DesignTokens.GapTight, 0, 0), TextWrapping = TextWrapping.Wrap,
                    };
                    AutomationProperties.SetAutomationId(heading, "FormatPreviewHeading");
                    AutomationProperties.SetHeadingLevel(heading, Microsoft.UI.Xaml.Automation.Peers.AutomationHeadingLevel.Level2);
                    TrackPickerText(heading);
                    page.Children.Add(heading);
                }
                page.Children.Add(SampleBibliography(entry, sample?.HangingIndent == true));
            }

            var scroll = new ScrollViewer
            {
                Content = page, IsTabStop = true,
                VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
                HorizontalScrollMode = ScrollMode.Disabled, HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
            };
            AutomationProperties.SetAutomationId(scroll, "FormatPreviewPage");
            formatPreviewBand.Child = scroll;
            ReflowFormatSample();
        }
        else
        {
            var unavailable = Themed.SecondaryText();
            unavailable.Text = SettingsDeclaration.Text("formatPreviewUnavailable");
            unavailable.TextWrapping = TextWrapping.Wrap;
            TrackPickerText(unavailable);
            AutomationProperties.SetAutomationId(unavailable, "FormatPreviewUnavailable");
            formatPreviewBand.Child = unavailable;
        }
        formatPreviewBand.Visibility = Visibility.Visible;
    }

    private RichTextBlock SampleBibliography(PickerPeekText entry, bool hanging)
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

    private RichTextBlock SampleText(string id, Paragraph? paragraph = null)
    {
        var text = new RichTextBlock
        {
            FontFamily = SampleFont, TextWrapping = TextWrapping.Wrap, IsTextSelectionEnabled = true,
        };
        if (paragraph is not null)
            text.Blocks.Add(paragraph);
        AutomationProperties.SetAutomationId(text, id);
        TrackPickerText(text);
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
            var reply = await engine.PickerWhyFormatAsync(new(state.Revision), closing.Token);
            if (!Current() || !active || menuOpen)
                return;

            var content = new StackPanel { Spacing = DesignTokens.GapRelated, Width = 320 };
            var flyout = new Flyout { Content = new ScrollViewer { Content = content, MaxHeight = 420 } };
            AddText(reply.Title, "SubtitleTextBlockStyle");
            AddText(reply.Reason);
            foreach (var option in reply.Options)
            {
                var name = AddText(option.Name, "BodyStrongTextBlockStyle");
                name.Margin = new Thickness(0, DesignTokens.GapRelated, 0, 0);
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
        FormatError.IsOpen = false;
        formatMenuRequest = null;
        FormatOptions.IsEnabled = FormatOnce.IsEnabled = FormatRemember.IsEnabled = false;
        FormatChooser.IsEnabled = false;
        long input = BeginInput();
        long source = libraryRevision;
        Enqueue(async engine =>
        {
            try
            {
                var state = await engine.PickerChangeFormatAsync(request, closing.Token);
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
