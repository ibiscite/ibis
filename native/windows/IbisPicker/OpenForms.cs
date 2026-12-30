using System.Runtime.CompilerServices;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace IbisPicker;

/// <summary>Words typed in a form are nowhere else, so Ibis stays open over them.</summary>
internal static class OpenForms
{
    private sealed record Typed(Window Window, InfoBar Reason);

    // A form that closed no longer counts: it can be shown again with the same words.
    private static readonly ConditionalWeakTable<ContentDialog, Typed> typed = [];

    /// <summary>Counts what a person types in a form's field. Call it once the field holds its first text.</summary>
    internal static void Watch(TextBox box, Window window)
    {
        // The first text raises TextChanged too, and a field turns every line end into \r.
        string first = Lines(box.Text);
        box.TextChanged += (_, _) =>
        {
            if (Lines(box.Text) == first) return;
            DependencyObject? part = box;
            while (part is not null and not ContentDialog) part = VisualTreeHelper.GetParent(part);
            if (part is ContentDialog dialog && !typed.TryGetValue(dialog, out _))
                typed.Add(dialog, new(window, new()
                {
                    Severity = InfoBarSeverity.Warning, IsClosable = false, Message = SettingsDeclaration.Text("home-form-open"),
                }));
        };
    }

    private static string Lines(string text) => text.ReplaceLineEndings("\r");

    /// <summary>Brings a form with typed words to the front, says in it what to do, and tells whether there was one.</summary>
    /// <param name="only">Looks at the forms of this window alone.</param>
    internal static bool Hold(Window? only = null)
    {
        foreach (var (dialog, form) in typed)
        {
            if (only is not null && only != form.Window || dialog.XamlRoot is not { } root ||
                !VisualTreeHelper.GetOpenPopupsForXamlRoot(root).Any(popup => popup.Child == dialog)) continue;
            // A form that is drawn again loses the line.
            if (dialog.Content is ScrollViewer { Content: Panel fields } && !fields.Children.Contains(form.Reason))
                fields.Children.Insert(0, form.Reason);
            form.Reason.IsOpen = true;
            form.Reason.StartBringIntoView();
            form.Window.AppWindow.Show();
            form.Window.Activate();
            return true;
        }
        return false;
    }
}
