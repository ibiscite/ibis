using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using System.Runtime.InteropServices;
using Windows.ApplicationModel.DataTransfer;

namespace IbisPicker;

public sealed partial class IbisWindow
{
    internal void AddReference() => RunWhenReady(client => AddAsync(client, [], ""));

    private void PasteIntake() => RunWhenReady(async client =>
    {
        try
        {
            var data = Clipboard.GetContent();
            if (data.Contains(StandardDataFormats.StorageItems))
            {
                var files = await data.GetStorageItemsAsync();
                await AddAsync(client, files.Select(f => f.Path).Where(p => p.Length > 0).ToArray(), "");
            }
            else if (data.Contains(StandardDataFormats.Text))
            {
                var text = await data.GetTextAsync();
                await AddAsync(client, [], text);
            }
        }
        catch (OperationCanceledException) { }
        catch (COMException) { ShowProblem(SettingsDeclaration.Text("requestFailed")); }
    });

    private async Task AddAsync(PickerEngine client, string[] paths, string text, bool dropped = false)
    {
        var source = libraryGeneration;
        Task<HomeResult?> Read() => JobAsync(client, new HomeWorkLibraryChange(
            dropped ? new HomeLibraryChangeDropFiles(paths) : new HomeLibraryChangeReadIntake(Paths: paths, Text: text)));
        if (paths.Length > 0 || !string.IsNullOrWhiteSpace(text))
        {
            await AnsweredAsync(client, await Read());
            return;
        }
        Navigation.SelectedItem = LibraryItem;
        var content = new StackPanel { Spacing = DesignTokens.GapGroup };
        var dialog = ReferenceDialog(SettingsDeclaration.Text("home-add-reference"), content);
        dialog.Resources["ContentDialogMaxWidth"] = 760d;
        dialog.CloseButtonText = SettingsDeclaration.Text("home-cancel");
        dialog.DefaultButton = ContentDialogButton.Primary;
        if (overview is { } current)
            content.Children.Add(IntakeLabel(Symbol.Library, Themed.Note(current.Name)));
        var failure = ReviewText("");
        failure.Visibility = Visibility.Collapsed;
        content.Children.Add(failure);
        var input = new TextBox
        {
            PlaceholderText = SettingsDeclaration.Text("home-reference-input"), AcceptsReturn = true,
            TextWrapping = TextWrapping.Wrap, MinHeight = 112, MaxHeight = 240,
        };
        AutomationProperties.SetName(input, SettingsDeclaration.Text("home-reference-input"));
        content.Children.Add(input);
        OpenForms.Watch(input, this);
        dialog.PrimaryButtonText = SettingsDeclaration.Text("intake-review");
        dialog.IsPrimaryButtonEnabled = false;
        var selected = new List<string>();
        void Changed()
        {
            dialog.IsPrimaryButtonEnabled = selected.Count > 0 || !string.IsNullOrWhiteSpace(input.Text);
            failure.Visibility = Visibility.Collapsed;
        }
        input.TextChanged += (_, _) => Changed();
        if (libraryView is not null)
        {
            var buttons = new StackPanel { Orientation = Orientation.Horizontal, Spacing = DesignTokens.GapRelated };
            var files = new StackPanel { Spacing = DesignTokens.GapTight };
            var scroll = new ScrollViewer
            {
                Content = files, MaxHeight = 160, Visibility = Visibility.Collapsed,
                HorizontalContentAlignment = HorizontalAlignment.Stretch,
                HorizontalScrollMode = ScrollMode.Disabled, HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
                VerticalScrollMode = ScrollMode.Enabled, VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            };
            AutomationProperties.SetAutomationId(scroll, "IntakeFiles");
            content.Children.Add(buttons);
            content.Children.Add(scroll);
            var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            string removeLabel = SettingsDeclaration.Text("session-remove");
            Button? import = null;
            Task Choose(bool folder)
            {
                foreach (string path in PickIntakeFiles(folder))
                {
                    string key = Path.TrimEndingDirectorySeparator(path);
                    if (!seen.Add(key)) continue;
                    selected.Add(path);
                    var row = IntakeFileRow(path, folder, removeLabel, out var remove);
                    files.Children.Add(row);
                    scroll.Visibility = Visibility.Visible;
                    Changed();
                    remove.Click += (_, _) =>
                    {
                        int index = files.Children.IndexOf(row);
                        if (index < 0) return;
                        seen.Remove(key);
                        selected.RemoveAt(index);
                        files.Children.RemoveAt(index);
                        if (files.Children.Count == 0)
                        {
                            scroll.Visibility = Visibility.Collapsed;
                            import?.Focus(FocusState.Keyboard);
                        }
                        else if (files.Children[Math.Min(index, files.Children.Count - 1)] is Grid next &&
                                 next.Children[^1] is Button nextRemove)
                            nextRemove.Focus(FocusState.Keyboard);
                        Changed();
                    };
                }
                return Task.CompletedTask;
            }
            import = IntakeChoice(Symbol.OpenFile, "home-local-import", false);
            IntakeChoice(Symbol.Folder, "intake-folder", true);

            Button IntakeChoice(Symbol icon, string word, bool folder)
            {
                string label = SettingsDeclaration.Text(word);
                var button = AddLibraryButton(buttons, label, () => Choose(folder));
                button.Content = IntakeLabel(icon, new TextBlock { Text = label });
                AutomationProperties.SetName(button, label);
                return button;
            }
        }
        dialog.StartIn(input);
        while (!closing.IsCancellationRequested && source == libraryGeneration)
        {
            libraryDialog = dialog;
            try
            {
                if (await dialog.ShowAsync() != ContentDialogResult.Primary) return;
            }
            finally { libraryDialog = null; }
            if (source != libraryGeneration) return;
            paths = [.. selected];
            text = input.Text;
            var answer = await Read();
            if (source != libraryGeneration || await AnsweredAsync(client, answer)) return;
            // Nothing was read. What the person typed can be tried again.
            failure.Text = Problem.Title;
            failure.Visibility = Visibility.Visible;
            // The dialog says it, so the window behind it doesn't as well.
            Problem.IsOpen = false;
        }
    }

