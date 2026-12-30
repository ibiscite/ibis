using Microsoft.UI.Text;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Documents;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using System.Text;
using Windows.System;

namespace IbisPicker;

/// <summary>
/// The Demo's window: pretend documents the real picker cites into, a tour beside them, and the same scenes as
/// a full-screen talk. The engine owns every word, the tabs, the tour and the talk's order; <see cref="DemoHost"/>
/// starts this process on a settings folder of its own.
/// </summary>
internal sealed partial class DemoWindow : Window
{
    private const double PageWidth = 640;
    private const double WideWidth = 1000;
    private const double TourWidth = 340;
    private const double WindowHeight = 760;
    // The talk draws on a slide of this size and scales it to the screen.
    private const double SlideWidth = 1000;
    private const double SlideHeight = 560;

    private static Demo Words => SettingsDeclaration.Onboarding.Demo;
    private static string Text(string id) => SettingsDeclaration.Text(id);

    private readonly string folder = Environment.GetEnvironmentVariable("IBIS_CONFIG_DIR") ?? "";
    private readonly string shortcut;
    private readonly PickerWindow picker;
    private readonly CancellationTokenSource closing = new();
    private readonly StreamWriter output = new(Console.OpenStandardOutput(), new UTF8Encoding(false)) { AutoFlush = true };
    private readonly SemaphoreSlim home = new(1);
    private readonly Dictionary<DemoTabId, RichEditBox> documents = [];
    private readonly Dictionary<DemoEvent, FontIcon> marks = [];
    private readonly HashSet<DemoEvent> done = [];
    private readonly TitleBar title = new();
    private readonly CommandBar bar = new() { DefaultLabelPosition = CommandBarDefaultLabelPosition.Right };
    private readonly ComboBox scenes = new();
    private readonly Border stage = new();
    private readonly ScrollViewer tour = new();
    private readonly StackPanel talkButtons = new() { Orientation = Orientation.Horizontal, Spacing = DesignTokens.GapRelated };
    private readonly StackPanel talkFooter = new() { HorizontalAlignment = HorizontalAlignment.Center, Spacing = DesignTokens.GapGroup };
    private readonly ProgressBar talkProgress = new() { Maximum = 1 };
    private readonly InfoBar notice = new() { Severity = InfoBarSeverity.Error };
    private readonly TextBlock tourProgress = new();
    private readonly TextBlock tourDone = Paragraph(Words.TourDone, "BodyTextBlockStyle");
    private Window? notes;
    private TextBlock? notesScene, notesCue;

    private DemoTabId selected = Words.Tabs[0].Id;
    // The tab the open picker cites into.
    private DemoTabId target = Words.Tabs[0].Id;
    private int? stop;
    private int turns = 1;
    private bool working;
    // Rises when a scene starts over, so a late answer is dropped.
    private int revision;
    private ulong captures;
    private readonly Dictionary<string, HomeCitation[]> citations = [];
    private HomeReport? report;
    private HomeCard? pack;
    private PickerScene? scene;

    private DemoTab Tab => Words.Tabs.First(tab => tab.Id == selected);
    private bool Presenting => stop is not null;
    /// <summary>The drawn slide the talk is on; none while a scene is live.</summary>
    private DemoTalkStop? Slide => stop is { } at && Words.Talk[at] is not DemoTalkStop.Scene ? Words.Talk[at] : null;

    internal nint Handle => WinRT.Interop.WindowNative.GetWindowHandle(this);

