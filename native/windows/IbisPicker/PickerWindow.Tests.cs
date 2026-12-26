#if DEBUG
using Microsoft.UI.Windowing;

namespace IbisPicker;

public sealed partial class PickerWindow
{
    internal static void CheckCommandHandlers()
    {
        var display = new MonitorInfo
        {
            Bounds = new MonitorRect { Left = -1920, Top = 100 },
            Work = new MonitorRect { Left = -1920, Top = 140, Right = 0, Bottom = 1140 },
        };
        var popup = new Windows.Graphics.SizeInt32(900, 540);
        if (RestorePosition(display, [100, 300], 1.5, popup) is not { X: -1770, Y: 550 } ||
            RestorePosition(display, [100, 20], 1.5, popup) is not null ||
            RestorePosition(display, [700, 100], 1.5, popup) is not null ||
            RestorePosition(display, [100, 600], 1.5, popup) is not null)
            throw new InvalidOperationException("The footer must fit on the display too.");
        double needed = PeekWidth + PeekGap;
        if (ChoosePeekSide(needed, needed, PeekWidth) != PeekSide.Right ||
            ChoosePeekSide(needed, needed - 1, PeekWidth) != PeekSide.Left ||
            ChoosePeekSide(needed - 1, needed - 1, PeekWidth) != PeekSide.Inline)
            throw new InvalidOperationException("Peek needs the full paper width and gap beside the picker.");

        var picker = new PickerWindow(connectServices: false);
        try
        {
            picker.ShowScreen(null);
            if (picker.LibraryTool.Visibility != Microsoft.UI.Xaml.Visibility.Visible ||
                picker.ScreenSearchTool.Visibility != Microsoft.UI.Xaml.Visibility.Visible ||
                picker.LibraryTool.IsHitTestVisible || picker.ScreenSearchTool.IsHitTestVisible ||
                picker.DeliveryKey.Opacity != 0 || picker.ActionsKey.Text != PickerKeys.Shown(DefaultCommandsKey))
                throw new InvalidOperationException("Reserve the tools and show only the commands key before the first reply.");
            picker.Search.IsEnabled = true;
            picker.SetSearchText("Invented lanterns", select: true);
            picker.WordClicked(new Microsoft.UI.Xaml.Controls.Button { Tag = "Invented" }, null!);
            if (picker.Search.Text != "Invented lanterns")
                throw new InvalidOperationException("An old heading must keep newly typed words.");
            if (picker.Search.SelectionLength != picker.Search.Text.Length)
                throw new InvalidOperationException("A restored search must be replaceable.");
            picker.SetSearchText("");
            long undo = picker.BeginInput();
            picker.Search.Text = "vale";
            picker.QueryChanged(picker.Search, null);
            if (picker.SearchAfterUndo(undo, "vale") != "vale" || picker.SearchAfterUndo(picker.inputRevision, "vale") != "")
                throw new InvalidOperationException("Only words typed after Undo follow the library switch.");
            picker.Search.Select(4, 0);
            picker.SetSearchText("vale", select: true);
            if (picker.Search.SelectionLength != 0 || picker.Search.SelectionStart != 4)
                throw new InvalidOperationException("Opening selected text typed into the picker.");
            var scopes = System.Text.Json.JsonSerializer.Deserialize<PickerScopeSuggestion[]>(
                """[{"label":"東京","query":"in:東京 "}]""");
            picker.ShowScopes(scopes, 17);
            if (picker.Scopes.Children[0] is not Microsoft.UI.Xaml.Controls.Button { Tag: PickerIntentCompleteScope { Index: 0, Shown: 17 } } choice ||
                Microsoft.UI.Xaml.Automation.AutomationProperties.GetName(choice) != "東京" ||
                picker.ScopeKey("Return", picker.Search, false) || picker.ScopeKey("Down", picker.Search, false) ||
                !picker.ScopeKey("Tab", picker.Search, false) || !picker.ScopeKey("Return", choice, true))
                throw new InvalidOperationException("Tab and Return belong to the shown scope.");
            picker.composing = true;
            if (picker.ScopeKey("Tab", picker.Search, false))
                throw new InvalidOperationException("The input method keeps Tab.");
            picker.composing = false;
            picker.ShowScopes(null, 18);
            if (picker.ScopeKey("Tab", picker.Search, false))
                throw new InvalidOperationException("The closed scope list kept Tab.");
            // This window has no engine action list. Exercise the native Escape path.
            picker.ClearSearch();
            if (picker.Search.Text.Length != 0 || picker.inputQuery.Length != 0)
                throw new InvalidOperationException("Clear Search did not clear the picker query.");

            if (picker.AppWindow.Presenter is not OverlappedPresenter presenter)
                throw new InvalidOperationException("The picker requires an overlapped presenter.");
            picker.ApplyPin(true);
            if (!presenter.IsAlwaysOnTop)
                throw new InvalidOperationException("Keep Open did not pin the picker.");
            picker.ApplyPin(false);
            if (presenter.IsAlwaysOnTop)
                throw new InvalidOperationException("Keep Open did not unpin the picker.");
            picker.CheckDeliveryCancellation();
        }
        finally
        {
            picker.Close();
        }
    }

