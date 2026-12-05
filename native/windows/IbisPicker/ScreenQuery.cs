using System.Text.RegularExpressions;

namespace IbisPicker;

internal static partial class ScreenQuery
{
    private const int TitleLength = 180;

    internal static string FromText(string text)
    {
        string unwrapped = WrappedWord().Replace(text, "");
        foreach (Match match in Doi().Matches(unwrapped))
        {
            string doi = Whitespace().Replace(match.Value, "").TrimEnd('.', ';', ':');
            int unmatched = doi.Count(c => c == ')') - doi.Count(c => c == '(');
            while (unmatched > 0 && doi.EndsWith(')'))
            {
                doi = doi[..^1].TrimEnd('.', ';', ':');
                unmatched--;
            }
            if (!doi.EndsWith('/'))
                return doi;
        }

        string joined = Whitespace().Replace(unwrapped, " ").Trim();
        if (joined.Length <= TitleLength)
            return joined;

        int space = joined.LastIndexOf(' ', TitleLength);
        if (space >= TitleLength - 40)
            return joined[..space];
        int end = char.IsHighSurrogate(joined[TitleLength - 1]) ? TitleLength - 1 : TitleLength;
        return joined[..end];
    }

    [GeneratedRegex(@"(?<=\p{L})[-\u00AD][^\S\r\n]*(?:\r\n?|\n)[^\S\r\n]*(?=\p{L})")]
    private static partial Regex WrappedWord();

    [GeneratedRegex(@"\s+")]
    private static partial Regex Whitespace();

    // OCR can leave spaces around punctuation, such as "10 .0000/invented . lantern".
    [GeneratedRegex(@"\b10[^\S\r\n]*\.[^\S\r\n]*[0-9]{4,9}[^\S\r\n]*/[^\S\r\n]*[-._;()/:a-z0-9]+(?:[^\S\r\n]+[./_-][^\S\r\n]*[-._;()/:a-z0-9]+)*",
        RegexOptions.IgnoreCase | RegexOptions.CultureInvariant)]
    private static partial Regex Doi();
}