    internal DemoWindow(string shortcut)
    {
        this.shortcut = shortcut;
        var root = new Grid { Background = Brush("SolidBackgroundFillColorBaseBrush") };
        foreach (var height in new[] { GridLength.Auto, GridLength.Auto, new GridLength(1, GridUnitType.Star), GridLength.Auto })
            root.RowDefinitions.Add(new RowDefinition { Height = height });
        root.ColumnDefinitions.Add(new ColumnDefinition());
        root.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        void Place(FrameworkElement element, int row, int span = 2, int column = 0)
        {
            Grid.SetRow(element, row);
            Grid.SetColumn(element, column);
            Grid.SetColumnSpan(element, span);
            root.Children.Add(element);
        }
        Place(title, 0);
        Place(bar, 1);
        Place(stage, 2, span: 1);
        Place(tour, 2, span: 1, column: 1);
        Place(talkFooter, 3);
        Place(notice, 2, span: 1);
        notice.VerticalAlignment = VerticalAlignment.Bottom;
        notice.Margin = new Thickness(DesignTokens.GapSection);
        // The brushes below keep the theme they were read in, so the window keeps it too.
        root.RequestedTheme = Application.Current.RequestedTheme == ApplicationTheme.Dark ? ElementTheme.Dark : ElementTheme.Light;
        AppWindow.TitleBar.PreferredTheme = root.RequestedTheme == ElementTheme.Dark ? TitleBarTheme.Dark : TitleBarTheme.Light;
        Content = root;
        SettingsDeclaration.Mirror(this);
        WindowChrome.Extend(this, title, Text(Words.Title));

        AutomationProperties.SetName(scenes, Text(Words.Scene));
        foreach (var tab in Words.Tabs)
            scenes.Items.Add(Text(tab.Title));
        scenes.SelectionChanged += (_, _) =>
        {
            if (scenes.SelectedIndex >= 0 && Words.Tabs[scenes.SelectedIndex].Id is var chosen && chosen != selected)
            {
                selected = chosen;
                Draw();
            }
        };
        scenes.Margin = new Thickness(DesignTokens.GapSection, DesignTokens.GapRelated, 0, 0);
        bar.Content = scenes;
        tour.Content = Tour();
        tour.Width = TourWidth;
        BuildTalkFooter();
        foreach (var tab in Words.Tabs.Where(tab => tab.App is not null))
        {
            var document = new RichEditBox
            {
                AcceptsReturn = true,
                IsSpellCheckEnabled = false,
                BorderThickness = new Thickness(0),
                Padding = new Thickness(DesignTokens.GapPage),
                TextWrapping = TextWrapping.Wrap,
                FontFamily = new FontFamily(tab.Id == DemoTabId.Word ? "Georgia" : "Cascadia Mono, Consolas"),
            };
            AutomationProperties.SetName(document, Text(tab.Title));
            documents[tab.Id] = document;
            Fill(tab);
        }

        picker = new PickerWindow(this);
        root.PreviewKeyDown += TalkKey;
        Activated += (_, _) => SayFront();
        picker.Activated += (_, _) => SayFront();
        AppWindow.Changed += (_, args) =>
        {
            // Leaving full screen another way ends the talk as well.
            if (args.DidPresenterChange && Presenting && AppWindow.Presenter.Kind != AppWindowPresenterKind.FullScreen)
                Go(null);
        };
        Closed += (_, _) =>
        {
            closing.Cancel();
            notes?.Close();
            picker.Close();
        };
        double scale = PickerWindow.ScaleOf(Handle);
        AppWindow.Resize(new((int)((WideWidth + TourWidth) * scale), (int)(WindowHeight * scale)));
        Draw();
        ShowTour();
        _ = Listen();
    }

    // The other Ibis

    private bool saidFront;

    private void SayFront() => DispatcherQueue.TryEnqueue(() =>
    {
        bool front = PickerWindow.OwnWindowInFront;
        if (front == saidFront || closing.IsCancellationRequested)
            return;
        saidFront = front;
        Say(front ? DemoHost.InFront : DemoHost.Behind);
    });

    private void Say(string line)
    {
        try { output.WriteLine(line); }
        catch (IOException) { }
    }

    /// <summary>What Ibis says over this process's input. Its end is the Demo's end.</summary>
    private async Task Listen()
    {
        using var input = new StreamReader(Console.OpenStandardInput(), new UTF8Encoding(false));
        while (!closing.IsCancellationRequested && await Task.Run(input.ReadLine) is { } line)
        {
            if (closing.IsCancellationRequested) return;
            if (line == "cite") Cite();
            else if (line == "present") Activate();
            else if (line == "import-failed") Fail(Words.LibraryImportFailed);
        }
        if (!closing.IsCancellationRequested)
            Close();
    }

    private void Fail(string word)
    {
        notice.Message = Text(word);
        notice.IsOpen = true;
    }

    // The documents

    /// <summary>Puts the tab's starting text back, with the cursor at its end.</summary>
    private void Fill(DemoTab tab)
    {
        if (!documents.TryGetValue(tab.Id, out var document))
            return;
        string start = tab.Text is { } text ? Text(text) : "";
        document.Document.SetText(TextSetOptions.None, start);
        document.Document.Selection.SetRange(start.Length, start.Length);
        document.Document.ClearUndoRedoHistory();
    }

    private string Source(DemoTabId id)
    {
        documents[id].Document.GetText(TextGetOptions.UseLf, out string text);
        return text;
    }

    /// <summary>The app the picker treats the document as.</summary>
    internal NativeCapture Capture()
    {
        var tab = Words.Tabs.First(tab => tab.Id == target);
        return new(++captures, new PasteTarget(tab.App!, null, Text(tab.Title), null, null), Handle);
    }

    /// <summary>Opens the picker over the document in front.</summary>
    private void Cite()
    {
        if (Tab.App is null || Slide is not null)
        {
            Activate();
            return;
        }
        target = selected;
        scene = null;
        picker.Summon();
    }

