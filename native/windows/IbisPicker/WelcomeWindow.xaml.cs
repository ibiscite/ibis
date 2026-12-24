using CommunityToolkit.WinUI;
using CommunityToolkit.WinUI.Controls;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Documents;
using Microsoft.UI.Xaml.Input;
using Windows.Graphics;
using Windows.System;
using Windows.UI.ViewManagement;

namespace IbisPicker;

/// <summary>Four steps, each with something to read or watch on one side and its controls on the other.</summary>
public sealed partial class WelcomeWindow : Window
{
    private static readonly Onboarding Words = SettingsDeclaration.Onboarding;
    private static string Text(string id) => SettingsDeclaration.Text(id);

    // Closing keeps the step and what was done there; only finishing starts over.
    private static int index;
    private static bool practiceOpened;
    private static string? landed;
    private static List<WritingPlace> places = [];

    private sealed record Page(FrameworkElement Hero, StackPanel Beside, StackPanel Controls);

    private readonly Dictionary<OnboardingStepId, Page> pages = [];
    private readonly Action openLibrary;
    private readonly Action enableShortcut;
    private readonly Action tryPractice;
    private readonly TextBlock libraryName = new() { TextWrapping = TextWrapping.Wrap };
    private readonly TextBlock libraryStatus;
    private string? shownLibrary;
    private readonly List<(FontIcon Mark, OnboardingTryStep Step)> ticks = [];
    private readonly TextBlock practised;
    private readonly Expander moves = new()
    {
        HorizontalAlignment = HorizontalAlignment.Stretch,
        HorizontalContentAlignment = HorizontalAlignment.Stretch,
    };
    private readonly TextBlock preview;
    private readonly TextBlock previewLine;
    private readonly Dictionary<WritingPlace, (StackPanel Rows, Button Show)> setup = [];
    // The chosen place whose setup was asked for, in place of the latest one.
    private WritingPlace? asked;
    private readonly TextBlock cite = new() { TextWrapping = TextWrapping.Wrap, Style = Look("BodyStrongTextBlockStyle") };
    internal SettingsRows Rows { get; }
    internal bool WaitingForShortcut => Words.Steps[index].Id == OnboardingStepId.Practice;

    internal WelcomeWindow(Action<SettingsRows, SettingsChangeRequest> submit, Action<Window, SettingsRows, string?> chooseFile,
        Action reloadLibrary, OpeningShortcutHost opening, Action enableShortcut, Action tryPractice, Action openLibrary)
    {
        InitializeComponent();
        SettingsDeclaration.Mirror(this);
        WindowChrome.Extend(this, WindowTitleBar, Text(Words.Title));
        this.openLibrary = openLibrary;
        this.enableShortcut = enableShortcut;
        this.tryPractice = tryPractice;
        libraryStatus = Quiet();
        practised = Sentence();
        preview = Sentence();
        previewLine = Quiet();
        var inset = Progress.Margin;
        Sides.Padding = inset with { Top = DesignTokens.GapPage - inset.Bottom };
        // The two sides keep their share of the window, which grows with the text.
        Beside.Width = new GridLength(LayoutTokens.WelcomeSidePercent, GridUnitType.Star);
        Controls.Width = new GridLength(100 - LayoutTokens.WelcomeSidePercent, GridUnitType.Star);
        // The column is narrower than Settings: a card's control stays beside its words, and goes
        // under them only when the screen has no room for text this large.
        StepRows.Resources["SettingsCardWrapThreshold"] = LayoutTokens.WelcomeWidth / 2 * new UISettings().TextScaleFactor;
        Hero.Height = LayoutTokens.WelcomeMark;
        Rows = new SettingsRows(this, Status, submit, chooseFile, reloadLibrary, opening)
        {
            CardInset = (Thickness)Application.Current.Resources["WelcomeCardInset"],
        };
        Closed += (_, _) => Rows.Close();
        Back.Content = Text("onboarding-back");
        foreach (var step in Words.Steps)
            pages[step.Id] = step.Id switch
            {
                OnboardingStepId.Library => LibraryPage(),
                OnboardingStepId.Practice => PracticePage(),
                OnboardingStepId.Writing => WritingPage(submit),
                OnboardingStepId.Settings => SettingsPage(),
            };
        Rows.OnSaved = ShowSaved;
        Show(index);
    }

    private Page LibraryPage()
    {
        var bird = new BitmapIcon
        {
            UriSource = new Uri("ms-appx:///Assets/PickerMark.png"),
            Style = Own<Style>("WelcomeBird"),
            Width = LayoutTokens.WelcomeMark,
            Height = LayoutTokens.WelcomeMark,
        };
        var choices = Stack(DesignTokens.GapTight);
        Rows.AddLibraryCards(choices, checked((int)Words.FoundLimit));
        return new(bird,
            Stack(DesignTokens.GapRelated, Card(Caption(Words.LibraryTitle), libraryName, libraryStatus)),
            Stack(DesignTokens.GapRelated, Caption(Words.ChoicesTitle), choices));
    }

