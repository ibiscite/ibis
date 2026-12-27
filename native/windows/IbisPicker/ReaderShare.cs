namespace IbisPicker;

internal static class ReaderShare
{
    // The engine's home/save-share accepts staged packs only. Reader exports live in preview-shares.
    internal static async Task SaveCopy(string source, string destination, Func<(string Path, bool Replace)?> confirm,
        CancellationToken token)
    {
        while (true)
        {
            string temporary = Path.Combine(Path.GetDirectoryName(destination)!, Path.GetRandomFileName());
            var output = new FileStream(temporary, FileMode.CreateNew, FileAccess.Write, FileShare.None);
            bool placed = false;
            try
            {
                using (output)
                using (var input = File.OpenRead(source))
                {
                    await input.CopyToAsync(output, token);
                    output.Flush(flushToDisk: true);
                }
                token.ThrowIfCancellationRequested();
                if (confirm() is not { } target) return;
                token.ThrowIfCancellationRequested();
                // A different folder can be on another drive. Stage there and check again.
                if (target.Path != destination)
                {
                    destination = target.Path;
                    continue;
                }
                if (target.Replace) File.Replace(temporary, destination, null);
                else File.Move(temporary, destination);
                placed = true;
                return;
            }
            finally
            {
                if (!placed) File.Delete(temporary);
            }
        }
    }

    internal static async Task Review(Func<bool, Task<bool>> chooseShare, Func<bool> launch,
        CancellationToken review = default)
    {
        bool failed = false;
        while (true)
        {
            review.ThrowIfCancellationRequested();
            bool share = await chooseShare(failed);
            review.ThrowIfCancellationRequested();
            if (!share || launch()) return;
            failed = true;
        }
    }
}
