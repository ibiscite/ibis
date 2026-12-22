namespace IbisPicker;

internal static class ReaderShare
{
    internal static async Task Review(Func<bool, Task<bool>> chooseShare, Func<bool> launch)
    {
        bool failed = false;
        while (await chooseShare(failed))
        {
            if (launch())
                return;
            failed = true;
        }
    }
}
