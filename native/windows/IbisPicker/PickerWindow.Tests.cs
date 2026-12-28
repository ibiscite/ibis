#if DEBUG
using Microsoft.UI.Input;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Documents;

namespace IbisPicker;

public sealed partial class PickerWindow
{
    internal static void CheckCommandHandlers()
    {
        var beforeFilter = new HomeLibraryQuery(0, "");
        var filtered = beforeFilter with { Query = "has:pdf" };
        var attached = new HomeLibraryUndo("first", "Undo Attach PDF");
        if (!beforeFilter.AllowsCommand(filtered, attached, attached with { }) ||
            beforeFilter.AllowsCommand(filtered, attached, null) ||
            beforeFilter.AllowsCommand(beforeFilter, attached, attached with { Change = "second" }) ||
            beforeFilter.AllowsCommand(filtered, null, attached))
            throw new InvalidOperationException("Only the same Undo can follow a search into a new list.");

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
        // A 150% display left of the primary, with the taskbar along its left edge.
        var work = new MonitorRect { Left = -1848, Top = 100, Right = 0, Bottom = 1180 };
        var caret = new MonitorRect { Left = -1547, Top = 1101, Right = -1545, Bottom = 1128 };
        var request = PlacementRequest(OpeningPlacement.Sentence, PickerSize.Standard, work, caret, 1.5);
        if (request.Area is not { X: 0, Y: 0, Width: 1232, Height: 720 } ||
            request.Sentence is not { X: 200, Y: 667, Width: 2, Height: 19 } ||
            PlacementRequest(request.Placement, request.Size, work, null, 1.5).Sentence is not null)
            throw new InvalidOperationException("Send only a known line, in the same units as the usable display.");
        var above = new PickerBox(X: 200, Y: 99, Width: 720, Height: 556);
        if (ScreenFrame(above, work, 1.5) is not { X: -1548, Y: 249, Width: 1080, Height: 834 })
            throw new InvalidOperationException("Put the returned frame above the line on the same display.");
        work.Left--;
        caret.Left = -1;
        caret.Right = 0;
        if (PlacementRequest(request.Placement, request.Size, work, caret, 1.5).Sentence is not { X: 1231 })
            throw new InvalidOperationException("The last physical pixel belongs to the display.");
        caret.Bottom = caret.Top;
        if (PlacementRequest(request.Placement, request.Size, work, caret, 1.5).Sentence is not null)
            throw new InvalidOperationException("Rounding must not turn an empty caret into a line.");

        double needed = PeekWidth + PeekGap;
        if (ChoosePeekSide(needed, needed, PeekWidth) != PeekSide.Right ||
            ChoosePeekSide(needed, needed - 1, PeekWidth) != PeekSide.Left ||
            ChoosePeekSide(needed - 1, needed - 1, PeekWidth) != PeekSide.Inline)
            throw new InvalidOperationException("Peek needs the full paper width and gap beside the picker.");

        var winword = new PasteTarget("WINWORD.EXE", new string('a', 64), null, null, null);
        var captured = new NativeCapture(1, winword, 17);
        if (!WordHistory.CanRead(captured, 17, true, null) ||
            WordHistory.CanRead(captured, 17, false, null) || WordHistory.CanRead(captured, 18, true, null) ||
            WordHistory.CanRead(captured, 17, true, "editor") ||
            WordHistory.CanRead(captured with { Target = winword with { Refusal = CopyReason.SecureField } }, 17, true, null) ||
            WordHistory.CanRead(captured with { Target = winword with { App = "other.exe" } }, 17, true, null))
            throw new InvalidOperationException("Only an enabled capture of the matching Word window can name a document.");
        if (WordHistory.SavedFile(17, 17, @"C:\Invented\First draft.tex")?.Url != "file:///C:/Invented/First%20draft.tex" ||
            WordHistory.SavedFile(17, 18, @"C:\Invented\Draft.tex") is not null ||
            WordHistory.SavedFile(17, 17, @"\\example.invalid\papers\Draft.tex") is not null)
            throw new InvalidOperationException("Only the matching Word window can supply a local document URL.");
        const string northFile = @"C:\Invented\North\Draft.docx";
        var north = WordHistory.Identify(17, 17, northFile);
        if (north is not { Name: "Draft.docx", Identity.Length: 64 } || !north.Identity.All(char.IsAsciiHexDigit) ||
            north != WordHistory.Identify(23, 23, northFile) || north == WordHistory.Identify(17, 17, @"C:\Invented\South\Draft.docx") ||
            WordHistory.Identify(17, 18, northFile) is not null || WordHistory.Identify(0, 0, northFile) is not null ||
            WordHistory.Identify(17, 17, "Draft.docx") is not null ||
            WordHistory.Identify(17, 17, "https://example.invalid/Draft.docx") is not null ||
            WordHistory.Identify(17, 17, @"\\example.invalid\papers\Draft.docx") is not null)
            throw new InvalidOperationException("A saved document keeps its own identity across windows, never just its title.");

        WelcomeWindow.CheckIntroduction();
        var picker = new PickerWindow(connectServices: false);
        try
        {
            var beside = new PickerPlace(above with { Height = 260 }, OpeningPlacement.Sentence, Room: above with { Height = 260 });
            picker.PlacePopup(picker.Handle, frame: new PopupFrame(picker.Handle, display, picker.DisplayScale, PickerSize.Standard, beside));
            if (!picker.openedBesideLine || picker.openingBounds is null)
                throw new InvalidOperationException("A move beside a line belongs only to this opening.");
            picker.reviewingAddition = true;
            if (picker.DesiredFrame != LayoutTokens.PickerFrame(PickerSize.Large))
                throw new InvalidOperationException("Give the addition review room even in a short opening.");
            picker.reviewingAddition = false;
            picker.ApplyFrame(PickerSize.Large);
            if (picker.DesiredFrame != LayoutTokens.PickerFrame(PickerSize.Large))
                throw new InvalidOperationException("Larger Picker must override the opening size.");
            picker.ApplyFrame(PickerSize.Standard);
            if (picker.DesiredFrame != (720, 260))
                throw new InvalidOperationException("Restore the short frame after a temporary enlargement.");
            picker.PlacePopup(picker.Handle);
            if (picker.openedBesideLine || picker.DesiredFrame != LayoutTokens.PickerFrame(PickerSize.Standard))
                throw new InvalidOperationException("A new opening without a frame inherited the old line or height.");

            picker.ShowScreen(null);
            picker.CheckSearchMark(picker.IbisSearchMark);
            double edge = picker.SearchArea.Padding.Left + picker.SearchMarkSlot.Width +
                picker.SearchMarkSlot.Margin.Right + picker.Search.Padding.Left;
            if (picker.SearchArea.BorderThickness.Bottom != 0 || edge != picker.ReadsAs.Margin.Left ||
                edge != picker.PreviewStrip.Padding.Left || edge != picker.CitationFooter.Padding.Left)
                throw new InvalidOperationException("Search, paper and citation must share a leading edge without a search divider.");
            picker.CheckPaperRows(edge);
            if (picker.FormatChooser.Parent != picker.ActionsButton.Parent ||
                picker.CitationPreviewButton.HorizontalContentAlignment != Microsoft.UI.Xaml.HorizontalAlignment.Left)
                throw new InvalidOperationException("Keep the style with Commands and the arrow with the citation.");
            picker.FormatChooser.Visibility = Visibility.Visible;
            picker.ShowPreviewStrip();
            if (picker.PreviewStrip.Visibility == Visibility.Visible)
                throw new InvalidOperationException("A style on its own must leave just the action row.");
            picker.ShowFooter();
            if (picker.SheetCite.IsTabStop || picker.SheetCite.IsHitTestVisible || picker.SheetCite.Opacity != 0 ||
                AutomationProperties.GetName(picker.SheetCite) != picker.SheetCiteLabel.Text)
                throw new InvalidOperationException("A page still loading must reserve its label without offering a button.");

            var sentence = new TextBlock();
            PreviewWireWords[] words = [new(false, new string('x', 72)), new(true, "lantern")];
            ShowFoundWords(sentence, FromFoundWord(words, 2.25), "In the PDF");
            if (sentence.Inlines.Count != 3 || sentence.Inlines[0] is not Run source ||
                !source.Text.Contains("In the PDF") || sentence.Inlines[1] is not Run { Text: "\u2026" } ||
                sentence.Inlines[2] is not Run { Text: "lantern", TextDecorations: Windows.UI.Text.TextDecorations.Underline })
                throw new InvalidOperationException("Keep the source and the marked word together even after an unbroken prefix.");
            ShowFoundWords(sentence, [new(false, "Second paper")]);
            if (sentence.Inlines.Count != 1 || sentence.Inlines[0] is not Run { Text: "Second paper" })
                throw new InvalidOperationException("A new paper inherited the old passage or source.");

            if (picker.LibraryTool.Visibility != Visibility.Visible ||
                picker.ScreenSearchTool.Visibility != Visibility.Visible ||
                picker.LibraryTool.IsHitTestVisible || picker.ScreenSearchTool.IsHitTestVisible ||
                picker.DeliveryKey.Opacity != 0 || picker.ActionsKey.Text != PickerKeys.Shown(DefaultCommandsKey))
                throw new InvalidOperationException("Reserve the tools and show only the commands key before the first reply.");
            picker.Search.IsEnabled = true;
            picker.SetSearchText("Invented lanterns", select: true);
            picker.ShowSearchMark(SearchIcon.Magnifier);
            picker.CheckSearchMark(picker.MagnifierMark);
            if (picker.MagnifierMark.Symbol != Symbol.Find || picker.Search.SelectionLength != picker.Search.Text.Length)
                throw new InvalidOperationException("Switch to the magnifier without disturbing the selected search.");
            picker.WordClicked(new Microsoft.UI.Xaml.Controls.Button { Tag = "Invented" }, null!);
            if (picker.Search.Text != "Invented lanterns")
                throw new InvalidOperationException("An old heading must keep newly typed words.");
            if (picker.Search.SelectionLength != picker.Search.Text.Length)
                throw new InvalidOperationException("A restored search must be replaceable.");
            picker.SetSearchText("");
            var first = new PickerResultGroup(new(PickerSectionKind.Best, []), first: true);
            var later = new PickerResultGroup(new(PickerSectionKind.CitedHere, [], Heading: true));
            picker.screen = new([], new(DeliveryAction.Copy, "", ""), [], [], "", "", false, [], [], [],
                true, PickerSize.Standard, default, [], [], [], EmptySearchHint: new(1, "First hint"));
            picker.CitationPreviewButton.Visibility = Visibility.Visible;
            picker.ShowFooter();
            picker.ShowPreviewStrip();
            picker.ShowPageAction(true);
            picker.SetNoticeBar("Library updated");
            if (Grid.GetRow(picker.NoticeBar) != Grid.GetRow(picker.Results) ||
                picker.NoticeBar.VerticalAlignment != VerticalAlignment.Bottom ||
                picker.PreviewStrip.Visibility != Visibility.Visible || picker.CitationLine.Visibility != Visibility.Visible ||
                picker.SheetCite.Visibility != Visibility.Visible || !picker.SheetCite.IsEnabled ||
                !picker.SheetCite.IsHitTestVisible || !picker.SheetCite.IsTabStop || picker.SheetCite.Opacity != 1)
                throw new InvalidOperationException("A notice must leave the list in place and Cite This Page available.");
            picker.SetNoticeBar(null);
            if (!picker.SheetCite.IsEnabled)
                throw new InvalidOperationException("Dismissing a notice must not change the page action.");
            picker.SetNotice(new(false, 1, PickerNoticeKind.Problem, 1, "One entry to check",
                ActionLabel: "Check Library", Command: PickerActionId.CheckLibrary));
            if (picker.NoticeBar.ActionButton != picker.noticeAction || picker.noticeAction.Content is not "Check Library")
                throw new InvalidOperationException("The entry count must offer the engine's Library check.");
            picker.SetNotice(null);
            picker.ShowPageAction(false);
            picker.CitationPreviewButton.Visibility = Visibility.Collapsed;
            picker.ShowPreviewStrip();
            picker.ShowEmptySearchHint(picker.screen.EmptySearchHint);
            if (picker.EmptySearchKeys.Visibility != Visibility.Visible || picker.EmptySearchKeys.Text != "First hint")
                throw new InvalidOperationException("An empty picker needs visible keys even without a result group.");
            picker.SetNoticeBar("Copied");
            if (picker.EmptySearchKeys.Visibility != Visibility.Collapsed)
                throw new InvalidOperationException("The receipt takes the reminder's place.");
            picker.SetNoticeBar(null);
            picker.resultGroups = [first, later];
            picker.ShowEmptySearchHint(picker.screen.EmptySearchHint);
            if (picker.EmptySearchKeys.Visibility != Visibility.Collapsed || first.HeadingVisibility != Visibility.Collapsed ||
                first.HintVisibility != Visibility.Visible || first.SearchHint != "First hint" || later.HintVisibility != Visibility.Collapsed ||
                ToolTipService.GetToolTip(picker.Search) is not "First hint")
                throw new InvalidOperationException("Show the keys on the first group alone, even without a heading.");
            var draft = new HomeDocument([], "Lanterns.TEX", @"C:\Invented\Lanterns.TEX");
            picker.ShowDocumentCheck(["tex"], draft);
            if (picker.CheckDocument.Visibility != Visibility.Visible || !ReferenceEquals(picker.CheckDocument.Tag, draft) ||
                !AutomationProperties.GetName(picker.CheckDocument).Contains(draft.Name))
                throw new InvalidOperationException("Check the document this picker opened over by name.");
            picker.ShowDocumentCheck(["md"], draft);
            if (picker.CheckDocument.Visibility != Visibility.Visible || picker.CheckDocument.Tag is not null ||
                AutomationProperties.GetName(picker.CheckDocument) != SettingsDeclaration.Text("checkDocumentAction"))
                throw new InvalidOperationException("A document outside the supported formats must use the chooser.");
            picker.ShowDocumentCheck(["tex"], null);
            if (picker.CheckDocument.Visibility != Visibility.Visible || picker.CheckDocument.Tag is not null)
                throw new InvalidOperationException("Offer a chooser when the foreground app supplies no document.");
            picker.editorRequest = "invented";
            picker.ShowDocumentCheck(["tex"], draft);
            if (picker.CheckDocument.Visibility != Visibility.Collapsed)
                throw new InvalidOperationException("An editor request must stay in its own flow.");
            picker.editorRequest = null;
            picker.SetSearchText("invented");
            picker.ShowDocumentCheck(["tex"], draft);
            if (picker.CheckDocument.Visibility != Visibility.Collapsed)
                throw new InvalidOperationException("A typed search must hide the document action.");
            picker.SetSearchText("");
            picker.ShowSearchMark(SearchIcon.None);
            picker.CheckSearchMark(null);
            picker.SetMode(PickerMode.Formats);
            picker.ShowDocumentCheck(["tex"], draft);
            if (picker.CheckDocument.Visibility != Visibility.Collapsed)
                throw new InvalidOperationException("Formats must hide the document action.");
            picker.CheckSearchMark(picker.FormatMark);
            picker.ShowSearchMark(SearchIcon.Magnifier);
            picker.CheckSearchMark(picker.FormatMark);
            if (ToolTipService.GetToolTip(picker.Search) is not null)
                throw new InvalidOperationException("Change Format inherited the library reminder.");
            picker.SetMode(PickerMode.Results);
            picker.CheckSearchMark(picker.MagnifierMark);
            picker.ShowSearchMark(SearchIcon.Bird);
            picker.CheckSearchMark(picker.IbisSearchMark);
            if (ToolTipService.GetToolTip(picker.Search) is not "First hint")
                throw new InvalidOperationException("Returning to an empty search must restore the reminder.");
            picker.palette = new([]);
            picker.ShowEmptySearchHint(picker.screen.EmptySearchHint);
            picker.ShowDocumentCheck(["tex"], draft);
            if (picker.CheckDocument.Visibility != Visibility.Collapsed)
                throw new InvalidOperationException("Commands must hide the document action.");
            if (ToolTipService.GetToolTip(picker.Search) is not null || first.SearchHint != "\u00a0")
                throw new InvalidOperationException("Commands inherited the library reminder.");
            picker.palette = null;
            picker.ShowEmptySearchHint(picker.screen.EmptySearchHint);
            picker.screen = null;
            // Hold TextChanged back as if Ctrl+K beat it to the dispatcher.
            picker.composing = true;
            picker.Search.Text = "lamp";
            picker.composing = false;
            long beforeCommands = picker.inputRevision;
            picker.OpenCommands();
            if (picker.lastTyped != beforeCommands + 1 || picker.inputRevision != picker.lastTyped + 1 ||
                picker.Search.Text.Length != 0 || picker.inputQuery.Length != 0)
                throw new InvalidOperationException("Commands must save the visible search before clearing it.");

            long undo = picker.BeginInput();
            picker.Search.Text = "vale";
            picker.QueryChanged(picker.Search, null);
            if (first.SearchHint != "\u00a0" || first.HintVisibility != Visibility.Visible ||
                ToolTipService.GetToolTip(picker.Search) is not null)
                throw new InvalidOperationException("Typing must clear the keys without moving the first row.");
            picker.resultGroups = [];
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
            PreviewWindow.CheckPageAnswers();

            // The first citation can arrive before the preview gets its theme brush.
            picker.ShowMissingPage(new([], [], "Add page for Vale", "add page", new(0, new("vale", "papers"), 1)));
            picker.Preview.Foreground = new Microsoft.UI.Xaml.Media.SolidColorBrush();
            if (picker.Preview.Inlines[0] is not Hyperlink link || link.Foreground != picker.Preview.Foreground)
                throw new InvalidOperationException("Add page must follow the citation's foreground after it appears.");
        }
        finally
        {
            picker.Close();
        }
    }