    private Page PracticePage()
    {
        var steps = Stack(DesignTokens.GapGroup);
        foreach (var step in Words.TrySteps)
        {
            var mark = new FontIcon { FontSize = 16 };
            ticks.Add((mark, step));
            var row = new Grid { ColumnSpacing = DesignTokens.GapGroup };
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            row.ColumnDefinitions.Add(new ColumnDefinition());
            var words = new TextBlock { Text = StepText(step), TextWrapping = TextWrapping.Wrap };
            Grid.SetColumn(words, 1);
            row.Children.Add(mark);
            row.Children.Add(words);
            steps.Children.Add(row);
        }
        var tips = Stack(DesignTokens.GapTight);
        foreach (var tip in Words.Moves)
            tips.Children.Add(new SettingsCard
            {
                Header = Text(tip.Title),
                Description = Text(tip.Line),
                Content = tip.Keys,
                Padding = (Thickness)Application.Current.Resources["WelcomeCardInset"],
                MinHeight = 0,
            });
        moves.Header = Text(Words.MovesTitle);
        moves.Content = tips;
        return new(Symbol("\uE70F"), steps, Stack(DesignTokens.GapSection, Card(practised), moves));
    }

    private Page WritingPage(Action<SettingsRows, SettingsChangeRequest> submit)
    {
        var checks = Stack(0);
        var controls = Stack(DesignTokens.GapGroup, checks);
        foreach (var place in Words.Writing)
        {
            var check = new CheckBox { Content = Text(place.Title), IsChecked = places.Contains(place.Id) };
            check.Click += (_, _) =>
            {
                var proposed = places.Where(id => id != place.Id).ToList();
                if (check.IsChecked == true)
                    proposed.Add(place.Id);
                checks.IsHitTestVisible = false;
                Rows.WritingSaved = saved =>
                {
                    if (saved)
                    {
                        places = proposed;
                        asked = null;
                    }
                    else
                        check.IsChecked = places.Contains(place.Id);
                    checks.IsHitTestVisible = true;
                    ShowPlace();
                    Announce(previewLine, previewLine.Text);
                };
                submit(Rows, new SettingsChangeRequestChooseWritingPlaces([.. proposed]));
            };
            var show = new Button { Content = Text(Words.WritingSetUp), Visibility = Visibility.Collapsed };
            AutomationProperties.SetName(show, $"{Text(Words.WritingSetUp)}, {Text(place.Title)}");
            show.Click += (_, _) =>
            {
                asked = place.Id;
                check.Focus(FocusState.Programmatic);
                ShowPlace();
                Announce(previewLine, previewLine.Text);
            };
            var line = new Grid { ColumnSpacing = DesignTokens.GapRelated };
            line.ColumnDefinitions.Add(new ColumnDefinition());
            line.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            Grid.SetColumn(show, 1);
            line.Children.Add(check);
            line.Children.Add(show);
            checks.Children.Add(line);
            var rows = Stack(DesignTokens.GapTight);
            setup[place.Id] = (rows, show);
            foreach (var row in place.Setup)
                Rows.Add(row, rows);
            controls.Children.Add(rows);
        }
        return new(Symbol("\uE8A5"),
            Stack(DesignTokens.GapGroup, Card(Caption(Words.PreviewTitle), preview), previewLine), controls);
    }

    private Page SettingsPage()
    {
        var controls = Stack(DesignTokens.GapTight);
        Rows.AddRecommended(Words.Recommended, controls);
        var beside = Stack(DesignTokens.GapGroup, cite);
        Rows.Add(Words.Shortcut, beside);
        var home = Quiet();
        home.Text = Text(Words.Home);
        beside.Children.Add(home);
        return new(Symbol("\uE713"), beside, controls);
    }

    private static string StepText(OnboardingTryStep step) => SettingsDeclaration.Text(step.Title, step.Key ?? "");

    internal void PracticeOpened()
    {
        practiceOpened = true;
        ShowPractice(announce: true);
    }

    internal bool PracticeLanded(string citation)
    {
        if (!WaitingForShortcut)
            return false;
        landed = citation;
        Show(index);
        Activate();
        Next.Focus(FocusState.Programmatic);
        // Read once, as it lands: the finished sentence, which holds the citation.
        Announce(practised, Write(practised, citation));
        return true;
    }