    /// <summary>Takes a granted citation at the cursor, as a paste into that app would.</summary>
    internal void Insert(PickerHandOver grant)
    {
        bool entry = scene?.Peek?.Paper.Entry?.Text == grant.Text;
        var document = documents[target].Document;
        var at = document.Selection;
        string before = "";
        if (Math.Min(at.StartPosition, at.EndPosition) is > 0 and var start)
            document.GetRange(start - 1, start).GetText(TextGetOptions.None, out before);
        document.BeginUndoGroup();
        at.SetText(TextSetOptions.None, Separator(before, entry));
        at.Collapse(false);
        int from = at.StartPosition;
        if (target == DemoTabId.Word && grant.Rtf is { } rtf)
        {
            var plain = document.GetDefaultCharacterFormat();
            at.SetText(TextSetOptions.FormatRtf, rtf);
            // The document's own type, with the citation's emphasis.
            at.CharacterFormat.Name = plain.Name;
            at.CharacterFormat.Size = plain.Size;
            at.CharacterFormat.ForegroundColor = plain.ForegroundColor;
        }
        else
            at.SetText(TextSetOptions.None, grant.Text);
        at.Collapse(false);
        document.EndUndoGroup();
        if (Presenting)
            Flash(document.GetRange(from, at.EndPosition));

        if (entry)
            Record(DemoEvent.Bibliography);
        else
        {
            Record(DemoEvent.Cite);
            if (scene?.Citation?.References.Length > 1) Record(DemoEvent.Add);
            if (scene?.Citation?.References.Any(cited => cited.Details.Locator is not null) == true) Record(DemoEvent.Locator);
        }
        if (selected != target)
        {
            selected = target;
            Draw();
        }
        Activate();
        documents[target].Focus(FocusState.Programmatic);
    }

    /// <summary>What goes between the text before the cursor and an insertion, as ibis_engine::demo::separator.</summary>
    private static string Separator(string before, bool entry)
    {
        if (before.Length == 0)
            return "";
        char last = before[^1];
        if (entry)
            return last is '\r' or '\n' ? "" : "\r\r";
        return (char.IsLetterOrDigit(last) || char.IsPunctuation(last)) && !"([{~".Contains(last) ? " " : "";
    }

    /// <summary>Shows an audience where the citation landed.</summary>
    private async void Flash(ITextRange cited)
    {
        var plain = cited.CharacterFormat.BackgroundColor;
        cited.CharacterFormat.BackgroundColor = (Windows.UI.Color)Application.Current.Resources["SystemAccentColorLight3"];
        await Task.Delay(1500);
        if (!closing.IsCancellationRequested)
            cited.CharacterFormat.BackgroundColor = plain;
    }

    // The tour

    internal void Observe(PickerScene shown)
    {
        if (Enum.TryParse<DemoEvent>(shown.TourStep, ignoreCase: true, out var step) && Enum.IsDefined(step))
            Record(step);
        scene = shown;
    }

    internal void Record(DemoEvent step)
    {
        if (done.Add(step))
            ShowTour();
    }

    private void ShowTour()
    {
        foreach (var (step, mark) in marks)
        {
            bool ticked = done.Contains(step);
            mark.Glyph = ticked ? "\uE73E" : "\uECCA";
            mark.Foreground = Brush(ticked ? "AccentTextFillColorPrimaryBrush" : "TextFillColorSecondaryBrush");
        }
        tourProgress.Text = SettingsDeclaration.Text(Words.TourProgress, done.Count.ToString(SettingsDeclaration.Culture))
            .Replace("{IBIS_COUNT}", Words.Steps.Length.ToString(SettingsDeclaration.Culture));
        tourDone.Visibility = done.Count == Words.Steps.Length ? Visibility.Visible : Visibility.Collapsed;
    }

    private StackPanel Tour()
    {
        var panel = new StackPanel { Spacing = DesignTokens.GapGroup, Padding = new Thickness(DesignTokens.GapSection) };
        panel.Children.Add(Quiet(Words.Line));
        panel.Children.Add(Paragraph(Words.TourTitle, "SubtitleTextBlockStyle"));
        panel.Children.Add(tourProgress);
        foreach (var step in Words.Steps)
        {
            var mark = marks[step.Id] = new FontIcon { FontSize = DesignTokens.GapSection, VerticalAlignment = VerticalAlignment.Top };
            var words = new StackPanel { Spacing = DesignTokens.GapTight };
            words.Children.Add(Paragraph(step.Title, "BodyStrongTextBlockStyle"));
            words.Children.Add(Quiet(step.Hint));
            if ((step.Keys is { } keys ? PickerKeys.Shown(keys) : shortcut) is { Length: > 0 } key)
                words.Children.Add(new TextBlock { Text = key, FontFamily = new FontFamily("Cascadia Mono, Consolas") });
            var row = new Grid { ColumnSpacing = DesignTokens.GapGroup };
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            row.ColumnDefinitions.Add(new ColumnDefinition());
            Grid.SetColumn(words, 1);
            row.Children.Add(mark);
            row.Children.Add(words);
            panel.Children.Add(Card(row));
        }
        panel.Children.Add(tourDone);
        var again = Action(Words.Reset, Reset);
        ToolTipService.SetToolTip(again, Text(Words.ResetLine));
        panel.Children.Add(again);
        return panel;
    }

