using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.Graphics;
using Windows.System;
using Windows.UI.ViewManagement;

namespace IbisPicker;

/// <summary>The engine keeps the person's place. Closing the window only releases the native controls.</summary>
internal sealed class WelcomeSession
{
    internal WelcomeState? State;
    internal int Scene;
    internal bool ShownSample;
}

public sealed partial class WelcomeWindow : Window
{
    private static readonly Onboarding Words = SettingsDeclaration.Onboarding;
    private static string Text(string id) => SettingsDeclaration.Text(id);
    private static Visibility Show(bool visible) => visible ? Visibility.Visible : Visibility.Collapsed;
    private Style Look(string key) => (Style)Layout.Resources[key];
    private readonly WelcomeSession session;
    private readonly Action enableShortcut;
    private readonly Action<SettingsRows, SettingsChangeRequest> submit;
    private readonly SemaphoreSlim turns = new(1);
    private readonly CancellationTokenSource closing = new();
    private PickerEngine? client;
    private bool navigating;
    private bool saving;
    private bool loaded;
    private bool drawing;
    private SettingsLibrary? library;
    private readonly bool firstRun;
    private readonly UISettings system = new();
    private double TypeScale => PickerWindow.ScaleFor(Rows.Saved?.Preferences.TextSize ?? TextSize.Default);
    private double ReadingScale => TypeScale * system.TextScaleFactor;
    private readonly Dictionary<OnboardingPlaceId, StackPanel> integration = [];
    internal SettingsRows Rows { get; }
    private WelcomeState State { get; set; } = null!;
    private OnboardingPlace Place => Words.Places.First(p => p.Id == State.Place);
    private OnboardingMoment Moment => Words.Moments.First(m => m.Id == State.Moment);
    internal Action<PickerPracticeOpenRequest>? Practice { get; set; }
    internal bool WaitingForShortcut => !navigating && session.State is { Instruction: PracticeProgress.Opened } && !Rows.Recording;

    internal WelcomeWindow(WelcomeSession session, bool firstRun,
        Action<SettingsRows, SettingsChangeRequest> submit, Action<Window, SettingsRows, SettingsLibrarySourceId?> chooseFile,
        Action reloadLibrary, OpeningShortcutHost opening, Action enableShortcut)
    {
        InitializeComponent();
        SettingsDeclaration.Mirror(this);
        WindowChrome.Extend(this, WindowTitleBar, Text(Words.Title));
        this.session = session;
        this.firstRun = firstRun;
        this.submit = submit;
        this.enableShortcut = enableShortcut;
        Setup.Resources["SettingsCardWrapThreshold"] = LayoutTokens.WelcomeWidth / 2 * system.TextScaleFactor;
        Rows = new SettingsRows(this, Status, submit, chooseFile, reloadLibrary, opening)
        {
            CardInset = (Thickness)Application.Current.Resources["WelcomeCardInset"],
            OnSaved = ShowSaved,
            WelcomeSaved = Finished,
        };
        Rows.AddLibraryCards(Library, Words);
        foreach (var row in Words.Ready)
            Rows.Add(row, Ready);
        Back.Content = Text(Words.Back);
        Layout.SizeChanged += (_, _) => Fit();
        Closed += (_, _) =>
        {
            openingTimer.Stop();
            Rows.Close();
            closing.Cancel();
            client?.Dispose();
        };
    }

    // Picker replies, including a quick Return or dismissal, must reach the reducer in order.
    internal void Progress(WelcomeAction action) => Step(action, fromPicker: true);

    private async void Step(WelcomeAction action, bool fromPicker = false)
    {
        if (Rows.IsClosed || saving || (!fromPicker && (navigating || !Content.IsHitTestVisible)))
            return;
        if (!fromPicker)
            navigating = true;
        await turns.WaitAsync();
        try
        {
            if (Rows.IsClosed)
                return;
            client ??= SettingsDeclaration.OpenEngine();
            var reply = await client.WelcomeStepAsync(new WelcomeRequest(action, session.State), closing.Token);
            if (Rows.IsClosed)
                return;
            Present(reply, action);
        }
        catch (OperationCanceledException) when (Rows.IsClosed) { }
        catch (Exception error) when (PickerWindow.IsEngineError(error))
        {
            client?.Dispose();
            client = null;
            if (!Rows.IsClosed)
            {
                Rows.ShowProblem(error is PickerRequestException refusal ? refusal.Error.Text : Text("disconnected"));
                if (!loaded)
                {
                    Bar.Visibility = Next.Visibility = Visibility.Visible;
                    Back.Visibility = Visibility.Collapsed;
                    Next.Content = Text("tryAgain");
                }
            }
        }
        finally
        {
            turns.Release();
            if (!fromPicker)
                navigating = false;
        }
    }

