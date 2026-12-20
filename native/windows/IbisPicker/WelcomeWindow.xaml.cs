using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.Graphics;
using Windows.System;

namespace IbisPicker;

/// <summary>
/// Welcome: the engine's seven pages in three parts, the same on every system.
/// Set up (hello, library), practice (one citation in the real picker over sample
/// papers, then a few more moves) and make it yours (where you write, everyday
/// settings, ready). Each page is two equal columns in a fixed window, so nothing
/// scrolls: the left teaches, the right sets something up or lets the person try
/// it. The parts sit under the title bar; Back, Skip Practice and an accent
/// Continue sit in the footer. Closing at any page leaves a working Ibis.
/// </summary>
public sealed partial class WelcomeWindow : Window
{
    private static readonly Onboarding Words = SettingsDeclaration.Onboarding;
    private readonly Action tryPractice;
    private readonly Action zoteroWeb;
    private readonly Action<WritingPlace[]> choosePlaces;
    private readonly OnboardingStepId[] steps = Words.Steps.Select(step => step.Id).ToArray();
    private readonly Dictionary<OnboardingStepId, (UIElement Teach, UIElement Rows)> pages = [];
    private readonly List<WritingPlace> places = [];
    private readonly List<(OnboardingPart Part, TextBlock Name, List<Border> Pips)> parts = [];
    private readonly List<TextBlock> tryMarks = [];
    private readonly TextBlock firstStep = new() { TextWrapping = TextWrapping.Wrap, VerticalAlignment = VerticalAlignment.Center };
    private readonly TextBlock landedText = new() { VerticalAlignment = VerticalAlignment.Center };
    private readonly Border landedChip = new() { Visibility = Visibility.Collapsed, Padding = new Thickness(DesignTokens.GapRelated, 0, DesignTokens.GapRelated, 0) };
    private readonly Border practicePage = new();
    private readonly Button tryButton = new() { Style = (Style)Application.Current.Resources["AccentButtonStyle"] };
    private readonly Border keepOpen;
    private readonly TextBlock found = new() { Visibility = Visibility.Collapsed };
    private int index;
    private bool opened;
    private string? landed;
    internal SettingsRows Rows { get; }
    private readonly Action<SettingsRows, SettingsChangeRequest> submit;
    /// <summary>The recommended settings' one switch and its card.</summary>
    private readonly ToggleSwitch recommended = new() { IsOn = true, OnContent = "", OffContent = "" };
    private CommunityToolkit.WinUI.Controls.SettingsCard? recommendedCard;
    private bool? loginOn;
    private bool confirming;
    private CommunityToolkit.WinUI.Controls.SettingsCard? zoteroChoice, fileChoice;
    private FontIcon? zoteroCheck, fileCheck, zoteroWebCheck, sampleCheck;
    private Border? zoteroPill;
    private ProgressRing? zoteroOpening;
    private bool sampling, openingZotero;

    internal WelcomeWindow(Action<SettingsRows, SettingsChangeRequest> submit, Action<Window, SettingsRows, string?> chooseFile,
        Action reloadLibrary, OpeningShortcutHost opening, Action tryPractice, Action zoteroWeb)
    {
        InitializeComponent();
        Layout.Resources["SettingsCardPadding"] = new Thickness(DesignTokens.GapGroup, DesignTokens.GapRelated,
            DesignTokens.GapGroup, DesignTokens.GapRelated);
        found.Style = S("WelcomeFound");
        keepOpen = Keycap("");
        SettingsDeclaration.Mirror(this);
        this.tryPractice = tryPractice;
        this.submit = submit;
        this.zoteroWeb = zoteroWeb;
        choosePlaces = chosen => submit(Rows!, new SettingsChangeRequestChooseWritingPlaces(chosen));
        WindowChrome.Extend(this, WindowTitleBar, SettingsDeclaration.Text(Words.Title));
        if (AppWindow.Presenter is OverlappedPresenter presenter)
        {
            presenter.IsMaximizable = false;
            presenter.IsResizable = false;
        }
        Rows = new SettingsRows(this, Status, submit, chooseFile, reloadLibrary, opening, tryPractice);
        Back.Content = SettingsDeclaration.Text("onboarding-back");
        Skip.Content = SettingsDeclaration.Text(Words.SkipPractice);
        BuildParts();
        foreach (var step in steps)
            pages[step] = Page(step);
        Rows.OnSaved = () =>
        {
            found.Visibility = Rows.ZoteroFound ? Visibility.Visible : Visibility.Collapsed;
            ShowRecommended();
            ShowLibraryChoices();
            Update();
        };
        WindowsLoginItem.Changed += LoginChanged;
        Closed += (_, _) =>
        {
            WindowsLoginItem.Changed -= LoginChanged;
            Rows.Close();
        };
        Show(0);
    }

