using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.System;

namespace IbisPicker;

public sealed partial class SettingsWindow : Window
{
    private readonly Action<string> saveGlyph;
    private readonly Action reloadLibrary;
    private ComboBoxItem? savedGlyph;
    private bool applying;

    internal SettingsWindow(Action<string> saveGlyph, Action reloadLibrary)
    {
        this.saveGlyph = saveGlyph;
        this.reloadLibrary = reloadLibrary;
        InitializeComponent();
        SystemBackdrop = new MicaBackdrop();
        if (AppWindowTitleBar.IsCustomizationSupported())
            AppWindow.TitleBar.PreferredTheme = TitleBarTheme.UseDefaultAppMode;
        Sections.SelectedItem = General;
    }

    private void SectionChanged(NavigationView sender, NavigationViewSelectionChangedEventArgs args)
    {
        sender.Header = (args.SelectedItem as NavigationViewItem)?.Content;
        GeneralPage.Visibility = args.SelectedItem == General ? Visibility.Visible : Visibility.Collapsed;
        AppearancePage.Visibility = args.SelectedItem == Appearance ? Visibility.Visible : Visibility.Collapsed;
        LibraryPage.Visibility = args.SelectedItem == Library ? Visibility.Visible : Visibility.Collapsed;
        UpdateStatus();
    }

    private void GlyphChanged(object sender, SelectionChangedEventArgs args)
    {
        if (applying || !Glyph.IsEnabled || Glyph.SelectedItem is not ComboBoxItem { Tag: string choice })
            return;
        Glyph.IsEnabled = false;
        saveGlyph(choice);
    }

    private void SettingsKeyDown(object sender, KeyRoutedEventArgs args)
    {
        if (args.Key == VirtualKey.Escape && !Glyph.IsDropDownOpen)
        {
            args.Handled = true;
            Close();
        }
    }

    private void LibraryActionClicked(object sender, RoutedEventArgs args) => reloadLibrary();

    internal void ShowLibrary(string library, string? problem, bool opening, bool connected)
    {
        LibrarySourceLabel.Text = !connected && library.Length > 0 ? "Last opened library" : "Current library";
        CurrentLibrary.Text = library.Length == 0 ? "No library open" : library;
        LibraryMessage.Text = opening ? "Opening the sample library…" :
            !connected ? "The engine is disconnected. Reconnect to use the sample library." :
            problem ?? "This development build only opens the bundled sample.";
        LibraryAction.Content = !connected ? "Reconnect engine" : problem is null ? "Reload sample" : "Retry library";
        LibraryAction.IsEnabled = !opening;
    }

    internal void Show(PickerSettings state)
    {
        Version.Text = state.Version;
        VersionRow.Visibility = string.IsNullOrWhiteSpace(state.Version) ? Visibility.Collapsed : Visibility.Visible;
        savedGlyph = state.SearchGlyph switch
        {
            "magnifier" => Magnifier,
            "none" => None,
            _ => Bird,
        };
        ShowSelection("");
    }

    internal void ShowOpening() => ShowSelection("Opening settings…", connected: false);

    internal void ShowFailure(string message) => ShowSelection(message);

    internal void ShowConnectionFailure(string message) => ShowSelection(message, connected: false);

    private void ShowSelection(string message, bool connected = true)
    {
        applying = true;
        Glyph.SelectedItem = savedGlyph;
        Glyph.IsEnabled = connected && savedGlyph is not null;
        Status.Text = message;
        UpdateStatus();
        applying = false;
    }

    private void UpdateStatus() =>
        Status.Visibility = Sections.SelectedItem == Library || Status.Text.Length == 0
            ? Visibility.Collapsed : Visibility.Visible;
}
