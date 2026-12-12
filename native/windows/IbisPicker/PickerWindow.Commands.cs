using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Windows.System;

namespace IbisPicker;

// The engine names each command, whether it can run now and its keys on
// Windows, custom keys included. This picker runs the commands it has a
// place for and matches pressed keys against the engine's.
public sealed partial class PickerWindow
{
    private readonly MenuFlyout actionsMenu = new() { Placement = FlyoutPlacementMode.TopEdgeAlignedLeft };
    private readonly Button noticeAction = new();
    private PickerScreen? screen;
    private PickerNotice? notice;
    private (ulong Opening, NoticePrompt Prompt)? reportedNotice;
    private PickerPalette? palette;
    private FlyoutBase? openFlyout;
    private bool menuOpen => openFlyout is not null;
    private bool actionsPressedByMouse;

    private void ConfigureCommands()
    {
        Search.AddHandler(UIElement.PointerPressedEvent, new PointerEventHandler(ReportMouseInput), true);
        // Actions reports its mouse use once clicked: a tip shown on the press would move the button
        // out from under the pointer before the release, and the click would not happen.
        ActionsButton.AddHandler(UIElement.PointerPressedEvent,
            new PointerEventHandler((sender, args) => actionsPressedByMouse = IsMousePress(sender, args)), true);
        TrackFlyout(actionsMenu);
        copiedScreenshotAction.Click += (_, _) => UseCopiedScreenshot();
        noticeAction.Click += (_, _) =>
        {
            if (notice is { } shown && CanActOnNotice(shown))
                ActOnNotice(shown);
            else if (notice is null)
                LocatePickerLibrary();
        };
        NoticeBar.CloseButtonClick += (_, _) =>
        {
            if (notice is { } shown && CanRun(PickerActionId.DismissNotice))
                DismissNotice(shown);
        };
    }

    private void TrackFlyout(FlyoutBase flyout)
    {
        flyout.Opening += (_, _) =>
        {
            openFlyout = flyout;
            // A flyout's content takes the picker's own light or dark, not the system's.
            if (flyout is Flyout { Content: FrameworkElement content })
                content.RequestedTheme = Layout.ActualTheme;
        };
        // WinUI can return focus to the search before Closed; keys typed from
        // then on belong to the picker.
        flyout.Closing += (_, _) =>
        {
            if (openFlyout == flyout)
                openFlyout = null;
        };
        flyout.Closed += (_, _) =>
        {
            if (openFlyout == flyout)
                openFlyout = null;
            dispatcher.TryEnqueue(() =>
            {
                // Inside the open citation, a reference's menu hands focus back to its row.
                if (!menuOpen && !detailsOpen && active && AppWindow.IsVisible && settingsWindow is null && Search.IsEnabled)
                    Search.Focus(FocusState.Programmatic);
                HideIfInactive();
            });
        };
    }

    /// <summary>The engine's screen for the current input: commands, labels and keys.</summary>
    private void ShowScreen(PickerState? state)
    {
        screen = state?.Screen;
        palette = state?.Palette;
        ShowSearchPrompt();
        ShowBands();
        Hint(ActionsButton, Action(PickerActionId.Actions), "Ctrl+K");
        if (Action(PickerActionId.Actions) is { } actions)
            ActionsButton.Content = actions.Label.TrimEnd('…', '.');
        if (Action(PickerActionId.Deliver) is { } deliver)
        {
            // The primary names what Enter does; Alt with a click, or the Copy key, copies instead.
            string? key = PickerKeys.Shown(deliver);
            string tip = key is null ? deliver.Label : $"{deliver.Label} ({key})";
            if (Action(PickerActionId.Copy) is { } copy && copy.Label != deliver.Label)
            {
                string copyKey = PickerKeys.Shown(copy) ?? "Alt+click";
                tip += $"\n{SettingsDeclaration.Text("copyInstead")} ({copyKey})";
            }
            ToolTipService.SetToolTip(CopyCitation, tip);
        }
    }

    private void ShowSearchPrompt()
    {
        Search.PlaceholderText = formatOpen ? SettingsDeclaration.Text("searchFormats") : screen?.SearchPrompt ?? SettingsDeclaration.Text("search");
        AutomationProperties.SetName(Search, Search.PlaceholderText);
        IbisSearchMark.Visibility = formatOpen ? Visibility.Collapsed : Visibility.Visible;
        FormatMark.Visibility = formatOpen ? Visibility.Visible : Visibility.Collapsed;
        ShowSearchTools();
    }

    /// <summary>Search from Screen and Choose Library, named and enabled by the engine, while the search is empty.</summary>
    private void ShowSearchTools()
    {
        bool shown = !formatOpen && palette is null && Search.Text.Length == 0;
        SearchTools.Opacity = shown ? 1 : 0;
        SearchTools.IsHitTestVisible = shown;
        foreach (var (button, id) in new[] { (ScreenSearchTool, PickerActionId.SearchFromScreen), (LibraryTool, PickerActionId.ChooseLibrary) })
        {
            var action = Action(id);
            button.Visibility = action is null ? Visibility.Collapsed : Visibility.Visible;
            button.Tag = id;
            button.IsEnabled = CanRun(id);
            button.IsTabStop = shown;
            if (action is not null)
                Hint(button, action, "");
        }
    }

