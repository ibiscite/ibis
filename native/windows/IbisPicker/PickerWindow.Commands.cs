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
        NoticeBar.PointerEntered += (_, _) =>
        {
            pointerOnNotice = true;
            NoticeInteractionChanged();
        };
        NoticeBar.PointerExited += (_, _) =>
        {
            pointerOnNotice = false;
            NoticeInteractionChanged();
        };
        NoticeBar.GotFocus += (_, _) => NoticeInteractionChanged();
        NoticeBar.LostFocus += (_, _) => dispatcher.TryEnqueue(NoticeInteractionChanged);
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
        SearchTools.Visibility = shown ? Visibility.Visible : Visibility.Collapsed;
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

    private bool CanRun(PickerActionId id) =>
        Action(id) is { Enabled: true } && !closing.IsCancellationRequested && CanRunHere(id);

    /// <summary>Whether this shell implements the action exposed on the screen.</summary>
    private static bool CanRunHere(PickerActionId id) => id switch
    {
        PickerActionId.Settings or PickerActionId.Actions or PickerActionId.KeepOpen or PickerActionId.KeyboardHelp
            or PickerActionId.LargerPicker or PickerActionId.OpenIbisWindow or PickerActionId.CitedSinceOpening
            or PickerActionId.LargerText or PickerActionId.SmallerText or PickerActionId.ResetTextSize
            or PickerActionId.OpenSource or PickerActionId.FocusFooter or PickerActionId.Practice
            or PickerActionId.ChooseLibrary or PickerActionId.Reload or PickerActionId.LocateLibrary
            or PickerActionId.EnableOnlineLookup or PickerActionId.Deliver or PickerActionId.Copy
            or PickerActionId.DeliverBibliography or PickerActionId.Format or PickerActionId.WhyFormat
            or PickerActionId.Page or PickerActionId.KeepOrder or PickerActionId.Peek or PickerActionId.ClearSearch
            or PickerActionId.Toggle or PickerActionId.RowMenu or PickerActionId.Undo or PickerActionId.Redo or PickerActionId.StartOver
            or PickerActionId.ReopenLast or PickerActionId.SearchFromScreen or PickerActionId.ReferenceList
            or PickerActionId.SortRelevance or PickerActionId.SortYear or PickerActionId.SortDateAdded
            or PickerActionId.DismissNotice or PickerActionId.LookupOnline or PickerActionId.RetractionCheck
            or PickerActionId.FindFreeCopy or PickerActionId.DeadLinkCheck or PickerActionId.ArchiveLink
            or PickerActionId.SaveArchiveLink or PickerActionId.AddLookupBibtex or PickerActionId.AddLookupZotero
            or PickerActionId.UndoLookup or PickerActionId.CopyOnlineResult or PickerActionId.WordBibliography
            or PickerActionId.WordRefresh or PickerActionId.WordRestyle or PickerActionId.CitationDetails
            or PickerActionId.AddReference or PickerActionId.QuickLookPdf or PickerActionId.ShareReferences
            or PickerActionId.VerifyCitations or PickerActionId.ResetPosition or PickerActionId.RespondToNotice => true,
        // These actions are provided by a row's own controls or require an unsupported system integration.
        PickerActionId.Library or PickerActionId.OpenReference or PickerActionId.OpenAtPage
            or PickerActionId.RevealInZotero or PickerActionId.AllowPaste or PickerActionId.AllowFileAccess => false,
    };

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
                SubmitAct(new PickerIntentSetKeepOpen(screen?.KeepOpen != true));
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
            case PickerActionId.RowMenu:
                ShowTargetRowMenu();
                break;
            case PickerActionId.Toggle when palette is null:
                SubmitAct(new PickerIntentToggleHighlighted());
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
                // A problem can cover the result while its command is still available.
                if (notice is { Dismissible: true, Prompt: null, AssistantOutput: null } result)
                    CopyText(result.Text);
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
                SubmitAct(new PickerIntentToggleLargerPicker());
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
                _ = RunWordCommand(id);
                break;
        }
    }

    private async Task RunWordCommand(PickerActionId id)
    {
        // Only a format the engine offers for Restyle is a Word style. With a key format
        // the CLI keeps the document's style, or uses its default for a new document.
        string? format = Action(PickerActionId.WordRestyle)?.Enabled == true ? shownState?.Format : null;
        bool ready = await ReturnToWordAsync();
        if (closing.IsCancellationRequested)
            return;
        string report = ready ? await WordPane.DocumentAsync(id, format) : SettingsDeclaration.Text("picker-word-not-done");
        if (!closing.IsCancellationRequested)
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
        if (pressed == "Escape")
        {
            if (!args.KeyStatus.WasKeyDown)
                EscapePicker();
            return true;
        }
        if (mode != PickerMode.Results)
        {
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
        // While a search is queued, Add follows that search. Its reply decides
        // which pending works to stage and whether to clear the field.
        if (inSearch && Search.Text.Trim().Length > 0 &&
            ((shownState?.Screen.TypedAdd is { } typedAdd && PickerKeys.Has([typedAdd], pressed)) ||
             (pressed == "Tab" && InputPending && !Practicing && palette is null && shownState?.Query != Search.Text)))
        {
            if (!args.KeyStatus.WasKeyDown)
                SubmitAct(new PickerIntentAdd(), clearSearch: true);
            return true;
        }
        // Shift+F10 or the menu key opens the highlighted row's menu, not the text box's.
        if ((PickerKeys.Has(Action(PickerActionId.RowMenu)?.Keys, pressed, StringComparison.OrdinalIgnoreCase) ||
             string.Equals(pressed, "Application", StringComparison.OrdinalIgnoreCase)) && inSearch &&
            CanRun(PickerActionId.RowMenu))
        {
            if (!args.KeyStatus.WasKeyDown)
                ShowTargetRowMenu();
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

        if (pressed == "Return" && (screen is not null || Search.IsEnabled))
        {
            if (!args.KeyStatus.WasKeyDown)
                SubmitReturn(origin);
            return true;
        }

        foreach (var action in screen?.Actions ?? [])
        {
            if (!PickerKeys.Has(action.Keys, pressed) || (Practicing && action.Id is not (PickerActionId.Settings
                or PickerActionId.Actions or PickerActionId.ChooseLibrary or PickerActionId.ClearSearch)))
                continue;
            if (action.Id == PickerActionId.Toggle && inSearch && palette is null &&
                Search.IsEnabled && (action.Enabled || InputPending))
            {
                if (!args.KeyStatus.WasKeyDown)
                {
                    // Select synchronously so typing before the reply replaces the whole query.
                    Search.SelectAll();
                    SubmitAct(new PickerIntentToggleHighlighted());
                }
                return true;
            }
            if (action.Id == PickerActionId.Copy && Search.IsEnabled && InputPending)
            {
                if (!args.KeyStatus.WasKeyDown)
                    SubmitCopy(copyOnly: true);
                return true;
            }
            if (action.Id == PickerActionId.FocusFooter && (!inSearch || FooterTarget() is null))
                continue;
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
        }

        if (inSearch && Search.IsEnabled && pressed is "Up" or "Down")
        {
            SubmitAct(new PickerIntentMove(pressed == "Up" ? -1 : 1));
            return true;
        }
        return false;
    }

    private void EscapePicker(bool waitForDraft = true)
    {
        if (screen is not { } policy)
        {
            if (!opening)
                DismissPopup(returnFocus: true);
            return;
        }

        foreach (var step in policy.EscapeSteps)
        {
            switch (step)
            {
                case PickerEscapeStep.Popover:
                    if (CancelScreenReading())
                        return;
                    break;
                case PickerEscapeStep.Details:
                    if (SetMode(PickerMode.Results))
                        return;
                    break;
                case PickerEscapeStep.Peek:
                    if (peekItem is not null)
                    {
                        ClosePeek();
                        return;
                    }
                    break;
                case PickerEscapeStep.Palette:
                    if (shownState?.Palette is not null)
                    {
                        SubmitAct(new PickerIntentClosePalette());
                        Search.Focus(FocusState.Programmatic);
                        return;
                    }
                    break;
                case PickerEscapeStep.Query:
                    if (Search.IsEnabled && Search.Text.Length > 0)
                    {
                        ClearSearch();
                        return;
                    }
                    break;
                case PickerEscapeStep.Draft when waitForDraft && InputPending:
                    long source = libraryRevision;
                    long input = inputRevision;
                    Enqueue(async client =>
                    {
                        if (!IsCurrent(source, input) || !AppWindow.IsVisible)
                            return;
                        // A queued Add may have cleared the field before its draft was drawn.
                        var state = await client.ReadPickerAsync(closing.Token);
                        ApplyReply(state, source, input);
                        if (IsCurrent(source, input) && AppWindow.IsVisible)
                            EscapePicker(waitForDraft: false);
                    });
                    return;
                case PickerEscapeStep.Draft when policy.HasDraft:
                    SubmitAct(new PickerIntentClearDraft());
                    return;
                case PickerEscapeStep.Dismiss:
                    DismissPopup(returnFocus: true);
                    return;
            }
        }
    }

    /// <summary>Shift+Tab from the search goes to the footer, as on the Mac: the references, then the citation, then the delivery.</summary>
    private Control? FooterTarget() => new Control[] { CitationPreviewButton, CopyCitation }
        .FirstOrDefault(control => control.Visibility == Visibility.Visible && control.IsEnabled);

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
        pendingSearch = null;
        long input = inputRevision;
        long source = libraryRevision;
        var seen = InputPending ? null : shownState?.Highlight;
        var shownPlan = shownState?.Screen.DeliveryPlan;
        string query = inputQuery;
        var intent = new PickerIntentEnter(RunAction: true, Seen: seen);
        Enqueue(engine => ResolveEnter(engine, source, input, query, origin, intent, shownPlan));
    }

    private void SubmitCommand(ItemRef item)
    {
        // A tap can arrive before the selection reply. Run the command the person tapped.
        long input = BeginInput();
        long source = libraryRevision;
        string query = inputQuery;
        var shownPlan = shownState?.Screen.DeliveryPlan;
        var intent = new PickerIntentRunPalette(item);
        Enqueue(engine => ResolveEnter(engine, source, input, query, Search, intent, shownPlan));
    }

    private async Task ResolveEnter(PickerEngine engine, long source, long input, string query, Control? origin,
        PickerIntent intent, DeliveryPlan? shownPlan)
    {
        if (!await ValidateDeliveryInput(engine, source, input, query))
            return;

        var state = await engine.ActAsync(intent, closing.Token);
        ApplyReply(state, source, input, intent);
        if (!IsCurrent(source, input) || !AppWindow.IsVisible || shownState?.Revision != state.Revision)
            return;

        if (state.Deliver && preview is { } selected)
            await DeliverPreview(engine, source, input, selected, shownPlan, PickerActionId.Deliver);
        else if (state.Effect is PickerEffectRun { Action: var action })
        {
            if (action is PickerActionId.Copy or PickerActionId.Deliver)
                await Copy(engine, source, input, state.Query, action == PickerActionId.Copy, state.Highlight, shownPlan);
            else if (action == PickerActionId.DeliverBibliography && CanRun(action) && preview is { } entryPreview)
                await DeliverPreview(engine, source, input, entryPreview, shownPlan, action);
            else if (CanRunHere(action))
                Run(action, origin);
        }
        else if (state.Effect is { } effect)
            await PerformEffect(effect);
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
            PickerActionId.KeepOpen => new ToggleMenuFlyoutItem { IsChecked = screen?.KeepOpen == true },
            PickerActionId.LargerPicker => new ToggleMenuFlyoutItem { IsChecked = screen?.Size == PickerSize.Large },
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

    /// <summary>The button and the command's key use the same engine choice. Only a response needs a notice.</summary>
    private bool CanActOnNotice(PickerNotice shown) =>
        !closing.IsCancellationRequested && shown.Command is { } command &&
        (command == PickerActionId.RespondToNotice
            ? shown.Prompt is not null || shown.AssistantOutput is not null
            : CanRunHere(command));

    private void ActOnNotice(PickerNotice shown)
    {
        switch (shown.Command)
        {
            // A correction names the particular occurrence to edit, even if the editor is open.
            case PickerActionId.Page when shown.Status is { } status:
                EditDetails(status.Item, status.Occurrence);
                return;
            case PickerActionId.RespondToNotice when shown.AssistantOutput is { } output:
                ReviewAssistantOutput(output, shown.ActionLabel);
                break;
            case PickerActionId.RespondToNotice when shown.Prompt is { } prompt:
                SubmitAct(new PickerIntentNoticeFeedback(NoticeFeedback.Answered, shown.Opening, prompt));
                break;
            case { } command:
                Execute(command, noticeAction);
                if (command != PickerActionId.Undo)
                    return;
                break;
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
        else if (shown.Prompt is { } prompt)
            SubmitAct(new PickerIntentNoticeFeedback(NoticeFeedback.Dismissed, shown.Opening, prompt));
        else if (shown.Dismissible)
            SubmitAct(new PickerIntentDismissOnlineResult());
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
