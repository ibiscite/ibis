using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.Graphics;
using Windows.System;

namespace IbisPicker;

public sealed partial class WelcomeWindow : Window
{
    private static readonly Onboarding Words = SettingsDeclaration.Onboarding;
    private static string Text(string id) => SettingsDeclaration.Text(id);
    private readonly Dictionary<OnboardingStepId, StackPanel> pages = [];
    private List<WritingPlace> places = [];
    private readonly TextBlock sentence = new() { IsTextSelectionEnabled = true, TextWrapping = TextWrapping.Wrap };
    private readonly Button practice = new();
    private readonly TextBlock library = new() { TextWrapping = TextWrapping.Wrap, Visibility = Visibility.Collapsed };
    private readonly TextBlock keyFormat = new() { TextWrapping = TextWrapping.Wrap };
    private readonly TextBlock launcher = new() { TextWrapping = TextWrapping.Wrap };
    private readonly Action openLibrary;
    private readonly Action startCiting;
    private readonly Action enableShortcut;
    private int index;
    private string? landed;
    internal SettingsRows Rows { get; }
    internal bool WaitingForShortcut => Words.Steps[index].Id == OnboardingStepId.Practice;

    internal WelcomeWindow(Action<SettingsRows, SettingsChangeRequest> submit, Action<Window, SettingsRows, string?> chooseFile,
        Action reloadLibrary, OpeningShortcutHost opening, Action enableShortcut, Action tryPractice,
        Action connect, Action openLibrary, Action startCiting)
    {
        InitializeComponent();
        SettingsDeclaration.Mirror(this);
        WindowChrome.Extend(this, WindowTitleBar, Text(Words.Title));
        this.openLibrary = openLibrary;
        this.startCiting = startCiting;
        this.enableShortcut = enableShortcut;
        Rows = new SettingsRows(this, Status, submit, chooseFile, reloadLibrary, opening);
        Closed += (_, _) => Rows.Close();
        Back.Content = Text("onboarding-back");
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetLiveSetting(sentence,
            Microsoft.UI.Xaml.Automation.Peers.AutomationLiveSetting.Polite);
        foreach (var step in Words.Steps)
        {
            var panel = pages[step.Id] = new StackPanel { Spacing = DesignTokens.GapRelated };
            switch (step.Id)
            {
                case OnboardingStepId.Library:
                    Microsoft.UI.Xaml.Automation.AutomationProperties.SetLiveSetting(library,
                        Microsoft.UI.Xaml.Automation.Peers.AutomationLiveSetting.Polite);
                    panel.Children.Add(library);
                    AddButton(Words.File, () => chooseFile(this, Rows, null));
                    AddButton("settings-welcome-connect", connect);
                    AddButton(Words.Sample, () => { Show(index + 1); tryPractice(); });
                    panel.Children.Add(Rows.FoundPanel());
                    break;
                case OnboardingStepId.Practice:
                    panel.Children.Add(sentence);
                    practice.ContentTemplate = (DataTemplate)Layout.Resources["WelcomeActionLabel"];
                    practice.Click += (_, _) => tryPractice();
                    panel.Children.Add(practice);
                    var tips = new StackPanel();
                    foreach (var tip in Words.Moves)
                        tips.Children.Add(new CommunityToolkit.WinUI.Controls.SettingsCard
                        {
                            Header = Text(tip.Title), Description = Text(tip.Line), Content = tip.Keys,
                        });
                    panel.Children.Add(new Expander { Header = Text("settings-more"), Content = tips });
                    break;
                case OnboardingStepId.Writing:
                    foreach (var place in Words.Writing)
                    {
                        var check = new CheckBox { Content = Text(place.Title) };
                        check.Click += (_, _) =>
                        {
                            var proposed = places.Where(id => id != place.Id).ToList();
                            if (check.IsChecked == true)
                                proposed.Add(place.Id);
                            foreach (var option in panel.Children.OfType<CheckBox>())
                                option.IsEnabled = false;
                            Rows.WritingSaved = saved =>
                            {
                                if (saved)
                                    places = proposed;
                                else
                                    check.IsChecked = places.Contains(place.Id);
                                foreach (var option in panel.Children.OfType<CheckBox>())
                                    option.IsEnabled = true;
                            };
                            submit(Rows, new SettingsChangeRequestChooseWritingPlaces([.. proposed]));
                        };
                        panel.Children.Add(check);
                    }
                    panel.Children.Add(keyFormat);
                    panel.Children.Add(new TextBlock { Text = Text(Words.WritingFooter), TextWrapping = TextWrapping.Wrap });
                    var apps = new StackPanel();
                    foreach (var row in Words.Integrations)
                        Rows.Add(row, apps);
                    panel.Children.Add(new Expander { Header = Text(Words.IntegrationsTitle), Content = apps,
                        HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Stretch });
                    Rows.Add(Words.Shortcut, panel);
                    foreach (var row in Words.QuickSettings)
                        Rows.Add(row, panel);
                    panel.Children.Add(launcher);
                    break;
                default:
                    throw new ArgumentOutOfRangeException(nameof(step));
            }

            void AddButton(string id, Action click)
            {
                var button = new Button { Content = Text(id), ContentTemplate = (DataTemplate)Layout.Resources["WelcomeActionLabel"] };
                button.Click += (_, _) => click();
                panel.Children.Add(button);
            }
        }
        Rows.OnSaved = () =>
        {
            if (Rows.Saved?.Libraries.FirstOrDefault() is { File: not null } chosen)
            {
                library.Text = $"{chosen.Name} · {chosen.Status}";
                library.Visibility = Visibility.Visible;
            }
            launcher.Text = Text(Rows.LiveShortcut is null ? "setup-open-without-shortcut" : Words.Home);
            var saved = Rows.Saved?.DefaultKeyFormat;
            var example = saved is null ? null : Words.Writing.FirstOrDefault(place => place.KeyFormat == saved)?.Example;
            keyFormat.Text = $"{Text("settings-default-key-format")} · {example ?? saved ?? Text("settings-format-default")}";
        };
        Show(0);
    }