    private void SearchToolClicked(object sender, RoutedEventArgs args)
    {
        if (sender is Button { Tag: PickerActionId id } button && CanRun(id))
            Run(id, button);
    }

    private static void Hint(Button button, PickerAction? action, string fallback)
    {
        string key = action is null ? fallback : PickerKeys.Shown(action) ?? "";
        string label = action?.Label ?? AutomationProperties.GetName(button);
        AutomationProperties.SetName(button, label);
        AutomationProperties.SetAcceleratorKey(button, key);
        ToolTipService.SetToolTip(button, key.Length == 0 ? label : $"{label} ({key})");
    }

    private PickerAction? Action(PickerActionId id) => screen?.Actions.FirstOrDefault(action => action.Id == id);

    /// <summary>The engine allows the command now and this picker has a place for it. What a command
    /// needs (a highlight, a draft, something to undo, no practice) is the engine's to say, in
    /// <see cref="PickerAction.Enabled"/>; the arms below only wait for what this window is still
    /// doing itself (opening, typing not yet sent) or need a control that is showing, as on the Mac.</summary>
    private bool CanRun(PickerActionId id)
    {
        if (Action(id) is not { Enabled: true } || closing.IsCancellationRequested)
            return false;
        if (notice is { } shown && shown.Command == id)
            return CanActOnNotice(shown);
        return CanRunHere(id);
    }

    /// <summary>Whether this window can run the command now, apart from a notice that offers it.</summary>
    private bool CanRunHere(PickerActionId id)
    {
        return id switch
        {
            PickerActionId.Settings or PickerActionId.Actions or PickerActionId.KeepOpen or PickerActionId.KeyboardHelp
                or PickerActionId.LargerPicker or PickerActionId.OpenIbisWindow or PickerActionId.CitedSinceOpening => true,
            PickerActionId.LargerText or PickerActionId.SmallerText or PickerActionId.ResetTextSize => engine is not null,
            PickerActionId.OpenSource => !opening && (openedLibrary?.File is not null || ZoteroLibrary),
            PickerActionId.FocusFooter => Search.FocusState != FocusState.Unfocused &&
                CitationFooter.Visibility == Visibility.Visible && FooterTarget() is not null,
            PickerActionId.Practice or PickerActionId.ChooseLibrary or PickerActionId.Reload or PickerActionId.LocateLibrary
                or PickerActionId.EnableOnlineLookup => !opening,
            PickerActionId.Deliver or PickerActionId.Copy => Search.IsEnabled && (preview is not null || PreviewPending),
            PickerActionId.DeliverBibliography => Search.IsEnabled && !InputPending && preview?.Entry is not null,
            PickerActionId.Format => FormatChooser.IsEnabled,
            PickerActionId.WhyFormat => FormatChooser.IsEnabled && !InputPending,
            PickerActionId.Page or PickerActionId.KeepOrder => Search.IsEnabled && !InputPending,
            PickerActionId.Peek => Search.IsEnabled && (palette is null ? shownState?.Highlight is not null : shownState?.Citation.Length > 0),
            PickerActionId.ClearSearch => Search.IsEnabled && Search.Text.Length != 0,
            PickerActionId.Toggle or PickerActionId.Undo or PickerActionId.Redo or PickerActionId.StartOver
                or PickerActionId.ReopenLast => Search.IsEnabled,
            PickerActionId.SearchFromScreen or PickerActionId.ReferenceList or PickerActionId.SortRelevance
                or PickerActionId.SortYear or PickerActionId.SortDateAdded => Search.IsEnabled && !opening,
            PickerActionId.DismissNotice => notice?.Prompt is not null || notice?.AssistantOutput is not null
                || notice?.Kind == PickerNoticeKind.OnlineResult,
            PickerActionId.LookupOnline or PickerActionId.RetractionCheck or PickerActionId.FindFreeCopy
                or PickerActionId.DeadLinkCheck
                or PickerActionId.ArchiveLink or PickerActionId.SaveArchiveLink or PickerActionId.AddLookupBibtex
                or PickerActionId.AddLookupZotero or PickerActionId.UndoLookup or PickerActionId.CopyOnlineResult => !opening,
            PickerActionId.WordBibliography or PickerActionId.WordRefresh or PickerActionId.WordRestyle => !opening,
            PickerActionId.CitationDetails => CitationPreviewButton.Visibility == Visibility.Visible,
            // Only through the notice that offers it, above.
            PickerActionId.RespondToNotice => false,
            // A row's own menu and buttons and a notice's fixes run where they show, not from here.
            PickerActionId.RowMenu or PickerActionId.Library or PickerActionId.OpenReference or PickerActionId.OpenAtPage
                or PickerActionId.RevealInZotero or PickerActionId.AllowPaste or PickerActionId.AllowFileAccess => false,
            PickerActionId.AddReference => !opening && !InputPending && palette is null,
            PickerActionId.QuickLookPdf => !opening && !InputPending && shownState?.Highlight is not null,
            PickerActionId.ShareReferences => !opening && !InputPending && shownState?.Citation.Length > 0,
            PickerActionId.VerifyCitations => !opening,
            PickerActionId.ResetPosition => true,
        };
    }

