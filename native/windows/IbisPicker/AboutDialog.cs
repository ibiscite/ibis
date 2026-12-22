using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;

namespace IbisPicker;

/// <summary>
/// About Ibis, from Settings or the notification area: the app, its version, where to read more or report a
/// problem, and the two lines a bug report needs.
/// </summary>
internal static class AboutDialog
{
    // The engine's own addresses (Cargo's repository), as the Linux About gives them.
    private const string Website = "https://ibiscite.org";
    private const string Source = "https://github.com/ibiscite/ibis";
    private const string Releases = Source + "/releases";
    private const string Problems = Source + "/issues/new?template=bug_report.yml";

    private static string Text(string id, string? value = null) =>
        value is null ? SettingsDeclaration.Text(id) : SettingsDeclaration.Text(id, value);

    /// <summary>The version as a bug report wants it: the release, then the commit it was built from.</summary>
    internal static string VersionLine(string version, string? commit)
    {
        if (commit is null)
            return version;
        string suffix = $"+{commit}";
        return $"{(version.EndsWith(suffix, StringComparison.Ordinal) ? version[..^suffix.Length] : version)} ({commit})";
    }

    /// <summary>Plain text on the clipboard, kept there after Ibis quits.</summary>
    internal static bool CopyText(string text)
    {
        try
        {
            var data = new Windows.ApplicationModel.DataTransfer.DataPackage();
            data.SetText(text);
            Windows.ApplicationModel.DataTransfer.Clipboard.SetContent(data);
            Windows.ApplicationModel.DataTransfer.Clipboard.Flush();
            return true;
        }
        catch (Exception error) when (error is System.Runtime.InteropServices.COMException or UnauthorizedAccessException)
        {
            return false;
        }
    }

    internal static async Task ShowAsync(XamlRoot root, ElementTheme theme, string? version, string? commit,
        Func<Task<bool>> copyDiagnostics)
    {
        var icon = new Image
        {
            Source = new BitmapImage(new Uri("ms-appx:///Assets/AboutIcon.png")),
            Width = 64,
            Height = 64,
            VerticalAlignment = VerticalAlignment.Top,
        };
        AutomationProperties.SetAccessibilityView(icon, AccessibilityView.Raw);
        var secondary = (Brush)Application.Current.Resources["TextFillColorSecondaryBrush"];
        var heading = new StackPanel { Spacing = DesignTokens.GapTight };
        heading.Children.Add(new TextBlock { Text = Text("app"), Style = Style("SubtitleTextBlockStyle") });
        heading.Children.Add(new TextBlock { Text = Text("aboutMission"), TextWrapping = TextWrapping.Wrap });
        if (version is not null)
            heading.Children.Add(new TextBlock
            {
                Text = Text("aboutVersion", VersionLine(version, commit)),
                Foreground = secondary,
                IsTextSelectionEnabled = true,
                Style = Style("CaptionTextBlockStyle"),
            });
        var top = new Grid { ColumnSpacing = DesignTokens.GapSection };
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        top.ColumnDefinitions.Add(new ColumnDefinition());
        top.Children.Add(icon);
        Grid.SetColumn(heading, 1);
        top.Children.Add(heading);

        var linksHeading = new TextBlock { Text = Text("aboutLinks"), Style = Style("BodyStrongTextBlockStyle") };
        AutomationProperties.SetHeadingLevel(linksHeading, AutomationHeadingLevel.Level2);
        var links = new StackPanel();
        foreach (var (label, address) in new[]
        {
            (Text("aboutWebsite"), Website),
            (Text("aboutSource"), Source),
            (Text("whatsNew"), Releases),
            (Text("aboutProblem"), Problems),
        })
            links.Children.Add(new HyperlinkButton { Content = label, NavigateUri = new Uri(address), Padding = new Thickness(0, DesignTokens.GapTight, 0, DesignTokens.GapTight) });

        var body = new StackPanel { Spacing = DesignTokens.GapGroup, MinWidth = 360 };
        body.Children.Add(top);
        body.Children.Add(new StackPanel { Spacing = DesignTokens.GapTight, Children = { linksHeading, links } });
        body.Children.Add(new TextBlock
        {
            Text = Text("aboutFree"),
            Foreground = secondary,
            TextWrapping = TextWrapping.Wrap,
            Style = Style("CaptionTextBlockStyle"),
        });

        // What the last copy did; the buttons keep their names.
        var said = new TextBlock { TextWrapping = TextWrapping.Wrap, Visibility = Visibility.Collapsed };
        AutomationProperties.SetLiveSetting(said, AutomationLiveSetting.Polite);
        body.Children.Add(said);
        void Say(string text)
        {
            said.Text = text;
            said.Visibility = Visibility.Visible;
            Announce(said, text);
        }

        var dialog = new ContentDialog
        {
            XamlRoot = root,
            RequestedTheme = theme,
            Title = Text("about"),
            Content = body,
            CloseButtonText = Text("closeWindow"),
            DefaultButton = ContentDialogButton.Close,
            SecondaryButtonText = Text("copyDiagnostics"),
        };
        if (version is not null)
            dialog.PrimaryButtonText = Text("copyVersion");
        // Copying keeps the dialog open and says what happened under the links.
        dialog.PrimaryButtonClick += (_, args) =>
        {
            args.Cancel = true;
            if (version is null)
                return;
            Say(Text(CopyText(VersionLine(version, commit)) ? "versionCopied" : "versionCopyFailed"));
        };
        dialog.SecondaryButtonClick += async (_, args) =>
        {
            args.Cancel = true;
            var deferral = args.GetDeferral();
            try
            {
                Say(Text(await copyDiagnostics() ? "diagnosticsCopied" : "requestFailed"));
            }
            finally
            {
                deferral.Complete();
            }
        };
        await dialog.ShowAsync();
    }

    private static Style Style(string key) => (Style)Application.Current.Resources[key];

    private static void Announce(UIElement element, string text)
    {
        if (FrameworkElementAutomationPeer.FromElement(element) is { } peer)
            peer.RaiseNotificationEvent(AutomationNotificationKind.ActionCompleted,
                AutomationNotificationProcessing.ImportantMostRecent, text, "AboutCopy");
    }
}
