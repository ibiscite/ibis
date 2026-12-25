using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace IbisPicker;

// Practice, as on the Mac: one citation from the engine's invented sample
// references before any library is chosen. It runs on a connection of its own,
// so Settings keeps reading and the picker's session stays apart. Return makes
// the practice citation in the picker; nothing is copied or pasted.
public sealed partial class PickerWindow
{
    private WelcomeWindow? practiceOwner;
    private PickerEngine? practiceEngine;
    private PickerPracticeResult? practiceResult;
    private bool Practicing => practiceEngine is not null;

    private void StartPractice(WelcomeWindow? owner = null)
    {
        if (Practicing || opening || closing.IsCancellationRequested)
            return;
        PickerEngine practice;
        try
        {
            practice = SettingsDeclaration.OpenEngine();
        }
        catch (Exception error) when (IsEngineError(error))
        {
            if (owner is null)
                SetStatus(SettingsDeclaration.Text("disconnected"));
            else
                owner.Rows.ShowProblem(SettingsDeclaration.Text("disconnected"));
            return;
        }

        practiceOwner = owner;
        practiceEngine = practice;
        libraryRevision++;
        long source = libraryRevision;
        long input = BeginInput();
        ResetPickerState();
        SetNotice(null);
        SetLibraryEmpty(null);
        SetSearchText("");
        FormatChooser.Visibility = Visibility.Collapsed;
        Search.IsEnabled = true;
        Search.Focus(FocusState.Programmatic);
        Enqueue(_ => RunPractice(practice, null, source, input));
    }

    /// <summary>Only actions supported by the isolated practice session go to its engine.</summary>
    private Task ActInPractice(PickerIntent intent, long source, long input)
    {
        PickerPracticeRequest? request = intent switch
        {
            PickerIntentAdd => new PickerPracticeRequestAdd(),
            PickerIntentType type => new PickerPracticeRequestType(type.Query),
            PickerIntentMove move => new PickerPracticeRequestMove(move.Step),
            PickerIntentHighlight highlight => new PickerPracticeRequestHighlight(highlight.Item),
            _ => null,
        };
        return request is not null && practiceEngine is { } practice
            ? RunPractice(practice, request, source, input)
            : Task.CompletedTask;
    }

    private void CompletePractice()
    {
        // After the practice citation, the same button and Return go on to the person's own library.
        if (practiceResult is { Completed: not null } && CanRun(PickerActionId.ChooseLibrary))
        {
            Run(PickerActionId.ChooseLibrary, CopyCitation);
            return;
        }
        if (practiceEngine is not { } practice || composing)
            return;
        long source = libraryRevision;
        long input = inputRevision;
        Enqueue(_ => IsCurrent(source, input) && !composing && practiceResult is { Preview: not null, Completed: null }
            ? RunPractice(practice, new PickerPracticeRequestComplete(), source, input)
            : Task.CompletedTask);
    }

    /// <summary>One practice turn; with no request, the practice opens.</summary>
    private async Task RunPractice(PickerEngine practice, PickerPracticeRequest? request, long source, long input)
    {
        PickerPracticeResult result;
        try
        {
            result = request is null
                ? await practice.PickerPracticeOpenAsync(new(SettingsDeclaration.Language), closing.Token)
                : await practice.PickerPracticeAsync(request, closing.Token);
        }
        catch (PickerRequestException refusal)
        {
            if (practiceEngine == practice && IsCurrent(source, input))
                SetStatus(refusal.Error.Text);
            return;
        }
        catch (Exception error) when (IsEngineError(error) && !closing.IsCancellationRequested)
        {
            if (practiceEngine == practice)
            {
                if (practiceOwner is { } ownerWindow)
                {
                    HidePopup();
                    ownerWindow.Activate();
                    ownerWindow.Rows.ShowProblem(SettingsDeclaration.Text("disconnected"));
                }
                else
                {
                    EndPractice();
                    SetStatus(SettingsDeclaration.Text("disconnected"));
                }
            }
            return;
        }
        if (practiceEngine != practice)
            return;

        practiceResult = result;
        if (practiceOwner is { WaitingForShortcut: true } owner)
        {
            if (request is null)
                owner.Record(PracticeProgress.Opened);
            else if (request is PickerPracticeRequestType type && SettingsDeclaration.Onboarding.Instructions
                .Any(item => item.Event == PracticeProgress.Typed && string.Equals(item.Key, type.Query.Trim(), StringComparison.OrdinalIgnoreCase)))
                owner.Record(PracticeProgress.Typed);
            else if (request is PickerPracticeRequestComplete && result.Completed is { } citation)
            {
                owner.Record(PracticeProgress.Submitted);
                HidePopup();
                owner.PracticeLanded(citation);
                return;
            }
        }
        ApplyReply(result.State, source, input);
        if (IsCurrent(source, input))
            ShowPracticeLine(result);
    }

    /// <summary>The footer shows the sample citation, then the finished one; its button makes it.</summary>
    private void ShowPracticeLine(PickerPracticeResult result)
    {
        string? citation = result.Completed ?? result.Preview?.Text;
        CitationPreviewButton.Visibility = citation is null ? Visibility.Collapsed : Visibility.Visible;
        ShowStatusLine();
        Preview.Text = citation ?? "";
        if (citation is not null)
            AutomationProperties.SetName(CitationPreviewButton, citation);

        string confirm = SettingsDeclaration.Text(result.Completed is null ? "practiceConfirm" : "ownLibrary");
        CopyCitation.Content = confirm;
        AutomationProperties.SetName(CopyCitation, confirm);
        var key = SettingsDeclaration.Onboarding.Instructions.First(item => item.Event == PracticeProgress.Submitted).Key;
        ToolTipService.SetToolTip(CopyCitation, key is null ? confirm : $"{confirm} ({key})");
        CopyCitation.Visibility = result.State.Screen.EnterAction == PickerEnterAction.Deliver && result.Preview is not null
            ? Visibility.Visible : Visibility.Collapsed;
        if (result.Completed is not null)
            SetStatus(SettingsDeclaration.Text("practiceResult"));
        else
            SetStatus(result.State.Screen.Empty is { } empty ? empty.Detail ?? empty.Title
                : SettingsDeclaration.Text("sampleReferences"));
    }

    // No target capture or library open for a citation that belongs only to Welcome.
    private void WelcomePractice()
    {
        if (welcomeWindow is not { WaitingForShortcut: true } owner || !EnsureEngine())
            return;
        if (opening)
        {
            Enqueue(_ =>
            {
                if (owner == welcomeWindow && !opening && GetForegroundWindow() == WinRT.Interop.WindowNative.GetWindowHandle(owner))
                    WelcomePractice();
                return Task.CompletedTask;
            });
            return;
        }
        if (AppWindow.IsVisible)
            HidePopup();
        StartPractice(owner);
        if (!Practicing)
            return;
        PresentPopup(GetForegroundWindow(), openLibrary: false);
        SetForegroundWindow(Handle);
        Search.Focus(FocusState.Programmatic);
    }

    /// <summary>Leave the practice; the next showing opens the picker as usual.</summary>
    private void EndPractice(bool reopen = false)
    {
        if (practiceEngine is not { } practice)
            return;
        practiceOwner = null;
        practiceEngine = null;
        practiceResult = null;
        practice.Dispose();
        FormatChooser.Visibility = Visibility.Visible;
        AutomationProperties.SetName(CopyCitation, null);
        libraryRevision++;
        BeginInput();
        ResetPickerState();
        Search.IsEnabled = false;
        if (reopen && AppWindow.IsVisible)
            OpenForTarget(summoned: false);
    }
}