    internal bool PracticeLanded(string citation)
    {
        if (!WaitingForShortcut)
            return false;
        landed = citation;
        Show(index);
        Activate();
        Next.Focus(FocusState.Programmatic);
        return true;
    }

    private void Show(int page)
    {
        bool changedStep = page != index;
        index = page;
        var step = Words.Steps[index];
        Heading.Text = Text(step.Title);
        Line.Text = Text(step.Line);
        StepRows.Content = pages[step.Id];
        if (changedStep && WaitingForShortcut)
            DispatcherQueue.TryEnqueue(enableShortcut.Invoke);
        Progress.Text = SettingsDeclaration.Text("onboarding-progress", (index + 1).ToString())
            .Replace("{IBIS_COUNT}", Words.Steps.Length.ToString());
        Back.IsEnabled = index > 0;
        bool pending = WaitingForShortcut && landed is null;
        Alternative.Visibility = index == 0 || pending ? Visibility.Visible : Visibility.Collapsed;
        Alternative.Content = Text(index == 0 ? "settings-welcome-library-button" : Words.SkipPractice);
        Next.Content = Text(step.Next);
        Next.IsEnabled = !pending;
        sentence.Text = landed is null ? Text(Words.TrySentence) : $"{Text(Words.TrySentence)} {landed}";
        practice.Content = Text(landed is null ? Words.TryOpen : Words.TryDoneButton);
        PageScroll.ChangeView(null, 0, null, disableAnimation: true);
        if (pending)
            DispatcherQueue.TryEnqueue(() => practice.Focus(FocusState.Programmatic));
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
    }

    private void GoBack(object sender, RoutedEventArgs args) => Show(index - 1);

    private void ChooseAlternative(object sender, RoutedEventArgs args)
    {
        if (WaitingForShortcut)
            Show(index + 1);
        else
        {
            Close();
            openLibrary();
        }
    }

    private void GoNext(object sender, RoutedEventArgs args)
    {
        if (index + 1 < Words.Steps.Length)
            Show(index + 1);
        else
        {
            Close();
            startCiting();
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
