using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace IbisPicker;

public sealed partial class SettingsWindow : Window
{
    private readonly Action<string> saveGlyph;
    private ComboBoxItem? savedGlyph;
    private bool applying;

    internal SettingsWindow(Action<string> saveGlyph)
    {
        this.saveGlyph = saveGlyph;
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
    }

    private void GlyphChanged(object sender, SelectionChangedEventArgs args)
    {
        if (applying || !Glyph.IsEnabled || Glyph.SelectedItem is not ComboBoxItem { Tag: string choice })
            return;
        Glyph.IsEnabled = false;
        saveGlyph(choice);
    }

    internal void ShowLibrary(string library, string? problem)
    {
        CurrentLibrary.Text = library;
        LibraryRow.Visibility = library.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
        LibraryMessage.Text = problem ?? "";
        LibraryMessage.Visibility = problem is null ? Visibility.Collapsed : Visibility.Visible;
    }

    internal void Show(PickerSettings state)
    {
        Version.Text = state.Version;
        VersionRow.Visibility = state.Version.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
        savedGlyph = state.SearchGlyph switch
        {
            "magnifier" => Magnifier,
            "none" => None,
            _ => Bird,
        };
        ShowSelection("");
    }

    internal void ShowFailure(string message) => ShowSelection(message);

    internal void ShowConnectionFailure(string message) => ShowSelection(message, connected: false);

    private void ShowSelection(string message, bool connected = true)
    {
        applying = true;
        Glyph.SelectedItem = savedGlyph;
        Glyph.IsEnabled = connected && savedGlyph is not null;
        Status.Text = message;
        Status.Visibility = message.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
        applying = false;
    }
}
