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
    private bool Practicing => practiceEngine is not null;

    private void StartPractice()
    {
        if (Practicing || opening || closing.IsCancellationRequested)
            return;
        PickerEngine practice;
        try
        {
            practice = new PickerEngine(Path.Combine(AppContext.BaseDirectory, "ibis.exe"), useDaemon: true,
                interfaceLanguage: SettingsDeclaration.Language);
        }
        catch (Exception error) when (IsEngineError(error))
        {
            SetStatus(SettingsDeclaration.Text("disconnected"));
            return;
        }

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
                EndPractice();
                SetStatus(SettingsDeclaration.Text("disconnected"));
            }
            return;
        }
        if (practiceEngine != practice)
            return;

        practiceResult = result;
        ApplyReply(result.State, source, input);
        if (result.Completed is { } citation && welcomeWindow?.PracticeLanded(citation) == true)
            StepBackToWelcome(practice);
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
        ToolTipService.SetToolTip(CopyCitation, $"{confirm} (Enter)");
        CopyCitation.Visibility = result.State.Screen.EnterAction == PickerEnterAction.Deliver && result.Preview is not null
            ? Visibility.Visible : Visibility.Collapsed;
        if (result.Completed is not null)
            SetStatus(SettingsDeclaration.Text("practiceResult"));
        else
            SetStatus(result.State.Screen.Empty is { } empty ? empty.Detail ?? empty.Title
                : SettingsDeclaration.Text("sampleReferences"));
    }

    /// <summary>Welcome's Try it page: the picker opens in practice over sample papers.</summary>
    private void WelcomePractice()
    {
        welcomeWindow?.PracticeOpened();
        // The practice has its own engine; opening the library first would keep it from starting.
        ShowPopup(forceForeground: true, openLibrary: false);
        if (!Practicing)
            StartPractice();
    }

    /// <summary>The practice citation landed in Welcome: the picker steps back once it shows there.</summary>
    private async void StepBackToWelcome(PickerEngine practice)
    {
        await Task.Delay(450);
        if (practiceEngine != practice || closing.IsCancellationRequested)
            return;
        HidePopup();
        EndPractice();
        welcomeWindow?.Activate();
    }

    /// <summary>Leave the practice; the next showing opens the picker as usual.</summary>
    private void EndPractice(bool reopen = false)
    {
        if (practiceEngine is not { } practice)
            return;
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
