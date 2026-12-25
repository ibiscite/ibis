using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Animation;
using Windows.Graphics;
using Windows.System;
using Windows.UI.ViewManagement;

namespace IbisPicker;

public sealed partial class WelcomeWindow : Window
{
    private static readonly Onboarding Words = SettingsDeclaration.Onboarding;
    private static string Text(string id) => SettingsDeclaration.Text(id);

    // Closing keeps the page and the attempt. Only finishing starts over.
    private static bool practice;
    private static readonly HashSet<PracticeProgress> progress = [];
    private static string? landed;

    private readonly Action enableShortcut;
    private readonly Action tryPractice;
    internal SettingsRows Rows { get; }
    internal bool WaitingForShortcut => practice && !Rows.Recording && AppWindow.IsVisible;

    internal WelcomeWindow(Action<SettingsRows, SettingsChangeRequest> submit, Action<Window, SettingsRows, SettingsLibrarySourceId> chooseFile,
        Action reloadLibrary, OpeningShortcutHost opening, Action enableShortcut, Action tryPractice, Action<SettingsPageId> settings)
    {
        InitializeComponent();
        SettingsDeclaration.Mirror(this);
        WindowChrome.Extend(this, WindowTitleBar, Text(Words.Title));
        this.enableShortcut = enableShortcut;
        this.tryPractice = tryPractice;
        Column.MaxWidth = Footer.MaxWidth = Words.ColumnWidth;
        Bird.Width = Bird.Height = Words.BirdSize;
        Back.Content = Text(Words.Back);
        ChoicesTitle.Text = Text(Words.ChoicesTitle);
        BeforeTitle.Text = Text(Words.BeforeWriting);
        Rows = new SettingsRows(this, Status, submit, chooseFile, reloadLibrary, opening)
        {
            LibraryCards = Choices,
            OnSaved = ShowHints,
            FocusDefault = FocusNext,
        };
        Before.Resources["SettingsCardWrapThreshold"] = LayoutTokens.WelcomeWidth / 2 * new UISettings().TextScaleFactor;
        Rows.Add(Words.Shortcut, Before);
        Rows.Add(Words.Login, Before);
        Before.Children.Add(Rows.WelcomeCard(Text(Words.EditorsLabel), () => settings(Words.EditorsPage)));
        Citation.Foreground = Accent.Foreground;
        Accent.ActualThemeChanged += (_, _) => Citation.Foreground = Accent.Foreground;
        Closed += (_, _) => Rows.Close();
        ShowPage();
    }

    private void ShowPage()
    {
        var page = practice ? landed is null ? Words.Pages[1] : Words.Landed : Words.Pages[0];
        Heading.Text = Text(page.Title);
        Line.Text = Text(page.Line);
        Next.Content = Text(page.Next);
        Alternative.Content = page.Other is { } other ? Text(other) : null;
        Alternative.Visibility = page.Other is null ? Visibility.Collapsed : Visibility.Visible;
        Bird.Opacity = practice ? 0 : 1;
        Library.Visibility = practice ? Visibility.Collapsed : Visibility.Visible;
        Back.Visibility = PracticePage.Visibility = practice ? Visibility.Visible : Visibility.Collapsed;
        var parts = Text(Words.TrySentence).Split("{IBIS_VALUE}");
        Prefix.Text = landed is null ? parts[0].TrimEnd(' ', '\u2068') : parts[0];
        Citation.Text = landed ?? "|";
        Suffix.Text = landed is null ? "" : parts[^1];
        AutomationProperties.SetName(Sentence, landed is null ? Prefix.Text : SettingsDeclaration.Text(Words.TrySentence, landed));
        ShowHints();
        PageScroll.ChangeView(null, 0, null, disableAnimation: true);
    }

    private void ShowHints()
    {
        if (!practice)
            return;
        Hints.Children.Clear();
        if (landed is null)
        {
            foreach (var item in Words.Instructions)
                Hint(item.Title, item.Key ?? Rows.LiveShortcut ?? Text(Words.Pages[1].Next), progress.Contains(item.Event));
        }
        else
        {
            foreach (var tip in Words.NextMoves)
            {
                var binding = Rows.Saved?.Keys.FirstOrDefault(key => key.Command == tip.Command);
                Hint(tip.Title, binding?.Keys.FirstOrDefault() is { } chord ? PickerKeys.Shown(chord)
                    : binding is null && tip.Keys is { } fallback ? fallback : Text("shortcutNotAssigned"));
            }
        }
    }