    private void CheckSearchMark(UIElement? expected)
    {
        if (SearchMarkSlot.Visibility != Visibility.Visible || SearchMarkSlot.IsHitTestVisible ||
            AutomationProperties.GetName(Search) != Search.PlaceholderText)
            throw new InvalidOperationException("Reserve the mark's space and let the search prompt name the field.");
        foreach (var mark in SearchMarkSlot.Children)
            if (mark.Visibility != (mark == expected ? Visibility.Visible : Visibility.Collapsed) ||
                AutomationProperties.GetAccessibilityView(mark) != Microsoft.UI.Xaml.Automation.Peers.AccessibilityView.Raw)
                throw new InvalidOperationException("Show only the chosen mark without announcing it.");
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

    private void CheckPaperRows(double edge)
    {
        var paper = new ListViewItem { Style = Results.ItemContainerStyle };
        var group = Results.GroupStyle[0];
        var header = new ListViewHeaderItem { Style = group.HeaderContainerStyle };
        var caption = (Grid)group.HeaderTemplate.LoadContent();
        var label = (TextBlock)caption.FindName("GroupCaption");
        var hint = (TextBlock)caption.FindName("GroupHint");
        var row = (Grid)Results.ItemTemplate.LoadContent();
        var toggle = (Button)row.FindName("RowToggle");
        var peekButton = (Button)row.FindName("RowPeek");
        void CheckTools(bool selected, PointerDeviceType? pointer, Visibility expected)
        {
            ShowRowTools(row, selected, pointer);
            if (toggle.Visibility != expected || peekButton.Visibility != expected)
                throw new InvalidOperationException($"Expected Add and Peek {expected} for {pointer}, selected={selected}.");
        }
        CheckTools(false, PointerDeviceType.Mouse, Visibility.Visible);
        CheckTools(false, null, Visibility.Collapsed);
        CheckTools(false, PointerDeviceType.Pen, Visibility.Visible);
        CheckTools(false, PointerDeviceType.Touch, Visibility.Collapsed);
        CheckTools(true, PointerDeviceType.Touch, Visibility.Visible);
        CheckTools(true, null, Visibility.Visible);
        // LoadContent creates a detached template. Inspect the named grid directly.
        var tools = (Grid)row.FindName("ReferenceTools");
        if (!tools.Children.Contains(peekButton) || !tools.Children.Contains(toggle))
            throw new InvalidOperationException("Keep Peek and Add in the reference tools grid.");
        if (peekButton.IsTabStop)
            throw new InvalidOperationException("Peek must leave the keyboard in Search.");
        int peekColumn = Grid.GetColumn(peekButton), addColumn = Grid.GetColumn(toggle);
        if (peekColumn + 1 != addColumn || addColumn >= tools.ColumnDefinitions.Count)
            throw new InvalidOperationException($"Place Peek before Add, found columns {peekColumn} and {addColumn}.");
        var slot = tools.ColumnDefinitions[peekColumn].Width;
        if (slot.GridUnitType != GridUnitType.Pixel || slot.Value != 36)
            throw new InvalidOperationException($"Reserve 36 pixels for Peek, found {slot.Value} {slot.GridUnitType}.");
        const double fieldInset = 4; // WinUI's ListViewItemPresenter
        if (edge != Results.Padding.Left + header.Margin.Left + caption.Margin.Left ||
            edge != Results.Padding.Left + paper.Padding.Left || edge - Results.Padding.Left - fieldInset != 16 ||
            Results.Padding.Right + fieldInset != CitationFooter.Padding.Right)
            throw new InvalidOperationException("Align the heading and title, with selection from 16 before them to the Paste edge.");
        double plus = Results.Padding.Right + paper.Padding.Right + toggle.MinWidth / 2;
        double clear = SearchArea.Padding.Right + SearchTools.Margin.Right + LibraryTool.MinWidth / 2;
        if (plus != clear || clear != 38 || Search.Padding.Top != 8 || Search.Padding.Bottom != 8 ||
            SearchArea.RowDefinitions.Count != 0 || SearchArea.Padding.Bottom + caption.Margin.Top != 12)
            throw new InvalidOperationException("Keep one search row, 12 px before the heading and Add under Clear.");
        if (header.HorizontalContentAlignment != HorizontalAlignment.Stretch ||
            Results.Padding.Right + header.Margin.Right + hint.Margin.Right != CitationFooter.Padding.Right ||
            Grid.GetRow(hint) != Grid.GetRow(label) || Grid.GetColumn(label) != 0 || Grid.GetColumn(hint) != 1 ||
            caption.ColumnDefinitions[0].Width.GridUnitType != GridUnitType.Auto ||
            caption.ColumnDefinitions[1].Width.GridUnitType != GridUnitType.Star || caption.ColumnSpacing < DesignTokens.GapRelated ||
            hint.TextAlignment != TextAlignment.Right || hint.TextWrapping != TextWrapping.NoWrap ||
            hint.TextTrimming != TextTrimming.CharacterEllipsis ||
            AutomationProperties.GetAccessibilityView(hint) != Microsoft.UI.Xaml.Automation.Peers.AccessibilityView.Raw)
            throw new InvalidOperationException("Trim the keys between the heading and the Paste edge without announcing them twice.");

        foreach (var (size, height) in new[] { (Density.Small, 56), (Density.Medium, 64), (Density.Large, 92) })
            if (RowHeight(size, 1) != height || RowHeight(size, 2.25) != height * 2.25)
                throw new InvalidOperationException("Scale the entire reference row with the text.");

        var title = (TextBlock)row.FindName("RowTitle");
        var line = (TextBlock)row.FindName("RowSentence");
        var about = (TextBlock)row.FindName("RowAbout");
        var source = new PickerRow(1, ["Ada Vale"], ["Ada Vale"], "", "", new("lamp", "papers"),
            PickerRowKind.Book, "Book", [], [], new string('T', 140), About: "A summary");
        var opened = new PickerEditTarget(Index: 1, Item: source.Id, Revision: 3, Occurrence: 8);
        var moved = new PickerEntry(Added: true, Details: new(), Row: source, LocatorKind: default,
            EditTarget: opened with { Revision = 4, Index = 0 });
        var other = moved with { EditTarget = moved.EditTarget with { Index = 1, Occurrence = 7 } };
        if (CurrentCitationEntry([moved, other], opened)?.EditTarget != moved.EditTarget ||
            CurrentCitationEntry([other], opened) is not null)
            throw new InvalidOperationException("Late results must keep the draft on the same occurrence.");

        var again = new PickerResult(source with
        {
            Title = "(Vale, 2026, p. 71)", FullByline = "Lanterns", Bylines = ["Lanterns"],
            Citation = new DisplayTree([new DisplayNode([], [new DisplayRun("(Vale, 2026, p. 71)", Italic: true)])]),
        });
        ShowRowWords(row, again);
        if (again.ReferenceVisibility != Visibility.Collapsed || !again.ToString().Contains(again.Row.FullByline) ||
            title.Inlines.Count != 1 || title.Inlines[0] is not Run { Text: "(Vale, 2026, p. 71)", FontStyle: Windows.UI.Text.FontStyle.Italic })
            throw new InvalidOperationException("A whole citation keeps its formatting, locator and spoken byline.");
        var match = new PickerSentence("In the PDF", [new(false, new string('x', 120)), new(true, "lantern")]);
        var hit = new PickerResult(source with { Sentence = match });
        if (!hit.PeekLabel.Contains(source.Title))
            throw new InvalidOperationException("Name the paper in its Peek action.");
        ShowDensity(paper, hit);
        ShowRowWords(row, hit);
        if (paper.Height != ReferenceHeight || line.Visibility != Visibility.Visible || about.Visibility != Visibility.Collapsed ||
            title.MaxLines != 1 || row.Children[0] is not StackPanel { VerticalAlignment: VerticalAlignment.Center } words || !words.Children.Contains(title) ||
            !hit.ToString().Contains(source.KindLabel) || hit.Glyph.Length != 0)
            throw new InvalidOperationException("Centre a three-line match and keep the type in the spoken label.");
        var plain = new PickerResult(source);
        string original = plain.Byline;
        plain.ShowItemType = true;
        hit.ShowItemType = true;
        if (plain.Byline != "\u2068Book\u2069 · " + original || hit.Byline != plain.Byline ||
            plain.ToString() != new PickerResult(source).ToString())
            throw new InvalidOperationException("Lead the byline with the type without repeating it aloud.");
        plain.ShowItemType = false;
        var near = new PickerResult(source with { MatchReasons = ["Missing 2019", "Matches lantern"], LineParts = [new(3, "Missing 2019")] });
        if (near.Byline != "Missing 2019 · " + original + " · Matches lantern")
            throw new InvalidOperationException("Lead a closest match with the words it lacks, once.");
        var data = new PickerResult(source with { ItemType = "dataset", KindLabel = "Dataset" }) { ShowItemType = true };
        if (plain.Byline != original || original.Contains("Book") || data.Byline != "\u2068Dataset\u2069 · " + original)
            throw new InvalidOperationException("Switching the type off must restore the byline, and datasets get one type.");
        var previous = density;
        density = Density.Large;
        ShowDensity(paper, plain);
        ShowRowWords(row, plain);
        if (paper.Height != ReferenceHeight || about.Visibility != Visibility.Visible || about.Text != source.About ||
            about.MaxLines != 2 || about.TextWrapping != TextWrapping.Wrap)
            throw new InvalidOperationException("A large row must leave two lines for its abstract.");
        ShowRowWords(row, hit);
        if (about.Visibility != Visibility.Collapsed || line.Visibility != Visibility.Visible)
            throw new InvalidOperationException("A matching sentence replaces the abstract.");
        density = previous;
        ShowDensity(paper, plain);
        ShowRowWords(row, plain);
        if (paper.Height != ReferenceHeight || line.Visibility != Visibility.Collapsed || line.Inlines.Count != 0 ||
            about.Visibility != Visibility.Collapsed)
            throw new InvalidOperationException("A recycled two-line row must keep its height without a blank third line.");

        var peek = PeekPanel(hit.Row, new PickerPeek("Preview", [], false, [],
            Entry: new(new DisplayTree([]), "Entry", "Vale, 2026")));
        if (peek.Child is not ScrollViewer { Content: StackPanel contents } ||
            !contents.Children.OfType<TextBlock>().Any(t => t.Text == source.Title && t.MaxLines == 0 && t.TextWrapping == TextWrapping.Wrap) ||
            !contents.Children.OfType<TextBlock>().Any(t => t.MaxLines == 0 && t.TextWrapping == TextWrapping.Wrap &&
                t.Inlines.OfType<Run>().Select(run => run.Text).SequenceEqual(match.Words.Select(word => word.Text))))
            throw new InvalidOperationException("Peek must show the full title and sentence even with a shortened entry.");
    }
}
#endif