    private void ShowPractice(bool announce = false)
    {
        for (int step = 0; step < ticks.Count; step++)
        {
            var (mark, declared) = ticks[step];
            bool done = landed is not null || (step == 0 && practiceOpened);
            string glyph = done ? "\uE73E" : "\uEA3A";
            if (announce && done && mark.Glyph != glyph)
                Announce(practised, $"{StepText(declared)}. {Text(Words.Steps[^1].Next)}");
            mark.Glyph = glyph;
        }
        Write(practised, landed);
        moves.Visibility = landed is null ? Visibility.Collapsed : Visibility.Visible;
    }

    /// <summary>The place asked for, the latest one chosen, or the one that needs nothing.</summary>
    private void ShowPlace()
    {
        var place = Words.Writing.FirstOrDefault(place => places.Count > 0 && place.Id == (asked ?? places[^1]));
        foreach (var (id, (rows, show)) in setup)
        {
            bool offered = places.Contains(id) && rows.Children.Count > 0;
            rows.Visibility = offered && id == place?.Id ? Visibility.Visible : Visibility.Collapsed;
            show.Visibility = offered && id != place?.Id ? Visibility.Visible : Visibility.Collapsed;
        }
        place ??= Words.Writing[^1];
        Write(preview, place.Example);
        previewLine.Text = Text(place.Line);
    }

    private void ShowSaved()
    {
        var library = Rows.Saved?.Libraries.FirstOrDefault();
        libraryName.Text = library?.Name ?? Text(Words.LibraryName);
        libraryStatus.Text = library?.Status ?? Text(Words.LibraryReady);
        if (Rows.Saved is not null)
        {
            // The pressed choice leaves the list, so say what is in use and move on.
            if (shownLibrary is not null && shownLibrary != libraryName.Text && Words.Steps[index].Id == OnboardingStepId.Library)
            {
                Announce(libraryName, $"{libraryName.Text}. {libraryStatus.Text}");
                Next.Focus(FocusState.Programmatic);
            }
            shownLibrary = libraryName.Text;
        }
        cite.Text = Rows.LiveShortcut is { } keys ? SettingsDeclaration.Text(Words.Cite, keys) : Text(Words.CiteUnset);
        ShowButtons();
    }

    private void Show(int page)
    {
        bool changedStep = page != index;
        index = page;
        var step = Words.Steps[index];
        var shown = pages[step.Id];
        bool practisedNow = WaitingForShortcut && landed is not null;
        Heading.Text = Text(practisedNow ? Words.TryDoneTitle : step.Title);
        Line.Text = Text(practisedNow ? Words.TryDone : step.Line);
        Unsaid.Visibility = WaitingForShortcut ? Visibility.Visible : Visibility.Collapsed;
        UnsaidHeading.Text = Text(practisedNow ? step.Title : Words.TryDoneTitle);
        UnsaidLine.Text = Text(practisedNow ? step.Line : Words.TryDone);
        Hero.Content = shown.Hero;
        StepShown.Content = shown.Beside;
        StepRows.Content = shown.Controls;
        Progress.Text = SettingsDeclaration.Text("onboarding-progress", (index + 1).ToString())
            .Replace("{IBIS_COUNT}", Words.Steps.Length.ToString());
        if (changedStep && WaitingForShortcut)
            DispatcherQueue.TryEnqueue(enableShortcut.Invoke);
        ShowPractice();
        ShowPlace();
        ShowSaved();
        PageScroll.ChangeView(null, 0, null, disableAnimation: true);
        if (changedStep)
            DispatcherQueue.TryEnqueue(() => Next.Focus(FocusState.Programmatic));
    }

    // Practice goes forward by practising, and an empty library by filling it.
    private bool Pending => WaitingForShortcut && landed is null;
    private bool Last => index == Words.Steps.Length - 1;
    private bool FillsLibrary => Last && Rows.Saved?.FirstRun == true;

    private void ShowButtons()
    {
        var step = Words.Steps[index];
        string? other = WaitingForShortcut && !Pending ? Words.TryAgain : FillsLibrary ? step.Next : step.Other;
        Back.IsEnabled = index > 0;
        Alternative.Visibility = other is null ? Visibility.Collapsed : Visibility.Visible;
        if (other is not null)
            Alternative.Content = Text(other);
        Next.Content = Text(Pending ? Words.TryOpen : FillsLibrary ? Words.FirstPaper : step.Next);
    }

    private static Style Look(string key) => (Style)Application.Current.Resources[key];
    private T Own<T>(string key) => (T)Layout.Resources[key];

    private static StackPanel Stack(double spacing, params UIElement[] children)
    {
        var stack = new StackPanel { Spacing = spacing };
        foreach (var child in children)
            stack.Children.Add(child);
        return stack;
    }

    private Border Card(params UIElement[] children) => new()
    {
        Child = Stack(DesignTokens.GapTight, children),
        Style = Own<Style>("WelcomeCard"),
    };

