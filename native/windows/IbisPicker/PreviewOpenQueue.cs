namespace IbisPicker;

// The current request can be awaiting a page prompt inside the queue drain.
// Supersede it at enqueue time, even when the next drain cannot start yet.
internal sealed class PreviewOpenQueue<T> where T : class
{
    private T? pending;
    internal int Revision { get; private set; }

    internal void Enqueue(T request, bool supersedes, Action? cancelPrompt)
    {
        pending = request;
        if (supersedes)
        {
            Revision++;
            cancelPrompt?.Invoke();
        }
    }

    internal T? Take()
    {
        var request = pending;
        pending = null;
        return request;
    }
}