    private void Run(PickerActionId id, Control? origin = null)
    {
        if (notice is { } shown && shown.Command == id)
        {
            ActOnNotice(shown);
            return;
        }
        Execute(id, origin);
    }

    /// <summary>The command itself, as its key runs it.</summary>
    private void Execute(PickerActionId id, Control? origin = null)
    {
        switch (id)
        {
            case PickerActionId.Settings:
                OpenSettings(origin ?? ActionsButton);
                break;
            case PickerActionId.Actions:
                OpenActions();
                break;
            case PickerActionId.KeepOpen:
                SetKeepOpen(!keepOpen);
                HideIfInactive();
                break;
            case PickerActionId.LargerText:
            case PickerActionId.SmallerText:
            case PickerActionId.ResetTextSize:
                ChangeTextSize(id);
                break;
            case PickerActionId.OpenSource:
                OpenSource();
                break;
            case PickerActionId.FocusFooter:
                FooterTarget()?.Focus(FocusState.Keyboard);
                break;
            case PickerActionId.Practice:
                StartPractice();
                break;
            case PickerActionId.ChooseLibrary:
                if (Practicing)
                    EndPractice(reopen: true);
                ChooseLibrary(origin);
                break;
            case PickerActionId.LocateLibrary:
                LocatePickerLibrary();
                break;
            case PickerActionId.Reload:
                ReloadLibrary();
                break;
            case PickerActionId.SearchFromScreen:
                SearchFromScreen(Handle);
                break;
            case PickerActionId.Deliver:
                SubmitCopy();
                break;
            case PickerActionId.Copy:
                SubmitCopy(copyOnly: true);
                break;
            case PickerActionId.DeliverBibliography:
                if (CanRun(id) && preview is { } entryPreview)
                {
                    long source = libraryRevision;
                    long input = inputRevision;
                    var shownPlan = screen?.DeliveryPlan;
                    Enqueue(engine => DeliverPreview(engine, source, input, entryPreview, shownPlan, id));
                }
                break;
            case PickerActionId.Format:
                // The same key closes the chooser again, as its button does.
                if (!CloseFormats())
                    OpenFormats();
                break;
            case PickerActionId.WhyFormat:
                ExplainFormat();
                break;
            case PickerActionId.Toggle when shownState?.Highlight is { } item:
                SubmitAct(new PickerIntentToggle(item));
                break;
            case PickerActionId.Page:
                // The same key folds the open citation away again.
                if (!CloseDetails())
                    EditDetails();
                break;
            case PickerActionId.Peek:
                TogglePeek();
                break;
            case PickerActionId.CitationDetails when CitationPreviewButton.Visibility == Visibility.Visible:
                // Opens or folds the citation, as clicking its shelf does.
                CitationPreviewClicked(CitationPreviewButton, new RoutedEventArgs());
                break;
            case PickerActionId.KeepOrder when shownState is { } state:
                SubmitAct(new PickerIntentKeepOrder(!state.KeepOrder));
                break;
            case PickerActionId.ClearSearch when Practicing:
                Search.Text = "";
                break;
            case PickerActionId.ClearSearch:
                ClearSearch();
                break;
            case PickerActionId.Undo:
                SubmitAct(new PickerIntentUndo());
                break;
            case PickerActionId.Redo:
                SubmitAct(new PickerIntentRedo());
                break;
            case PickerActionId.StartOver:
                SubmitAct(new PickerIntentStartOver(), clearSearch: true);
                Search.Focus(FocusState.Programmatic);
                break;
            case PickerActionId.ReopenLast:
                SubmitAct(new PickerIntentReopenLast());
                Search.Focus(FocusState.Programmatic);
                break;
            case PickerActionId.LookupOnline:
            case PickerActionId.RetractionCheck:
            case PickerActionId.FindFreeCopy:
            case PickerActionId.DeadLinkCheck:
            case PickerActionId.ArchiveLink:
            case PickerActionId.SaveArchiveLink:
            case PickerActionId.AddLookupBibtex:
            case PickerActionId.AddLookupZotero:
            case PickerActionId.UndoLookup:
            case PickerActionId.EnableOnlineLookup:
                SubmitAct(new PickerIntentOnline(id));
                break;
            case PickerActionId.CopyOnlineResult:
                if (notice is { Kind: PickerNoticeKind.OnlineResult } result)
                {
                    var data = new Windows.ApplicationModel.DataTransfer.DataPackage();
                    data.SetText(result.Text);
                    Windows.ApplicationModel.DataTransfer.Clipboard.SetContent(data);
                }
                break;
            case PickerActionId.SortRelevance:
                SubmitAct(new PickerIntentSort(PickerSort.Relevance));
                break;
            case PickerActionId.SortYear:
                SubmitAct(new PickerIntentSort(PickerSort.Year));
                break;
            case PickerActionId.SortDateAdded:
                SubmitAct(new PickerIntentSort(PickerSort.DateAdded));
                break;
            case PickerActionId.AddReference:
                if (string.IsNullOrWhiteSpace(Search.Text))
                    OpenAddReference();
                else
                    SubmitAct(new PickerIntentLookupText(Search.Text));
                break;
            case PickerActionId.QuickLookPdf when shownState?.Highlight is { } pdf:
                SubmitAct(new PickerIntentRowAction(PickerRowAction.QuickLookPdf, pdf));
                break;
            case PickerActionId.ResetPosition:
                PlacePopup(Handle);
                if (peekPopup.IsOpen)
                {
                    peekRequest = null;
                    UpdatePeek();
                }
                break;
            case PickerActionId.ShareReferences when shownState is { } selection:
                OpenIbisWindow()?.ShareReferences(selection.Citation, openedLibrary?.File);
                break;
            case PickerActionId.VerifyCitations:
                CheckClipboardCitations();
                break;
            case PickerActionId.OpenIbisWindow:
                OpenIbisWindow();
                break;
            case PickerActionId.CitedSinceOpening:
                OpenIbisWindow(citedSinceOpening: true);
                break;
            case PickerActionId.ReferenceList:
                SubmitAct(new PickerIntentReferenceList());
                break;
            case PickerActionId.LargerPicker:
                ToggleLargerPicker();
                break;
            case PickerActionId.KeyboardHelp:
                // Every key, where each can also be changed, as Help's Keyboard Shortcuts.
                ShowSettingsPage(SettingsPageId.Shortcuts);
                break;
            case PickerActionId.DismissNotice:
                if (notice is { } dismissed)
                    DismissNotice(dismissed);
                break;
            case PickerActionId.WordBibliography:
            case PickerActionId.WordRefresh:
            case PickerActionId.WordRestyle:
                // The command works on Word's document, so the picker gives Word back the keyboard.
                string? format = shownState?.Format;
                HidePopup(returnFocus: true);
                _ = RunWordCommand(id, format);
                break;
        }
    }

