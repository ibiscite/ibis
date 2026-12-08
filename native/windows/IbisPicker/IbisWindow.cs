using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.ApplicationModel.DataTransfer;
using Windows.Graphics;
using Windows.Storage;
using Windows.System;

namespace IbisPicker;

/// <summary>
/// The Ibis window, for jobs that take minutes: a NavigationView on Mica with This Document, Cited, Inbox and
/// Share, as Windows Settings lays out its pages. Ctrl+1 to 4 pick a section; dropping a document on the window
/// opens This Document. The engine will own each section's model, jobs and words; until then each section shows
/// its title and an empty state.
/// </summary>
internal sealed partial class IbisWindow : Window
{
    internal enum Section { Document, Cited, Inbox, Share }

    private static readonly (Section Id, string Word, string Empty, string Glyph)[] Sections =
    [
        (Section.Document, "windowDocument", "windowDocumentEmpty", ""),
        (Section.Cited, "windowCited", "windowCitedEmpty", ""),
        (Section.Inbox, "windowInbox", "windowInboxEmpty", ""),
        (Section.Share, "windowShare", "windowShareEmpty", ""),
    ];

    private readonly NavigationView navigation = new()
    {
        PaneDisplayMode = NavigationViewPaneDisplayMode.Left,
        IsBackButtonVisible = NavigationViewBackButtonVisible.Collapsed,
        IsSettingsVisible = false,
        IsPaneToggleButtonVisible = false,
        OpenPaneLength = 200,
    };
    private readonly TextBlock heading = new()
    {
        Margin = new Thickness(24, 16, 24, 12),
        Style = (Style)Application.Current.Resources["TitleTextBlockStyle"],
    };
    private readonly TextBlock empty = Themed.SecondaryText();
    private readonly TextBlock dropped = new() { TextWrapping = TextWrapping.Wrap, TextAlignment = TextAlignment.Center };

    internal IbisWindow()
    {
        Title = SettingsDeclaration.Text("app");
        AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Assets", "Window.ico"));
        SystemBackdrop = new MicaBackdrop();
        AutomationProperties.SetHeadingLevel(heading, Microsoft.UI.Xaml.Automation.Peers.AutomationHeadingLevel.Level1);
        empty.TextWrapping = TextWrapping.WrapWholeWords;
        empty.TextAlignment = TextAlignment.Center;
        empty.MaxWidth = 480;
        AutomationProperties.SetLiveSetting(empty, Microsoft.UI.Xaml.Automation.Peers.AutomationLiveSetting.Polite);

        foreach (var (id, word, _, glyph) in Sections)
            navigation.MenuItems.Add(new NavigationViewItem
            {
                Content = SettingsDeclaration.Text(word),
                Icon = new FontIcon { Glyph = glyph },
                Tag = id,
                KeyboardAcceleratorPlacementMode = KeyboardAcceleratorPlacementMode.Hidden,
            });
        navigation.SelectionChanged += (_, args) =>
        {
            if (args.SelectedItem is NavigationViewItem { Tag: Section id })
                ShowSection(id);
        };

        var state = new StackPanel { Spacing = 8, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center };
        state.Children.Add(empty);
        state.Children.Add(dropped);
        var page = new Grid();
        page.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        page.RowDefinitions.Add(new RowDefinition());
        Grid.SetRow(state, 1);
        page.Children.Add(heading);
        page.Children.Add(state);
        navigation.Content = page;

        // A document dropped anywhere on the window opens This Document.
        navigation.AllowDrop = true;
        navigation.DragOver += (_, args) =>
        {
            if (args.DataView.Contains(StandardDataFormats.StorageItems))
                args.AcceptedOperation = DataPackageOperation.Copy;
        };
        navigation.Drop += async (_, args) =>
        {
            if (!args.DataView.Contains(StandardDataFormats.StorageItems))
                return;
            var items = await args.DataView.GetStorageItemsAsync();
            if (items.OfType<StorageFile>().FirstOrDefault() is { } file)
                OpenDocument(file.Name);
        };

        // Ctrl+1 to 4 pick a section, as on the Mac and Linux.
        for (int index = 0; index < Sections.Length; index++)
        {
            var accelerator = new KeyboardAccelerator { Key = VirtualKey.Number1 + index, Modifiers = VirtualKeyModifiers.Control };
            int section = index;
            accelerator.Invoked += (_, args) =>
            {
                args.Handled = true;
                Show((Section)section);
            };
            navigation.KeyboardAccelerators.Add(accelerator);
        }

        Content = navigation;
        SettingsDeclaration.Mirror(this);
        navigation.Loaded += SizeOnOpen;
        Show(Section.Document);
    }

    internal void Show(Section section) =>
        navigation.SelectedItem = navigation.MenuItems.OfType<NavigationViewItem>().First(item => (Section)item.Tag == section);

    /// <summary>The document's name, until the engine's checks arrive to run on it.</summary>
    internal void OpenDocument(string name)
    {
        Show(Section.Document);
        dropped.Text = name;
    }

    private void ShowSection(Section id)
    {
        var (_, word, emptyWord, _) = Sections.First(section => section.Id == id);
        heading.Text = SettingsDeclaration.Text(word);
        empty.Text = SettingsDeclaration.Text(emptyWord);
        dropped.Visibility = id == Section.Document && dropped.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
    }

    private void SizeOnOpen(object sender, RoutedEventArgs args)
    {
        navigation.Loaded -= SizeOnOpen;
        double scale = navigation.XamlRoot?.RasterizationScale ?? 1.0;
        // 900 by 600, resizable down to 720 by 480.
        var work = DisplayArea.GetFromWindowId(AppWindow.Id, DisplayAreaFallback.Nearest).WorkArea;
        AppWindow.ResizeClient(new SizeInt32(Math.Min((int)Math.Ceiling(900 * scale), work.Width),
            Math.Min((int)Math.Ceiling(600 * scale), work.Height)));
        var size = AppWindow.Size;
        if (AppWindow.Presenter is OverlappedPresenter presenter)
        {
            var client = AppWindow.ClientSize;
            presenter.PreferredMinimumWidth = (int)Math.Ceiling(720 * scale) + size.Width - client.Width;
            presenter.PreferredMinimumHeight = (int)Math.Ceiling(480 * scale) + size.Height - client.Height;
        }
        AppWindow.Move(new PointInt32(work.X + Math.Max(0, (work.Width - size.Width) / 2),
            work.Y + Math.Max(0, (work.Height - size.Height) / 2)));
        // Set on open by code, so no keyboard ring shows until a key is used.
        (navigation.SelectedItem as Control)?.Focus(FocusState.Pointer);
    }
}
