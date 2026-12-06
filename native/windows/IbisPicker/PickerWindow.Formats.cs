using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace IbisPicker;

public sealed partial class PickerWindow
{
    private bool changingFormat;
    // The menu's first row shows how the highlighted style writes this citation.
    private MenuFlyoutItem? formatPreview;
    private string? previewedFormat;

    private void ConfigureFormats()
    {
        TrackFlyout(FormatMenu);
        FormatMenu.Opening += (_, _) => BuildFormatMenu();
    }

    private void ShowFormat(PickerState state)
    {
        FormatLabel.Text = state.Screen.FormatName;
        FormatChooser.IsEnabled = !changingFormat && state.FormatScope is not null && state.Screen.Action(PickerActionId.Format).Enabled;
        ToolTipService.SetToolTip(FormatChooser, state.Screen.FormatContext);
        AutomationProperties.SetName(FormatChooser, state.Screen.FormatAccessibilityLabel);
        AutomationProperties.SetHelpText(FormatChooser, state.Screen.FormatContext ?? "");
        AutomationProperties.SetAcceleratorKey(FormatChooser, PickerKeys.Shown(state.Screen.Action(PickerActionId.Format)) ?? "");
    }

    private void BuildFormatMenu()
    {
        var items = FormatMenu.Items;
        items.Clear();
        if (shownState is not { FormatScope: { } scope, FormatChoices: { } ranked } state || catalog is not { } choices)
            return;

        previewedFormat = null;
        if (CanRun(PickerActionId.WhyFormat))
            items.Add(MenuItem(state.Screen.Action(PickerActionId.WhyFormat).Label, ExplainFormat));
        formatPreview = new MenuFlyoutItem { Text = SettingsDeclaration.Text("formatPreview"), IsEnabled = false };
        AutomationProperties.SetLiveSetting(formatPreview, Microsoft.UI.Xaml.Automation.Peers.AutomationLiveSetting.Polite);
        items.Add(formatPreview);
        items.Add(new MenuFlyoutSeparator());
        if (state.Screen.FormatContext is { } context)
            items.Add(MenuHeading(context));
        if (state.FormatHeld)
        {
            string usual = choices.Formats.FirstOrDefault(format => format.Id == scope.Format)?.Name ?? SettingsDeclaration.Text("formatDefault");
            items.Add(MenuItem(SettingsDeclaration.Text("formatLibraryUsual", usual), () => SubmitAct(new PickerIntentUseFormat())));
        }
        if (state.Screen.RememberedFormatOwner is { } remembered)
        {
            var forget = MenuItem(SettingsDeclaration.Text("formatForget", remembered),
                () => ChangeSavedFormat(new PickerChangeFormatRequestForget(scope)));
            if (choices.Formats.FirstOrDefault(format => format.Id == scope.UsualFormat) is { } usual)
                ToolTipService.SetToolTip(forget, SettingsDeclaration.Text("formatLibraryUsual", usual.Name));
            items.Add(forget);
        }

        string onceLabel = SettingsDeclaration.Text("formatForOne");
        if (scope.Project is null && state.Screen.FormatOwner is { } owner)
        {
            var once = new MenuFlyoutSubItem { Text = onceLabel };
            AddFormatChoices(once.Items, choices.Formats, ranked, state, remembering: false);
            items.Add(once);
            items.Add(new MenuFlyoutSeparator());
            items.Add(MenuHeading(SettingsDeclaration.Text("formatRememberFor", owner)));
            AddFormatChoices(items, choices.Formats, ranked, state, remembering: true);
        }
        else
        {
            if (items.Count > 0)
                items.Add(new MenuFlyoutSeparator());
            items.Add(MenuHeading(onceLabel));
            AddFormatChoices(items, choices.Formats, ranked, state, remembering: false);
        }
    }

    private void AddFormatChoices(IList<MenuFlyoutItemBase> items, PickerFormat[] choices, PickerFormatChoices ranked,
        PickerState state, bool remembering)
    {
        if (choices.FirstOrDefault(choice => choice.Id == ranked.Suggested) is { } suggested)
        {
            items.Add(MenuHeading(ranked.SuggestedLabel));
            items.Add(FormatOption(suggested, state, remembering));
        }
        if (ranked.Recent.Length > 0)
        {
            items.Add(MenuHeading(ranked.RecentLabel));
            foreach (var id in ranked.Recent)
                if (choices.FirstOrDefault(choice => choice.Id == id) is { } recent)
                    items.Add(FormatOption(recent, state, remembering));
        }
        var more = new MenuFlyoutSubItem { Text = ranked.MoreLabel };
        string? group = null;
        foreach (var choice in choices)
        {
            if (choice.Group != group)
            {
                group = choice.Group;
                more.Items.Add(MenuHeading(group));
            }
            more.Items.Add(FormatOption(choice, state, remembering));
        }
        items.Add(more);
    }

