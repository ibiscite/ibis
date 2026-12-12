using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.Graphics;
using Windows.System;

namespace IbisPicker;

/// <summary>
/// Welcome: the engine's five pages, the same on every system. Hello, choose a
/// library, try one citation in the real picker over sample papers, where you
/// write, then the keys worth knowing. Back and an accent Continue sit in the
/// footer with pips between them; closing at any page leaves a working Ibis.
/// </summary>
public sealed partial class WelcomeWindow : Window
{
    private static readonly Onboarding Words = SettingsDeclaration.Onboarding;
    private readonly ToggleSwitch login = new() { IsOn = true, OnContent = "", OffContent = "" };
    private readonly Action tryPractice;
    private readonly Action zoteroWeb;
    private readonly Action<WritingPlace[]> choosePlaces;
    private readonly OnboardingStepId[] steps = Words.Steps.Select(step => step.Id).ToArray();
    private readonly Dictionary<OnboardingStepId, UIElement> pages = [];
    private readonly List<WritingPlace> places = [];
    private readonly TextBlock prompt = new() { TextWrapping = TextWrapping.Wrap, TextAlignment = TextAlignment.Center };
    private readonly TextBlock landedText = new() { VerticalAlignment = VerticalAlignment.Center };
    private readonly Border landedChip = new() { Visibility = Visibility.Collapsed, Padding = new Thickness(6, 1, 6, 1) };
    private readonly Button tryButton = new();
    private readonly TextBlock found = new()
    {
        TextAlignment = TextAlignment.Center,
        Visibility = Visibility.Collapsed,
        Foreground = (Brush)Application.Current.Resources["SystemFillColorSuccessBrush"],
    };
    private int index;
    private string? landed;
    internal SettingsRows Rows { get; }

    internal WelcomeWindow(Action<SettingsRows, SettingsChangeRequest> submit, Action<Window, SettingsRows, string?> chooseFile,
        Action reloadLibrary, OpeningShortcutHost opening, Action tryPractice, Action zoteroWeb)
    {
        InitializeComponent();
        SettingsDeclaration.Mirror(this);
        this.tryPractice = tryPractice;
        this.zoteroWeb = zoteroWeb;
        choosePlaces = chosen => submit(Rows!, new SettingsChangeRequestChooseWritingPlaces(chosen));
        Title = SettingsDeclaration.Text(Words.Title);
        SystemBackdrop = new MicaBackdrop();
        AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Assets", "Window.ico"));
        WindowChrome.Extend(this, WindowTitleBar, Title, tall: false);
        if (AppWindow.Presenter is OverlappedPresenter presenter)
            presenter.IsMaximizable = false;
        Rows = new SettingsRows(this, Status, submit, chooseFile, reloadLibrary, opening, tryPractice);
        Rows.ZoteroWeb = zoteroWeb;
        Back.Content = SettingsDeclaration.Text("onboarding-back");
        Pips.NumberOfPages = steps.Length;
        foreach (var step in steps)
            pages[step] = Page(step);
        Rows.OnSaved = () =>
        {
            found.Visibility = Rows.ZoteroFound ? Visibility.Visible : Visibility.Collapsed;
            Update();
        };
        Closed += (_, _) => Rows.Close();
        Show(0);
    }

    /// <summary>On the Try it page the opening shortcut opens the practice picker.</summary>
    internal bool WaitingForShortcut => steps[index] == OnboardingStepId.Practice;

    /// <summary>The practice citation lands in the Try it page; false when Welcome is on another page.</summary>
    internal bool PracticeLanded(string citation)
    {
        if (!WaitingForShortcut)
            return false;
        landed = citation;
        Update();
        Activate();
        return true;
    }

