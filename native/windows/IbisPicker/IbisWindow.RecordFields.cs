using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace IbisPicker;

public sealed partial class IbisWindow
{
    private Task AddRecordAsync() => RunAsync(async client =>
    {
        var generation = libraryGeneration;
        var destination = overview;
        var form = await client.HomeRecordAsync(new(client.InterfaceLanguage), closing.Token);
        if (generation != libraryGeneration) return;
        var panel = new StackPanel { Spacing = DesignTokens.GapRelated };
        var dialog = ReferenceDialog(destination is { } source ? $"{SettingsDeclaration.Text("home-add-reference")} · {source.Name}" : SettingsDeclaration.Text("home-add-reference"), panel);
        dialog.PrimaryButtonText = SettingsDeclaration.Text("picker-online-confirm-save");
        dialog.CloseButtonText = SettingsDeclaration.Text("home-cancel");
        dialog.DefaultButton = ContentDialogButton.Primary;
        var error = new InfoBar { Severity = InfoBarSeverity.Error, IsClosable = false };
        HomeResultLibraryChanged? saved = null;
        Func<RecordDraft> read = null!;
        read = Draw(form);

        dialog.PrimaryButtonClick += async (_, args) =>
        {
            var deferral = args.GetDeferral();
            args.Cancel = true;
            try
            {
                if (generation != libraryGeneration)
                {
                    ShowError(SettingsDeclaration.Text("requestFailed"));
                    return;
                }
                var change = new HomeLibraryChangeSave(read(), destination?.Destination);
                switch (await JobAsync(client, new HomeWorkLibraryChange(change)))
                {
                    case HomeResultRecordProblems problems:
                        read = Draw(problems.Form);
                        break;
                    case HomeResultLibraryChanged changed:
                        saved = changed;
                        args.Cancel = false;
                        break;
                    default:
                        ShowError(Problem.Title ?? SettingsDeclaration.Text("requestFailed"));
                        Problem.IsOpen = false;
                        break;
                }
            }
            catch (Exception ex) when (PickerWindow.IsEngineError(ex))
            {
                ShowError(ex is PickerRequestException refusal ? refusal.Error.Text : SettingsDeclaration.Text("requestFailed"));
            }
            finally { deferral.Complete(); }
        };
        await dialog.ShowAsync();
        if (saved is not null && generation == libraryGeneration)
            await LibraryChangedAsync(client, saved);

        void ShowError(string? text)
        {
            error.Message = text ?? "";
            error.IsOpen = text is not null;
        }

        Func<RecordDraft> Draw(RecordForm current)
        {
            bool opening = panel.Children.Count == 0;
            panel.Children.Clear();
            panel.Children.Add(error);
            ShowError(current.Problem);
            var type = new ComboBox
            {
                Header = SettingsDeclaration.Text("peek-type"), ItemsSource = current.Types.Select(t => t.Label).ToArray(),
                SelectedIndex = Array.FindIndex(current.Types, t => t.Id == current.ItemType),
            };
            if (current.Types.Length > 0)
                panel.Children.Add(type);
            Control? first = current.Problem is null || current.Types.Length == 0 ? null : type;
            var people = new ListView
            {
                CanDragItems = true, CanReorderItems = true, AllowDrop = true,
                SelectionMode = ListViewSelectionMode.None, MaxHeight = 360,
            };
            AutomationProperties.SetName(people, SettingsDeclaration.Text("record-people"));
            if (current.Roles.Length > 0)
            {
                Heading(SettingsDeclaration.Text("record-people"));
                panel.Children.Add(people);
                foreach (var creator in current.People)
                    AddPerson(creator);
                var add = new Button { Content = SettingsDeclaration.Text("record-add-person") };
                add.Click += (_, _) => AddPerson(null);
                panel.Children.Add(add);
            }

            var values = new Dictionary<string, TextBox>();
            foreach (bool longer in new[] { false, true })
            {
                var fields = current.Fields.Where(f => f.Visible && (f.Control == RecordControl.Multiline) == longer).ToArray();
                if (fields.Length == 0) continue;
                Heading(longer ? SettingsDeclaration.Text("record-longer") : SettingsDeclaration.Text("picker-details"));
                foreach (var field in fields)
                {
                    var box = new TextBox
                    {
                        Header = field.Label, Text = field.Value, AcceptsReturn = longer, IsSpellCheckEnabled = longer,
                        TextWrapping = longer ? TextWrapping.Wrap : TextWrapping.NoWrap, MaxHeight = 160,
                    };
                    AutomationProperties.SetAutomationId(box, "LibraryEdit-" + field.Id);
                    panel.Children.Add(box);
                    values.Add(field.Id, box);
                    Mark(panel, box, field.Problem);
                }
            }
            if (first is { } invalid)
                invalid.DispatcherQueue.TryEnqueue(() => invalid.Focus(FocusState.Programmatic));
            else if (opening && values.Values.FirstOrDefault() is { } title)
                dialog.StartIn(title);

            RecordDraft Draft() => new(type.SelectedIndex < 0 ? current.ItemType : current.Types[type.SelectedIndex].Id,
                people.Items.Cast<ListViewItem>().Select(row => ((Func<RecordPerson>)row.Tag)()).ToArray(),
                current.Fields.Select(f => new RecordValue(f.Id, values.TryGetValue(f.Id, out var box) ? box.Text : f.Value)).ToArray());

            type.SelectionChanged += async (_, _) =>
            {
                if (type.SelectedIndex < 0 || current.Types[type.SelectedIndex].Id == current.ItemType) return;
                dialog.IsEnabled = false;
                try
                {
                    var next = await client.HomeRecordAsync(new(client.InterfaceLanguage, Draft()), closing.Token);
                    read = Draw(next);
                }
                catch (Exception ex) when (PickerWindow.IsEngineError(ex))
                {
                    type.SelectedIndex = Array.FindIndex(current.Types, t => t.Id == current.ItemType);
                    ShowError(ex is PickerRequestException refusal ? refusal.Error.Text : SettingsDeclaration.Text("requestFailed"));
                }
                finally { dialog.IsEnabled = true; }
            };
            return Draft;

            void Heading(string title)
            {
                var heading = ReviewText(title);
                heading.Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"];
                panel.Children.Add(heading);
            }

            void Mark(Panel container, Control box, string? message)
            {
                if (message is null) return;
                first ??= box;
                AutomationProperties.SetHelpText(box, message);
                var text = ReviewText(message);
                text.Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"];
                container.Children.Add(text);
            }

            void AddPerson(RecordCreator? creator)
            {
                var person = creator?.Person;
                var role = new ComboBox
                {
                    Header = SettingsDeclaration.Text("record-role"), ItemsSource = current.Roles.Select(r => r.Label).ToArray(),
                    SelectedIndex = person is null ? 0 : Array.FindIndex(current.Roles, r => r.Role == person.Role),
                };
                var kind = new ComboBox
                {
                    Header = SettingsDeclaration.Text("peek-type"), ItemsSource = new[] { SettingsDeclaration.Text("record-person"), SettingsDeclaration.Text("record-organization") },
                    SelectedIndex = person?.Name is RecordNameOrganization ? 1 : 0,
                };
                var family = new TextBox { Header = SettingsDeclaration.Text("record-family"), Text = (person?.Name as RecordNamePerson)?.Family ?? "" };
                var given = new TextBox { Header = SettingsDeclaration.Text("record-given"), Text = (person?.Name as RecordNamePerson)?.Given ?? "" };
                var name = new TextBox { Header = SettingsDeclaration.Text("home-local-name"), Text = (person?.Name as RecordNameOrganization)?.Name ?? "" };
                void ShowName()
                {
                    family.Visibility = given.Visibility = kind.SelectedIndex == 0 ? Visibility.Visible : Visibility.Collapsed;
                    name.Visibility = kind.SelectedIndex == 1 ? Visibility.Visible : Visibility.Collapsed;
                }
                ShowName();
                kind.SelectionChanged += (_, _) => ShowName();
                var content = new StackPanel { Spacing = DesignTokens.GapRelated, Children = { role, kind, family, given, name } };
                Mark(content, kind.SelectedIndex == 1 ? name : family, creator?.Problem);
                var row = new ListViewItem { Content = content, HorizontalContentAlignment = HorizontalAlignment.Stretch };
                row.Tag = (Func<RecordPerson>)(() => new(
                    kind.SelectedIndex == 1 ? new RecordNameOrganization(name.Text) : new RecordNamePerson(family.Text, given.Text),
                    current.Roles[role.SelectedIndex].Role));
                var menu = new MenuFlyout();
                foreach (var (label, delta) in new[] { (SettingsDeclaration.Text("record-up"), -1), (SettingsDeclaration.Text("record-down"), 1), (SettingsDeclaration.Text("session-remove"), 0) })
                {
                    var command = new MenuFlyoutItem { Text = label };
                    command.Click += (_, _) =>
                    {
                        int index = people.Items.IndexOf(row);
                        int next = index + delta;
                        if (index < 0 || next < 0 || next >= people.Items.Count) return;
                        people.Items.RemoveAt(index);
                        if (delta == 0) return;
                        people.Items.Insert(next, row);
                        row.Focus(FocusState.Programmatic);
                    };
                    menu.Items.Add(command);
                }
                row.ContextFlyout = menu;
                var more = new Button { Content = new SymbolIcon(Symbol.More), Flyout = menu };
                AutomationProperties.SetName(more, SettingsDeclaration.Text("record-people"));
                content.Children.Add(more);
                people.Items.Add(row);
                if (creator is null)
                {
                    people.ScrollIntoView(row);
                    family.DispatcherQueue.TryEnqueue(() => family.Focus(FocusState.Programmatic));
                }
            }
        }
    });
}