    internal event Action? DiscoveryPageChanged;
    internal bool ShowsLibrarySetup => steps[index] is OnboardingStepId.Hello or OnboardingStepId.Library;

    /// <summary>On the practice pages the opening shortcut opens the practice picker.</summary>
    internal bool WaitingForShortcut => steps[index] is OnboardingStepId.Practice or OnboardingStepId.Moves;

    /// <summary>The practice picker opened from Welcome: the first step ticks.</summary>
    internal void PracticeOpened()
    {
        opened = true;
        Update();
    }

    /// <summary>The practice citation lands in the first citation's page; false when Welcome is on another page.</summary>
    internal bool PracticeLanded(string citation)
    {
        if (!WaitingForShortcut)
            return false;
        landed = citation;
        Update();
        Activate();
        return true;
    }

    /// <summary>Each part's name over one pip per page.</summary>
    private void BuildParts()
    {
        foreach (var part in Words.Parts)
        {
            var column = new StackPanel { Spacing = DesignTokens.GapTight };
            var name = new TextBlock
            {
                Text = SettingsDeclaration.Text(part.Title),
                HorizontalAlignment = HorizontalAlignment.Center,
                Style = S("WelcomePart"),
            };
            var pipRow = new StackPanel { Orientation = Orientation.Horizontal, Spacing = DesignTokens.GapTight, HorizontalAlignment = HorizontalAlignment.Center };
            var pips = new List<Border>();
            foreach (var _ in Words.Steps.Where(step => step.Part == part.Id))
            {
                var pip = new Border
                {
                    Width = DesignTokens.GapTight,
                    Height = DesignTokens.GapTight,
                    CornerRadius = Themed.FullRadius(DesignTokens.GapTight),
                };
                pips.Add(pip);
                pipRow.Children.Add(pip);
            }
            column.Children.Add(name);
            column.Children.Add(pipRow);
            Parts.Children.Add(column);
            parts.Add((part.Id, name, pips));
        }
    }

