using System.Diagnostics;
using System.Globalization;
using System.Runtime.InteropServices;
using CommunityToolkit.WinUI.Controls;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media.Imaging;
using Microsoft.Win32;
using Windows.ApplicationModel.DataTransfer;
using Windows.System;

namespace IbisPicker;

public sealed partial class SettingsWindow
{
    private readonly Stack<SettingsDetailTarget> detailPath = new();
    private SettingsPageId activePage;

    private void ShowDetail(SettingsDetailTarget target)
    {
        DismissSearch();
        detailPath.Push(target);
        DisplayDetail();
    }

    private void PopDetail()
    {
        if (detailPath.TryPop(out _))
        {
            if (detailPath.Count == 0)
                DisplayPage(activePage);
            else
                DisplayDetail();
        }
    }

    private void DisplayDetail()
    {
        ShowBack(true);
        Layout.Content = FrameSettingsContent(DetailContent(detailPath.Peek(), inline: false));
        Layout.ChangeView(null, 0, null, disableAnimation: true);
    }

    private StackPanel DetailContent(SettingsDetailTarget target, bool inline)
    {
        var view = new StackPanel { Spacing = DesignTokens.GapTight, Padding = inline ? new Thickness(0) : new Thickness(DesignTokens.GapPage, 0, DesignTokens.GapPage, DesignTokens.GapPage) };
        var search = new TextBox { Visibility = Visibility.Collapsed };
        var problem = new TextBlock { TextWrapping = TextWrapping.Wrap };
        var rows = new StackPanel { Spacing = DesignTokens.GapTight };
        view.Children.Add(search);
        view.Children.Add(problem);
        view.Children.Add(rows);
        long revision = 0;
        bool performing = false;
        bool askedZotero = false;

        async Task Load(bool debounce = false, string? notice = null)
        {
            long turn = ++revision;
            try
            {
                if (debounce)
                    await Task.Delay(150);
                if (!view.IsLoaded || turn != revision)
                    return;
                using var engine = SettingsDeclaration.OpenEngine();
                var reply = await engine.SettingsDetailAsync(new SettingsDetailRequest(target, search.Text), CancellationToken.None);
                if (!view.IsLoaded || turn != revision)
                    return;
                problem.Text = notice ?? "";
                search.Visibility = reply.SearchPrompt is null ? Visibility.Collapsed : Visibility.Visible;
                search.PlaceholderText = reply.SearchPrompt ?? "";
                AutomationProperties.SetName(search, search.PlaceholderText);
                if (!inline)
                    PageTitle.Text = reply.Title;
                rows.Children.Clear();
                if (reply.BrandMark == true)
                    rows.Children.Add(new Image {
                        Source = new BitmapImage(new Uri("ms-appx:///Assets/AboutIcon.png")),
                        Width = 64, Height = 64, HorizontalAlignment = HorizontalAlignment.Left,
                    });
                foreach (var group in reply.Groups)
                {
                    if (group.Title is { } title)
                    {
                        var heading = new TextBlock { Text = title, Style = Style("BodyStrongTextBlockStyle") };
                        AutomationProperties.SetHeadingLevel(heading, AutomationHeadingLevel.Level2);
                        rows.Children.Add(heading);
                    }
                    foreach (var row in group.Rows)
                        rows.Children.Add(DetailRow(row, Perform));
                }
            }
            catch (Exception error) when (PickerWindow.IsShellError(error))
            {
                if (view.IsLoaded && turn == revision)
                    problem.Text = DetailError(error);
            }
        }

        async Task Perform(SettingsDetailAction action)
        {
            if (performing)
                return;
            performing = true;
            rows.IsHitTestVisible = false;
            try
            {
                switch (action)
                {
                    case SettingsDetailActionNavigate link: ShowDetail(link.Target); return;
                    case SettingsDetailActionPage page: ShowPage(page.Page); return;
                    case SettingsDetailActionCopy copy: problem.Text = Copying.Put(copy.Text) ? "" : Text("requestFailed"); return;
                    case SettingsDetailActionCopyDiagnostics:
                        problem.Text = Text(await copyDiagnostics() ? "diagnosticsCopied" : "requestFailed");
                        return;
                    case SettingsDetailActionReveal reveal:
                        Process.Start(new ProcessStartInfo("explorer.exe", $"/select,\"{reveal.Path}\""));
                        return;
                    case SettingsDetailActionOpenLink open:
                        if (!await PickerWindow.LaunchAsync(open.Url))
                            problem.Text = Text("requestFailed");
                        return;
                    case SettingsDetailActionRefresh: await Load(); return;
                    case SettingsDetailActionChange { Request: SettingsChangeRequestClearHistory history }:
                        // A private engine keeps its own last citation. Clear it on the picker's connection.
                        Rows.ClearCitationHistory(history);
                        return;
                    case SettingsDetailActionInstallUserPath install:
                        AddUserPath(install.Directory);
                        await Load(notice: Text("settings-tool-path-installed"));
                        return;
                }

                using var engine = SettingsDeclaration.OpenEngine();
                switch (action)
                {
                    case SettingsDetailActionChange change:
                        askedZotero = change.Request is SettingsChangeRequestAskZotero;
                        var saved = await engine.SettingsChangeAsync(change.Request, CancellationToken.None);
                        confirmSaved(saved);
                        // Applying another computer's settings can be undone right after.
                        if (change.Request is SettingsChangeRequestApplyFolderBackup && saved.ResetUndo is { } undo)
                            Rows.ShowUndo(undo);
                        if (change.ReturnToParent && view.IsLoaded)
                            PopDetail();
                        else
                            await Load(notice: saved.Notice);
                        break;
                    case SettingsDetailActionAgent agent:
                        var reply = await engine.SettingsAiChangeAsync(agent.Request, CancellationToken.None);
                        await Load(notice: reply.Outcome);
                        break;
                    case SettingsDetailActionPickFile { Purpose: SettingsFilePurpose.BackupFolder }:
                        if (LibraryFilePicker.PickFolder(this, Text("settings-choose")) is { } folder)
                        {
                            var chosen = await engine.SettingsChangeAsync(new SettingsChangeRequestSetBackupFolder(folder), CancellationToken.None);
                            confirmSaved(chosen);
                            await Load(notice: chosen.Notice);
                        }
                        break;
                    case SettingsDetailActionPickProjectFile project:
                        if (LibraryFilePicker.Pick(this, ["bib"], null, save: false, button: Text("settings-choose")) is { } bibliography)
                        {
                            var chosenFile = await engine.SettingsChangeAsync(new SettingsChangeRequestSetProjectFile(project.Name, bibliography), CancellationToken.None);
                            confirmSaved(chosenFile);
                            await Load(notice: chosenFile.Notice);
                        }
                        break;
                    case SettingsDetailActionPickFile picker:
                        bool kept = picker.Purpose == SettingsFilePurpose.KeptBib;
                        bool importing = picker.Purpose != SettingsFilePurpose.ExportSettings && !kept;
                        bool style = picker.Purpose == SettingsFilePurpose.ImportStyle;
                        bool preflight = picker.Purpose == SettingsFilePurpose.ImportPreflight;
                        string[] extensions = kept || preflight
                            ? (kept ? ["bib"] : ["bib", "bibtex", "biblatex", "ris", "xml"])
                            : [style ? "csl" : "json"];
                        string? name = kept ? "Library.bib" : importing ? null : $"ibis-settings-{DateTime.Now.ToString("yyyy-MM-dd", CultureInfo.InvariantCulture)}.json";
                        if (LibraryFilePicker.Pick(this, extensions, null, save: !importing, name: name,
                            button: Text(kept ? "settings-kept-bib-choose" : preflight ? "import-preflight-choose" :
                                style ? "settings-custom-style-load" :
                                importing ? "settings-import-button" : "settings-export-button")) is { } file)
                        {
                            if (kept)
                            {
                                confirmSaved(await engine.SettingsChangeAsync(new SettingsChangeRequestKeepBib(file), CancellationToken.None));
                                await Load();
                            }
                            else if (preflight)
                            {
                                ShowDetail(new SettingsDetailTargetImportPreflight(file));
                            }
                            else if (style)
                            {
                                confirmSaved(await engine.SettingsChangeAsync(new SettingsChangeRequestImportStyle(file), CancellationToken.None));
                                await Load();
                            }
                            else
                            {
                                var backup = importing
                            ? await engine.SettingsImportAsync(new(file), CancellationToken.None)
                            : await engine.SettingsExportAsync(new(file), CancellationToken.None);
                                if (importing)
                                    confirmSaved(await engine.SettingsReadAsync(new SettingsReadRequestRead(), CancellationToken.None));
                                await Load(notice: backup.Message);
                            }
                        }
                        break;
                }
            }
            catch (Exception error) when (PickerWindow.IsShellError(error))
            {
                await Load(notice: DetailError(error));
            }
            finally
            {
                rows.IsHitTestVisible = true;
                performing = false;
            }
        }

        // Zotero asks in its own window, and stores the answer a moment after this one is back in front.
        async void ReadAnswer(object _, WindowActivatedEventArgs args)
        {
            if (!askedZotero || args.WindowActivationState == WindowActivationState.Deactivated)
                return;
            await Task.Delay(1000);
            if (view.IsLoaded)
                await Load();
        }

        view.Loaded += async (_, _) =>
        {
            Activated += ReadAnswer;
            await Load();
        };
        view.Unloaded += (_, _) => Activated -= ReadAnswer;
        search.TextChanged += async (_, _) => await Load(debounce: true);
        return view;
    }

