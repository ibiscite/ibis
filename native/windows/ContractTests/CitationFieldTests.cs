#if WINDOWS
using System.Runtime.InteropServices;
using System.Text;
using IbisPicker;

// Real Unicode Edit controls on a private desktop. No keyboard events, focus
// changes, clipboard, or other program's documents are involved.
internal static class CitationFieldTests
{
    internal static async Task Run()
    {
        using var editor = new Editor();
        const int Tries = 50;
        const string mark = "[@atlas]";
        const string paper = "🌱 [@atlas] and [@atlas].";
        int at = paper.LastIndexOf(mark, StringComparison.Ordinal);
        var range = new PickerOver(Before: 3, After: 5, Text: mark);
        static bool Current() => true;

        async Task<CitationField> Capture(string text, int cursor)
        {
            for (int tries = 0; tries < Tries; tries++)
            {
                editor.Set(text, cursor);
                if (await CitationField.ReadAsync(editor.Field) is { } field) return field;
                await Task.Delay(100);
            }
            throw new Exception("No editable caret.");
        }

        // A busy computer answers too late, and then a correction is refused and
        // the text stays: that is right, so ask again. Any other text is a wrong edit.
        async Task Corrects(Editor target, string text, int cursor, string expected, string rule)
        {
            for (int tries = 0; tries < Tries; tries++)
            {
                target.Set(text, cursor);
                if (await CitationField.ReadAsync(target.Field) is { } field)
                {
                    var effect = await field.ReplaceAsync(range, "[@bay]", Current);
                    string after = target.Text();
                    if (after == expected && effect is (DeliveryEffectPasteSent or DeliveryEffectUnknown))
                    {
                        if (target.Undo() && target.Text() == text) return;
                        throw new Exception($"{rule} Undo left: {target.Text()}");
                    }
                    if (after != text || effect is DeliveryEffectPasteSent)
                        throw new Exception($"{rule} {effect.GetType().Name} left: {after}");
                }
                await Task.Delay(100);
            }
            throw new Exception($"{rule} It was refused every time.");
        }

        // The first read loads UI Automation. On a slow computer that alone takes
        // longer than a reading may, so it happens before anything is measured.
        editor.Set(mark, 3);
        for (int tries = 0; tries < 100 && await CitationField.ReadAsync(editor.Field) is null; tries++)
            await Task.Delay(100);

        var single = await Capture(mark, 3);
        if (single.Context() is not { Before: "[@a", After: "tlas]" } ||
            editor.Text() != mark)
            throw new Exception("Reading must give the words around the caret and change nothing.");
        await Corrects(editor, mark, 3, "[@bay]", "A correction must leave a single Undo.");
        await Corrects(editor, paper, at + 3, "🌱 [@atlas] and [@bay].",
            "Only the citation at the UTF-16 caret can change.");

        async Task Refuse(CitationField field, string expected)
        {
            if (await field.ReplaceAsync(range, "[@bay]", Current) is not DeliveryEffectStopped || editor.Text() != expected)
                throw new Exception("An uncertain citation must stay put.");
        }
        var original = await Capture(mark, 3);
        editor.Set("[@other]", 3);
        await Refuse(original, "[@other]");
        await Refuse(await Capture("[@other]", 3), "[@other]");
        bool changed = false;
        bool ChangedAfterSelection()
        {
            if (editor.Selection != (mark.Length << 16)) return true;
            editor.Set("[@other]", 3);
            return changed = true;
        }
        for (int tries = 0; tries < Tries && !changed; tries++)
        {
            original = await Capture(mark, 3);
            if (await original.ReplaceAsync(range, "[@bay]", ChangedAfterSelection) is not DeliveryEffectStopped ||
                editor.Text() != (changed ? "[@other]" : mark))
                throw new Exception("The field changed after selection, before replacement.");
        }
        if (!changed) throw new Exception("The citation was never selected.");

        original = await Capture(paper, at + 3);
        editor.Set(paper, paper.IndexOf(mark, StringComparison.Ordinal) + 3);
        await Refuse(original, paper);

        using (var multi = new Editor(0x0044))
        {
            const string lines = "Paper\r\n[@atlas]";
            await Corrects(multi, lines, 10, "Paper\r\n[@bay]",
                "A multiline citation must preserve line endings and Undo.");
        }

        foreach (int style in new[] { 0x800, 0x20 })
        {
            using var locked = new Editor(style);
            locked.Set(mark, 3);
            if (await CitationField.ReadAsync(locked.Field) is not null || locked.Text() != mark)
                throw new Exception("Protected text offered a correction.");
        }

        original = await Capture(mark, 3);
        editor.Pause();
        try
        {
            if (await original.ReplaceAsync(range, "[@bay]", Current).WaitAsync(TimeSpan.FromSeconds(2))
                is not DeliveryEffectStopped) throw new Exception("An unresponsive field accepted a correction.");
        }
        finally { editor.Resume(); }
        if (editor.Text() != mark) throw new Exception("An abandoned read edited the document.");

        editor.Dispose();
        if (await original.ReplaceAsync(range, "[@bay]", Current) is not DeliveryEffectStopped)
            throw new Exception("A closed field accepted a correction.");
    }