    // The picker is hidden by now, so the report, success or not, comes from the notification area.
    private async Task RunWordCommand(PickerActionId id, string? format)
    {
        string report = await WordPane.DocumentAsync(id, format);
        notificationArea?.Notify(report);
    }

    // VK_PROCESSKEY: Windows reports this key while an input method owns the keystroke.
    private const int VkProcessKey = 0xE5;

    // PreviewKeyDown sees Backspace before the search box handles text editing.
    private void PickerKeyDown(object sender, KeyRoutedEventArgs args)
    {
        // While an input method composes, its keys are its own: Enter picks a candidate, arrows move
        // through them, Escape cancels the composition. The picker acts on none of them.
        if (pickerDialog is not null || composing || (int)args.Key == VkProcessKey)
            return;
        // Alt held alone shows the Alt+number on each visible row; any other key ends the wait. Alt repeats.
        if (args.Key != VirtualKey.Menu)
            HoldNumbers(false);
        else if (!args.KeyStatus.WasKeyDown)
            HoldNumbers(!PickerKeys.IsDown(VirtualKey.Control) && !PickerKeys.IsDown(VirtualKey.Shift));
        if (RunKey(args))
            args.Handled = true;
    }

    private void PickerKeyUp(object sender, KeyRoutedEventArgs args)
    {
        if (args.Key == VirtualKey.Menu)
            HoldNumbers(false);
    }

    private Microsoft.UI.Dispatching.DispatcherQueueTimer? numbersTimer;

    /// <summary>
    /// After half a second of Alt alone, each row Alt+1 to 9 reaches shows its key over the row buttons, as the Mac shows
    /// Command+number; letting go hides them. A quick Alt+number never flashes them.
    /// </summary>
    private void HoldNumbers(bool held)
    {
        numbersTimer?.Stop();
        if (!held)
        {
            ShowRowNumbers(false);
            return;
        }
        if (numbersTimer is null)
        {
            numbersTimer = dispatcher.CreateTimer();
            numbersTimer.Interval = TimeSpan.FromMilliseconds(500);
            numbersTimer.IsRepeating = false;
            numbersTimer.Tick += (_, _) => ShowRowNumbers(true);
        }
        numbersTimer.Start();
    }

