using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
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
    private readonly MenuFlyout actionsMenu = new() { Placement = FlyoutPlacementMode.BottomEdgeAlignedRight };
    private readonly Button noticeAction = new();
    private PickerScreen? screen;
    private PickerNotice? notice;
    private (ulong Opening, NoticePrompt Prompt)? reportedNotice;
    private PickerPalette? palette;

    private void ConfigureCommands()
    {
        Search.AddHandler(UIElement.PointerPressedEvent, new PointerEventHandler(ReportMouseInput), true);
        ActionsButton.AddHandler(UIElement.PointerPressedEvent, new PointerEventHandler(ReportMouseInput), true);
        actionsMenu.Opened += (_, _) => menuOpen = true;
        actionsMenu.Closed += (_, _) =>
        {
            menuOpen = false;
            dispatcher.TryEnqueue(HideIfInactive);
        };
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

    /// <summary>The engine's screen for the current input: commands, labels and keys.</summary>
    private void ShowScreen(PickerState? state)
    {
        screen = state?.Screen;
        palette = state?.Palette;
        Hint(OpenSettingsButton, Action(PickerActionId.Settings), "Ctrl+,");
        Hint(ActionsButton, Action(PickerActionId.Actions), "Ctrl+K");
        if (Action(PickerActionId.Deliver) is { } deliver && PickerKeys.Shown(deliver) is { } key)
            ToolTipService.SetToolTip(CopyCitation, $"{deliver.Label} ({key})");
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

    /// <summary>The engine allows the command now and this picker has a place for it.</summary>
    private bool CanRun(PickerActionId id)
    {
        if (Action(id) is not { Enabled: true } || closing.IsCancellationRequested)
            return false;
        if (notice is { } shown && shown.Command == id)
            return CanActOnNotice(shown);
        return id switch
        {
            PickerActionId.Settings or PickerActionId.Actions => true,
            PickerActionId.ChooseLibrary or PickerActionId.Reload => !opening,
            PickerActionId.LocateLibrary => !opening && openedLibrary?.File is not null,
            PickerActionId.Deliver or PickerActionId.Copy => Search.IsEnabled && preview is not null,
            PickerActionId.Format => FormatChooser.IsEnabled,
            PickerActionId.ClearSearch => Search.IsEnabled && Search.Text.Length != 0,
            PickerActionId.Undo or PickerActionId.StartOver => Search.IsEnabled,
            PickerActionId.DismissNotice => notice?.Prompt is not null || notice?.Kind == PickerNoticeKind.OnlineResult,
            PickerActionId.LookupOnline or PickerActionId.RetractionCheck or PickerActionId.DeadLinkCheck
                or PickerActionId.ArchiveLink or PickerActionId.SaveArchiveLink or PickerActionId.AddLookupBibtex
                or PickerActionId.AddLookupZotero or PickerActionId.UndoLookup or PickerActionId.CopyOnlineResult => !opening,
            _ => false,
        };
    }

    private void Run(PickerActionId id, Control? origin = null)
    {
        if (notice is { } shown && shown.Command == id)
        {
            ActOnNotice(shown);
            return;
        }
        switch (id)
        {
            case PickerActionId.Settings:
                OpenSettings(origin ?? OpenSettingsButton);
                break;
            case PickerActionId.Actions:
                OpenActions();
                break;
            case PickerActionId.ChooseLibrary:
                ChooseLibrary(origin);
                break;
            case PickerActionId.LocateLibrary:
                LocatePickerLibrary();
                break;
            case PickerActionId.Reload:
                ReloadLibrary();
                break;
            case PickerActionId.Deliver:
                SubmitCopy();
                break;
            case PickerActionId.Copy:
                SubmitCopy(copyOnly: true);
                break;
            case PickerActionId.Format:
                FormatChooser.Flyout.ShowAt(FormatChooser);
                break;
            case PickerActionId.ClearSearch:
                ClearSearch();
                break;
            case PickerActionId.Undo:
                SubmitAct(new PickerIntentUndo());
                break;
            case PickerActionId.StartOver:
                SubmitAct(new PickerIntentStartOver());
                break;
            case PickerActionId.LookupOnline:
            case PickerActionId.RetractionCheck:
            case PickerActionId.DeadLinkCheck:
            case PickerActionId.ArchiveLink:
            case PickerActionId.SaveArchiveLink:
            case PickerActionId.AddLookupBibtex:
            case PickerActionId.AddLookupZotero:
            case PickerActionId.UndoLookup:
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
            case PickerActionId.DismissNotice:
                if (notice is { } dismissed)
                    DismissNotice(dismissed);
                break;
        }
    }

    /// <summary>Picker keys come from the engine, so custom keys work here as they are saved.</summary>
    private bool RunKey(KeyRoutedEventArgs args)
    {
        if (menuOpen || PickerKeys.Pressed(args.Key, args.KeyStatus.ScanCode) is not { } pressed)
            return false;
        if (screen is null)
        {
            if (pressed != "Control+,")
                return false;
            if (!args.KeyStatus.WasKeyDown)
                OpenSettings(FocusManager.GetFocusedElement(Layout.XamlRoot) as Control ?? OpenSettingsButton);
            return true;
        }
        // Return and Space still press a focused button.
        if (pressed is "Return" or "Space" && FocusManager.GetFocusedElement(Layout.XamlRoot) is ButtonBase)
            return false;

        var origin = FocusManager.GetFocusedElement(Layout.XamlRoot) as Control;
        foreach (var action in screen.Actions)
        {
            if (!action.Keys.Contains(pressed))
                continue;
            if (action.Id == PickerActionId.Deliver && Search.IsEnabled && screen.Empty?.ReturnRunsPrimary != true)
            {
                if (!args.KeyStatus.WasKeyDown)
                    SubmitReturn(origin);
                return true;
            }
            if (CanRun(action.Id))
            {
                // A held key runs its command once.
                if (!args.KeyStatus.WasKeyDown)
                {
                    if (action.Id == PickerActionId.Actions)
                        SubmitAct(new PickerIntentInputUsed(Mouse: false, Action: action.Id));
                    Run(action.Id, origin);
                }
                return true;
            }
            // Return runs a library screen's first choice, as on the Mac.
            if (action.Id == PickerActionId.Deliver && screen.Empty is { ReturnRunsPrimary: true, Primary: { } primary } &&
                CanRun(primary.Id))
            {
                if (!args.KeyStatus.WasKeyDown)
                    Run(primary.Id, origin);
                return true;
            }
        }
        return false;
    }

    private void SubmitReturn(Control? origin)
    {
        long input = inputRevision;
        // Resolve the highlighted command after queued input and navigation reach the engine.
        Enqueue(engine =>
        {
            if (input != inputRevision || Search.Text != inputQuery)
                return Task.CompletedTask;
            return palette is { } shown
                ? RunPalette(engine, shown, input, origin)
                : Copy(engine, input, copyOnly: false);
        });
    }

    private async Task RunPalette(PickerEngine engine, PickerPalette shown, long input, Control? origin)
    {
        if (shown.Uri is { } uri)
        {
            await Launcher.LaunchUriAsync(new Uri(uri));
            return;
        }

        if (shown.Action is not { } action)
            return;

        switch (action)
        {
            case PickerActionId.Copy:
            case PickerActionId.Deliver:
                await Copy(engine, input, action == PickerActionId.Copy);
                return;
            case PickerActionId.Settings or PickerActionId.ChooseLibrary or PickerActionId.Format or PickerActionId.Reload:
            case PickerActionId.CopyOnlineResult:
                if (CanRun(action))
                    Run(action, origin);
                return;
        }

        var state = await engine.ActAsync(new PickerIntentRunPalette(), closing.Token);
        if (closing.IsCancellationRequested || input != inputRevision)
            return;
        if (state.Query != Search.Text)
        {
            queryRevision++;
            inputQuery = state.Query;
            Search.Text = inputQuery;
        }
        Show(state, currentInput: true);
    }

    /// <summary>Ctrl+K: every command that can run now, grouped, with its key.</summary>
    private void OpenActions()
    {
        actionsMenu.Items.Clear();
        string? group = null;
        foreach (var action in screen?.Actions ?? [])
        {
            if (action.Group is not { } heading || !CanRun(action.Id))
                continue;
            if (group is not null && heading != group)
                actionsMenu.Items.Add(new MenuFlyoutSeparator());
            group = heading;
            var item = new MenuFlyoutItem
            {
                Text = action.Label,
                KeyboardAcceleratorTextOverride = PickerKeys.Shown(action) ?? "",
            };
            var id = action.Id;
            // After the menu has closed, so a command that opens a menu or window keeps it.
            item.Click += (_, _) => dispatcher.TryEnqueue(() =>
            {
                if (Search.IsEnabled)
                    Search.Focus(FocusState.Programmatic);
                if (CanRun(id))
                    Run(id);
            });
            actionsMenu.Items.Add(item);
        }
        if (actionsMenu.Items.Count != 0)
            actionsMenu.ShowAt(ActionsButton);
    }

    private void ActionsClicked(object sender, RoutedEventArgs args)
    {
        if (CanRun(PickerActionId.Actions))
            OpenActions();
    }

    private void ReportMouseInput(object sender, PointerRoutedEventArgs args)
    {
        var point = args.GetCurrentPoint((UIElement)sender);
        if (point.PointerDeviceType == Microsoft.UI.Input.PointerDeviceType.Mouse && point.Properties.IsLeftButtonPressed
            && Search.IsEnabled)
            SubmitAct(new PickerIntentInputUsed(Mouse: true, Action: ReferenceEquals(sender, ActionsButton) ? PickerActionId.Actions : null));
    }

    private void ChooseLibrary(Control? origin)
    {
        OpenSettings(origin ?? OpenSettingsButton);
        settingsWindow?.ChooseLibraryWhenReady();
    }

    private void ClearSearch()
    {
        Search.Text = "";
        Search.Focus(FocusState.Programmatic);
    }

    /// <summary>The notice's own button runs what the engine offers with it.</summary>
    private static bool CanFix(PickerFix? fix) => fix is PickerFix.ChooseLibrary or PickerFix.LocateLibrary
        or PickerFix.ReloadLibrary or PickerFix.ClearSearch or PickerFix.ChooseFormat;

    private bool CanActOnNotice(PickerNotice shown) => shown.Action switch
    {
        PickerNoticeAction.Fix => CanFix(shown.Status?.Fix) && !opening,
        PickerNoticeAction.Undo => Search.IsEnabled,
        PickerNoticeAction.Respond => shown.Prompt is not null,
        _ => false,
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
                        if (FormatChooser.IsEnabled)
                            FormatChooser.Flyout.ShowAt(FormatChooser);
                        return;
                }
                break;
            case PickerNoticeAction.Undo:
                SubmitAct(new PickerIntentUndo());
                break;
            case PickerNoticeAction.Respond when shown.Prompt is { } prompt:
                SubmitAct(new PickerIntentNoticeFeedback(NoticeFeedback.Answered, shown.Opening, prompt));
                break;
        }
        if (Search.IsEnabled)
            Search.Focus(FocusState.Programmatic);
    }

    private void DismissNotice(PickerNotice shown)
    {
        if (shown.Kind == PickerNoticeKind.OnlineResult)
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
        return noticeAction.Content is null ? null : noticeAction;
    }
}