    private sealed class Editor : IDisposable
    {
        private readonly ManualResetEventSlim run = new(true), paused = new(), ready = new();
        private readonly Thread thread;
        private volatile bool done;
        internal nint Field { get; private set; }

        internal Editor(int style = 0)
        {
            thread = new Thread(() =>
            {
                nint previous = GetThreadDesktop(GetCurrentThreadId());
                nint desktop = CreateDesktopW(Guid.NewGuid().ToString("N"), 0, 0, 0, 0x10000000, 0);
                if (desktop == 0 || !SetThreadDesktop(desktop)) throw new Exception("No private desktop.");
                Field = CreateWindowExW(0, "Edit", "", 0x80000000u | (uint)style, 0, 0, 400, 80, 0, 0, 0, 0);
                ready.Set();
                while (!done)
                {
                    if (!run.IsSet)
                    {
                        paused.Set();
                        run.Wait();
                    }
                    while (PeekMessageW(out var message, 0, 0, 0, 1)) DispatchMessageW(ref message);
                    Thread.Sleep(1);
                }
                DestroyWindow(Field);
                SetThreadDesktop(previous);
                CloseDesktop(desktop);
            }) { IsBackground = true };
            thread.Start();
            if (!ready.Wait(TimeSpan.FromSeconds(5)) || Field == 0) throw new Exception("No test field.");
        }
        internal void Pause() { run.Reset(); if (!paused.Wait(2000)) throw new TimeoutException(); }
        internal void Resume() => run.Set();
        internal void Set(string text, int cursor)
        {
            SetWindowTextW(Field, text);
            SendMessageW(Field, 0xB1, cursor, cursor);
        }
        internal string Text()
        {
            var text = new StringBuilder(256);
            GetWindowTextW(Field, text, text.Capacity);
            return text.ToString();
        }
        internal nint Selection => SendMessageW(Field, 0xB0, 0, 0);
        internal bool Undo() => SendMessageW(Field, 0xC7, 0, 0) != 0;
        public void Dispose()
        {
            if (done) return;
            done = true;
            run.Set();
            if (!thread.Join(3000)) throw new TimeoutException();
            ready.Dispose();
            paused.Dispose();
            run.Dispose();
        }
    }

    [StructLayout(LayoutKind.Sequential, Size = 48)] private struct Message { }
    [DllImport("user32", CharSet = CharSet.Unicode, ExactSpelling = true)] private static extern nint CreateDesktopW(string name, nint device, nint mode, uint flags, uint access, nint security);
    [DllImport("user32")] private static extern bool SetThreadDesktop(nint desktop);
    [DllImport("kernel32")] private static extern uint GetCurrentThreadId();
    [DllImport("user32")] private static extern nint GetThreadDesktop(uint thread);
    [DllImport("user32")] private static extern bool CloseDesktop(nint desktop);
    [DllImport("user32", CharSet = CharSet.Unicode, ExactSpelling = true)] private static extern nint CreateWindowExW(uint ex, string cls, string text, uint style, int x, int y, int width, int height, nint parent, nint menu, nint instance, nint param);
    [DllImport("user32")] private static extern bool PeekMessageW(out Message message, nint window, uint from, uint to, uint remove);
    [DllImport("user32")] private static extern nint DispatchMessageW(ref Message message);
    [DllImport("user32")] private static extern bool DestroyWindow(nint field);
    [DllImport("user32", CharSet = CharSet.Unicode, ExactSpelling = true)] private static extern bool SetWindowTextW(nint field, string text);
    [DllImport("user32", CharSet = CharSet.Unicode, ExactSpelling = true)] private static extern int GetWindowTextW(nint field, StringBuilder text, int size);
    [DllImport("user32")] private static extern nint SendMessageW(nint field, uint message, nint w, nint l);
}
#endif
