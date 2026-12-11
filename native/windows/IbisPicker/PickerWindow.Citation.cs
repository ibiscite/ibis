using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Documents;
using Windows.UI.Text;

namespace IbisPicker;

public sealed partial class PickerWindow
{
    private readonly MenuFlyout referencesMenu = new() { Placement = FlyoutPlacementMode.TopEdgeAlignedRight };
    private readonly Flyout detailsFlyout = new() { Placement = FlyoutPlacementMode.Top };
    private CitationDetailsEditor? editor;
    private PickerFormsRequest? requestedForms;

    private void ConfigureCitation()
    {
        TrackFlyout(referencesMenu);
        TrackFlyout(detailsFlyout);
        detailsFlyout.Opened += (_, _) => editor?.FocusLocator();
        detailsFlyout.Closed += (_, _) =>
        {
            editor = null;
            requestedForms = null;
            detailsFlyout.Content = null;
        };
        Layout.ActualThemeChanged += (_, _) =>
        {
            if (shownState is { } state)
                ShowPreview(state);
        };
    }

    private void ShowCitation(PickerState? state)
    {
        int added = state?.Citation.Count(entry => entry.Added) ?? 0;
        ReferencesButton.Visibility = added > 1 ? Visibility.Visible : Visibility.Collapsed;
        if (added > 1)
        {
            string label = state?.AddedLabel ?? "";
            ReferencesLabel.Text = label;
            AutomationProperties.SetName(ReferencesButton, label);
        }
        ShowPreview(state);
        if (state is not null)
            ShowDetailForms(state);
    }

    private void ShowPreview(PickerState? state)
    {
        // While the engine formats the highlighted row's citation, the last one stays in place.
        var (text, display, warnings) = state?.Screen switch
        {
            { Preview: { Text.Length: > 0 } rendered } =>
                (rendered.Text, rendered.Display, string.Join("\n", rendered.Warnings.Select(warning => warning.Text))),
            { PreviewPending: true, ShownPreview: { Text.Length: > 0 } shown } => (shown.Text, shown.Display, ""),
            _ => (null, null, ""),
        };
        if (state is null || text is null || display is null)
        {
            CitationPreviewButton.Visibility = Visibility.Collapsed;
            Preview.Text = "";
            ShowStatusLine();
            return;
        }

        CitationPreviewButton.Visibility = Visibility.Visible;
        ShowStatusLine();
        AutomationProperties.SetName(CitationPreviewButton, SettingsDeclaration.Text("token", text));
        ToolTipService.SetToolTip(CitationPreviewButton, warnings.Length == 0 ? text : $"{text}\n{warnings}");
        AutomationProperties.SetHelpText(CitationPreviewButton, warnings);
        ShowDisplay(Preview, display, text, singleLine: true,
            quiet: index => index < (ulong)state.Citation.Length && !state.Citation[(int)index].Added, quietBrush: ReadsAs.Foreground);
    }

    /// <summary>
    /// The engine's rich runs as text, with italics, bold, small caps, underline and superscripts kept, as the
    /// Mac draws them. Runs of a reference not yet added take the quiet brush.
    /// </summary>
    internal static void ShowDisplay(TextBlock target, DisplayTree display, string fallback, bool singleLine,
        Func<ulong, bool>? quiet = null, Microsoft.UI.Xaml.Media.Brush? quietBrush = null) =>
        ShowDisplay(target.Inlines, display, fallback, singleLine, quiet, quietBrush);

    private static void ShowDisplay(InlineCollection inlines, DisplayTree display, string fallback, bool singleLine,
        Func<ulong, bool>? quiet = null, Microsoft.UI.Xaml.Media.Brush? quietBrush = null)
    {
        inlines.Clear();
        if (!display.Nodes.Any(node => node.Content.Length > 0))
        {
            inlines.Add(new Run { Text = singleLine ? fallback.Replace('\n', ' ') : fallback });
            return;
        }
        foreach (var node in display.Nodes)
        {
            bool provisional = quiet is not null && node.Item is { } index && quiet(index);
            AppendDisplayRuns(inlines, node.Content, singleLine, provisional ? quietBrush : null);
        }
    }

    private static void AppendDisplayRuns(InlineCollection inlines, IEnumerable<DisplayRun> parts, bool singleLine,
        Microsoft.UI.Xaml.Media.Brush? brush = null)
    {
        foreach (var part in parts)
        {
            string[] lines = singleLine ? [part.Text.Replace('\n', ' ')] : part.Text.Split('\n');
            for (int line = 0; line < lines.Length; line++)
            {
                if (line > 0)
                    inlines.Add(new LineBreak());
                var run = new Run { Text = lines[line] };
                if (brush is not null)
                    run.Foreground = brush;
                if (part.Bold == true)
                    run.FontWeight = Microsoft.UI.Text.FontWeights.Bold;
                if (part.Italic == true)
                    run.FontStyle = FontStyle.Italic;
                if (part.Underline == true)
                    run.TextDecorations = TextDecorations.Underline;
                if (part.SmallCaps == true)
                    Typography.SetCapitals(run, FontCapitals.SmallCaps);
                if (part.Script is Script.Superscript or Script.Subscript)
                    Typography.SetVariants(run, part.Script == Script.Superscript ? FontVariants.Superscript : FontVariants.Subscript);
                inlines.Add(run);
            }
        }
    }