    // Use the picker's actual handlers and continuations without a grant, clipboard or Word process.
    private void CheckDeliveryCancellation()
    {
        DeliveryPresses.Press PressNow() => presses.Begin(inputRevision, editorRequest);
        void MustStop(string reason, System.Action change)
        {
            var press = PressNow();
            change();
            if (Wanted(press) || !Wanted(PressNow()))
                throw new InvalidOperationException(reason);
        }

        MustStop("Escape must stop Return even when the search stays put.",
            () => PickerOwnsKey(Windows.System.VirtualKey.Escape));
        MustStop("Opening Formats must stop Return.", () =>
        {
            FormatChooser.IsEnabled = true;
            OpenFormats();
        });
        MustStop("Typing in Formats must stop Return before TextChanged.", () => Search.Text = "Vale");
        CloseFormats();

        ActivationChanged(true);
        var own = PressNow();
        ActivationChanged(false, ownWindow: true);
        ActivationChanged(true);
        if (!Wanted(own))
            throw new InvalidOperationException("Moving to Preview retired Return.");
        MustStop("Reactivating a pinned picker revived Return.", () =>
        {
            ActivationChanged(false);
            ActivationChanged(true);
        });
        summonPending = true; // Do not open an engine. Even a coalesced summon cancels immediately.
        MustStop("A queued shortcut left Return live.", () => Summon(fromShortcut: true));

        var background = presses.Begin(inputRevision, editorRequest, 42);
        var copy = new PickerDeliverResult(false, new DeliveryPlan(DeliveryAction.Copy, "Copy", "Copy Citation"), "Vale");
        ForegroundChanged();
        if (presses.AllowsInactiveCopy(background, 42, new DeliveryIntentCopy(), copy))
            throw new InvalidOperationException("An inactive Copy survived a foreground round trip.");

        editorRequest = "first";
        MustStop("A different editor inherited the press.", () => editorRequest = "second");
        uint? Answer(DeliveryAction action, Func<Func<bool>, uint?> copyResult)
        {
            var attempt = PressNow();
            bool Current() => Wanted(attempt);
            // The stand-in completes synchronously, after the event that a busy open let through.
            var answer = AnswerEditor(attempt, action, Current, () => Task.FromResult(copyResult(Current)))
                .GetAwaiter().GetResult();
            editorDelivering = false;
            return answer;
        }
        if (Answer(DeliveryAction.SendToEditor, current =>
            {
                EditorChanged(null);
                if (current())
                    throw new InvalidOperationException("An editor disconnect allowed another clipboard write.");
                return null;
            }) is not null)
            throw new InvalidOperationException("A disconnected editor received an answer.");
        if (Answer(DeliveryAction.SendToEditor, _ => { CancelDelivery(); return 0; }) is not null ||
            Answer(DeliveryAction.SendToEditor, _ => null) is not null)
            throw new InvalidOperationException("A cancelled copy accepted the editor answer.");
        if (Answer(DeliveryAction.SendToEditor, _ => 0) != 1 || Answer(DeliveryAction.Copy, _ => 0) != 0)
            throw new InvalidOperationException("Only an optional copy may fail without refusing the editor.");
        editorRequest = null;

        var paste = PastePermission(PressNow(), () => true);
        HidePopup(forDelivery: true);
        ActivationChanged(false);
        if (!paste())
            throw new InvalidOperationException("The picker's own focus handoff cancelled the paste.");
        Summon(fromShortcut: true);
        if (paste())
            throw new InvalidOperationException("The paste worker kept permission after a summon.");

        var word = new NativeCapture(1, null, 42);
        capture = word;
        var held = PressNow();
        bool Waiting() => WaitingForWord(held, word, libraryRevision);
        if (!Waiting())
            throw new InvalidOperationException("The picker's own hide prevented a Word insertion.");
        Summon(fromShortcut: true);
        if (Waiting())
            throw new InvalidOperationException("A cancelled Word delivery could still start.");
        summonPending = false;
    }
}
#endif
