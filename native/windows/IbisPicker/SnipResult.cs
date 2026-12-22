namespace IbisPicker;

internal static class SnipResult
{
    // Only a matching cancellation is silent. Never redeem a stale or unsolicited token.
    internal static string? Token(IDictionary<string, object>? values, string request)
    {
        if (values is null || !values.TryGetValue("x-request-correlation-id", out var id) ||
            !request.Equals(id) || !values.TryGetValue("code", out var status))
            throw new InvalidDataException();
        return status switch
        {
            499 => null,
            200 when values.TryGetValue("file-access-token", out var token) &&
                token is string text && !string.IsNullOrWhiteSpace(text) => text,
            _ => throw new InvalidDataException(),
        };
    }
}
