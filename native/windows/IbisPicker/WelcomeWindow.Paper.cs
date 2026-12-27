using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Documents;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Animation;

namespace IbisPicker;

public sealed partial class WelcomeWindow
{
    private readonly Dictionary<string, PickerPracticePaper> papers = [];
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

    // The preview in the dock, the practice page and its finished paper share the same typesetting.
    private StackPanel Document(OnboardingPlace place, bool sample = false, bool small = false)
    {
        bool style = !sample && State.Moment == OnboardingMomentId.Style;
        bool finished = style && place.Finished is not null && State.Output != place.Output;
        string document = Text(finished ? place.Finished! : place.Document);
        var face = new FontFamily(finished ? "Cambria" : place.Id switch
        {
            OnboardingPlaceId.Word or OnboardingPlaceId.LibreOffice => "Cambria",
            OnboardingPlaceId.Latex or OnboardingPlaceId.Markdown => "Consolas",
            OnboardingPlaceId.GoogleDocs or OnboardingPlaceId.Anywhere => "Segoe UI",
        });
        double scale = sample ? 1 : TypeScale;
        var page = Stack(small ? DesignTokens.GapRelated : DesignTokens.GapSection);
        var title = Label(document, (small ? 14 : 16) * scale);
        page.Children.Add(title);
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
            page.Children.Add(Sentence(sentences.First().Sentence!, place.Citation, face, small ? 15 : 21));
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
        if (!Still && action is WelcomeActionChoose)
        {
            var animation = ConnectedAnimationService.GetForCurrentView().GetAnimation("WelcomePage");
            animation?.TryStart(Sheet);
        }
        if (State.Cited.Length > 0 && action is not WelcomeActionStyle)
            _ = FormatPaper(++revision);
    }

    // Preformat the whole document over the engine's sample items. A late reply cannot
    // replace the sheet after a new citation, a different destination or a close.
    private async Task FormatPaper(int request)
    {
        var citations = State.Cited.Select(c => c.Items).ToArray();
        foreach (var style in Place.Styles.OrderByDescending(s => s.Output == State.Output))
        {
            if (papers.ContainsKey(style.Output))
                continue;
            try
            {
                var paper = await client!.PickerPracticePaperAsync(new(citations, style.Output), closing.Token);
                if (Rows.IsClosed || revision != request || State.Opening)
                    return;
                papers[style.Output] = paper;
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
}
