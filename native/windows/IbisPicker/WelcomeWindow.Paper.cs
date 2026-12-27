using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Documents;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Animation;

namespace IbisPicker;

public sealed partial class WelcomeWindow
{
    private readonly Dictionary<string, PickerPracticePaper> papers = [];
    // The engine accepts two pending requests. Keep one available for
    // navigation while the example is being formatted in several styles.
    private readonly SemaphoreSlim formatting = new(1);
    private int revision;

    private static StackPanel Stack(double spacing, params UIElement[] children)
    {
        var stack = new StackPanel { Spacing = spacing };
        foreach (var child in children)
            stack.Children.Add(child);
        return stack;
    }

    private TextBlock Quiet(string text) => new() { Style = Look("WelcomeQuiet"), Text = text };

    private static TextBlock Label(string text, double size = 16) => new()
    {
        Text = text, TextWrapping = TextWrapping.Wrap, FontWeight = FontWeights.SemiBold, FontSize = size,
    };

    private TextBlock Sentence(string sentence, string? citation, FontFamily face, double size)
    {
        var text = (TextBlock)((DataTemplate)Layout.Resources["WelcomeSentence"]).LoadContent();
        text.FontFamily = face;
        text.FontSize = size;
        var words = Text(sentence).Split("{IBIS_VALUE}");
        string[] parts = citation is null ? [words[0].TrimEnd('\u2068'), "\u2502", ""] : [words[0], citation, words[^1]];
        foreach (var (run, part) in text.Inlines.OfType<Run>().Zip(parts))
            run.Text = part;
        AutomationProperties.SetName(text, citation is null ? parts[0] : string.Concat(parts));
        return text;
    }

    // The sample is already complete and available to automation. Fade in only the
    // citation's ink once, without a picker turn, focus change or announcement.
    private static void LandSample(object sender, RoutedEventArgs args)
    {
        var sentence = (TextBlock)sender;
        sentence.Loaded -= LandSample;
        if (sentence.Foreground is not SolidColorBrush ink || new Windows.UI.ViewManagement.AccessibilitySettings().HighContrast)
            return;
        var citation = sentence.Inlines.OfType<Run>().ElementAt(1);
        var brush = new SolidColorBrush(ink.Color);
        citation.Foreground = brush;
        var fade = new ColorAnimation
        {
            From = ink.Color with { A = 0 }, To = ink.Color,
            Duration = new Duration(TimeSpan.FromMilliseconds(220)),
        };
        Storyboard.SetTarget(fade, brush);
        Storyboard.SetTargetProperty(fade, "Color");
        var landing = new Storyboard { Children = { fade } };
        landing.Completed += (_, _) => citation.ClearValue(TextElement.ForegroundProperty);
        landing.Begin();
    }

