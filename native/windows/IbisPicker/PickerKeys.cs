using System.Runtime.InteropServices;
using Windows.System;
using Windows.UI.Core;

namespace IbisPicker;

/// <summary>
/// Picker keys as Windows reads and shows them. The engine owns which keys a
/// command has and which it refuses, and sends each as a chord; this only
/// names the key that was pressed, in the engine's grammar (<c>Control+Shift+c</c>).
/// </summary>
internal static class PickerKeys
{
    private const uint KeepKeyboardState = 0x4;
    private const byte Down = 0x80;

    /// <summary>The pressed key in the engine's grammar, or null for a lone modifier or a key it has no name for.</summary>
    internal static string? Pressed(VirtualKey key, uint scanCode)
    {
        bool shift = IsDown(VirtualKey.Shift);
        string? name = Name(key, scanCode, shift);
        if (name is null)
            return null;

        var parts = new List<string>(5);
        if (IsDown(VirtualKey.Control))
            parts.Add("Control");
        if (IsDown(VirtualKey.Menu))
            parts.Add("Alt");
        // A symbol already says whether Shift made it, as in the engine: Shift and = type +.
        if (shift && !IsSymbol(name))
            parts.Add("Shift");
        if (IsDown(VirtualKey.LeftWindows) || IsDown(VirtualKey.RightWindows))
            parts.Add("Command");
        parts.Add(name);
        return string.Join('+', parts);
    }

    /// <summary>A key as Windows writes it, such as Ctrl+Shift+C.</summary>
    internal static string Shown(PickerKeyChord chord)
    {
        var parts = chord.Modifiers
            .Select(modifier => modifier switch
            {
                KeyModifier.Control => "Ctrl",
                KeyModifier.Alt => "Alt",
                KeyModifier.Shift => "Shift",
                _ => "Win",
            })
            .ToList();
        string key = chord.Key;
        parts.Add(key switch
        {
            "Return" => "Enter",
            "Escape" => "Esc",
            "Delete" => "Del",
            "PageUp" => "PgUp",
            "PageDown" => "PgDn",
            _ when key.Length == 1 => key.ToUpperInvariant(),
            _ => key,
        });
        return string.Join('+', parts);
    }

    /// <summary>A chord in the engine's grammar, as <see cref="Pressed"/> writes a key, so the two compare.</summary>
    internal static string Written(PickerKeyChord chord) =>
        string.Join('+', chord.Modifiers.Select(modifier => modifier switch
        {
            KeyModifier.Control => "Control",
            KeyModifier.Alt => "Alt",
            KeyModifier.Shift => "Shift",
            _ => "Command",
        }).Append(chord.Key));

    /// <summary>Whether a pressed key, in the engine's grammar, is one of these chords.</summary>
    internal static bool Has(IEnumerable<PickerKeyChord>? keys, string pressed, StringComparison comparison = StringComparison.Ordinal) =>
        keys?.Any(key => string.Equals(Written(key), pressed, comparison)) == true;

    /// <summary>A command's primary key as Windows writes it, or null when it has none.</summary>
    internal static string? Shown(PickerAction? action) =>
        action?.Keys.FirstOrDefault() is { } primary ? Shown(primary) : null;

    /// <summary>Keys that only modify another wait for the key they modify.</summary>
    internal static bool IsModifier(VirtualKey key) => key is VirtualKey.Shift or VirtualKey.Control or VirtualKey.Menu
        or VirtualKey.LeftShift or VirtualKey.RightShift or VirtualKey.LeftControl or VirtualKey.RightControl
        or VirtualKey.LeftMenu or VirtualKey.RightMenu or VirtualKey.LeftWindows or VirtualKey.RightWindows
        or VirtualKey.CapitalLock;

    /// <summary>A Return still held from before a question opened never answers it: only a new press does.</summary>
    internal static void AnswerOnlyNewReturn(Microsoft.UI.Xaml.UIElement question) => question.PreviewKeyDown += (_, args) =>
        args.Handled |= args.Key == VirtualKey.Enter && args.KeyStatus.WasKeyDown;

