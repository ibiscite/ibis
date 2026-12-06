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
    // The last step's Open Picker row gives way to the live shortcut, which is how people will open Ibis.
    private FrameworkElement? openPickerCard;
    internal SettingsRows Rows { get; }

    internal WelcomeWindow(Action<SettingsRows, SettingsChangeRequest> submit, Action<Window, SettingsRows, string?> chooseFile,
        Action reloadLibrary, OpeningShortcutHost opening, Action openPicker)
    {
        InitializeComponent();
        Title = SettingsDeclaration.Text(Words.Title);
        SystemBackdrop = new MicaBackdrop();
        AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Assets", "Window.ico"));
        if (AppWindow.Presenter is OverlappedPresenter presenter)
            presenter.IsMaximizable = false;
        Rows = new SettingsRows(this, Status, submit, chooseFile, reloadLibrary, opening, openPicker);
        steps = Words.Steps.Select(step =>
        {
            var panel = new StackPanel { Spacing = 4 };
            Control? first = null;
            foreach (var row in step.Rows)
            {
                var rendered = Rows.Add(row, panel);
                if (row.Id == SettingsRowId.OpenPicker)
                    openPickerCard = rendered?.Card;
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
        StepRows.Content = steps[stepIndex].Panel;
        if (openPickerCard is not null)
            openPickerCard.Visibility = WaitingForShortcut ? Visibility.Collapsed : Visibility.Visible;
        Progress.Text = SettingsDeclaration.Text(Words.Progress)
            .Replace("{IBIS_VALUE}", (stepIndex + 1).ToString())
            .Replace("{IBIS_COUNT}", steps.Length.ToString());
        Back.IsEnabled = stepIndex != 0;
        SetLabel(Next, IsLast ? Words.Done : Words.Next);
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
        if (IsLast)
        {
            Close();
            return;
        }
        stepIndex++;
        ShowStep();
        if (IsLast)
            (WaitingForShortcut ? Next : steps[stepIndex].FirstControl ?? Next).Focus(FocusState.Programmatic);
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