    private static TextBlock Caption(string id) => new() { Text = Text(id), TextWrapping = TextWrapping.Wrap, Style = Look("BodyStrongTextBlockStyle") };
    private TextBlock Quiet() => new() { Style = Own<Style>("WelcomeQuiet") };
    private TextBlock Sentence() => (TextBlock)Own<DataTemplate>("WelcomeSentence").LoadContent();
    private FontIcon Symbol(string glyph) => new()
    {
        Glyph = glyph,
        FontSize = LayoutTokens.WelcomeMark,
        Style = Own<Style>("WelcomeSymbol"),
    };

    /// <summary>The line's three runs: the words before, the citation and what follows.</summary>
    private static string Write(TextBlock sentence, string? citation)
    {
        var words = Text(Words.TrySentence).Split("{IBIS_VALUE}");
        string[] parts = citation is null ? [words[0].TrimEnd(' ', '\u2068') + "\u2026", "", ""] : [words[0], citation, words[^1]];
        foreach (var (run, part) in sentence.Inlines.OfType<Run>().Zip(parts))
            run.Text = part;
        return string.Concat(parts);
    }

    private static void Announce(FrameworkElement from, string words) =>
        FrameworkElementAutomationPeer.CreatePeerForElement(from)?.RaiseNotificationEvent(
            AutomationNotificationKind.ActionCompleted, AutomationNotificationProcessing.All, words, "Welcome");

    private void SizeOnOpen(object sender, RoutedEventArgs args)
    {
        Layout.Loaded -= SizeOnOpen;
        if (Layout.XamlRoot is not { } root)
            return;
        double scale = root.RasterizationScale * new UISettings().TextScaleFactor;
        var work = DisplayArea.GetFromWindowId(AppWindow.Id, DisplayAreaFallback.Nearest).WorkArea;
        var frame = AppWindow.Size;
        var previous = AppWindow.ClientSize;
        int width = Math.Min((int)Math.Ceiling(LayoutTokens.WelcomeWidth * scale),
            Math.Max(1, work.Width - (frame.Width - previous.Width)));
        int client = Math.Min((int)Math.Ceiling(LayoutTokens.WelcomeHeight * scale),
            Math.Max(1, work.Height - (frame.Height - previous.Height)));
        AppWindow.ResizeClient(new SizeInt32(width, client));
        var size = AppWindow.Size;
        AppWindow.Move(new PointInt32(work.X + Math.Max(0, (work.Width - size.Width) / 2),
            work.Y + Math.Max(0, (work.Height - size.Height) / 2)));
        Next.Focus(FocusState.Programmatic);
        Activated += (_, change) =>
        {
            if (change.WindowActivationState != WindowActivationState.Deactivated)
                DispatcherQueue.TryEnqueue(StartAtNext);
        };
        if (PageScroll.FindDescendant<ScrollBar>(bar => bar.Name == "VerticalScrollBar") is { } bar)
        {
            bar.RegisterPropertyChangedCallback(ScrollBar.IndicatorModeProperty, (_, _) => DispatcherQueue.TryEnqueue(KeepScrollBar));
            bar.RegisterPropertyChangedCallback(RangeBase.MaximumProperty, (_, _) => DispatcherQueue.TryEnqueue(KeepScrollBar));
            KeepScrollBar();
        }
    }

    /// <summary>The main button has the keyboard until the person moves on. A window that opens behind others
    /// loses it when it comes forward.</summary>
    private void StartAtNext()
    {
        if (Layout.XamlRoot is { } root && FocusManager.GetFocusedElement(root) is null or ScrollViewer)
            Next.Focus(FocusState.Programmatic);
    }

    /// <summary>Windows hides a scroll bar until the pointer moves. While part of a step is out of sight, this one stays.</summary>
    private void KeepScrollBar()
    {
        if (PageScroll.ScrollableHeight > 0)
            VisualStateManager.GoToState(PageScroll, "MouseIndicator", false);
    }

    private void GoBack(object sender, RoutedEventArgs args) => Show(index - 1);

    private void ChooseAlternative(object sender, RoutedEventArgs args)
    {
        if (WaitingForShortcut && !Pending)
            tryPractice();
        else if (Last)
            Finish(toLibrary: !FillsLibrary);
        else
            Show(index + 1);
    }

    private void GoNext(object sender, RoutedEventArgs args)
    {
        if (Pending)
            tryPractice();
        else if (Last)
            Finish(toLibrary: FillsLibrary);
        else
            Show(index + 1);
    }

    private void Finish(bool toLibrary)
    {
        index = 0;
        Close();
        if (toLibrary)
            openLibrary();
    }

    private void WelcomeKeyDown(object sender, KeyRoutedEventArgs args)
    {
        if (args.Key == VirtualKey.Escape && !Rows.LibraryMenuOpen && !Rows.Recording)
        {
            args.Handled = true;
            Close();
        }
    }
}