    private RadioMenuFlyoutItem FormatOption(PickerFormat choice, PickerState state, bool remembering)
    {
        bool remember = remembering && !choice.OnceOnly;
        var item = new RadioMenuFlyoutItem
        {
            Text = choice.Name,
            GroupName = remember ? "RememberedFormats" : "OneCitationFormats",
            IsChecked = choice.Id == state.Format && (remember ? !state.FormatHeld : state.FormatHeld || state.Screen.FormatOwner is null),
        };
        item.PointerEntered += (_, _) => PreviewFormat(choice.Id);
        item.GotFocus += (_, _) => PreviewFormat(choice.Id);
        RunAfterMenu(item, () =>
        {
            if (remember)
                ChangeSavedFormat(new PickerChangeFormatRequestRemember(state.FormatScope!, choice.Id));
            else
                SubmitAct(new PickerIntentUseFormat(choice.Id));
        });
        return item;
    }

    private void PreviewFormat(string id)
    {
        if (previewedFormat == id || formatPreview is not { } row || shownState is not { } state)
            return;
        previewedFormat = id;
        row.Text = SettingsDeclaration.Text("formatPreview");
        ulong revision = state.Revision;
        Enqueue(async engine =>
        {
            string? text;
            try
            {
                text = await engine.PreviewFormatAsync(new PickerFormatPreviewRequest(id, revision), closing.Token);
            }
            catch (PickerRequestException)
            {
                text = null;
            }
            if (previewedFormat == id && formatPreview == row)
            {
                row.Text = (text ?? SettingsDeclaration.Text("formatPreviewUnavailable")).Replace('\n', ' ');
                ToolTipService.SetToolTip(row, row.Text);
            }
        });
    }

    private void ExplainFormat()
    {
        if (shownState is not { } state || !CanRun(PickerActionId.WhyFormat))
            return;
        long source = libraryRevision;
        long input = inputRevision;
        bool Current() => IsCurrent(source, input) && shownState?.Revision == state.Revision && AppWindow.IsVisible;
        Enqueue(async engine =>
        {
            if (!Current())
                return;
            var reply = await engine.WhyFormatAsync(state.Revision, closing.Token);
            if (!Current() || !active || menuOpen)
                return;

            var content = new StackPanel { Spacing = 8, Width = 320 };
            var flyout = new Flyout { Content = new ScrollViewer { Content = content, MaxHeight = 420 } };
            AddText(reply.Title, "SubtitleTextBlockStyle");
            AddText(reply.Reason);
            foreach (var option in reply.Options)
            {
                var name = AddText(option.Name, "BodyStrongTextBlockStyle");
                name.Margin = new Thickness(0, 8, 0, 0);
                AddText(option.Label, "CaptionTextBlockStyle");
                AddText(option.Text ?? SettingsDeclaration.Text("formatPreviewUnavailable")).IsTextSelectionEnabled = true;
                if (option.UseOnce is { } once)
                    AddAction(reply.UseOnceLabel, option.Name, () => SubmitAct(new PickerIntentUseFormat(once.Id)));
                if (option.MakeDefault is { } save)
                    AddAction(reply.MakeDefaultLabel, option.Name, () => ChangeSavedFormat(save));
            }
            TrackFlyout(flyout);
            flyout.ShowAt(FormatChooser);

            TextBlock AddText(string text, string style = "BodyTextBlockStyle")
            {
                var label = new TextBlock
                {
                    Text = text,
                    TextWrapping = TextWrapping.WrapWholeWords,
                    Style = (Style)Application.Current.Resources[style],
                };
                content.Children.Add(label);
                return label;
            }

            void AddAction(string label, string format, System.Action run)
            {
                var button = new Button { Content = label };
                AutomationProperties.SetName(button, $"{label} · {format}");
                button.Click += (_, _) =>
                {
                    flyout.Hide();
                    if (Current())
                        run();
                };
                content.Children.Add(button);
            }
        });
    }

    private void ChangeSavedFormat(PickerChangeFormatRequest request)
    {
        if (changingFormat || !Search.IsEnabled)
            return;

        changingFormat = true;
        FormatChooser.IsEnabled = false;
        long input = BeginInput();
        long source = libraryRevision;
        Enqueue(async engine =>
        {
            try
            {
                var state = await engine.ChangeFormatAsync(request, closing.Token);
                ApplyReply(state, source, input);
            }
            catch (PickerRequestException refusal)
            {
                await RecoverPicker(engine, source, input, refusal);
            }
            finally
            {
                changingFormat = false;
                if (shownState is { } state && !closing.IsCancellationRequested)
                    ShowFormat(state);
            }
        });
    }
}
