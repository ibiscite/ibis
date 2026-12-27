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
    private PickerEngine? practiceEngine;
    private PickerPracticeResult? practiceResult;
    private WelcomeWindow? practiceOwner;
    private bool? practiceTyped;
    private bool Practicing => practiceEngine is not null;

    private void StartPractice(WelcomeWindow? owner = null)
    {
        if (Practicing || opening || closing.IsCancellationRequested || !EnsureEngine())
        {
            owner?.Rows.ShowProblem(SettingsDeclaration.Text("requestFailed"));
            return;
        }
        PickerEngine practice;
        try
        {
            practice = SettingsDeclaration.OpenEngine();
        }
        catch (Exception error) when (IsEngineError(error))
        {
            owner?.Rows.ShowProblem(SettingsDeclaration.Text("disconnected"));
            SetStatus(SettingsDeclaration.Text("disconnected"));
            return;
        }

        practiceOwner = owner;
        practiceTyped = null;
        practiceEngine = practice;
        ShowScreen(null);
        SetStatus("");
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
        QueryChanged(Search, null);
        long source = libraryRevision;
        long input = inputRevision;
        Enqueue(_ => IsCurrent(source, input) && !composing && practiceResult is { Preview: not null, Completed: null }
            ? RunPractice(practice, new PickerPracticeRequestComplete(), source, input)
            : Task.CompletedTask);
    }

    /// <summary>One practice turn; with no request, the practice opens.</summary>
    private async Task RunPractice(PickerEngine practice, PickerPracticeRequest? request, long source, long input)
    {
        if (practice != practiceEngine)
            return;
        PickerPracticeResult result;
        try
        {
            result = request is null
                ? await practice.PickerPracticeOpenAsync(practiceOwner?.Practice ?? new(SettingsDeclaration.Language), closing.Token)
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
                if (practiceOwner is { } owner)
                {
                    HidePopup();
                    owner.Rows.ShowProblem(SettingsDeclaration.Text("disconnected"));
                    owner.Activate();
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
        ApplyReply(result.State, source, input);
        if (practiceOwner is { } welcome && request is null)
            ShowPracticeProgress(welcome, result);
        if (!IsCurrent(source, input))
            return;
        if (practiceOwner is { } ownerWindow)
        {
            if (result.Completed is { } citation)
            {
                HidePopup();
                ownerWindow.Activate();
                ownerWindow.Progress(new WelcomeActionLand(result.Cited, citation));
                return;
            }
            ShowPracticeProgress(ownerWindow, result);
        }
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
        DeliveryLabel.Text = confirm;
        AutomationProperties.SetName(CopyCitation, confirm);
        ToolTipService.SetToolTip(CopyCitation, $"{confirm} (Enter)");
        CopyCitation.Visibility = result.State.Screen.EnterAction == PickerEnterAction.Deliver && result.Preview is not null
            ? Visibility.Visible : Visibility.Collapsed;
        if (result.Completed is not null)
            SetStatus(SettingsDeclaration.Text("practiceResult"));
        else
            SetStatus(result.State.Screen.Empty is { } empty ? empty.Detail ?? empty.Title
                : SettingsDeclaration.Text("sampleReferences"));
    }

    private void WelcomePractice()
    {
        if (welcomeWindow is not { } window || Practicing)
            return;
        // Clear any earlier results before showing the window. Do not capture a
        // selection, open a library or give this showing a paste target.
        StartPractice(window);
        if (practiceOwner != window)
            return;
        capture = null;
        editorRequest = null;
        PresentPopup(WinRT.Interop.WindowNative.GetWindowHandle(window), openLibrary: false);
        SetForegroundWindow(Handle);
        Search.Focus(FocusState.Programmatic);
    }

    private void ShowPracticeProgress(WelcomeWindow owner, PickerPracticeResult result)
    {
        // A preview for "Turing" already matches. Keep prompting for the page until
        // the complete example (or a different valid search) has actually been typed.
        string query = result.State.Query;
        string? words = owner.Practice.Words;
        bool prefix = words is not null && query.Length < words.Length && words.StartsWith(query, StringComparison.OrdinalIgnoreCase);
        bool typed = result.Preview is not null && !prefix && !string.IsNullOrWhiteSpace(query);
        if (practiceTyped == typed)
            return;
        practiceTyped = typed;
        owner.Progress(typed ? new WelcomeActionTyped() : new WelcomeActionOpened());
    }

    /// <summary>Leave the practice; the next showing opens the picker as usual.</summary>
    private void EndPractice(bool reopen = false)
    {
        if (practiceEngine is not { } practice)
            return;
        if (practiceResult?.Completed is null)
            practiceOwner?.Progress(new WelcomeActionCancelPractice());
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