    private void Reset()
    {
        done.Clear();
        ShowTour();
        foreach (var tab in Words.Tabs)
            Fill(tab);
        StartOver();
        selected = Words.Tabs[0].Id;
        Draw();
    }

    private void StartOver()
    {
        revision++;
        turns = 1;
        report = null;
        pack = null;
    }

    // The talk

    private void TalkKey(object sender, KeyRoutedEventArgs args)
    {
        if (!Presenting || new[] { VirtualKey.Control, VirtualKey.Menu, VirtualKey.Shift }.Any(PickerKeys.IsDown))
            return;
        switch (args.Key)
        {
            case VirtualKey.Right or VirtualKey.PageDown or VirtualKey.Space: Step(1); break;
            case VirtualKey.Left or VirtualKey.PageUp: Step(-1); break;
            case VirtualKey.Escape: Go(null); break;
            default: return;
        }
        args.Handled = true;
    }

    private void Step(int by)
    {
        if (stop + by is { } next && next >= 0 && next < Words.Talk.Length)
            Go(next);
    }

    /// <summary>Moves the talk to a stop, starting it if need be; none ends it.</summary>
    private void Go(int? next)
    {
        stop = next;
        if (next is { } at && Words.Talk[at] is DemoTalkStop.Scene scene)
            selected = scene.Tab;
        AppWindow.SetPresenter(Presenting ? AppWindowPresenterKind.FullScreen : AppWindowPresenterKind.Default);
        title.Visibility = bar.Visibility = tour.Visibility = Presenting ? Visibility.Collapsed : Visibility.Visible;
        talkFooter.Visibility = Presenting ? Visibility.Visible : Visibility.Collapsed;
        if (!Presenting)
            notes?.AppWindow.Hide();
        Draw();
    }

    private Button Icon(string glyph, string word, Action run)
    {
        var button = new Button { Content = new FontIcon { Glyph = glyph, FontSize = DesignTokens.GapSection } };
        button.Click += (_, _) => run();
        AutomationProperties.SetName(button, Text(word));
        ToolTipService.SetToolTip(button, Text(word));
        return button;
    }

    private Button back = null!, forward = null!;