    private StackPanel Document(OnboardingPlace place, bool sample = false, bool small = false, bool land = false)
    {
        bool style = !sample && State.Moment == OnboardingMomentId.Style;
        bool finished = style && place.Finished is not null && State.Output != place.Output;
        string document = Text(finished ? place.Finished! : place.Document);
        var face = finished ? new FontFamily("Cambria") : place.Id switch
        {
            OnboardingPlaceId.Word or OnboardingPlaceId.LibreOffice => new FontFamily("Cambria"),
            OnboardingPlaceId.Latex or OnboardingPlaceId.Markdown => new FontFamily("Consolas"),
            OnboardingPlaceId.GoogleDocs or OnboardingPlaceId.Anywhere => Line.FontFamily,
        };
        double scale = TypeScale;
        var page = Stack(small ? DesignTokens.GapRelated : DesignTokens.GapSection);
        var title = Label(document, (small ? 14 : 16) * scale);
        var app = Quiet(Text(place.Title));
        app.FontSize = (small ? 12 : 14) * scale;
        app.TextAlignment = TextAlignment.End;
        app.VerticalAlignment = VerticalAlignment.Center;
        var header = new Grid { ColumnSpacing = DesignTokens.GapRelated };
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(3, GridUnitType.Star) });
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(2, GridUnitType.Star) });
        Grid.SetColumn(app, 1);
        header.Children.Add(title);
        header.Children.Add(app);
        page.Children.Add(header);
        var mail = Words.Opening.Mail;
        if (!finished && place.Id == OnboardingPlaceId.Anywhere)
        {
            page.Children.Add(Quiet($"{Text(mail.To)}   {Text(mail.People)}\n{Text(mail.Subject)}   {Text(mail.Topic)}"));
        }
        else
        {
            var heading = Label(Text(Words.Opening.Heading), (small ? 18 : 26) * scale);
            heading.FontFamily = face;
            page.Children.Add(heading);
        }
        var sentences = Words.Moments.Where(m => m.Sentence is not null);
        if (sample)
        {
            var sampleLine = Sentence(sentences.First().Sentence!, place.Citation, face, (small ? 15 : 21) * scale);
            AutomationProperties.SetAutomationId(sampleLine, "SampleSentence");
            if (land)
                sampleLine.Loaded += LandSample;
            page.Children.Add(sampleLine);
            return page;
        }
        papers.TryGetValue(State.Output, out var paper);
        foreach (var entry in sentences)
        {
            int index = Array.FindIndex(State.Cited, c => c.Moment == entry.Id);
            if (index < 0 && entry.Id != State.Moment)
                continue;
            string? citation = null;
            if (index >= 0)
            {
                var cited = State.Cited[index];
                citation = paper?.Citations.ElementAtOrDefault(index) ?? (cited.Output == State.Output ? cited.Text : null);
            }
            var sentence = Sentence(entry.Sentence!, citation, face, (small ? 15 : 20) * scale);
            AutomationProperties.SetAutomationId(sentence, $"Sentence{entry.Id}");
            page.Children.Add(sentence);
        }
        if (style && paper is { References.Length: > 0 })
        {
            var heading = Label(Text(Words.References), 18 * scale);
            heading.FontFamily = face;
            page.Children.Add(heading);
            foreach (var (index, entry) in paper.References.Index())
            {
                var paragraph = new TextBlock { FontFamily = face, FontSize = 16 * scale, TextWrapping = TextWrapping.Wrap };
                AutomationProperties.SetAutomationId(paragraph, $"Reference{index}");
                PickerWindow.AppendDisplayRuns(paragraph.Inlines, entry.Margin, singleLine: false);
                if (entry.Margin.Length != 0)
                    paragraph.Inlines.Add(new Run { Text = "  " });
                PickerWindow.AppendDisplayRuns(paragraph.Inlines, entry.Content, singleLine: false);
                page.Children.Add(paragraph);
            }
        }
        return page;
    }

    private void DrawPaper(WelcomeAction action)
    {
        if (action is WelcomeActionLand or WelcomeActionChoose)
        {
            revision++;
            papers.Clear();
        }
        bool beside = Setup.Visibility == Visibility.Visible;
        Sheet.MinHeight = beside ? 0 : 330;
        Sheet.Child = Document(Place, sample: beside && State.Cited.Length == 0, small: beside);
        if (State.Cited.Length > 0 && action is not WelcomeActionStyle)
            _ = FormatPaper(++revision);
    }

    // Preformat the whole document over the engine's sample items. A late reply cannot
    // replace the sheet after a new citation, a different destination or a close.
    private async Task FormatPaper(int request)
    {
        await formatting.WaitAsync();
        try
        {
            if (Rows.IsClosed || revision != request || State.Opening)
                return;
            var citations = State.Cited.Select(c => c.Items).ToArray();
            foreach (var style in Place.Styles.OrderByDescending(s => s.Output == State.Output))
            {
                if (papers.ContainsKey(style.Output))
                    continue;
                try
                {
                    if (Rows.IsClosed || revision != request || State.Opening || client is not { } engine)
                        return;
                    var paper = await engine.PickerPracticePaperAsync(new(citations, style.Output), closing.Token);
                    if (Rows.IsClosed || revision != request || State.Opening)
                        return;
                    papers[style.Output] = paper;
                    foreach (var item in Styles.Items.OfType<ComboBoxItem>().Where(item => (string)item.Tag == style.Output))
                        item.IsEnabled = true;
                    if (State.Output == style.Output)
                        Sheet.Child = Document(Place, small: Setup.Visibility == Visibility.Visible);
                }
                catch (Exception error) when (PickerWindow.IsEngineError(error))
                {
                    if (Rows.IsClosed || revision != request)
                        return;
                    Rows.ShowProblem(error is PickerRequestException refusal ? refusal.Error.Text : Text("requestFailed"));
                }
            }
        }
        finally
        {
            formatting.Release();
        }
    }
}