    /// <summary>Match engine commands and handle the picker's native navigation and dismissal.</summary>
    private bool RunKey(KeyRoutedEventArgs args)
    {
        if (menuOpen || reviewingAddition || PickerKeys.Pressed(args.Key, args.KeyStatus.ScanCode) is not { } pressed)
            return false;
        var origin = FocusManager.GetFocusedElement(Layout.XamlRoot) as Control;
        bool inSearch = Search.FocusState != FocusState.Unfocused;
        if (screen is null && ((savedSettings?.Keys.FirstOrDefault(key => key.Command == PickerActionId.Settings) is { } settingsKey)
            ? PickerKeys.Has(settingsKey.Keys, pressed) : pressed == "Control+,"))
        {
            if (!args.KeyStatus.WasKeyDown)
                OpenSettings(origin ?? ActionsButton);
            return true;
        }
        // Return and Space still press a focused button.
        if (pressed is "Return" or "Space" && origin is ButtonBase)
            return false;
        if (pressed == "Escape" && CancelScreenReading())
            return true;
        // Escape folds the citation or chooser. Only the citation keeps the draft's shortcuts.
        if (mode != PickerMode.Results)
        {
            if (pressed == "Escape")
            {
                if (!args.KeyStatus.WasKeyDown)
                    SetMode(PickerMode.Results);
                return true;
            }
            if (formatOpen)
            {
                if (PickerKeys.Has(Action(PickerActionId.Format)?.Keys, pressed))
                {
                    if (!args.KeyStatus.WasKeyDown)
                        CloseFormats();
                    return true;
                }
                // Editing shortcuts belong to the format query, never to the reference draft.
                return inSearch && FormatSearchKey(pressed);
            }
            if (!pressed.StartsWith("Control+", StringComparison.Ordinal) && !pressed.StartsWith("Alt+", StringComparison.Ordinal))
                return false;
        }
        if (pressed == "Escape" && peekItem is not null)
        {
            ClosePeek();
            return true;
        }
        if (pressed == "Escape" && palette is not null)
        {
            if (!args.KeyStatus.WasKeyDown)
                SubmitAct(new PickerIntentClosePalette());
            Search.Focus(FocusState.Programmatic);
            return true;
        }
        if (pressed == "Escape" && !inSearch && Search.IsEnabled)
        {
            Search.Focus(FocusState.Programmatic);
            return true;
        }
        // The engine says when Tab adds (typed search, highlight, no palette or practice); the
        // field's own text is checked live. Otherwise Tab moves to the next control.
        if (inSearch && Search.Text.Trim().Length > 0 && shownState?.Screen.TypedAdd is { } typedAdd
            && PickerKeys.Has([typedAdd], pressed))
        {
            if (!args.KeyStatus.WasKeyDown)
                SubmitAct(new PickerIntentAdd(), clearSearch: true);
            return true;
        }
        // Shift+F10 or the menu key opens the highlighted row's menu, not the text box's.
        if ((PickerKeys.Has(Action(PickerActionId.RowMenu)?.Keys, pressed, StringComparison.OrdinalIgnoreCase) ||
             string.Equals(pressed, "Application", StringComparison.OrdinalIgnoreCase)) && inSearch &&
            Results.SelectedItem is PickerResult { Toggles: true } &&
            Results.ContainerFromItem(Results.SelectedItem) is ListViewItem row)
        {
            // After the key is done: F10 would otherwise close the menu it opens.
            if (!args.KeyStatus.WasKeyDown)
                dispatcher.TryEnqueue(() => ShowRowMenu(row));
            return true;
        }
        if (pressed is ['A', 'l', 't', '+', >= '1' and <= '9'] && inSearch)
            return args.KeyStatus.WasKeyDown || QuickPick(pressed[^1] - '0');
        if (pressed == "Backspace" && inSearch && RemoveLastReference(args))
            return true;
        // Return makes the practice citation; the practice has no other citation commands.
        if (Practicing && pressed == "Return")
        {
            if (!args.KeyStatus.WasKeyDown)
                CompletePractice();
            return true;
        }

        foreach (var action in screen?.Actions ?? [])
        {
            if (!PickerKeys.Has(action.Keys, pressed) || (Practicing && action.Id is not (PickerActionId.Settings
                or PickerActionId.Actions or PickerActionId.ChooseLibrary or PickerActionId.ClearSearch)))
                continue;
            if (action.Id == PickerActionId.Toggle && inSearch && Search.IsEnabled && (action.Enabled || InputPending))
            {
                // In search the engine adds its pending reference and clears the query.
                if (!args.KeyStatus.WasKeyDown && (InputPending ||
                    shownState?.Citation.Any(entry => entry.Added && entry.Row.Id == shownState.Highlight) != true))
                    SubmitAct(new PickerIntentAdd(), clearSearch: true);
                return true;
            }
            // Resolve Return before a preview can make Deliver available during a review.
            if (action.Id == PickerActionId.Deliver && Search.IsEnabled && screen?.EnterAction != PickerEnterAction.Recovery &&
                (screen?.EnterAction is PickerEnterAction.RunPalette or PickerEnterAction.ConfirmAddition || InputPending))
            {
                if (!args.KeyStatus.WasKeyDown)
                    SubmitReturn(origin);
                return true;
            }
            if (action.Id == PickerActionId.Copy && Search.IsEnabled && InputPending)
            {
                if (!args.KeyStatus.WasKeyDown)
                    SubmitCopy(copyOnly: true);
                return true;
            }
            if (CanRun(action.Id))
            {
                // A held key runs its command once.
                if (!args.KeyStatus.WasKeyDown)
                {
                    if (action.Id == PickerActionId.Actions && Search.IsEnabled && !Practicing)
                    {
                        ReportInputUsed(mouse: false, action.Id);
                        SubmitAct(palette is null ? new PickerIntentOpenPalette() : new PickerIntentClosePalette());
                        Search.Focus(FocusState.Programmatic);
                    }
                    else
                        Run(action.Id, origin);
                }
                return true;
            }
            // Return runs a library screen's first choice, as on the Mac.
            if (action.Id == PickerActionId.Deliver && screen is { EnterAction: PickerEnterAction.Recovery, Empty.Primary: { } primary } &&
                CanRun(primary.Id))
            {
                if (!args.KeyStatus.WasKeyDown)
                    Run(primary.Id, origin);
                return true;
            }
        }

        if (inSearch && Search.IsEnabled && pressed is "Up" or "Down")
        {
            SubmitAct(new PickerIntentMove(pressed == "Up" ? -1 : 1));
            return true;
        }
        // Escape clears the search first, then any references not yet delivered, so they never leak
        // into the next citation, and then hides. Clicking away keeps them to resume.
        if (pressed == "Escape" && inSearch && !Practicing && Search.Text.Length == 0 &&
            shownState?.Citation.Any(entry => entry.Added) == true)
        {
            if (!args.KeyStatus.WasKeyDown)
                SubmitAct(new PickerIntentStartOver());
            return true;
        }
        if (pressed == "Escape" && Search.Text.Length == 0)
        {
            if (!args.KeyStatus.WasKeyDown)
                DismissPopup();
            return true;
        }
        return false;
    }