    internal static bool IsDown(VirtualKey key) =>
        Microsoft.UI.Input.InputKeyboardSource.GetKeyStateForCurrentThread(key).HasFlag(CoreVirtualKeyStates.Down);

    private static string? Name(VirtualKey key, uint scanCode, bool shift)
    {
        if (IsModifier(key))
            return null;
        // Letters and digits by their key, as Windows shortcuts are, whatever the layout types.
        if (key is >= VirtualKey.A and <= VirtualKey.Z)
            return ((char)('a' + (key - VirtualKey.A))).ToString();
        // A digit key with Shift is the symbol it types, as the engine reads it: Ctrl+Shift+1 is Control+! on a US layout.
        if (key is >= VirtualKey.Number0 and <= VirtualKey.Number9)
        {
            if (shift && Typed(key, scanCode, shift) is { } symbol && IsSymbol(symbol))
                return symbol;
            return ((char)('0' + (key - VirtualKey.Number0))).ToString();
        }
        if (key is >= VirtualKey.F1 and <= VirtualKey.F24)
            return $"F{key - VirtualKey.F1 + 1}";
        string? named = key switch
        {
            VirtualKey.Enter => "Return",
            VirtualKey.Tab => "Tab",
            VirtualKey.Escape => "Escape",
            VirtualKey.Application => "Application",
            VirtualKey.Back => "Backspace",
            VirtualKey.Delete => "Delete",
            VirtualKey.Space => "Space",
            VirtualKey.Up => "Up",
            VirtualKey.Down => "Down",
            VirtualKey.Left => "Left",
            VirtualKey.Right => "Right",
            VirtualKey.Home => "Home",
            VirtualKey.End => "End",
            VirtualKey.PageUp => "PageUp",
            VirtualKey.PageDown => "PageDown",
            _ => null,
        };
        return named ?? Typed(key, scanCode, shift);
    }

    /// <summary>The ASCII symbol a key types with only Shift held, in the current layout.</summary>
    private static string? Typed(VirtualKey key, uint scanCode, bool shift)
    {
        var state = new byte[256];
        if (shift)
            state[(int)VirtualKey.Shift] = Down;
        var buffer = new char[4];
        int count = ToUnicodeEx((uint)key, scanCode, state, buffer, buffer.Length, KeepKeyboardState, GetKeyboardLayout(0));
        if (count != 1)
            return null;
        string typed = buffer[0].ToString();
        if (IsSymbol(typed) || char.IsAsciiDigit(typed[0]))
            return typed;
        return !char.IsAscii(typed[0]) && (IsDown(VirtualKey.Control) || IsDown(VirtualKey.Menu)) ? Symbol(key, shift) : null;
    }

    /// <summary>
    /// The symbol a key has on an American keyboard. Russian and other layouts without Latin
    /// letters type a letter there, so Ctrl and that key still reach the shortcut.
    /// </summary>
    internal static string? Symbol(VirtualKey key, bool shift) => (int)key switch
    {
        0xBA => shift ? ":" : ";",
        0xBC => shift ? "<" : ",",
        0xBE => shift ? ">" : ".",
        0xBF => shift ? "?" : "/",
        0xC0 => shift ? "~" : "`",
        0xDB => shift ? "{" : "[",
        0xDC => shift ? "|" : "\\",
        0xDD => shift ? "}" : "]",
        0xDE => shift ? "\"" : "'",
        _ => null,
    };

    /// <summary>One printable ASCII character that is neither a letter nor a digit, as the engine reads punctuation.</summary>
    private static bool IsSymbol(string name) =>
        name.Length == 1 && name[0] is > ' ' and <= '~' && !char.IsAsciiLetterOrDigit(name[0]);

    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern nint GetKeyboardLayout(uint thread);

    [DllImport("user32.dll", ExactSpelling = true, CharSet = CharSet.Unicode)]
    private static extern int ToUnicodeEx(uint key, uint scanCode, byte[] state,
        [Out] char[] buffer, int size, uint flags, nint layout);
}
