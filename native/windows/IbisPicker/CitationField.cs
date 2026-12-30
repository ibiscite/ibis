using System.Runtime.InteropServices;
using System.Text;
using System.Windows.Automation;

namespace IbisPicker;

// UI Automation has no undoable replace operation. Only a native Edit with
// a verifiable selection can take EM_REPLACESEL in its own undo history.
internal sealed record CitationField(nint Handle, uint Thread, uint Process, int Cursor, string Text)
{
    private const uint GetSelection = 0xB0, SetSelection = 0xB1, ReplaceSelection = 0xC2;
    private const int Limit = 65534; // EM_GETSEL packs two UTF-16 offsets.
    private const uint Timeout = 120, Flags = 0x23; // block, abort if hung, fail on exit
    private static int reading;

    internal PickerDocumentText Context()
    {
        int start = Math.Max(0, Cursor - 2048), end = Math.Min(Text.Length, Cursor + 2048);
        if (start < Cursor && char.IsLowSurrogate(Text[start])) start++;
        if (end > Cursor && char.IsHighSurrogate(Text[end - 1])) end--;
        return new PickerDocumentText(After: Text[Cursor..end].Split('\r', '\n')[0],
            Before: Text[start..Cursor].Split('\r', '\n')[^1]);
    }

    internal static async Task<CitationField?> ReadAsync(nint field)
    {
        if (field == 0 || Interlocked.Exchange(ref reading, 1) != 0) return null;
        try
        {
            return await Task.Run(() =>
            {
                try
                {
                    uint thread = GetWindowThreadProcessId(field, out var process);
                    if (thread == 0 || !Writable(field) || Send(field, 0x000E) is not { } length ||
                        length < 0 || length > Limit || Send(field, GetSelection) is not { } selection)
                        return null;
                    int cursor = (int)(selection & 0xffff);
                    if (selection != Packed(cursor, cursor) || cursor > length) return null;
                    var element = AutomationElement.FromHandle(field);
                    if (element.Current.IsPassword || !element.Current.IsEnabled ||
                        element.Current.ProcessId != process ||
                        element.Current.ControlType != ControlType.Edit && element.Current.ControlType != ControlType.Document) return null;
                    string text;
                    if (element.TryGetCurrentPattern(ValuePattern.Pattern, out object value) && value is ValuePattern single)
                    {
                        if (single.Current.IsReadOnly) return null;
                        text = single.Current.Value;
                    }
                    else if (element.TryGetCurrentPattern(TextPattern.Pattern, out object range) && range is TextPattern multi)
                    {
                        var document = multi.DocumentRange;
                        if (document.GetAttributeValue(TextPattern.IsReadOnlyAttribute) is not false) return null;
                        text = document.GetText(Limit + 1);
                    }
                    else return null;
                    if (text.Length != length || cursor < text.Length && char.IsLowSurrogate(text[cursor])) return null;
                    var found = new CitationField(field, thread, process, cursor, text);
                    return found.Matches(cursor, cursor) ? found : null;
                }
                catch (Exception) { return null; } // an inaccessible or vanished provider
                finally { Volatile.Write(ref reading, 0); }
            }).WaitAsync(TimeSpan.FromMilliseconds(450));
        }
        catch (TimeoutException) { return null; } // the abandoned reader cannot edit
    }

    internal async Task<DeliveryEffect> ReplaceAsync(PickerOver over, string replacement, Func<bool> current)
    {
        if (over.Before > (ulong)Cursor || over.After > (ulong)(Text.Length - Cursor) ||
            over.Text.Length == 0 || replacement.Length == 0 || replacement.IndexOfAny(['\0', '\r', '\n']) >= 0 ||
            !current() || await ReadAsync(Handle) != this || !current())
            return new DeliveryEffectStopped();
        int start = Cursor - (int)over.Before, end = Cursor + (int)over.After;
        if (Text[start..end] != over.Text || over.Text.IndexOfAny(['\r', '\n']) >= 0 ||
            Send(Handle, 0x00D5) is not { } limit || Text.Length - over.Text.Length + replacement.Length > Math.Min(Limit, (long)limit) ||
            !Matches(Cursor, Cursor) || !current() || Send(Handle, SetSelection, start, end) is null)
            return new DeliveryEffectStopped();

        if (!current() || !Matches(start, end) || !current())
        {
            if (SameField() && Send(Handle, GetSelection) == Packed(start, end) && Contents() == Text)
                Send(Handle, SetSelection, Cursor, Cursor);
            return new DeliveryEffectStopped();
        }
        if (Replace(Handle, ReplaceSelection, 1, replacement, Flags, Timeout, out _) != 0 &&
            SameField() && Contents() == Text[..start] + replacement + Text[end..])
            return new DeliveryEffectPasteSent();
        return new DeliveryEffectUnknown(PasteUncertainty.NoAnswer);
    }

    private static nint Packed(int start, int end) => (nint)(((uint)end << 16) | (uint)start);
    private bool SameField() => GetWindowThreadProcessId(Handle, out var process) == Thread && process == Process;
    private bool Matches(int start, int end) => SameField() && Writable(Handle) && Contents() == Text &&
        Send(Handle, GetSelection) == Packed(start, end);

    private string? Contents()
    {
        var value = new StringBuilder(Limit + 2);
        return Read(Handle, 0x000D, value.Capacity, value, Flags, Timeout, out _) == 0 ? null : value.ToString();
    }

    internal static bool IsEdit(nint field)
    {
        var name = new StringBuilder(32);
        return GetClassName(field, name, name.Capacity) != 0 && name.ToString() == "Edit";
    }

    private static bool Writable(nint field) => IsEdit(field) &&
            IsWindowEnabled(field) && IsWindowUnicode(field) &&
            // Password, read-only, numeric, or automatic case conversion.
            (GetWindowLong(field, -16) & 0x2838) == 0 && Send(field, 0xD2) == 0;

    private static nint? Send(nint handle, uint message, nint w = 0, nint l = 0) =>
        SendMessageTimeoutW(handle, message, w, l, Flags, Timeout, out var result) != 0 ? result : null;

    [DllImport("user32")] private static extern uint GetWindowThreadProcessId(nint field, out uint process);
    [DllImport("user32")] private static extern bool IsWindowEnabled(nint field);
    [DllImport("user32")] private static extern bool IsWindowUnicode(nint field);
    [DllImport("user32", CharSet = CharSet.Unicode)] private static extern int GetWindowLong(nint field, int index);
    [DllImport("user32", CharSet = CharSet.Unicode)] private static extern int GetClassName(nint field, StringBuilder name, int size);
    [DllImport("user32")] private static extern nint SendMessageTimeoutW(nint field, uint msg, nint w, nint l,
        uint flags, uint timeout, out nint result);
    [DllImport("user32", EntryPoint = "SendMessageTimeoutW", CharSet = CharSet.Unicode, ExactSpelling = true)]
    private static extern nint Read(nint field, uint msg, nint size, StringBuilder text, uint flags, uint timeout, out nint result);
    [DllImport("user32", EntryPoint = "SendMessageTimeoutW", CharSet = CharSet.Unicode, ExactSpelling = true)]
    private static extern nint Replace(nint field, uint msg, nint undo, string text, uint flags, uint timeout, out nint result);
}
