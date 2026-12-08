using System.Runtime.InteropServices;

namespace IbisPicker;

/// <summary>
/// The shortcut that opens Ibis from any app, in the engine's grammar
/// (<c>Control+Shift+y</c>), and the hotkey Windows registers for it.
/// </summary>
internal static class OpeningShortcut
{
    internal const string Default = "Control+Shift+y";

    private const uint Alt = 0x1;
    private const uint Control = 0x2;
    private const uint Shift = 0x4;
    private const uint NoRepeat = 0x4000;

    /// <summary>The modifiers and virtual key RegisterHotKey takes, or null when Windows has no hotkey for it.</summary>
    internal static (uint Modifiers, uint Key)? Hotkey(string binding)
    {
        var (modifierNames, name) = Split(binding);
        uint modifiers = NoRepeat;
        foreach (string modifier in modifierNames.Split('+', StringSplitOptions.RemoveEmptyEntries))
        {
            uint? flag = modifier.ToLowerInvariant() switch
            {
                "control" or "ctrl" => Control,
                "alt" => Alt,
                "shift" => Shift,
                // Windows keeps the Windows key for itself, as the engine does.
                _ => null,
            };
            if (flag is not { } value)
                return null;
            modifiers |= value;
        }

        uint? key = name switch
        {
            { Length: 1 } when char.IsAsciiLetter(name[0]) => char.ToUpperInvariant(name[0]),
            { Length: 1 } when char.IsAsciiDigit(name[0]) => name[0],
            _ when name.Length is 2 or 3 && name[0] is 'F' or 'f' && int.TryParse(name[1..], out int number) && number is >= 1 and <= 24
                => (uint)(0x6F + number),
            "Space" => 0x20,
            "Backspace" => 0x08,
            "Delete" => 0x2E,
            "Home" => 0x24,
            "End" => 0x23,
            "PageUp" => 0x21,
            "PageDown" => 0x22,
            "Left" => 0x25,
            "Up" => 0x26,
            "Right" => 0x27,
            "Down" => 0x28,
            { Length: 1 } => Symbol(name[0], ref modifiers),
            _ => null,
        };
        return key is { } code ? (modifiers, code) : null;
    }

    /// <summary>The opening shortcut as Windows writes it, such as Ctrl+Shift+Y, as picker keys are shown.</summary>
    internal static string Shown(string binding)
    {
        var (modifierNames, key) = Split(binding);
        KeyModifier[] modifiers = modifierNames.Split('+', StringSplitOptions.RemoveEmptyEntries)
            .Select(modifier => modifier.ToLowerInvariant() switch
            {
                "control" or "ctrl" => KeyModifier.Control,
                "alt" => KeyModifier.Alt,
                "shift" => KeyModifier.Shift,
                _ => KeyModifier.Command,
            })
            .ToArray();
        return PickerKeys.Shown(new PickerKeyChord(key, modifiers));
    }

    /// <summary>Why Ibis will not take this shortcut, as a word id, or null when it may try.</summary>
    internal static string? Refusal(string binding, IEnumerable<string> pickerKeys)
    {
        if (Hotkey(binding) is not { } hotkey)
            return "shortcutInvalid";
        if ((hotkey.Modifiers & (Control | Alt)) == 0)
            return "shortcutNeedsCtrlOrAlt";
        // Ctrl+Alt with a typing key is AltGr on many layouts.
        if ((hotkey.Modifiers & (Control | Alt)) == (Control | Alt) && Split(binding).Key.Length == 1)
            return "shortcutAltGr";
        // A global hotkey would take the key before the picker sees it.
        if (pickerKeys.Any(key => Same(key, binding)))
            return "shortcutReserved";
        return null;
    }

    internal static bool Same(string? left, string? right) =>
        left is not null && right is not null && string.Equals(left, right, StringComparison.OrdinalIgnoreCase);

    /// <summary>The key that types a symbol, adding Shift when the layout needs it; null when it takes more.</summary>
    private static uint? Symbol(char symbol, ref uint modifiers)
    {
        short scan = VkKeyScanW(symbol);
        if (scan == -1)
            return null;
        int state = (scan >> 8) & 0xFF;
        if ((state & ~1) != 0)
            return null;
        if ((state & 1) != 0)
            modifiers |= Shift;
        return (uint)(scan & 0xFF);
    }

    /// <summary>The modifiers and the key of a binding; <c>Control++</c> is Control and the plus key.</summary>
    private static (string Modifiers, string Key) Split(string binding)
    {
        if (binding == "+")
            return ("", "+");
        if (binding.EndsWith("++", StringComparison.Ordinal))
            return (binding[..^2], "+");
        int at = binding.LastIndexOf('+');
        return at < 0 ? ("", binding) : (binding[..at], binding[(at + 1)..]);
    }

    [DllImport("user32.dll", ExactSpelling = true, CharSet = CharSet.Unicode)]
    private static extern short VkKeyScanW(char character);
}
