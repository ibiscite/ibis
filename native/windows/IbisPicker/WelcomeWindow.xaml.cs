using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.Graphics;
using Windows.System;

namespace IbisPicker;

public sealed partial class WelcomeWindow : Window
{
    private static readonly Onboarding Words = SettingsDeclaration.Onboarding;
    private readonly (StackPanel Panel, Control? FirstControl)[] steps;
    private int stepIndex;
    internal SettingsRows Rows { get; }

    internal WelcomeWindow(Action<SettingsRows, SettingsChangeRequest> submit, Action<Window, SettingsRows, string?> chooseFile,
        Action reloadLibrary, bool shortcutRegistered, Action openPicker)
    {
        InitializeComponent();
        Title = SettingsDeclaration.Text(Words.Title);
        SystemBackdrop = new MicaBackdrop();
        AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Assets", "Tray.ico"));
        if (AppWindow.Presenter is OverlappedPresenter presenter)
            presenter.IsMaximizable = false;
        Rows = new SettingsRows(this, Status, submit, chooseFile, reloadLibrary, shortcutRegistered, openPicker);
        steps = Words.Steps.Select(step =>
        {
            var panel = new StackPanel { Spacing = 4 };
            Control? first = null;
            foreach (var row in step.Rows)
            {
                var rendered = Rows.Add(row, panel);
                first ??= rendered?.Focus;
            }
            return (panel, first);
        }).ToArray();
        SetLabel(Back, Words.Back);
        ShowStep();
        Closed += (_, _) => Rows.Close();
    }

    private bool IsLast => stepIndex == steps.Length - 1;
    internal bool WaitingForShortcut => IsLast && Rows.LiveShortcut is not null;

    private void ShowStep()
    {
        var step = Words.Steps[stepIndex];
        Heading.Text = SettingsDeclaration.Text(step.Title);
        Line.Text = WaitingForShortcut
            ? SettingsDeclaration.Text("onboarding-try-shortcut").Replace("{IBIS_VALUE}", Rows.LiveShortcut)
            : SettingsDeclaration.Text(step.Line);
        StepRows.Content = WaitingForShortcut ? null : steps[stepIndex].Panel;
        Progress.Text = SettingsDeclaration.Text(Words.Progress)
            .Replace("{IBIS_VALUE}", (stepIndex + 1).ToString())
            .Replace("{IBIS_COUNT}", steps.Length.ToString());
        Back.IsEnabled = stepIndex != 0;
        Next.Visibility = IsLast ? Visibility.Collapsed : Visibility.Visible;
        SetLabel(Next, Words.Next);
        if (FrameworkElementAutomationPeer.FromElement(Progress) is { } peer)
            peer.RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
    }

    private static void SetLabel(Button button, string word)
    {
        string label = SettingsDeclaration.Text(word);
        button.Content = label;
        AutomationProperties.SetName(button, label);
    }

    private void SizeOnOpen(object sender, RoutedEventArgs args)
    {
        Layout.Loaded -= SizeOnOpen;
        double scale = Layout.XamlRoot.RasterizationScale;
        AppWindow.ResizeClient(new SizeInt32((int)Math.Ceiling(560 * scale), (int)Math.Ceiling(410 * scale)));
        var work = DisplayArea.GetFromWindowId(AppWindow.Id, DisplayAreaFallback.Nearest).WorkArea;
        var size = AppWindow.Size;
        AppWindow.Move(new PointInt32(work.X + Math.Max(0, (work.Width - size.Width) / 2),
            work.Y + Math.Max(0, (work.Height - size.Height) / 2)));
        if (steps[0].FirstControl is not { IsEnabled: true } control || !control.Focus(FocusState.Programmatic))
            Next.Focus(FocusState.Programmatic);
    }

    private void GoBack(object sender, RoutedEventArgs args)
    {
        stepIndex--;
        ShowStep();
        if (!Back.IsEnabled)
            Next.Focus(FocusState.Programmatic);
    }

    private void GoNext(object sender, RoutedEventArgs args)
    {
        stepIndex++;
        ShowStep();
        if (IsLast)
            (WaitingForShortcut ? Back : steps[stepIndex].FirstControl ?? Back).Focus(FocusState.Programmatic);
        else
            Next.Focus(FocusState.Programmatic);
    }

    private void WelcomeKeyDown(object sender, KeyRoutedEventArgs args)
    {
        if (args.Key == VirtualKey.Escape && !Rows.LibraryMenuOpen)
        {
            args.Handled = true;
            Close();
        }
    }
}