    private void Hint(string title, string key, bool? done = null)
    {
        var row = new Grid { ColumnSpacing = DesignTokens.GapRelated };
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        // "Press Enter" reads as one line; the next moves are a list with their keys at the end.
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = done is null ? new GridLength(1, GridUnitType.Star) : GridLength.Auto });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = done is null ? GridLength.Auto : new GridLength(1, GridUnitType.Star) });
        if (done is bool tick)
        {
            var mark = new FontIcon { FontSize = 16, Glyph = tick ? "\uE73E" : "\uEA3A" };
            AutomationProperties.SetAccessibilityView(mark, AccessibilityView.Raw);
            row.Children.Add(mark);
        }
        var label = new TextBlock { Text = Text(title), TextWrapping = TextWrapping.Wrap };
        if (done == true)
            AutomationProperties.SetItemStatus(label, Text(Words.Landed.Next));
        var cap = new ContentPresenter { ContentTemplate = (DataTemplate)Layout.Resources["Keycap"], Content = key, HorizontalAlignment = HorizontalAlignment.Left };
        Grid.SetColumn(label, 1);
        Grid.SetColumn(cap, 2);
        row.Children.Add(label);
        row.Children.Add(cap);
        Hints.Children.Add(row);
    }

    internal void Record(PracticeProgress step)
    {
        if (step == PracticeProgress.Opened)
        {
            progress.Clear();
            landed = null;
        }
        if (progress.Add(step))
            ShowPage();
    }

    internal void PracticeLanded(string citation)
    {
        landed = citation;
        ShowPage();
        Activate();
        FocusNext();
        if (new UISettings().AnimationsEnabled && Accent.Foreground is SolidColorBrush accent)
        {
            var ink = new SolidColorBrush(accent.Color);
            Citation.Foreground = ink;
            var fade = new DoubleAnimation { From = 0, To = 1, Duration = new Duration(TimeSpan.FromMilliseconds(180)), EnableDependentAnimation = true };
            fade.Completed += (_, _) => Citation.Foreground = Accent.Foreground;
            Storyboard.SetTarget(fade, ink);
            Storyboard.SetTargetProperty(fade, "Opacity");
            new Storyboard { Children = { fade } }.Begin();
        }
        FrameworkElementAutomationPeer.CreatePeerForElement(Sentence)?.RaiseNotificationEvent(
            AutomationNotificationKind.ActionCompleted, AutomationNotificationProcessing.All,
            AutomationProperties.GetName(Sentence), "Welcome");
    }

    private void SizeOnOpen(object sender, RoutedEventArgs args)
    {
        Layout.Loaded -= SizeOnOpen;
        if (Layout.XamlRoot is not { } root)
            return;
        double scale = root.RasterizationScale;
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
        if (practice)
            enableShortcut();
        FocusNext();
        Activated += (_, change) =>
        {
            if (change.WindowActivationState != WindowActivationState.Deactivated)
                DispatcherQueue.TryEnqueue(() =>
                {
                    if (Layout.XamlRoot is { } root && FocusManager.GetFocusedElement(root) is null or ScrollViewer)
                        FocusNext();
                });
        };
    }

    private void FocusNext() => Next.Focus(FocusState.Programmatic);

    private void GoBack(object sender, RoutedEventArgs args)
    {
        FocusNext();
        practice = false;
        ShowPage();
    }

    private void ChooseAlternative(object sender, RoutedEventArgs args)
    {
        if (!practice)
            Close();
        else if (landed is null)
            Finish();
        else
        {
            FocusNext();
            tryPractice();
        }
    }

    private void GoNext(object sender, RoutedEventArgs args)
    {
        if (!practice)
        {
            practice = true;
            ShowPage();
            enableShortcut();
            FocusNext();
        }
        else if (landed is null)
            tryPractice();
        else
            Finish();
    }

    private void Finish()
    {
        practice = false;
        progress.Clear();
        landed = null;
        Close();
    }

    // Buttons and the shortcut recorder handle their own keys first.
    private void DefaultKey(object sender, KeyRoutedEventArgs args)
    {
        if (args.Key == VirtualKey.Enter && !Rows.LibraryMenuOpen && !Rows.Recording)
        {
            args.Handled = true;
            if (!args.KeyStatus.WasKeyDown)
                GoNext(sender, args);
        }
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