    private static SettingsCard DetailRow(SettingsDetailRow row, Func<SettingsDetailAction, Task> perform)
    {
        var subtitle = new[] { row.Help, row.Value, row.Timestamp is { } time ?
            DateTimeOffset.FromUnixTimeSeconds((long)time).ToLocalTime().ToString("g", SettingsDeclaration.Culture) : null };
        var card = new PressCard { Header = row.Label, Description = string.Join("\n", subtitle.OfType<string>()) };
        if (row.Controls is [SettingsDetailControlButton { Action: SettingsDetailActionOpenLink destination } openLink] &&
            openLink.Label == row.Label && row.SettingsKey is null)
        {
            card.ActionIcon = new FontIcon { Glyph = "\uE8A7" };
            AutomationProperties.SetName(card, openLink.Label);
            card.Press = async () => await perform(destination);
            return card;
        }
        if (row.SettingsKey is { } key)
        {
            var menu = new MenuFlyout();
            var copy = new MenuFlyoutItem { Text = Text("settings-copy-key") };
            copy.Click += (_, _) => Copying.Put(key);
            menu.Items.Add(copy);
            card.ContextFlyout = menu;
            ToolTipService.SetToolTip(card, key);
        }
        var controls = new StackPanel { Orientation = Orientation.Horizontal, Spacing = DesignTokens.GapRelated };
        foreach (var control in row.Controls)
        {
            switch (control)
            {
                case SettingsDetailControlButton { Action: SettingsDetailActionOpenLink link } open:
                    controls.Children.Add(new HyperlinkButton { Content = open.Label, NavigateUri = new Uri(link.Url) });
                    break;
                case SettingsDetailControlButton press:
                    var button = new Button { Content = press.Label };
                    // Only the page's main action takes the accent, as Windows Settings marks it.
                    if (press.Main)
                        button.Style = (Style)Application.Current.Resources["AccentButtonStyle"];
                    AutomationProperties.SetName(button, $"{press.Label} · {row.Label}");
                    AutomationProperties.SetHelpText(button, string.Join("\n", subtitle.OfType<string>()));
                    button.Click += async (_, _) => await perform(press.Action);
                    controls.Children.Add(button);
                    break;
                case SettingsDetailControlToggle toggle:
                    var flag = new ToggleSwitch { IsOn = toggle.On, IsEnabled = toggle.Action is not null, OnContent = null, OffContent = null };
                    AutomationProperties.SetName(flag, row.Label);
                    if (toggle.Action is { } action)
                        flag.Toggled += async (_, _) =>
                        {
                            if (flag.IsOn != toggle.On)
                                await perform(action);
                        };
                    controls.Children.Add(flag);
                    break;
                case SettingsDetailControlChoice choice:
                    var select = new ComboBox();
                    foreach (var option in choice.Options)
                        select.Items.Add(new ComboBoxItem { Content = option.Label, Tag = option });
                    select.SelectedItem = select.Items.OfType<ComboBoxItem>().FirstOrDefault(item =>
                        item.Tag is SettingsDetailChoice option && option.Id == choice.Selected);
                    select.SelectionChanged += async (_, _) =>
                    {
                        if (select.SelectedItem is ComboBoxItem { Tag: SettingsDetailChoice option } && option.Id != choice.Selected)
                            await perform(option.Action);
                    };
                    AutomationProperties.SetName(select, row.Label);
                    controls.Children.Add(select);
                    break;
                case SettingsDetailControlSecretEntry entry:
                    controls.Children.Add(Entry(entry, row.Label, perform));
                    break;
                case SettingsDetailControlUniversityDomain domain:
                    controls.Children.Add(TextEntry(domain.Label, row.Label, "", domain.Placeholder, text =>
                        perform(new SettingsDetailActionChange(new SettingsChangeRequestSetUniversityDomain(text), false))));
                    break;
                case SettingsDetailControlProjectName project:
                    controls.Children.Add(TextEntry(project.Label, row.Label, project.Name, "", text => perform(
                        new SettingsDetailActionChange(new SettingsChangeRequestNameProject(text, project.Existing),
                            project.Existing is not null))));
                    break;
            }
        }
        if (controls.Children.Count > 0)
            card.Content = controls;
        return card;
    }