    private void Present(WelcomeResult reply, WelcomeAction action)
    {
        State = session.State = reply.State;
        switch (reply.Effect)
        {
            case WelcomeEffect.Practice:
                Practice?.Invoke(new(SettingsDeclaration.Language, Output: State.Output,
                    Words: Moment.Instructions.FirstOrDefault(i => i.Event == PracticeProgress.Typed)?.Key));
                return;
            case WelcomeEffect.Finish:
                saving = true;
                Next.IsEnabled = Back.IsEnabled = false;
                submit(Rows, new SettingsChangeRequestFinishWelcome(Place.Writing, State.Practiced));
                return;
            case WelcomeEffect.Close:
                Finished(true);
                return;
        }
        if (loaded && action is (WelcomeActionOpened or WelcomeActionTyped or WelcomeActionCancelPractice))
        {
            ShowSaved();
            return;
        }
        loaded = true;
        if (State.Opening)
            DrawOpening();
        else
        {
            if (State.Instruction is not null)
                enableShortcut();
            DrawDesk(action);
            if (action is WelcomeActionLand land && State.Landed)
                Announce(SettingsDeclaration.Text(Moment.Sentence!, land.Text));
        }
    }

    private void Finished(bool saved)
    {
        if (saved)
        {
            session.State = null;
            session.Scene = 0;
            session.ShownSample = false;
            if (!Rows.IsClosed)
                Close();
        }
        else if (!Rows.IsClosed)
        {
            saving = false;
            Next.IsEnabled = Back.IsEnabled = true;
            Next.Focus(FocusState.Programmatic);
        }
    }

    private void DrawDesk(WelcomeAction action)
    {
        drawing = true;
        Stage.Visibility = Dock.Visibility = Visibility.Collapsed;
        Stage.Child = null;
        Bar.Visibility = PageScroll.Visibility = Back.Visibility = Next.Visibility = Visibility.Visible;
        Heading.Text = Text(Moment.Title);
        bool style = State.Moment == OnboardingMomentId.Style;
        bool library = State.Moment == OnboardingMomentId.Library;
        bool ready = State.Moment == OnboardingMomentId.Ready;
        Line.Text = Moment.Line is { } line ? Text(line) : "";
        PlaceLine.Visibility = Show(ready);
        PlaceLine.Text = Text(Place.Line);
        Line.Visibility = Show(Line.Text.Length > 0);
        Setup.Visibility = Show(library || ready);
        Library.Visibility = Show(library);
        Ready.Visibility = Show(ready);
        if (ready)
        {
            if (!integration.TryGetValue(Place.Id, out var setup))
            {
                integration.Add(Place.Id, setup = new StackPanel { Spacing = DesignTokens.GapTight });
                foreach (var row in Place.Setup)
                    Rows.Add(row, setup);
                Ready.Children.Add(setup);
            }
            foreach (var panel in integration.Values)
                panel.Visibility = Show(panel == setup);
        }
        Styles.Visibility = Show(style);
        if (style && action is not WelcomeActionStyle)
        {
            Styles.Items.Clear();
            AutomationProperties.SetName(Styles, Heading.Text);
            foreach (var option in Place.Styles)
                Styles.Items.Add(new ComboBoxItem
                {
                    Content = Text(option.Title), Tag = option.Output, IsEnabled = papers.ContainsKey(option.Output),
                });
        }
        if (style)
            Styles.SelectedItem = Styles.Items.OfType<ComboBoxItem>().First(item => (string)item.Tag == State.Output);
        Fit();
        ShowSaved();
        DrawPaper(action);
        drawing = false;
        if (action is not WelcomeActionStyle)
        {
            PageScroll.ChangeView(null, 0, null, disableAnimation: true);
            FocusAfterLayout(Next);
        }
    }

    private void ShowSaved()
    {
        var chosen = Rows.Saved?.Libraries.FirstOrDefault();
        bool changed = library != chosen;
        library = chosen;
        Heading.FontSize = 28 * TypeScale;
        Instruction.FontSize = Line.FontSize = PlaceLine.FontSize = 14 * TypeScale;
        if (!loaded || State.Opening)
            return;
        if (changed && chosen is not null && State.Moment == OnboardingMomentId.Library)
        {
            Announce($"{chosen.Name}. {chosen.Status}");
            FocusAfterLayout(Next);
        }
        var instruction = Moment.Instructions.FirstOrDefault(i => i.Event == State.Instruction);
        Instruction.Text = instruction is null
            ? State.Landed && Moment.Landed?.Line is { } line ? Text(line) : ""
            : (instruction.Key ?? Rows.LiveShortcut) is { } key
                ? SettingsDeclaration.Text(instruction.Title, key)
                : Text(instruction.WithoutShortcut!);
        Instruction.Visibility = Show(Instruction.Text.Length > 0);
        bool later = State.Moment == OnboardingMomentId.Library && Rows.Saved?.Libraries.Length is not > 0;
        Alternative.Content = Moment.Skip is { } skip ? Text(skip) : "";
        Alternative.Visibility = Show(Moment.Skip is not null && State.Instruction is not null);
        Next.Content = Text(later ? Moment.Skip! : State.Landed ? Moment.Landed!.Next : Moment.Next);
        Next.Style = (Style)Application.Current.Resources[later ? "SubtleButtonStyle" : "AccentButtonStyle"];
        Next.IsEnabled = !saving && (State.Moment is not (OnboardingMomentId.Ready or OnboardingMomentId.Library) || Rows.CanContinue);
        AutomationProperties.SetHelpText(Next, $"{Heading.Text}. {Instruction.Text}");
    }

