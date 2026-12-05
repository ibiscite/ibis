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
        if (shownState is not { FormatScope: { } scope } state || catalog is not { } choices)
            return;

        previewedFormat = null;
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
            AddFormatChoices(once.Items, choices.Formats, state, remembering: false);
            items.Add(once);
            items.Add(new MenuFlyoutSeparator());
            items.Add(MenuHeading(SettingsDeclaration.Text("formatRememberFor", owner)));
            AddFormatChoices(items, choices.Formats, state, remembering: true);
        }
        else
        {
            if (items.Count > 0)
                items.Add(new MenuFlyoutSeparator());
            items.Add(MenuHeading(onceLabel));
            AddFormatChoices(items, choices.Formats, state, remembering: false);
        }
    }

    private void AddFormatChoices(IList<MenuFlyoutItemBase> items, PickerFormat[] choices, PickerState state, bool remembering)
    {
        string? group = null;
        foreach (var choice in choices)
        {
            // Share presets copy once and are never remembered.
            if (remembering && choice.OnceOnly)
                continue;
            if (choice.Group != group)
            {
                group = choice.Group;
                items.Add(MenuHeading(group));
            }
            var item = new RadioMenuFlyoutItem
            {
                Text = choice.Name,
                GroupName = remembering ? "RememberedFormats" : "OneCitationFormats",
                IsChecked = choice.Id == state.Format && (remembering ? !state.FormatHeld : state.FormatHeld || state.Screen.FormatOwner is null),
            };
            item.PointerEntered += (_, _) => PreviewFormat(choice.Id);
            item.GotFocus += (_, _) => PreviewFormat(choice.Id);
            RunAfterMenu(item, () =>
            {
                if (remembering)
                    ChangeSavedFormat(new PickerChangeFormatRequestRemember(state.FormatScope!, choice.Id));
                else
                    SubmitAct(new PickerIntentUseFormat(choice.Id));
            });
            items.Add(item);
        }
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