    private static StackPanel Entry(SettingsDetailControlSecretEntry entry, string label, Func<SettingsDetailAction, Task> perform)
    {
        var panel = new StackPanel { Orientation = Orientation.Horizontal, Spacing = DesignTokens.GapRelated };
        var button = new Button { Content = entry.Label, IsEnabled = false };
        AutomationProperties.SetName(button, $"{entry.Label} · {label}");
        var field = new PasswordBox { PlaceholderText = entry.Placeholder, MinWidth = 240 };
        AutomationProperties.SetName(field, label);
        field.PasswordChanged += (_, _) => button.IsEnabled = !string.IsNullOrWhiteSpace(field.Password);
        field.Unloaded += (_, _) => field.Password = "";
        field.KeyDown += async (_, e) =>
        {
            if (e.Key == VirtualKey.Enter && button.IsEnabled)
            {
                e.Handled = true;
                await Send();
            }
        };
        panel.Children.Add(field);
        button.Click += async (_, _) => await Send();
        panel.Children.Add(button);
        return panel;

        async Task Send()
        {
            var text = field.Password.Trim();
            if (text.Length == 0)
                return;
            field.Password = "";
            await perform(new SettingsDetailActionChange(new SettingsChangeRequestEnter(entry.Purpose, text), false));
        }
    }