    private (UIElement Teach, UIElement Rows) Page(OnboardingStepId step)
    {
        var teach = new StackPanel { Spacing = DesignTokens.GapRelated };
        var panel = new StackPanel { Spacing = DesignTokens.GapRelated };
        switch (step)
        {
            case OnboardingStepId.Hello:
                found.Text = "✓ " + SettingsDeclaration.Text(Words.HelloFound);
                panel.Children.Add(found);
                foreach (var fact in Words.Facts)
                {
                    panel.Children.Add(new CommunityToolkit.WinUI.Controls.SettingsCard
                    {
                        Header = SettingsDeclaration.Text(fact.Title),
                        Description = SettingsDeclaration.Text(fact.Line),
                        HeaderIcon = new FontIcon
                        {
                            Glyph = fact.Id switch
                            {
                                OnboardingFactId.Library => "",
                                OnboardingFactId.Anywhere => "",
                                _ => "",
                            },
                        },
                    });
                }
                break;
            case OnboardingStepId.Library:
                teach.Children.Add(Secondary(SettingsDeclaration.Text(Words.HelloNote)));
                LibraryChoices(panel);
                break;
            case OnboardingStepId.Practice:
                teach.Children.Add(TrySteps());
                panel.Children.Add(PracticePage());
                tryButton.Click += (_, _) =>
                {
                    landed = null;
                    opened = true;
                    Update();
                    tryPractice();
                };
                panel.Children.Add(tryButton);
                Rows.Add(Words.Shortcut, panel);
                break;
            case OnboardingStepId.Moves:
                foreach (var tip in Words.Moves)
                    panel.Children.Add(TipCard(tip));
                var again = new Button { Content = SettingsDeclaration.Text(Words.TryOpen) };
                again.Click += (_, _) => tryPractice();
                panel.Children.Add(again);
                break;
            case OnboardingStepId.Writing:
                teach.Children.Add(Secondary(SettingsDeclaration.Text(Words.WritingFooter)));
                var apps = new StackPanel { Spacing = DesignTokens.GapRelated, Width = 420 };
                foreach (var row in Words.Integrations)
                    Rows.Add(row, apps);
                teach.Children.Add(new Button
                {
                    Content = SettingsDeclaration.Text(Words.IntegrationsTitle),
                    Flyout = new Flyout { Content = new ScrollViewer { MaxHeight = 420, Content = apps } },
                });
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
                        Description = value ?? "",
                        Content = check,
                    });
                }
                break;
            case OnboardingStepId.Settings:
                // One switch for the lot, then each of its settings with why it helps,
                // then what most people never need, named and left off.
                var bundle = Words.Recommended;
                Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(recommended, SettingsDeclaration.Text(bundle.Title));
                recommended.Toggled += async (_, _) =>
                {
                    if (confirming)
                        return;
                    bool enabled = recommended.IsOn;
                    submit(Rows, new SettingsChangeRequestUseRecommended(enabled));
                    if (bundle.Rows.Any(row => row.Binding is SettingsBinding.Native { Key: SettingsNative.LoginItem }))
                        await WindowsLoginItem.UpdateAsync(enabled);
                };
                recommendedCard = new CommunityToolkit.WinUI.Controls.SettingsCard
                {
                    Header = SettingsDeclaration.Text(bundle.Title),
                    Description = SettingsDeclaration.Text(bundle.Line),
                    Content = recommended,
                };
                panel.Children.Add(recommendedCard);
                foreach (var row in bundle.Rows)
                    Rows.Add(row, panel);
                panel.Children.Add(new CommunityToolkit.WinUI.Controls.SettingsCard
                {
                    Header = SettingsDeclaration.Text(bundle.ExtrasTitle),
                    Description = string.Join(", ", bundle.Extras.Select(row => SettingsDeclaration.Text(row.Label))),
                    IsEnabled = false,
                });
                break;
            case OnboardingStepId.Ready:
                teach.Children.Add(Secondary(SettingsDeclaration.Text(Words.ReadyHelp)));
                panel.Children.Add(new CommunityToolkit.WinUI.Controls.SettingsCard
                {
                    Header = SettingsDeclaration.Text(Words.Open),
                    Description = SettingsDeclaration.Text(Words.Home),
                    Content = keepOpen,
                });
                foreach (var tip in Words.Keep)
                    panel.Children.Add(TipCard(tip));
                break;
        }
        return (teach, panel);
    }

    /// <summary>The library choices, as on the Mac: Use Zotero (when found), Open a Library File,
    /// Use zotero.org, Start Fresh and Try Sample References, with the active choice checked.</summary>
    private void LibraryChoices(StackPanel panel)
    {
        CommunityToolkit.WinUI.Controls.SettingsCard Choice(string title, string line, string glyph, out FontIcon check, Action click, bool opens)
        {
            check = new FontIcon { Glyph = "\uE73E", Style = S("WelcomeCheck"), Visibility = Visibility.Collapsed };
            var content = new StackPanel { Orientation = Orientation.Horizontal, Spacing = DesignTokens.GapRelated };
            content.Children.Add(check);
            var card = new CommunityToolkit.WinUI.Controls.SettingsCard
            {
                Header = SettingsDeclaration.Text(title),
                Description = SettingsDeclaration.Text(line),
                HeaderIcon = new FontIcon { Glyph = glyph },
                Content = content,
                IsClickEnabled = true,
                IsActionIconVisible = opens,
            };
            card.Click += (_, _) => click();
            return card;
        }
        zoteroChoice = Choice(Words.Zotero, Words.ZoteroFound, "\uE8F1", out zoteroCheck, () =>
        {
            sampling = false;
            // Opening Zotero can take a few seconds: the card says so until the engine answers.
            openingZotero = true;
            Rows.UseZotero();
            ShowLibraryChoices();
        }, false);
        zoteroPill = new Border
        {
            Style = S("WelcomePill"),
            Child = new TextBlock { Text = SettingsDeclaration.Text("settings-welcome-recommended"), Style = S("WelcomePillText") },
        };
        zoteroOpening = new ProgressRing { IsActive = true, Width = 16, Height = 16, Visibility = Visibility.Collapsed };
        var marks = (StackPanel)zoteroChoice.Content;
        marks.Children.Insert(0, zoteroPill);
        marks.Children.Add(zoteroOpening);
        Rows.OnLibraryChoiceFinished += ShowLibraryChoices;
        fileChoice = Choice(Words.File, "settings-welcome-file-line", "\uE8E5", out fileCheck, () =>
        {
            sampling = false;
            Rows.ChooseLibraryFile();
        }, true);
        var online = Choice(Words.ZoteroWeb, Words.ZoteroWebLine, "\uE774", out zoteroWebCheck, zoteroWeb, true);
        var create = Choice(Words.Create, "settings-welcome-create-line", "\uE8A5", out _, () =>
        {
            if (LibraryFilePicker.SaveNew(this, "bib", SettingsDeclaration.Text(Words.Create),
                    SettingsDeclaration.Text("settings-welcome-filename"), "BibTeX") is { } file)
            {
                sampling = false;
                Rows.CreateLibrary(file);
            }
        }, true);
        var sample = Choice(Words.Sample, "settings-welcome-sample-line", "\uE734", out sampleCheck, () =>
        {
            sampling = true;
            ShowLibraryChoices();
        }, false);
        foreach (var card in new[] { zoteroChoice, fileChoice, online, create, sample })
            panel.Children.Add(card);
        panel.Children.Add(Secondary(SettingsDeclaration.Text("settings-welcome-library-footer")));
        ShowLibraryChoices();
    }

    /// <summary>Checks the library in use, or the sample when it was picked; Zotero shows when found.</summary>
    private void ShowLibraryChoices()
    {
        if (zoteroChoice is null || fileChoice is null)
            return;
        var saved = Rows.Saved?.Libraries.FirstOrDefault();
        bool zoteroSaved = Rows.Saved?.ZoteroSelection is not null;
        openingZotero &= Rows.ChoosingLibrary;
        zoteroChoice.Visibility = zoteroSaved || Rows.ZoteroFound ? Visibility.Visible : Visibility.Collapsed;
        zoteroChoice.Description = SettingsDeclaration.Text(openingZotero ? Words.ZoteroOpening : Words.ZoteroFound);
        zoteroOpening!.Visibility = openingZotero ? Visibility.Visible : Visibility.Collapsed;
        zoteroPill!.Visibility = zoteroSaved || openingZotero ? Visibility.Collapsed : Visibility.Visible;
        zoteroCheck!.Visibility = zoteroSaved && !sampling && !openingZotero ? Visibility.Visible : Visibility.Collapsed;
        bool fileSaved = saved?.File is not null && !sampling;
        fileCheck!.Visibility = fileSaved ? Visibility.Visible : Visibility.Collapsed;
        fileChoice.Description = fileSaved ? saved!.Name : SettingsDeclaration.Text("settings-welcome-file-line");
        zoteroWebCheck!.Visibility = Rows.Saved is { ZoteroWeb.Length: > 0 } && !sampling
            ? Visibility.Visible : Visibility.Collapsed;
        sampleCheck!.Visibility = sampling || (Rows.Saved?.SampleSelected ?? true) ? Visibility.Visible : Visibility.Collapsed;
    }

    private void LoginChanged(WindowsLoginItem.State actual)
    {
        loginOn = actual.Reason == "startupChangeFailed" ? null : actual.IsOn;
        ShowRecommended();
    }

    /// <summary>Shows the bundle as the engine reads it: customised still reads as on, and says so.</summary>
    private void ShowRecommended()
    {
        if (Rows.Saved?.Recommended is not { } outcomes)
            return;
        var state = loginOn switch
        {
            true => outcomes.LoginOn,
            false => outcomes.LoginOff,
            null => outcomes.LoginUnconfirmed,
        };
        confirming = true;
        recommended.IsOn = state != RecommendedState.Off;
        confirming = false;
        if (recommendedCard is { } card)
            card.Description = state == RecommendedState.Customised
                ? outcomes.CustomisedText : SettingsDeclaration.Text(Words.Recommended.Line);
    }

    /// <summary>The first citation's steps: each number turns into a tick as it happens.</summary>
    private Grid TrySteps()
    {
        var grid = new Grid { ColumnSpacing = DesignTokens.GapRelated, RowSpacing = DesignTokens.GapRelated };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        for (int row = 0; row < Words.TrySteps.Length; row++)
        {
            grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            var mark = new TextBlock
            {
                Text = (row + 1).ToString(System.Globalization.CultureInfo.CurrentCulture),
                HorizontalAlignment = HorizontalAlignment.Center,
                VerticalAlignment = VerticalAlignment.Center,
                Style = S("WelcomeStepMark"),
            };
            tryMarks.Add(mark);
            var circle = new Border
            {
                Width = DesignTokens.GapPage,
                Height = DesignTokens.GapPage,
                CornerRadius = Themed.FullRadius(DesignTokens.GapPage),
                Style = S("WelcomeStep"),
                Child = mark,
            };
            Grid.SetRow(circle, row);
            grid.Children.Add(circle);
            var label = row == 0 ? firstStep : new TextBlock
            {
                Text = SettingsDeclaration.Text(Words.TrySteps[row]),
                TextWrapping = TextWrapping.Wrap,
                VerticalAlignment = VerticalAlignment.Center,
            };
            Grid.SetRow(label, row);
            Grid.SetColumn(label, 1);
            grid.Children.Add(label);
        }
        return grid;
    }

    /// <summary>A page of a document: the practice citation lands at its end.</summary>
    private Border PracticePage()
    {
        var sentence = new StackPanel { Orientation = Orientation.Horizontal, Spacing = DesignTokens.GapRelated };
        sentence.Children.Add(new TextBlock
        {
            Text = SettingsDeclaration.Text(Words.TrySentence),
            Style = S("WelcomeSentence"),
        });
        landedText.Style = S("WelcomeLanded");
        landedChip.Child = landedText;
        landedChip.CornerRadius = new CornerRadius(DesignTokens.RadiusControl);
        landedChip.Style = S("WelcomeChip");
        sentence.Children.Add(landedChip);
        practicePage.Padding = new Thickness(DesignTokens.GapSection, DesignTokens.GapGroup, DesignTokens.GapSection, DesignTokens.GapGroup);
        practicePage.CornerRadius = new CornerRadius(DesignTokens.RadiusCard);
        practicePage.BorderThickness = new Thickness(1);
        practicePage.Style = S("WelcomePage");
        practicePage.Child = sentence;
        return practicePage;
    }

    /// <summary>One of this window's styles, whose brushes follow its light or dark.</summary>
    private Style S(string key) => (Style)Layout.Resources[key];

    private CommunityToolkit.WinUI.Controls.SettingsCard TipCard(OnboardingTip tip) => new()
    {
        Header = SettingsDeclaration.Text(tip.Title),
        Description = SettingsDeclaration.Text(tip.Line),
        Content = tip.Keys is { } keys ? Keycap(keys) : null,
    };

    private Border Keycap(string keys) => new()
    {
        Padding = new Thickness(DesignTokens.GapRelated, 0, DesignTokens.GapRelated, 0),
        CornerRadius = new CornerRadius(DesignTokens.RadiusControl),
        BorderThickness = new Thickness(1),
        Style = S("WelcomeKeycap"),
        Child = new TextBlock { Text = keys, Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"] },
    };

    private TextBlock Secondary(string text) => new() { Text = text, Style = S("WelcomeSecondary") };

    /// <summary>The page's illustration: the bird on Hello and Ready, a Fluent symbol elsewhere.</summary>
    private UIElement MakeHero(OnboardingStepId step)
    {
        if (step is OnboardingStepId.Hello or OnboardingStepId.Ready)
        {
            string mark = Layout.ActualTheme == ElementTheme.Dark ? "WelcomeMarkDark" : "WelcomeMark";
            return new Image
            {
                Source = new Microsoft.UI.Xaml.Media.Imaging.BitmapImage(new Uri($"ms-appx:///Assets/{mark}.png")),
                Width = 64,
                Height = 64,
            };
        }
        string glyph = step switch
        {
            OnboardingStepId.Library => "",
            OnboardingStepId.Practice => "",
            OnboardingStepId.Moves => "",
            OnboardingStepId.Writing => "",
            _ => "",
        };
        return new FontIcon { Glyph = glyph, Style = S("WelcomeHero") };
    }

    private void Show(int page)
    {
        index = Math.Clamp(page, 0, steps.Length - 1);
        var step = Words.Steps[index];
        Hero.Content = MakeHero(step.Id);
        Heading.Text = SettingsDeclaration.Text(step.Title);
        Line.Text = SettingsDeclaration.Text(step.Line);
        // A page's panels move between pages' hosts only through these slots.
        Teach.Content = null;
        StepRows.Content = null;
        Teach.Content = pages[step.Id].Teach;
        StepRows.Content = pages[step.Id].Rows;
        Update();
        FitPage();
        DiscoveryPageChanged?.Invoke();
    }

    /// <summary>The parts, the footer and the first citation's ticks, from where the person is.</summary>
    private void Update()
    {
        bool last = index == steps.Length - 1;
        var current = Words.Steps[index];
        foreach (var (part, name, pips) in parts)
        {
            bool here = part == current.Part;
            name.Style = S(here ? "WelcomePartHere" : "WelcomePart");
            int first = Array.FindIndex(Words.Steps, step => step.Part == part);
            for (int offset = 0; offset < pips.Count; offset++)
            {
                int page = first + offset;
                pips[offset].Width = page == index ? 16 : 6;
                pips[offset].Style = S(page <= index ? "WelcomePipOn" : "WelcomePip");
            }
        }
        Back.Visibility = index > 0 ? Visibility.Visible : Visibility.Collapsed;
        Skip.Visibility = current.Skippable && landed is null ? Visibility.Visible : Visibility.Collapsed;
        Next.Content = SettingsDeclaration.Text(
            last ? Words.Finish
            : current.Id == OnboardingStepId.Hello ? "settings-welcome-get-started"
            : "onboarding-next");
        string? keys = Rows.LiveShortcut;
        firstStep.Text = keys is { } live ? SettingsDeclaration.Text(Words.TrySteps[0], live) : SettingsDeclaration.Text(Words.TryStepButton);
        ((TextBlock)keepOpen.Child).Text = keys ?? "";
        keepOpen.Visibility = keys is null ? Visibility.Collapsed : Visibility.Visible;
        bool[] done = [opened || landed is not null, landed is not null, landed is not null];
        for (int step = 0; step < tryMarks.Count; step++)
        {
            bool ticked = step < done.Length && done[step];
            tryMarks[step].Text = ticked ? "✓" : (step + 1).ToString(System.Globalization.CultureInfo.CurrentCulture);
            if (tryMarks[step].Parent is Border circle)
                circle.Style = S(ticked ? "WelcomeStepDone" : "WelcomeStep");
            tryMarks[step].Style = S(ticked ? "WelcomeStepMarkDone" : "WelcomeStepMark");
        }
        landedText.Text = landed ?? "";
        landedChip.Visibility = landed is null ? Visibility.Collapsed : Visibility.Visible;
        practicePage.Style = S(landed is null ? "WelcomePage" : "WelcomePageLanded");
        tryButton.Content = SettingsDeclaration.Text(landed is null ? Words.TryOpen : Words.TryDoneButton);
    }

    /// <summary>The engine's size, under the title bar, centred in the work area.</summary>
    private void SizeOnOpen(object sender, RoutedEventArgs args)
    {
        Layout.Loaded -= SizeOnOpen;
        FitPage(center: true);
    }

    /// <summary>Larger text grows the window taller rather than clip a page; it never
    /// shrinks back, so pages keep their place, and it stays inside the work area.</summary>
    private void FitPage(bool center = false)
    {
        if (Layout.XamlRoot is not { } root)
            return;
        double scale = root.RasterizationScale;
        Layout.Measure(new global::Windows.Foundation.Size(LayoutTokens.WelcomeWidth, double.PositiveInfinity));
        double height = Math.Max(LayoutTokens.WelcomeHeight + WindowTitleBar.DesiredSize.Height, Layout.DesiredSize.Height);
        var work = DisplayArea.GetFromWindowId(AppWindow.Id, DisplayAreaFallback.Nearest).WorkArea;
        int client = Math.Min((int)Math.Ceiling(height * scale), work.Height);
        if (!center && client <= AppWindow.ClientSize.Height)
            return;
        AppWindow.ResizeClient(new SizeInt32((int)Math.Ceiling(LayoutTokens.WelcomeWidth * scale), client));
        var size = AppWindow.Size;
        AppWindow.Move(new PointInt32(work.X + Math.Max(0, (work.Width - size.Width) / 2),
            work.Y + Math.Max(0, (work.Height - size.Height) / 2)));
    }

    private void GoBack(object sender, RoutedEventArgs args) => Show(index - 1);

    /// <summary>Skip Practice goes on to the first page after the practice part.</summary>
    private void SkipPractice(object sender, RoutedEventArgs args) =>
        Show(Array.FindLastIndex(Words.Steps, step => step.Part == OnboardingPart.Practice) + 1);

    private void GoNext(object sender, RoutedEventArgs args)
    {
        if (index == steps.Length - 1)
        {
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