    private static StackPanel IntakeLabel(Symbol symbol, FrameworkElement title)
    {
        var label = new StackPanel { Orientation = Orientation.Horizontal, Spacing = DesignTokens.GapRelated };
        label.Children.Add(IntakeIcon(symbol));
        label.Children.Add(title);
        return label;
    }

    private static SymbolIcon IntakeIcon(Symbol symbol)
    {
        var icon = new SymbolIcon(symbol) { VerticalAlignment = VerticalAlignment.Center };
        AutomationProperties.SetAccessibilityView(icon, AccessibilityView.Raw);
        return icon;
    }

    private static Grid IntakeFileRow(string path, bool folder, string removeLabel, out Button remove)
    {
        string trimmed = Path.TrimEndingDirectorySeparator(path);
        string name = Path.GetFileName(trimmed);
        if (name.Length == 0) name = path;
        var row = new Grid { ColumnSpacing = DesignTokens.GapRelated };
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        row.Children.Add(IntakeIcon(folder ? Symbol.Folder : Symbol.Page));
        var labels = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        labels.Children.Add(new TextBlock { Text = name, TextTrimming = TextTrimming.CharacterEllipsis });
        if (Path.GetDirectoryName(trimmed) is { Length: > 0 } parent)
            labels.Children.Add(new TextBlock
            {
                Text = parent, TextTrimming = TextTrimming.CharacterEllipsis,
                Style = (Style)Application.Current.Resources["SecondaryBodyTextBlockStyle"],
            });
        ToolTipService.SetToolTip(labels, path);
        Grid.SetColumn(labels, 1);
        row.Children.Add(labels);
        remove = new Button
        {
            Content = new FontIcon { Glyph = "\uE711", FontSize = 12 },
            Style = (Style)Application.Current.Resources["SubtleButtonStyle"],
            VerticalAlignment = VerticalAlignment.Center,
        };
        AutomationProperties.SetName(remove, $"{removeLabel} · {name}");
        AutomationProperties.SetHelpText(remove, path);
        ToolTipService.SetToolTip(remove, $"{removeLabel} · {name}");
        Grid.SetColumn(remove, 2);
        row.Children.Add(remove);
        return row;
    }
}