    private UIElement Page(OnboardingStepId step)
    {
        var panel = new StackPanel { Spacing = 12 };
        switch (step)
        {
            case OnboardingStepId.Hello:
                found.Text = "✓ " + SettingsDeclaration.Text(Words.HelloFound);
                panel.Children.Add(found);
                panel.Children.Add(Secondary(SettingsDeclaration.Text(Words.HelloNote)));
                break;
            case OnboardingStepId.Library:
                Rows.Add(Words.Library, panel);
                // zotero.org without the Zotero app: its Settings page takes the key.
                var online = new CommunityToolkit.WinUI.Controls.SettingsCard
                {
                    Header = SettingsDeclaration.Text(Words.ZoteroWeb),
                    Description = SettingsDeclaration.Text(Words.ZoteroWebLine),
                    IsClickEnabled = true,
                };
                online.Click += (_, _) => zoteroWeb();
                panel.Children.Add(online);
                break;
            case OnboardingStepId.Practice:
                prompt.Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"];
                panel.Children.Add(prompt);
                Rows.Add(Words.Shortcut, panel);
                tryButton.Click += (_, _) =>
                {
                    landed = null;
                    Update();
                    tryPractice();
                };
                panel.Children.Add(new CommunityToolkit.WinUI.Controls.SettingsCard
                {
                    Header = SettingsDeclaration.Text(Words.Sample),
                    Description = SettingsDeclaration.Text("settings-welcome-sample-line"),
                    Content = tryButton,
                });
                break;
            case OnboardingStepId.Writing:
                foreach (var place in Words.Writing)
                {
                    var check = new CheckBox { MinWidth = 0 };
                    var id = place.Id;
                    check.Checked += (_, _) => { places.Remove(id); places.Add(id); };
                    check.Unchecked += (_, _) => places.Remove(id);
                    string? value = place.Example ?? (place.Line is { } line ? SettingsDeclaration.Text(line) : null);
                    panel.Children.Add(new CommunityToolkit.WinUI.Controls.SettingsCard
                    {
                        Header = SettingsDeclaration.Text(place.Title),
                        Description = value,
                        Content = check,
                    });
                }
                panel.Children.Add(Secondary(SettingsDeclaration.Text(Words.WritingFooter)));
                break;
            case OnboardingStepId.Tour:
                panel.Children.Add(Tour());
                foreach (var item in Words.Optional.Where(item => item.Action == SettingsAction.AllowPaste))
                    Rows.Add(item.Row, panel);
                // Open at Login is on, as recommended, and takes effect when Welcome finishes.
                Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(login, SettingsDeclaration.Text(Words.Login));
                panel.Children.Add(new CommunityToolkit.WinUI.Controls.SettingsCard
                {
                    Header = SettingsDeclaration.Text(Words.Login),
                    Description = SettingsDeclaration.Text(Words.LoginLine),
                    Content = login,
                });
                // Basic lookups are on from the first run; the line says what they send.
                Rows.Add(Words.Online, panel);
                panel.Children.Add(Secondary(SettingsDeclaration.Text(Words.Home)));
                break;
        }
        return panel;
    }

    /// <summary>The keys worth knowing: each key in a keycap, then what it does.</summary>
    private static Grid Tour()
    {
        var grid = new Grid { ColumnSpacing = 12, RowSpacing = 10, HorizontalAlignment = HorizontalAlignment.Center };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        int row = 0;
        foreach (var tip in Words.Tour)
        {
            grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            if (tip.Keys is { } keys)
            {
                var key = new Border
                {
                    Padding = new Thickness(6, 1, 6, 2),
                    CornerRadius = new CornerRadius(4),
                    BorderThickness = new Thickness(1),
                    BorderBrush = (Brush)Application.Current.Resources["ControlStrokeColorDefaultBrush"],
                    Background = (Brush)Application.Current.Resources["ControlFillColorDefaultBrush"],
                    HorizontalAlignment = HorizontalAlignment.Right,
                    VerticalAlignment = VerticalAlignment.Top,
                    Child = new TextBlock { Text = keys, Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"] },
                };
                Grid.SetRow(key, row);
                grid.Children.Add(key);
            }
            var about = new StackPanel();
            about.Children.Add(new TextBlock
            {
                Text = SettingsDeclaration.Text(tip.Title),
                TextWrapping = TextWrapping.Wrap,
                Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"],
            });
            about.Children.Add(new TextBlock
            {
                Text = SettingsDeclaration.Text(tip.Line),
                TextWrapping = TextWrapping.Wrap,
                Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"],
                Foreground = (Brush)Application.Current.Resources["TextFillColorSecondaryBrush"],
            });
            Grid.SetRow(about, row);
            Grid.SetColumn(about, 1);
            grid.Children.Add(about);
            row++;
        }
        return grid;
    }

    private static TextBlock Secondary(string text) => new()
    {
        Text = text,
        TextWrapping = TextWrapping.Wrap,
        TextAlignment = TextAlignment.Center,
        Foreground = (Brush)Application.Current.Resources["TextFillColorSecondaryBrush"],
    };

    /// <summary>The page's hero: the bird first, the practice sentence on Try it, a Fluent symbol elsewhere.</summary>
    private UIElement MakeHero(OnboardingStepId step)
    {
        if (step == OnboardingStepId.Hello)
        {
            string mark = Layout.ActualTheme == ElementTheme.Dark ? "WelcomeMarkDark" : "WelcomeMark";
            return new Image
            {
                Source = new Microsoft.UI.Xaml.Media.Imaging.BitmapImage(new Uri($"ms-appx:///Assets/{mark}.png")),
                Width = 72,
                Height = 72,
            };
        }
        if (step == OnboardingStepId.Practice)
        {
            var sentence = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6 };
            sentence.Children.Add(new TextBlock
            {
                Text = SettingsDeclaration.Text(Words.TrySentence),
                Style = (Style)Application.Current.Resources["SubtitleTextBlockStyle"],
                Foreground = (Brush)Application.Current.Resources["TextFillColorSecondaryBrush"],
            });
            landedText.Style = (Style)Application.Current.Resources["SubtitleTextBlockStyle"];
            // The chip moves to this page's new sentence from the last one drawn.
            if (landedChip.Parent is Panel previous)
                previous.Children.Remove(landedChip);
            landedChip.Child = landedText;
            landedChip.CornerRadius = new CornerRadius(4);
            landedChip.Background = (Brush)Application.Current.Resources["AccentFillColorSelectedTextBackgroundBrush"];
            landedText.Foreground = (Brush)Application.Current.Resources["TextOnAccentFillColorSelectedTextBrush"];
            sentence.Children.Add(landedChip);
            return new Border
            {
                Padding = new Thickness(18, 12, 18, 12),
                CornerRadius = new CornerRadius(8),
                BorderThickness = new Thickness(1),
                BorderBrush = (Brush)Application.Current.Resources["CardStrokeColorDefaultBrush"],
                Background = (Brush)Application.Current.Resources["CardBackgroundFillColorDefaultBrush"],
                Child = sentence,
            };
        }
        string glyph = step switch
        {
            OnboardingStepId.Library => "",
            OnboardingStepId.Writing => "",
            _ => "",
        };
        return new FontIcon
        {
            Glyph = glyph,
            FontSize = 48,
            Foreground = (Brush)Application.Current.Resources["AccentTextFillColorPrimaryBrush"],
        };
    }