    /// <summary>Shift+Tab from the search goes to the footer, as on the Mac: the references, then the citation, then the delivery.</summary>
    private Control? FooterTarget() => new Control[] { CitationPreviewButton, CopyCitation }
        .FirstOrDefault(control => control.Visibility == Visibility.Visible && control.IsEnabled);

    private bool ZoteroLibrary => openedLibrary?.Kind == LibraryKind.Zotero ||
        catalog?.Status.Any(status => status.Fix == PickerFix.OpenZotero) == true;

    /// <summary>The library file in the app that opens it, or Zotero for a Zotero library, as the Mac opens them.</summary>
    private async void OpenSource()
    {
        // From the notification area the picker may not have opened the library yet: Settings knows its file.
        string? file = openedLibrary is { } opened ? opened.File : savedSettings?.Libraries.FirstOrDefault()?.File;
        if (file is not null && openedLibrary?.Kind != LibraryKind.Zotero)
        {
            HidePopup(returnFocus: false);
            try
            {
                var target = await Windows.Storage.StorageFile.GetFileFromPathAsync(file);
                if (await Launcher.LaunchFileAsync(target))
                    return;
            }
            catch (Exception error) when (error is IOException or UnauthorizedAccessException or ArgumentException)
            {
            }
            notificationArea?.Notify(SettingsDeclaration.Text("requestFailed"));
            return;
        }
        HidePopup(returnFocus: false);
        // Zotero registers its own scheme on Windows; selecting the library brings its window forward.
        if (!await Launcher.LaunchUriAsync(new Uri("zotero://select/library")))
            notificationArea?.Notify(SettingsDeclaration.Text("requestFailed"));
    }

    private bool RemoveLastReference(KeyRoutedEventArgs args)
    {
        if (InputPending || Search.Text.Length != 0 || shownState is not { Query.Length: 0 } state ||
            state.Citation.LastOrDefault(entry => entry.Added) is not { } last)
            return false;

        if (!args.KeyStatus.WasKeyDown)
            SubmitAct(new PickerIntentRemove(last.Row.Id, Occurrence: last.Occurrence));
        return true;
    }

    private void SubmitReturn(Control? origin)
    {
        if (screen?.EnterAction == PickerEnterAction.ConfirmAddition)
        {
            SubmitAct(new PickerIntentEnter(RunAction: true));
            return;
        }
        if (!Search.IsEnabled)
            return;

        pendingSearch = null;
        long input = inputRevision;
        long source = libraryRevision;
        var seen = InputPending ? null : shownState?.Highlight;
        // What the footer said Enter does when it was pressed, not what a later reply says.
        var shownPlan = shownState?.Screen.DeliveryPlan;
        // Resolve the highlighted command after queued input and navigation reach the engine.
        Enqueue(engine => palette is not null && IsCurrent(source, input)
            ? RunPalette(engine, source, input, origin, shownPlan)
            : Copy(engine, source, input, copyOnly: false, seen, shownPlan));
    }