    private void CitationPreviewClicked(object sender, RoutedEventArgs args)
    {
        if (shownState?.Citation.Length > 1)
            OpenReferences(CitationPreviewButton);
        else
            EditDetails();
    }

    private void ReferencesClicked(object sender, RoutedEventArgs args) => OpenReferences(ReferencesButton);

    private void OpenReferences(FrameworkElement anchor)
    {
        if (InputPending || shownState is not { Citation: { Length: > 1 } entries })
            return;

        referencesMenu.Items.Clear();
        for (int index = 0; index < entries.Length; index++)
        {
            var entry = entries[index];
            string title = entry.Note is { } note ? $"{entry.Row.Title} · {note}" : entry.Row.Title;
            var menu = new MenuFlyoutSubItem { Text = title };
            if (entry.Added)
                menu.Icon = new SymbolIcon(Symbol.Accept);
            var item = entry.Row.Id;
            menu.Items.Add(MenuItem(SettingsDeclaration.Text("editPage"), () => EditDetails(item)));
            if (entry.Added)
            {
                if (index > 0)
                    menu.Items.Add(MenuItem(SettingsDeclaration.Text("moveEarlier"), () => SubmitAct(new PickerIntentReorder(item, -1))));
                if (index < entries.Length - 1 && entries[index + 1].Added)
                    menu.Items.Add(MenuItem(SettingsDeclaration.Text("moveLater"), () => SubmitAct(new PickerIntentReorder(item, 1))));
                menu.Items.Add(new MenuFlyoutSeparator());
                menu.Items.Add(MenuItem(SettingsDeclaration.Text("remove"), () => SubmitAct(new PickerIntentRemove(item))));
            }
            referencesMenu.Items.Add(menu);
        }

        var commands = new[] { PickerActionId.KeepOrder, PickerActionId.Undo, PickerActionId.Redo }.Where(CanRun).ToArray();
        if (commands.Length > 0)
            referencesMenu.Items.Add(new MenuFlyoutSeparator());
        foreach (var id in commands)
        {
            if (Action(id) is { } action)
                referencesMenu.Items.Add(CommandItem(action));
        }
        referencesMenu.ShowAt(anchor);
    }

    private void EditDetails(ItemRef? item = null)
    {
        if (InputPending || shownState is not { } state || catalog is null)
            return;
        ClosePeek();
        var entry = item is null ? state.Citation.LastOrDefault() : state.Citation.FirstOrDefault(entry => entry.Row.Id == item);
        if (entry is null)
            return;

        var id = entry.Row.Id;
        editor = new CitationDetailsEditor(entry, catalog.Locators, details =>
        {
            bool provisional = shownState?.Citation.Any(entry => entry.Row.Id == id && !entry.Added) == true;
            SubmitAct(new PickerIntentDetails(details, id), clearSearch: provisional);
        }, detailsFlyout.Hide);
        editor.Content.PreviewKeyDown += (_, args) =>
        {
            if (PickerKeys.Pressed(args.Key, args.KeyStatus.ScanCode) is { } key &&
                PickerKeys.Has(Action(PickerActionId.Page)?.Keys, key))
            {
                args.Handled = true;
                detailsFlyout.Hide();
            }
        };
        detailsFlyout.Content = editor.Content;
        detailsFlyout.ShowAt(CitationPreviewButton.Visibility == Visibility.Visible ? CitationPreviewButton : FormatChooser);
        ShowDetailForms(state);
    }

    private void ShowDetailForms(PickerState state)
    {
        if (editor is not { } editing || catalog is not { } choices)
            return;
        int index = Array.FindIndex(state.Citation, entry => entry.Row.Id == editing.Item);
        if (index < 0)
        {
            detailsFlyout.Hide();
            return;
        }

        var current = state.Citation[index].Details.Form ?? CitationForm.Normal;
        if (state.Screen.Preview is not { Ticket.Length: > 0 } rendered || state.Forms.Length < 2)
        {
            requestedForms = null;
            // An invalid form can prevent the engine from issuing a ticket for examples.
            // Its edit fix can still return this reference to the format's default form.
            editing.ShowForms(state.Screen.Notice?.Status is { Cause: PickerProblemKind.InvalidCitation, Fix: PickerFix.EditCitation } problem &&
                problem.Item == editing.Item && state.Forms.Contains(CitationForm.Normal)
                ? choices.Forms.Where(option => option.Form == current || option.Form == CitationForm.Normal).ToArray()
                : []);
            return;
        }

        var request = new PickerFormsRequest(rendered.ContentHash, (ulong)index, rendered.Ticket);
        if (requestedForms == request)
            return;
        requestedForms = request;
        Enqueue(async engine =>
        {
            if (editor != editing || requestedForms != request)
                return;

            FormOption[] examples;
            try
            {
                examples = (await engine.FormsAsync(request, closing.Token)).Forms;
            }
            catch (PickerRequestException)
            {
                // The form menu depends on an example for this entry in this preview.
                examples = [];
            }
            if (editor != editing || requestedForms != request || closing.IsCancellationRequested)
                return;

            editing.ShowForms(choices.Forms.Where(option => state.Forms.Contains(option.Form) &&
                (option.Form == current || examples.Any(example => example.Form == option.Form &&
                    example.Reason is null && !string.IsNullOrEmpty(example.Example)))).ToArray());
        });
    }
}