    private void BuildTalkFooter()
    {
        back = Icon("\uE76B", Words.PreviousScene, () => Step(-1));
        forward = Icon("\uE76C", Words.NextScene, () => Step(1));
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = DesignTokens.GapGroup };
        foreach (var part in new FrameworkElement[] { back, talkButtons, Icon("\uE70B", Words.PresenterNotes, ToggleNotes),
                     Icon("\uE73F", Words.EndPresentation, () => Go(null)), forward })
            row.Children.Add(part);
        talkFooter.Children.Add(row);
        talkFooter.Children.Add(talkProgress);
        talkFooter.Padding = new Thickness(DesignTokens.GapSection);
        talkFooter.Visibility = Visibility.Collapsed;
        AutomationProperties.SetAccessibilityView(talkProgress, Microsoft.UI.Xaml.Automation.Peers.AccessibilityView.Raw);
    }

    /// <summary>The scene's prompt for the person presenting, in a window to keep on another screen.</summary>
    private void ToggleNotes()
    {
        if (notes is null)
        {
            notesScene = new TextBlock { Style = Style("SubtitleTextBlockStyle"), TextWrapping = TextWrapping.Wrap };
            notesCue = new TextBlock { TextWrapping = TextWrapping.Wrap };
            var panel = new StackPanel
            {
                Spacing = DesignTokens.GapGroup,
                Padding = new Thickness(DesignTokens.GapPage),
                Background = Brush("SolidBackgroundFillColorBaseBrush"),
            };
            panel.Children.Add(notesScene);
            panel.Children.Add(notesCue);
            panel.Children.Add(Action(Words.ReplayScene, () =>
            {
                StartOver();
                Fill(Tab);
                Draw();
            }));
            notes = new Window { Title = Text(Words.PresenterNotes), Content = panel };
            SettingsDeclaration.Mirror(notes);
            notes.Activated += (_, _) => SayFront();
            notes.Closed += (_, _) => notes = null;
            double scale = PickerWindow.ScaleOf(Handle);
            notes.AppWindow.Resize(new((int)(TourWidth * 1.5 * scale), (int)(TourWidth * scale)));
        }
        else if (notes.AppWindow.IsVisible)
        {
            notes.AppWindow.Hide();
            return;
        }
        ShowNotes();
        notes.Activate();
    }

    private void ShowNotes()
    {
        if (notesScene is not null) notesScene.Text = Text(Tab.Title);
        if (notesCue is not null) notesCue.Text = Text(Tab.Cue);
    }

    // What is on the stage

    private void Draw()
    {
        // A text box has one parent: let the last drawing go first.
        stage.Child = null;
        foreach (var document in documents.Values)
            if (document.Parent is Panel holder)
                holder.Children.Remove(document);
        scenes.SelectedIndex = Array.IndexOf(Words.Tabs, Tab);
        FrameworkElement scene = Slide is { } slide ? Drawn(slide) : Live(Tab);
        if (Presenting)
        {
            // Everything on the slide grows with the screen and always fits it.
            stage.Child = new Viewbox
            {
                Child = new Border { Width = SlideWidth, MinHeight = SlideHeight, Child = scene },
            };
        }
        else
            stage.Child = new ScrollViewer { Content = scene };
        scene.VerticalAlignment = Presenting ? VerticalAlignment.Center : VerticalAlignment.Top;

        bar.PrimaryCommands.Clear();
        bar.SecondaryCommands.Clear();
        talkButtons.Children.Clear();
        if (Presenting)
        {
            if (Slide is null)
                foreach (var button in SceneButtons())
                    talkButtons.Children.Add(button);
            talkProgress.Value = (stop!.Value + 1.0) / Words.Talk.Length;
            back.IsEnabled = stop > 0;
            forward.IsEnabled = stop + 1 < Words.Talk.Length;
        }
        else
        {
            foreach (var button in SceneButtons())
                bar.PrimaryCommands.Add(new AppBarElementContainer { Content = button, VerticalContentAlignment = VerticalAlignment.Center });
            void Add(IList<ICommandBarElement> menu, string word, Action run)
            {
                var item = new AppBarButton { Label = Text(word) };
                item.Click += (_, _) => run();
                menu.Add(item);
            }
            Add(bar.PrimaryCommands, Words.Present, () => Go(0));
            Add(bar.SecondaryCommands, Words.Library, () => Say(DemoHost.Library));
            Add(bar.SecondaryCommands, Words.ChooseLibraryCopy, Import);
            Add(bar.SecondaryCommands, Words.Reset, Reset);
            Add(bar.SecondaryCommands, Words.End, Close);
        }
        ShowNotes();
        if (Slide is null && documents.TryGetValue(selected, out var editor))
            DispatcherQueue.TryEnqueue(() => editor.Focus(FocusState.Programmatic));
    }

    private IEnumerable<Button> SceneButtons()
    {
        if (Tab.App is not null)
        {
            var cite = Action(Words.Cite, Cite, main: true);
            if (shortcut.Length > 0)
                ToolTipService.SetToolTip(cite, shortcut);
            yield return cite;
        }
        if (Tab.Action is { } action)
        {
            var run = Action(action, RunScene);
            run.IsEnabled = !working;
            yield return run;
        }
        if (selected == DemoTabId.Ai && Presenting && turns < Words.Conversation.Length)
            yield return Action(Words.ExampleContinue, () => { turns++; Draw(); }, main: true);
    }

    private static StackPanel Drawn(DemoTalkStop slide)
    {
        var content = new StackPanel { Spacing = 2 * DesignTokens.GapPage };
        slide.Match(
            onIntro: _ => content.Children.Add(Heading(Words.IntroTitle, Words.IntroLine, large: true)),
            onExplainer: at =>
            {
                var explainer = Words.Explainers[(int)at.Index];
                content.Children.Add(Heading(explainer.Title, explainer.Line, large: true));
                content.Children.Add(Boxes(explainer));
            },
            onScene: _ => { },
            onOutro: _ => content.Children.Add(Heading(Words.OutroTitle, Words.OutroLine, large: true)));
        return content;
    }

    /// <summary>Cards in a row, joined by arrows when they are a flow.</summary>
    private static Grid Boxes(DemoExplainer explainer)
    {
        var row = new Grid { ColumnSpacing = DesignTokens.GapGroup };
        void Add(FrameworkElement element, GridLength width)
        {
            Grid.SetColumn(element, row.ColumnDefinitions.Count);
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = width });
            row.Children.Add(element);
        }
        foreach (var step in explainer.Steps)
        {
            if (row.Children.Count > 0 && explainer.Joined)
                Add(new FontIcon { Glyph = "\uE72A" }, GridLength.Auto);
            var content = Heading(step.Title, step.Line, large: false);
            content.Children.Insert(0, new FontIcon
            {
                Glyph = step.Kind switch
                {
                    DemoExplainerKind.Library => "\uE8F1",
                    DemoExplainerKind.Ibis => "\uE848",
                    DemoExplainerKind.Editors => "\uE70F",
                    DemoExplainerKind.AiApp => "\uE8BD",
                    DemoExplainerKind.Offline => "\uE977",
                    DemoExplainerKind.Online => "\uE774",
                    DemoExplainerKind.Shortcut => "\uE765",
                    DemoExplainerKind.Pane => "\uE90D",
                },
                FontSize = 2 * DesignTokens.GapPage,
                Foreground = Brush("AccentTextFillColorPrimaryBrush"),
            });
            Add(Card(content), new GridLength(1, GridUnitType.Star));
        }
        return row;
    }

    /// <summary>A tab as it works, under its heading in the talk.</summary>
    private StackPanel Live(DemoTab tab)
    {
        var content = new StackPanel
        {
            Spacing = DesignTokens.GapPage,
            Padding = new Thickness(DesignTokens.GapPage),
            MaxWidth = Presenting ? SlideWidth : tab.Manuscript is null ? PageWidth : WideWidth,
        };
        if (Presenting)
            content.Children.Add(Heading(tab.SlideTitle, tab.SlideLine, large: true));
        content.Children.Add(tab.Id == DemoTabId.Ai ? Conversation()
            : tab.Manuscript is { } name ? Manuscript(tab, name)
            : Document(Text(tab.Title), documents[tab.Id]));
        return content;
    }

    /// <summary>An invented conversation in which an AI app asks Ibis. The talk shows it turn by turn.</summary>
    private Border Conversation()
    {
        var said = new StackPanel { Spacing = DesignTokens.GapGroup, Padding = new Thickness(DesignTokens.GapPage) };
        if (!Presenting)
            said.Children.Add(Quiet(Words.ExampleLine));
        foreach (var turn in Words.Conversation.Take(Presenting ? turns : Words.Conversation.Length))
        {
            var words = Paragraph(turn.Text, "BodyTextBlockStyle");
            if (turn.Role == DemoRole.Assistant)
            {
                said.Children.Add(words);
                continue;
            }
            var bubble = new StackPanel { Spacing = DesignTokens.GapTight };
            if (turn.Role == DemoRole.Tool)
                bubble.Children.Add(new TextBlock { Text = $"ibis · {turn.Tool}", FontFamily = new FontFamily("Cascadia Mono, Consolas") });
            bubble.Children.Add(words);
            var box = Card(bubble);
            if (turn.Role == DemoRole.Person)
                box.HorizontalAlignment = HorizontalAlignment.Right;
            said.Children.Add(box);
        }
        return Document(Text(Words.Example), said);
    }

    /// <summary>A draft and what Ibis makes of it, side by side.</summary>
    private Grid Manuscript(DemoTab tab, string name)
    {
        string draft = "";
        try { draft = File.ReadAllText(Path.Combine(folder, name)).TrimEnd(); }
        catch (Exception error) when (PickerWindow.IsShellError(error)) { }
        var checkedDraft = tab.Id == DemoTabId.Check ? report : null;
        var made = tab.Id == DemoTabId.Share ? pack : null;

        var source = new TextBlock
        {
            Text = draft,
            TextWrapping = TextWrapping.Wrap,
            IsTextSelectionEnabled = true,
            FontFamily = new FontFamily("Cascadia Mono, Consolas"),
            Padding = new Thickness(DesignTokens.GapPage),
        };
        // Gray until a check, then green for a key the library has and yellow for one it lacks.
        foreach (var citation in checkedDraft?.Citations ?? citations.GetValueOrDefault(name) ?? [])
        {
            string brush = checkedDraft is null ? "SystemFillColorNeutralBackgroundBrush"
                : citation.Works is { Length: > 0 } ? "SystemFillColorSuccessBackgroundBrush" : "SystemFillColorCautionBackgroundBrush";
            foreach (string key in citation.Text.Split("; ", StringSplitOptions.RemoveEmptyEntries))
                if (draft.IndexOf(key, StringComparison.Ordinal) is >= 0 and var at)
                    source.TextHighlighters.Add(new TextHighlighter
                    {
                        Background = Brush(brush),
                        Foreground = Brush("TextFillColorPrimaryBrush"),
                        Ranges = { new TextRange { StartIndex = at, Length = key.Length } },
                    });
        }

        var outcome = new StackPanel { Spacing = DesignTokens.GapGroup, Padding = new Thickness(DesignTokens.GapPage) };
        void Line(string glyph, string brush, string words)
        {
            var line = new Grid { ColumnSpacing = DesignTokens.GapGroup };
            line.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            line.ColumnDefinitions.Add(new ColumnDefinition());
            line.Children.Add(new FontIcon { Glyph = glyph, FontSize = DesignTokens.GapSection, Foreground = Brush(brush), VerticalAlignment = VerticalAlignment.Top });
            var text = new TextBlock { Text = words, TextWrapping = TextWrapping.Wrap };
            Grid.SetColumn(text, 1);
            line.Children.Add(text);
            outcome.Children.Add(line);
        }
        void Head(string words) => outcome.Children.Add(new TextBlock
        {
            Text = words,
            Style = Style("BodyStrongTextBlockStyle"),
            TextWrapping = TextWrapping.Wrap,
        });
        if (checkedDraft is not null)
        {
            Head(checkedDraft.Message);
            foreach (var finding in checkedDraft.Findings)
                Line("\uE7BA", "SystemFillColorCautionBrush", finding.Text);
            foreach (string work in (checkedDraft.Citations ?? []).SelectMany(citation => citation.Works ?? []))
                Line("\uE73E", "SystemFillColorSuccessBrush", work);
        }
        else if (made is not null)
        {
            Head(made.Message ?? "");
            // The last line says what kind of file it is, and how large.
            if (made.Rows.FirstOrDefault(row => row.Preview is not null) is { Preview: { } preview, Details: [.., var detail] details })
            {
                foreach (string entry in details.Skip((int)preview.First).Take((int)preview.Entries))
                    Line("\uE8A5", "AccentTextFillColorPrimaryBrush", entry);
                Line("\uE7C3", "TextFillColorSecondaryBrush", detail);
            }
        }
        if (!citations.ContainsKey(name))
            _ = ReadCitations(name);

        var cards = new Grid { ColumnSpacing = DesignTokens.GapPage };
        cards.ColumnDefinitions.Add(new ColumnDefinition());
        cards.ColumnDefinitions.Add(new ColumnDefinition());
        var result = Document(Text(tab.Title), outcome);
        Grid.SetColumn(result, 1);
        cards.Children.Add(Document(name, source));
        cards.Children.Add(result);
        return cards;
    }

    // Pieces

    private static Brush Brush(string name) => (Brush)Application.Current.Resources[name];

    private static Style Style(string name) => (Style)Application.Current.Resources[name];

    private static TextBlock Paragraph(string word, string style) =>
        new() { Text = Text(word), Style = Style(style), TextWrapping = TextWrapping.Wrap };

    private static TextBlock Quiet(string word)
    {
        var text = Themed.SecondaryText();
        text.Text = Text(word);
        text.TextWrapping = TextWrapping.Wrap;
        return text;
    }

    private static Button Action(string word, Action run, bool main = false)
    {
        var button = new Button { Content = Text(word) };
        if (main)
            button.Style = Style("AccentButtonStyle");
        button.Click += (_, _) => run();
        return button;
    }

    private static StackPanel Heading(string title, string line, bool large)
    {
        var content = new StackPanel { Spacing = DesignTokens.GapGroup };
        var name = Paragraph(title, large ? "TitleTextBlockStyle" : "SubtitleTextBlockStyle");
        var more = Quiet(line);
        name.TextAlignment = more.TextAlignment = TextAlignment.Center;
        AutomationProperties.SetHeadingLevel(name, Microsoft.UI.Xaml.Automation.Peers.AutomationHeadingLevel.Level1);
        content.Children.Add(name);
        content.Children.Add(more);
        return content;
    }

    private static Border Card(FrameworkElement content, double inset = DesignTokens.GapGroup) => new()
    {
        Background = Brush("CardBackgroundFillColorDefaultBrush"),
        BorderBrush = Brush("CardStrokeColorDefaultBrush"),
        BorderThickness = new Thickness(1),
        CornerRadius = (CornerRadius)Application.Current.Resources["OverlayCornerRadius"],
        Padding = new Thickness(inset),
        Child = content,
    };

    /// <summary>A document as a card: a line that names it, then what it holds.</summary>
    private static Border Document(string name, FrameworkElement content)
    {
        var page = new StackPanel();
        page.Children.Add(new TextBlock
        {
            Text = name,
            Style = Style("BodyStrongTextBlockStyle"),
            Margin = new Thickness(DesignTokens.GapPage, DesignTokens.GapGroup, DesignTokens.GapPage, 0),
        });
        page.Children.Add(content);
        return Card(page, inset: 0);
    }

    // What the scenes run

    /// <summary>Runs one Home job of the Demo's own engine to its end; its jobs take turns.</summary>
    private async Task<HomeResult?> RunHome(HomeWork work)
    {
        try
        {
            await home.WaitAsync(closing.Token);
            try
            {
                using var engine = SettingsDeclaration.OpenEngine();
                return (await engine.RunHomeAsync(work, null, closing.Token)).Result;
            }
            finally { home.Release(); }
        }
        catch (Exception error) when (PickerWindow.IsEngineError(error) || error is OperationCanceledException)
        {
            return null;
        }
    }

    /// <summary>Reads the draft's citations once, so the scene can mark them before anything runs.</summary>
    private async Task ReadCitations(string name)
    {
        if (await RunHome(new HomeWorkCheckDocumentLocal(Path.Combine(folder, name))) is not HomeResultReport { Report.Citations: { Length: > 0 } read })
            return;
        citations[name] = [.. read];
        if (!closing.IsCancellationRequested && Tab.Manuscript == name)
            Draw();
    }

    internal static string EssayCopy(string folder, string rtf)
    {
        if (!Path.IsPathFullyQualified(folder) || !Path.GetFileName(folder).StartsWith("IbisDemo-", StringComparison.Ordinal)
            || (File.GetAttributes(folder) & FileAttributes.ReparsePoint) != 0)
            throw new IOException();
        string path = Path.Combine(folder, $"IbisDemo-{Guid.NewGuid():N}.rtf");
        using var output = new FileStream(path, FileMode.CreateNew, FileAccess.Write, FileShare.None);
        output.Write(Encoding.Latin1.GetBytes(rtf));
        return path;
    }

    private async void RunScene()
    {
        if (working)
            return;
        working = true;
        Draw();
        var tab = Tab;
        int started = revision;
        string? problem = null;
        if (tab.Id == DemoTabId.Word)
        {
            try
            {
                documents[tab.Id].Document.GetText(TextGetOptions.FormatRtf, out string rtf);
                var path = EssayCopy(folder, rtf);
                await Task.Run(() =>
                {
                    var type = Type.GetTypeFromProgID("Word.Application", throwOnError: true)!;
                    dynamic word = Activator.CreateInstance(type)!;
                    word.Documents.Open(FileName: path, AddToRecentFiles: false);
                    word.Visible = true;
                    word.Activate();
                });
            }
            catch (Exception error) when (error is IOException or UnauthorizedAccessException or
                System.Runtime.InteropServices.COMException or System.Reflection.TargetInvocationException or
                Microsoft.CSharp.RuntimeBinder.RuntimeBinderException or TypeLoadException)
            {
                problem = Words.WordUnavailable;
            }
        }
        else if (tab.Manuscript is { } name)
        {
            string path = Path.Combine(folder, name);
            var result = await RunHome(tab.Id == DemoTabId.Check ? new HomeWorkCheckDocumentLocal(path)
                : new HomeWorkShareCard(new HomePackSourceDocument(path), Way: HomeShareAs.Pack));
            if (result is null)
                problem = "requestFailed";
            else if (started == revision)
            {
                report = (result as HomeResultReport)?.Report ?? report;
                pack = (result as HomeResultCard)?.Card ?? pack;
            }
        }
        else
            problem = await Render(tab.Id);
        working = false;
        if (closing.IsCancellationRequested)
            return;
        if (problem is not null)
            Fail(problem);
        Draw();
    }

    /// <summary>The draft as Pandoc or LaTeX makes it, in the app that opens such files.</summary>
    private async Task<string?> Render(DemoTabId id)
    {
        bool markdown = id == DemoTabId.Markdown;
        using var tool = DemoHost.Start(DemoHost.Engine, ["__demo_render", folder, markdown ? "markdown" : "latex"]);
        if (tool is null)
            return Words.ExternalFailed;
        try
        {
            await tool.StandardInput.WriteAsync(Source(id));
            tool.StandardInput.Close();
            string made = (await tool.StandardOutput.ReadToEndAsync(closing.Token)).Trim();
            await tool.WaitForExitAsync(closing.Token);
            // 4: the person has no such tool.
            if (tool.ExitCode == 4)
                return markdown ? Words.MarkdownUnavailable : Words.LatexUnavailable;
            return tool.ExitCode == 0 && await PickerWindow.LaunchAsync(made) ? null : Words.ExternalFailed;
        }
        catch (Exception error) when (error is IOException or OperationCanceledException)
        {
            return Words.ExternalFailed;
        }
    }

    private void Import()
    {
        if (LibraryFilePicker.Pick(this, ["bib", "json", "csljson"], null, button: Text(Words.ChooseLibraryCopy)) is { } path)
            Say($"{DemoHost.Library} {path}");
    }
}