    private async Task RunPalette(PickerEngine engine, long source, long input, Control? origin, DeliveryPlan? shownPlan)
    {
        var intent = new PickerIntentRunPalette();
        var state = await engine.ActAsync(intent, closing.Token);
        ApplyReply(state, source, input, intent);
        if (!IsCurrent(source, input) || !AppWindow.IsVisible || state.Effect is not { } effect)
            return;

        if (effect is not PickerEffectRun { Action: var action })
        {
            await PerformEffect(effect);
            return;
        }

        if (action is PickerActionId.Copy or PickerActionId.Deliver)
            await Copy(engine, source, input, action == PickerActionId.Copy, state.Highlight, shownPlan);
        else if (action == PickerActionId.DeliverBibliography && CanRun(action) && preview is { } entryPreview)
            await DeliverPreview(engine, source, input, entryPreview, shownPlan, action);
        else if (CanRun(action))
            // As on the Mac, the palette runs native commands as their keys would.
            Run(action, origin);
    }

    /// <summary>The pointer menu uses the engine's job names and key text, as in the searchable palette.</summary>
    private void OpenActions()
    {
        actionsMenu.Items.Clear();
        foreach (var group in (screen?.Actions ?? []).Where(action => action.Group is not null && CanRun(action.Id))
                     .GroupBy(action => action.Group!))
        {
            actionsMenu.Items.Add(MenuHeading(group.Key));
            foreach (var action in group)
            {
                var item = CommandItem(action);
                item.Icon = new FontIcon { Glyph = CommandGlyphs.For(action.Id) };
                actionsMenu.Items.Add(item);
            }
        }
        if (actionsMenu.Items.Count != 0)
            actionsMenu.ShowAt(ActionsButton);
    }

    private MenuFlyoutItem CommandItem(PickerAction action)
    {
        MenuFlyoutItem item = action.Id switch
        {
            PickerActionId.KeepOrder => new ToggleMenuFlyoutItem { IsChecked = shownState?.KeepOrder == true },
            PickerActionId.KeepOpen => new ToggleMenuFlyoutItem { IsChecked = keepOpen },
            PickerActionId.LargerPicker => new ToggleMenuFlyoutItem { IsChecked = largerPicker },
            _ => new MenuFlyoutItem(),
        };
        item.Text = action.Label;
        item.KeyboardAcceleratorTextOverride = PickerKeys.Shown(action) ?? "";
        RunAfterMenu(item, () =>
        {
            if (CanRun(action.Id))
                Run(action.Id);
        });
        return item;
    }

    private MenuFlyoutItem MenuItem(string label, System.Action run)
    {
        var item = new MenuFlyoutItem { Text = label };
        RunAfterMenu(item, run);
        return item;
    }

    private void RunAfterMenu(MenuFlyoutItem item, System.Action run) =>
        item.Click += (_, _) => dispatcher.TryEnqueue(() => run());

    private static MenuFlyoutItem MenuHeading(string label)
    {
        var heading = new MenuFlyoutItem { Text = label, IsEnabled = false };
        AutomationProperties.SetHeadingLevel(heading, AutomationHeadingLevel.Level2);
        return heading;
    }

    private void ActionsClicked(object sender, RoutedEventArgs args)
    {
        if (CanRun(PickerActionId.Actions))
            OpenActions();
        if (actionsPressedByMouse)
            ReportInputUsed(mouse: true, PickerActionId.Actions);
        actionsPressedByMouse = false;
    }

    private void ReportMouseInput(object sender, PointerRoutedEventArgs args)
    {
        if (!formatOpen && IsMousePress(sender, args))
            ReportInputUsed(mouse: true, null);
    }

    private bool IsMousePress(object sender, PointerRoutedEventArgs args)
    {
        var point = args.GetCurrentPoint((UIElement)sender);
        return point.PointerDeviceType == Microsoft.UI.Input.PointerDeviceType.Mouse && point.Properties.IsLeftButtonPressed
            && Search.IsEnabled;
    }

    private void ReportInputUsed(bool mouse, PickerActionId? action)
    {
        // A tip can change without making the displayed citation or Actions menu stale.
        long source = libraryRevision;
        long input = inputRevision;
        Enqueue(engine => Act(engine, new PickerIntentInputUsed(Mouse: mouse, Action: action), source, input));
    }

    private void ChooseLibrary(Control? origin)
    {
        OpenSettings(origin ?? ActionsButton);
        settingsWindow?.ChooseLibraryWhenReady();
    }

    private void ClearSearch()
    {
        SubmitAct(new PickerIntentClearSearch(), clearSearch: true);
        Search.Focus(FocusState.Programmatic);
    }

    /// <summary>The notice's own button runs what the engine offers with it.</summary>
    private static bool CanFix(PickerFix? fix) => fix is PickerFix.ChooseLibrary or PickerFix.LocateLibrary
        or PickerFix.ReloadLibrary or PickerFix.ClearSearch or PickerFix.ChooseFormat or PickerFix.EditLocator or PickerFix.EditCitation or PickerFix.OpenZotero;

    private bool CanActOnNotice(PickerNotice shown) => shown.Action switch
    {
        PickerNoticeAction.Fix => CanFix(shown.Status?.Fix) && !opening,
        PickerNoticeAction.Undo => Search.IsEnabled,
        PickerNoticeAction.Respond => shown.Prompt is not null || shown.AssistantOutput is not null,
        // Any other notice offers its command, as the engine names it, such as Look Up Online,
        // Turn On Online Lookups, Start Over or Settings: it runs as that command's key would.
        _ => shown.Command is { } command && command is not (PickerActionId.RespondToNotice or PickerActionId.DismissNotice)
            && !closing.IsCancellationRequested && CanRunHere(command),
    };

