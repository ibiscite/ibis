using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.Windows.Storage.Pickers;
using System.Runtime.InteropServices;
using Windows.Graphics;
using Windows.System;

namespace IbisPicker;

public sealed partial class SettingsWindow : Window
{
    private readonly Action<SearchGlyph> saveGlyph;
    private readonly Action<SettingsWindow, string> saveLibrary;
    private readonly Action reloadLibrary;
    private ComboBoxItem? savedGlyph;
    private PickerLibrary? library;
    private string[] libraryExtensions = [];
    private string? sourceProblem;
    private string? choiceProblem;
    private string? settingsProblem;
    private bool applying;
    private bool canEdit;
    private bool connected;
    private bool opening;
    private bool choosing;
    private bool closed;
    private bool chooseLibraryWhenReady;
    internal SettingsWindow(Action<SearchGlyph> saveGlyph, Action<SettingsWindow, string> saveLibrary, Action reloadLibrary, bool shortcutRegistered)
    {
        this.saveGlyph = saveGlyph;
        this.saveLibrary = saveLibrary;
        this.reloadLibrary = reloadLibrary;
        InitializeComponent();
        BuildPanes(shortcutRegistered);
        SystemBackdrop = new MicaBackdrop();
        AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Assets", "Tray.ico"));
        if (AppWindowTitleBar.IsCustomizationSupported())
            AppWindow.TitleBar.PreferredTheme = TitleBarTheme.UseDefaultAppMode;
        Activated += (_, args) =>
        {
            if (args.WindowActivationState != WindowActivationState.Deactivated)
                FocusScrollWhenReadOnly();
        };
        Closed += (_, _) =>
        {
            closed = true;
            chooseLibraryWhenReady = false;
        };
    }

    private void BuildPanes(bool shortcutRegistered)
    {
        Panes.Children.Clear();
        foreach (var page in SettingsDeclaration.Pages)
        {
            var title = SettingsDeclaration.Text(page.Title);
            foreach (var row in page.Groups.SelectMany(group => group.Rows))
            {
                var label = SettingsDeclaration.Text(row.Label);
                var help = SettingsDeclaration.Text(row.Help);
                row.Control.Match(
                    onShortcutStatus: _ =>
                    {
                        GeneralHeading.Text = title;
                        ShortcutLabel.Text = label;
                        ToolTipService.SetToolTip(ShortcutLabel, help);
                        Shortcut.Text = shortcutRegistered ? "Ctrl+Shift+Y" : SettingsDeclaration.Text("shortcuts-refusal-unavailable");
                        Panes.Children.Add(GeneralPane);
                    },
                    onLibraryList: _ =>
                    {
                        LibraryHeading.Text = title;
                        AutomationProperties.SetName(LibraryPane, label);
                        ToolTipService.SetToolTip(LibraryPane, help);
                        Panes.Children.Add(LibraryPane);
                    },
                    onSearchGlyphChoice: choice =>
                    {
                        AppearanceHeading.Text = title;
                        Glyph.Header = label;
                        AutomationProperties.SetName(Glyph, label);
                        ToolTipService.SetToolTip(Glyph, help);
                        foreach (var option in choice.Options)
                            Glyph.Items.Add(new ComboBoxItem { Content = SettingsDeclaration.Text(option.Label), Tag = option.Id });
                        Panes.Children.Add(AppearancePane);
                    });
            }
        }
    }

    private void SizeOnOpen(object sender, RoutedEventArgs args)
    {
        Layout.Loaded -= SizeOnOpen;
        double scale = Layout.XamlRoot?.RasterizationScale ?? 1.0;
        AppWindow.ResizeClient(new SizeInt32((int)Math.Ceiling(480 * scale), (int)Math.Ceiling(402 * scale)));
        FocusScrollWhenReadOnly();
    }

    private void GlyphChanged(object sender, SelectionChangedEventArgs args)
    {
        if (applying || !Glyph.IsEnabled || Glyph.SelectedItem is not ComboBoxItem { Tag: string choice } ||
            SearchGlyphConverter.Parse(choice) is not { } glyph)
            return;
        Glyph.IsEnabled = false;
        saveGlyph(glyph);
    }

    private void SettingsKeyDown(object sender, KeyRoutedEventArgs args)
    {
        if (args.Key == VirtualKey.Escape && !Glyph.IsDropDownOpen)
        {
            args.Handled = true;
            Close();
        }
    }

    internal void ChooseLibraryWhenReady()
    {
        chooseLibraryWhenReady = !closed && !choosing && (connected || opening);
        OfferRequestedLibraryChoice();
    }

