using System.Runtime.InteropServices;

namespace IbisPicker;

internal static class HighContrastEvents
{
    private const int ElementNotFound = unchecked((int)0x80070490);

    internal static Action? Subscribe(Action subscribe, Action unsubscribe)
    {
        try
        {
            subscribe();
            return unsubscribe;
        }
        catch (COMException error) when (error.HResult == ElementNotFound)
        {
            // WinRT can read high contrast even when it cannot register for changes.
            return null;
        }
    }
}