    private void ActOnNotice(PickerNotice shown)
    {
        switch (shown.Action)
        {
            case PickerNoticeAction.Fix:
                switch (shown.Status?.Fix)
                {
                    case PickerFix.ChooseLibrary:
                        ChooseLibrary(noticeAction);
                        return;
                    case PickerFix.LocateLibrary:
                        LocatePickerLibrary();
                        return;
                    case PickerFix.ReloadLibrary:
                        ReloadLibrary();
                        break;
                    case PickerFix.ClearSearch:
                        ClearSearch();
                        return;
                    case PickerFix.ChooseFormat:
                        OpenFormats();
                        return;
                    case PickerFix.EditLocator:
                    case PickerFix.EditCitation:
                        EditDetails(shown.Status?.Item, shown.Status?.Occurrence);
                        return;
                    case PickerFix.OpenZotero:
                        OpenSource();
                        return;
                }
                break;
            case PickerNoticeAction.Undo:
                SubmitAct(new PickerIntentUndo());
                break;
            case PickerNoticeAction.Respond when shown.AssistantOutput is { } output:
                ReviewAssistantOutput(output, shown.ActionLabel);
                break;
            case PickerNoticeAction.Respond when shown.Prompt is { } prompt:
                SubmitAct(new PickerIntentNoticeFeedback(NoticeFeedback.Answered, shown.Opening, prompt));
                break;
            case null when shown.Command is { } command:
                Execute(command, noticeAction);
                return;
        }
        if (Search.IsEnabled)
            Search.Focus(FocusState.Programmatic);
    }

    private void ReviewAssistantOutput(PickerAssistantOutput output, string? label)
    {
        if (output.Kind == PickerOutputKind.Insert)
        {
            SubmitAct(new PickerIntentAssistantOutput(PickerOutputDecision.Review, output.Id));
            return;
        }
        choosingLibraryFile = true;
        try
        {
            if (LibraryFilePicker.Pick(this, ["zip"], null, save: true, button: label) is { } file)
                SubmitAct(new PickerIntentAssistantOutput(PickerOutputDecision.Review, output.Id, file));
        }
        catch (Exception error) when (error is System.Runtime.InteropServices.COMException or UnauthorizedAccessException)
        {
            SetStatus(SettingsDeclaration.Text("requestFailed"));
        }
        finally
        {
            choosingLibraryFile = false;
        }
    }

    private void DismissNotice(PickerNotice shown)
    {
        if (shown.AssistantOutput is { } output)
            SubmitAct(new PickerIntentAssistantOutput(PickerOutputDecision.Reject, output.Id));
        else if (shown.Kind == PickerNoticeKind.OnlineResult)
            SubmitAct(new PickerIntentDismissOnlineResult());
        else if (shown.Prompt is { } prompt)
            SubmitAct(new PickerIntentNoticeFeedback(NoticeFeedback.Dismissed, shown.Opening, prompt));
        if (Search.IsEnabled)
            Search.Focus(FocusState.Programmatic);
    }

    /// <summary>The notice's action, labelled by the engine, as the InfoBar's own button.</summary>
    private ButtonBase? NoticeButton()
    {
        if (notice is not { } shown || !CanActOnNotice(shown))
            return null;
        noticeAction.Content = shown.ActionLabel ?? (shown.Command is { } command ? Action(command)?.Label : null);
        if (noticeAction.Content is not string label)
            return null;
        AutomationProperties.SetName(noticeAction, label);
        AutomationProperties.SetAcceleratorKey(noticeAction, shown.Command is { } id ? PickerKeys.Shown(Action(id)) ?? "" : "");
        return noticeAction;
    }

    /// Opens what the engine named. Windows launches no `file:` link, so a
    /// local file opens in its own app; when the engine gives a page and that
    /// app takes one on its command line, the file opens at that page.
    /// Anything else opens as a link.
    private static async Task<bool> LaunchAsync(string uri, ulong? page = null)
    {
        var target = new Uri(uri);
        if (!target.IsFile)
            return await Launcher.LaunchUriAsync(target);
        if (page is > 1 && PdfPageOpener.Open(target, page.Value))
            return true;
        try
        {
            return await Launcher.LaunchFileAsync(await Windows.Storage.StorageFile.GetFileFromPathAsync(target.LocalPath));
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException or ArgumentException
            or System.Runtime.InteropServices.COMException)
        {
            return false;
        }
    }

    /// Shows a local file selected in File Explorer.
    private static bool Reveal(string uri)
    {
        var target = new Uri(uri);
        if (!target.IsFile)
            return false;
        try
        {
            System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo("explorer.exe", $"/select,\"{target.LocalPath}\""));
            return true;
        }
        catch (System.ComponentModel.Win32Exception)
        {
            return false;
        }
    }
}
