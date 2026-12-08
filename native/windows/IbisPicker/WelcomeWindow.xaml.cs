using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.Graphics;
using Windows.System;

namespace IbisPicker;

public sealed partial class WelcomeWindow : Window
{
    private static readonly Onboarding Words = SettingsDeclaration.Onboarding;
    private readonly Action openPicker;
    internal SettingsRows Rows { get; }

    internal WelcomeWindow(Action<SettingsRows, SettingsChangeRequest> submit, Action<Window, SettingsRows, string?> chooseFile,
        Action reloadLibrary, OpeningShortcutHost opening, Action openPicker)
    {
        InitializeComponent();
        SettingsDeclaration.Mirror(this);
        this.openPicker = openPicker;
        Title = SettingsDeclaration.Text(Words.Title);
        SystemBackdrop = new MicaBackdrop();
        AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Assets", "Window.ico"));
        if (AppWindow.Presenter is OverlappedPresenter presenter)
            presenter.IsMaximizable = false;
        Rows = new SettingsRows(this, Status, submit, chooseFile, reloadLibrary, opening, openPicker);

        Heading.Text = Title;
        Line.Text = SettingsDeclaration.Text(Words.Job);
        var panel = new StackPanel { Spacing = 4 };
        Rows.Add(Words.Library, panel);
        Rows.Add(Words.Shortcut, panel);
        var optional = new StackPanel { Spacing = 4 };
        foreach (var item in Words.Optional)
            Rows.Add(item.Row, optional);
        panel.Children.Add(new Expander { Header = SettingsDeclaration.Text(Words.OptionalTitle), Content = optional });
        StepRows.Content = panel;
        Back.Visibility = Visibility.Collapsed;
        Progress.Visibility = Visibility.Collapsed;
        Next.Content = SettingsDeclaration.Text(Words.Open);
        Rows.OnSaved = () => Next.IsEnabled = Rows.HasLibrary;
        Next.IsEnabled = false;
        Closed += (_, _) => Rows.Close();
    }

    internal bool WaitingForShortcut => Rows.HasLibrary;

    private void SizeOnOpen(object sender, RoutedEventArgs args)
    {
        Layout.Loaded -= SizeOnOpen;
        double scale = Layout.XamlRoot.RasterizationScale;
        AppWindow.ResizeClient(new SizeInt32((int)Math.Ceiling(520 * scale), (int)Math.Ceiling(400 * scale)));
        var work = DisplayArea.GetFromWindowId(AppWindow.Id, DisplayAreaFallback.Nearest).WorkArea;
        var size = AppWindow.Size;
        AppWindow.Move(new PointInt32(work.X + Math.Max(0, (work.Width - size.Width) / 2),
            work.Y + Math.Max(0, (work.Height - size.Height) / 2)));
    }

    private void GoBack(object sender, RoutedEventArgs args) { }

    private void GoNext(object sender, RoutedEventArgs args)
    {
        if (!Rows.HasLibrary)
            return;
        Close();
        openPicker();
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