    private static StackPanel TextEntry(string title, string label, string name, string placeholder, Func<string, Task> submit)
    {
        var panel = new StackPanel { Orientation = Orientation.Horizontal, Spacing = DesignTokens.GapRelated };
        var button = new Button { Content = title, IsEnabled = false };
        AutomationProperties.SetName(button, $"{title} · {label}");
        var field = new TextBox { Text = name, PlaceholderText = placeholder, MinWidth = 240 };
        AutomationProperties.SetName(field, label);
        field.TextChanged += (_, _) => button.IsEnabled = field.Text.Trim() is { Length: > 0 } typed && typed != name;
        field.KeyDown += async (_, e) =>
        {
            if (e.Key == VirtualKey.Enter && button.IsEnabled)
            {
                e.Handled = true;
                await Send();
            }
        };
        button.Click += async (_, _) => await Send();
        panel.Children.Add(field);
        panel.Children.Add(button);
        return panel;

        Task Send() => submit(field.Text.Trim());
    }

    private static void AddUserPath(string directory)
    {
        if (!Path.IsPathFullyQualified(directory) || directory.Contains(';') ||
            !File.Exists(Path.Combine(directory, "ibis.exe")))
            throw new IOException();
        using var key = Registry.CurrentUser.CreateSubKey("Environment") ?? throw new IOException();
        var saved = key.GetValue("Path", null, RegistryValueOptions.DoNotExpandEnvironmentNames);
        if (saved is not null && saved is not string)
            throw new IOException();
        string path = (string?)saved ?? "";
        char[] separators = [Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar];
        if (path.Split(';', StringSplitOptions.RemoveEmptyEntries).Any(entry =>
            Environment.ExpandEnvironmentVariables(entry.Trim().Trim('"')).TrimEnd(separators)
                .Equals(directory.TrimEnd(separators), StringComparison.OrdinalIgnoreCase)))
            return;
        var kind = saved is null ? RegistryValueKind.ExpandString : key.GetValueKind("Path");
        key.SetValue("Path", path.TrimEnd(';') is { Length: > 0 } old ? $"{old};{directory}" : directory, kind);
        SendMessageTimeout(new nint(0xffff), 0x001a, 0, "Environment", 2, 1000, out _);
    }

    [DllImport("user32.dll", EntryPoint = "SendMessageTimeoutW", CharSet = CharSet.Unicode)]
    private static extern nint SendMessageTimeout(nint window, uint message, nint wParam, string lParam,
        uint flags, uint timeout, out nint result);

    private static string DetailError(Exception error) =>
        error is PickerRequestException refusal ? refusal.Error.Text : Text("requestFailed");
}