    private void Show(int page)
    {
        index = Math.Clamp(page, 0, steps.Length - 1);
        var step = Words.Steps[index];
        Hero.Content = MakeHero(step.Id);
        Heading.Text = SettingsDeclaration.Text(step.Title);
        Line.Text = SettingsDeclaration.Text(step.Line);
        // A page's panel moves between pages' hosts only through this one slot.
        StepRows.Content = null;
        StepRows.Content = pages[step.Id];
        Pips.SelectedPageIndex = index;
        Scroller.ChangeView(null, 0, null, disableAnimation: true);
        Update();
    }

    /// <summary>Continue's words: Get Started first, Skip on Try it until the citation lands, the finish last.</summary>
    private void Update()
    {
        bool last = index == steps.Length - 1;
        var step = steps[index];
        Back.Visibility = index > 0 ? Visibility.Visible : Visibility.Collapsed;
        Next.Content = SettingsDeclaration.Text(
            last ? Words.Finish
            : step == OnboardingStepId.Hello ? "settings-welcome-get-started"
            : step == OnboardingStepId.Practice && landed is null ? Words.Skip
            : "onboarding-next");
        string? keys = Rows.LiveShortcut;
        prompt.Text = (landed, keys) switch
        {
            (not null, { } live) => SettingsDeclaration.Text(Words.TryDone, live),
            (not null, null) => SettingsDeclaration.Text(Words.TryDoneOpen),
            (null, { } live) => SettingsDeclaration.Text(Words.TryPrompt, live),
            _ => SettingsDeclaration.Text(Words.TryPromptButton),
        };
        landedText.Text = landed ?? "";
        landedChip.Visibility = landed is null ? Visibility.Collapsed : Visibility.Visible;
        tryButton.Content = SettingsDeclaration.Text(landed is null ? Words.TryOpen : Words.TryDoneButton);
    }

    private void SizeOnOpen(object sender, RoutedEventArgs args)
    {
        Layout.Loaded -= SizeOnOpen;
        double scale = Layout.XamlRoot.RasterizationScale;
        AppWindow.ResizeClient(new SizeInt32((int)Math.Ceiling(600 * scale), (int)Math.Ceiling((620 + WindowChrome.Height(tall: false)) * scale)));
        var work = DisplayArea.GetFromWindowId(AppWindow.Id, DisplayAreaFallback.Nearest).WorkArea;
        var size = AppWindow.Size;
        AppWindow.Move(new PointInt32(work.X + Math.Max(0, (work.Width - size.Width) / 2),
            work.Y + Math.Max(0, (work.Height - size.Height) / 2)));
    }

    private void GoBack(object sender, RoutedEventArgs args) => Show(index - 1);

    /// A screen reader can pick a dot: an earlier page opens as Back would; a later
    /// one waits for Continue, which saves each page's choices on the way.
    private void PipsChanged(PipsPager sender, PipsPagerSelectedIndexChangedEventArgs args)
    {
        if (sender.SelectedPageIndex < index)
            Show(sender.SelectedPageIndex);
        else if (sender.SelectedPageIndex != index)
            sender.SelectedPageIndex = index;
    }

    private void GoNext(object sender, RoutedEventArgs args)
    {
        if (index == steps.Length - 1)
        {
            if (login.IsOn)
                _ = WindowsLoginItem.SetAsync(true);
            Close();
            return;
        }
        // Leaving the places page forward saves what they chose.
        if (steps[index] == OnboardingStepId.Writing)
            choosePlaces([.. places]);
        Show(index + 1);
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