    private void OfferRequestedLibraryChoice()
    {
        if (!chooseLibraryWhenReady || !LibraryAction.IsEnabled || !connected)
            return;
        chooseLibraryWhenReady = false;
        DispatcherQueue.TryEnqueue(() =>
        {
            if (!closed && LibraryAction.IsEnabled && connected)
                _ = ChooseLibraryAsync();
        });
    }

    private async void LibraryActionClicked(object sender, RoutedEventArgs args) =>
        await ChooseLibraryAsync();

    private async Task ChooseLibraryAsync()
    {
        if (!connected)
        {
            reloadLibrary();
            return;
        }

        choosing = true;
        UpdateLibraryView();
        bool submitted = false;
        try
        {
            var picker = new FileOpenPicker(AppWindow.Id)
            {
                SuggestedStartLocation = PickerLocationId.DocumentsLibrary,
            };
            foreach (string extension in libraryExtensions)
                picker.FileTypeFilter.Add($".{extension}");

            var result = await picker.PickSingleFileAsync();
            if (result is not null && connected && canEdit && !closed)
            {
                submitted = true;
                saveLibrary(this, result.Path);
            }
        }
        catch (Exception error) when (error is COMException or UnauthorizedAccessException)
        {
            ShowLibraryProblem("The library chooser could not open. Try again.");
        }
        finally
        {
            if (!submitted)
                FinishLibraryChoice(restoreFocus: true);
        }
    }

    internal void FinishLibraryChoice(bool restoreFocus)
    {
        if (closed)
            return;

        choosing = false;
        UpdateLibraryView();
        if (restoreFocus)
        {
            DispatcherQueue.TryEnqueue(() =>
            {
                if (!closed && LibraryAction.IsEnabled)
                    LibraryAction.Focus(FocusState.Programmatic);
            });
        }
    }

    internal void ShowLibrary(PickerLibrary? source, string? problem, bool isOpening, bool isConnected)
    {
        library = source;
        sourceProblem = problem;
        opening = isOpening;
        connected = isConnected;
        if (!connected && !opening)
            chooseLibraryWhenReady = false;
        UpdateLibraryView();
    }

    internal void ShowLibraryProblem(string? problem)
    {
        choiceProblem = problem;
        if (!closed)
            UpdateLibraryView();
    }

    private void UpdateLibraryView()
    {
        bool lastSource = library is not null && (!connected || opening ||
            (sourceProblem is not null && library.Condition == PickerLibraryCondition.Ready));
        LibrarySourceLabel.Text = lastSource ? "Last opened library" : "Current library";
        CurrentLibrary.Text = library?.Name ?? "No library chosen";
        LibraryMessage.Text = opening ? "Opening library…" :
            !connected ? "The engine is disconnected. Reconnect to use your library." :
            choiceProblem ?? sourceProblem ?? settingsProblem ?? "";
        LibraryMessage.Visibility = LibraryMessage.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        LibraryAction.Content = !connected ? "Reconnect engine" :
            library?.Condition == PickerLibraryCondition.Missing ? "Find…" : "Choose Library…";
        LibraryAction.IsEnabled = !opening && !choosing && (!connected || (canEdit && libraryExtensions.Length > 0));
        FocusScrollWhenReadOnly();
        OfferRequestedLibraryChoice();
    }

    private void FocusScrollWhenReadOnly()
    {
        if (!LibraryAction.IsEnabled && !Glyph.IsEnabled)
            Layout.Focus(FocusState.Programmatic);
    }

    internal void Show(SettingsResult state)
    {
        settingsProblem = null;
        libraryExtensions = state.LibraryExtensions;
        Version.Text = state.Version;
        VersionRow.Visibility = string.IsNullOrWhiteSpace(state.Version) ? Visibility.Collapsed : Visibility.Visible;
        savedGlyph = Glyph.Items.OfType<ComboBoxItem>().FirstOrDefault(item => item.Tag is string id && id == SearchGlyphConverter.Wire(state.Preferences.SearchGlyph));
        ShowSelection("", editable: true);
    }

    internal void ShowOpening() => ShowSelection("", editable: false);

    internal void ShowFailure(string message)
    {
        if (canEdit)
            ShowSelection(message, editable: true);
        else
        {
            settingsProblem = message;
            chooseLibraryWhenReady = false;
            UpdateLibraryView();
        }
    }

    internal void ShowConnectionFailure() => ShowSelection("", editable: false);

    private void ShowSelection(string message, bool editable)
    {
        canEdit = editable;
        applying = true;
        Glyph.SelectedItem = savedGlyph;
        Glyph.IsEnabled = editable;
        Status.Text = message;
        Status.Visibility = message.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        applying = false;
        UpdateLibraryView();
    }
}