    private void Fit()
    {
        if (!loaded)
            return;
        if (State.Opening)
        {
            if (State.Question)
                FitDock();
            return;
        }
        bool setup = Setup.Visibility == Visibility.Visible;
        bool beside = setup && Layout.ActualWidth >= 840 * ReadingScale;
        Sheet.Visibility = Show(!setup || beside);
        Desk.ColumnSpacing = beside ? DesignTokens.GapSection : 0;
        Beside.Width = new GridLength(!setup ? 1 : beside ? LayoutTokens.WelcomeSidePercent : 0, GridUnitType.Star);
        Controls.Width = setup ? new GridLength(100 - LayoutTokens.WelcomeSidePercent, GridUnitType.Star) : GridLength.Auto;
        Instruction.MaxWidth = Math.Max(160, Layout.ActualWidth - 420 * ReadingScale);
    }

    private void Begin() => Step(session.State switch
    {
        null => new WelcomeActionStart(firstRun, Still),
        { Opening: true } when Still => new WelcomeActionQuestion(),
        _ => new WelcomeActionCancelPractice(),
    });

    private void SizeOnOpen(object sender, RoutedEventArgs args)
    {
        Layout.Loaded -= SizeOnOpen;
        double scale = Layout.XamlRoot.RasterizationScale;
        var work = DisplayArea.GetFromWindowId(AppWindow.Id, DisplayAreaFallback.Nearest).WorkArea;
        var size = AppWindow.Size;
        var clientSize = AppWindow.ClientSize;
        int width = size.Width - clientSize.Width, height = size.Height - clientSize.Height;
        int Pixels(double dip) => (int)Math.Ceiling(dip * scale);
        AppWindow.ResizeClient(new SizeInt32(Math.Min(Pixels(900 * ReadingScale), work.Width - width),
            Math.Min(Pixels(620 * ReadingScale), work.Height - height)));
        if (AppWindow.Presenter is OverlappedPresenter presenter)
        {
            presenter.PreferredMinimumWidth = Math.Min(work.Width, Pixels(560) + width);
            presenter.PreferredMinimumHeight = Math.Min(work.Height, Pixels(460) + height);
        }
        size = AppWindow.Size;
        AppWindow.Move(new PointInt32(work.X + Math.Max(0, (work.Width - size.Width) / 2),
            work.Y + Math.Max(0, (work.Height - size.Height) / 2)));
        Begin();
    }

    private void FocusAfterLayout(Control control)
    {
        // Newly created choices may still be waiting for their first layout
        // when the dispatcher next runs. Focus once they join the visual tree.
        if (control.IsLoaded)
            DispatcherQueue.TryEnqueue(Focus);
        else
            control.Loaded += OnLoaded;

        void OnLoaded(object sender, RoutedEventArgs args)
        {
            control.Loaded -= OnLoaded;
            Focus();
        }

        void Focus()
        {
            if (!Rows.IsClosed && control.IsLoaded && control.Visibility == Visibility.Visible)
                control.Focus(FocusState.Programmatic);
        }
    }

    private void Announce(string words) =>
        FrameworkElementAutomationPeer.CreatePeerForElement(Heading)?.RaiseNotificationEvent(
            AutomationNotificationKind.ActionCompleted, AutomationNotificationProcessing.All, words, "Welcome");

    internal void PracticeFromShortcut() => Step(new WelcomeActionNext());

    private void GoBack(object sender, RoutedEventArgs args) => Step(new WelcomeActionBack());
    private void Skip(object sender, RoutedEventArgs args) => Step(new WelcomeActionSkip());
    private void GoNext(object sender, RoutedEventArgs args)
    {
        if (!loaded)
            Begin();
        else if (State.Opening || Next.IsEnabled)
            Step(new WelcomeActionNext());
    }

    private void StyleChanged(object sender, SelectionChangedEventArgs args)
    {
        if (!drawing && Styles.SelectedItem is ComboBoxItem { Tag: string output } && State.Output != output)
            Step(new WelcomeActionStyle(output));
    }

    private void WelcomeKeyDown(object sender, KeyRoutedEventArgs args)
    {
        if (!Content.IsHitTestVisible)
        {
            args.Handled = true;
            return;
        }
        if (Rows.LibraryMenuOpen || Rows.DialogOpen || Rows.Recording || Styles.IsDropDownOpen)
            return;
        if (args.Key == VirtualKey.Escape)
        {
            args.Handled = true;
            Close();
        }
        else if (loaded && State.Opening && State.Question)
            NavigateDock(args);
        else if (args.Key == VirtualKey.Enter && (Styles.FocusState != FocusState.Unfocused ||
            FocusManager.GetFocusedElement(Layout.XamlRoot) is null or ScrollViewer))
        {
            args.Handled = true;
            GoNext(sender, args);
        }
    }
}
