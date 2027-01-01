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
        var folder = Directory.CreateTempSubdirectory("IbisDemo-");
        try
        {
            const string essay = @"{\rtf1 An invented essay}";
            string first = DemoWindow.EssayCopy(folder.FullName, essay);
            string second = DemoWindow.EssayCopy(folder.FullName, essay + " ");
            if (first == second || System.IO.Path.GetDirectoryName(first) != folder.FullName ||
                File.ReadAllText(first) != essay || File.ReadAllText(second) != essay + " ")
                throw new InvalidOperationException("Each essay needs its own copy in the demo folder.");
        }
        finally { folder.Delete(recursive: true); }

        var beforeFilter = new HomeLibraryQuery(0, "");
        var filtered = beforeFilter with { Query = "has:pdf" };
        var attached = new UndoOffer("first", "Undo Attach PDF");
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

        if (WordPane.ReadOffer("""{"citation":"opaque","style":"apa","undo":"change-id"}""") != new PickerDocumentWord("opaque", "apa", "change-id") ||
            WordPane.ReadOffer("{}") is not PickerDocumentWord { Citation: null } ||
            WordPane.ReadOffer("""{"unavailable":true}""") is not PickerDocumentUnavailable ||
            WordPane.ReadOffer("""{"outside":true,"unavailable":true}""") is not PickerDocumentOutside ||
            WordPane.ReadOffer("""{"citation":3}""") is not PickerDocumentUnavailable ||
            WordPane.ReadOffer("") is not PickerDocumentUnavailable)
            throw new InvalidOperationException("An unreadable Word offer cannot authorize an insertion.");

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
            if (picker.DesiredFrame != (720, 260))
                throw new InvalidOperationException("Keep the short frame that fits the line.");
            picker.scene = Scene(panel: new PickerPanelAsk([], ["Invented"], "Add this entry?"));
            picker.ApplyFrame();
            if (picker.DesiredFrame != LayoutTokens.PickerFrame(PickerSize.Large))
                throw new InvalidOperationException("Give a question room even in a short opening.");
            picker.scene = null;
            picker.ApplyFrame();
            if (picker.DesiredFrame != (720, 260))
                throw new InvalidOperationException("Restore the short frame after a question.");
            picker.PlacePopup(picker.Handle);
            if (picker.openedBesideLine || picker.DesiredFrame != LayoutTokens.PickerFrame(PickerSize.Standard))
                throw new InvalidOperationException("A new opening without a frame inherited the old line or height.");

            picker.CheckSearchMark(picker.IbisSearchMark);
            double edge = picker.SearchArea.Padding.Left + picker.SearchMarkSlot.Width +
                picker.SearchMarkSlot.Margin.Right + picker.Search.Padding.Left;
            if (picker.SearchArea.BorderThickness.Bottom != 0 || edge != picker.EmptySearchKeys.Margin.Left ||
                picker.SearchArea.Padding.Left != picker.PreviewStrip.Padding.Left ||
                picker.PreviewStrip.Padding.Left != picker.CitationFooter.Padding.Left ||
                picker.CitationFooter.Padding.Left != picker.CitationFooter.Padding.Right)
                throw new InvalidOperationException("Keep the shelf and actions aligned with the search area.");
            picker.CheckPaperRows(edge);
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

            picker.CheckScenes();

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

    private static PickerScene Scene(PickerPanel? panel = null, PickerSetText? set = null, PickerButton[]? buttons = null,
        string? main = null, PickerSection[]? sections = null, ulong? marked = null, string? hint = null, PickerSay[]? says = null,
        PickerCitationLine? citation = null, string? count = null, string[]? footer = null, bool stays = false) =>
        new(buttons ?? [], new("Search", 0, set), [], footer ?? [], "APA", 1, 7, [], says ?? [], [], false, sections ?? [], PickerSize.Standard, stays, TextSize.Default,
            Citation: citation, Count: count, Hint: hint, Main: main, Marked: marked, Panel: panel);

    // The window has no engine here, so nothing is sent. It only draws, and says what it would press.
    private void CheckScenes()
    {
        session = 7;
        ShowSearchMark(SearchIcon.Magnifier);
        CheckSearchMark(MagnifierMark);
        ShowSearchMark(SearchIcon.None);
        CheckSearchMark(null);
        ShowSearchMark(SearchIcon.Bird);

        PickerButton[] tools = [
            new("cmd-ChooseLibrary", [], "Choose Library", false),
            new("cmd-SearchFromScreen", [], "Search from Screen", false, Symbol: "\uEE6F"),
            new("escape", [], "Close", false),
        ];
        Draw(Scene(buttons: tools) with { Library = "Invented Papers" });
        if (LibraryButton.Visibility != Visibility.Visible || ScreenSearch.Visibility != Visibility.Visible ||
            ClosePicker.Visibility != Visibility.Visible || LibraryButton.Tag as string != "cmd-ChooseLibrary" ||
            ScreenSearch.Tag as string != "cmd-SearchFromScreen" || Grid.GetColumn(Searching) != Grid.GetColumn(SearchMarkSlot))
            throw new InvalidOperationException("Offer the engine's search actions without moving the text for progress.");

        // The engine's text goes in once, and never over what was typed since.
        Draw(Scene(set: new(0, 1, true, "lanterns"), buttons: tools));
        if (LibraryButton.Visibility != Visibility.Collapsed || ScreenSearch.Visibility != Visibility.Collapsed ||
            ClosePicker.Visibility != Visibility.Collapsed)
            throw new InvalidOperationException("Only the native clear button belongs in a nonempty query.");
        if (Search.Text != "lanterns" || fieldText != "lanterns" || typed != 0 || Search.SelectionLength != 8)
            throw new InvalidOperationException("Draw the engine's search, selected, without sending it back.");
        Search.Text = "lamps";
        Draw(Scene(set: new(0, 2, false, "lanterns")));
        if (Search.Text != "lamps")
            throw new InvalidOperationException("What was typed since then wins.");
        Type();
        if (typed != 1 || fieldText != "lamps")
            throw new InvalidOperationException("Send each change of the search once.");
        Draw(Scene(set: new(0, 3, false, "vale")));
        if (Search.Text != "lamps")
            throw new InvalidOperationException("A text for an earlier search arrived late.");
        Draw(Scene(set: new(1, 3, false, "vale")));
        Draw(Scene(set: new(1, 3, false, "vale")));
        if (Search.Text != "vale" || typed != 1)
            throw new InvalidOperationException("A cleared or completed search is not typed by the person.");
        composing = true;
        Search.Text = "ひ";
        Type();
        Draw(Scene(set: new(1, 4, false, "")));
        if (typed != 1 || Search.Text != "ひ")
            throw new InvalidOperationException("Text an input method still composes is neither sent nor replaced.");
        composing = false;
        Search.Text = fieldText;

        double height = ReferenceHeight;
        PickerButton cite = new("cite", [new("Return", [])], "Cite", false, Description: "Paste\nCopy instead (Ctrl+C)"),
            more = new("more", [new("k", [KeyModifier.Control])], "Actions", false),
            off = new("format", [], "Format", false, Off: "Nothing to format");
        Draw(Scene(buttons: [cite, more, off], main: "cite", footer: ["more", "format"],
            citation: new([], false, Text: "(Vale, 2026)"), count: "3 results") with { TextSize = TextSize.Larger, Library = "Invented Papers" });
        if (ReferenceHeight != height || TextFactor <= 1 || !Equals(ToolTipService.GetToolTip(MainButton), cite.Description))
            throw new InvalidOperationException("Use the scene's text size and complete delivery hint.");
        if (MainButton.Visibility != Visibility.Visible || MainCap.Visibility != Visibility.Visible || FooterButtons.Children.Count != 2 ||
            FooterButtons.Children[1] is not Button { IsEnabled: true } format || AutomationProperties.GetHelpText(format) != "Nothing to format" ||
            CitationPreviewButton.Visibility != Visibility.Visible || Status.Visibility != Visibility.Collapsed)
            throw new InvalidOperationException("Draw the scene's buttons, one of them accented, and the citation without a status line.");
        if (LibraryLine.Visibility != Visibility.Visible || LibraryName.Text != "Invented Papers" || ResultCount.Text != "3 results")
            throw new InvalidOperationException("Name the library beside the number of results.");
        var kept = FooterButtons.Children[0];
        Draw(Scene(buttons: [cite with { }, more with { Keys = [new("k", [KeyModifier.Control])] }, off with { }], main: "cite", footer: ["more", "format"]));
        if (ReferenceHeight != height || LibraryLine.Visibility != Visibility.Collapsed)
            throw new InvalidOperationException("Restore the text size and drop the library's line on the next scene.");
        if (!ReferenceEquals(kept, FooterButtons.Children[0]))
            throw new InvalidOperationException("A scene between press and release must not take the button away.");

        var vale = new PickerRow(1, ["Ada Vale"], ["Ada Vale"], "", "", new("lamp", "papers"), PickerRowKind.Book, "Book", [], [], "Lanterns");
        PickerSection[] sections = [new(PickerSectionKind.Best, [vale]), new(PickerSectionKind.CitedHere, [vale with { Id = new("lens", "papers") }], Heading: true)];
        Draw(Scene(sections: sections, marked: 1, hint: "First hint",
            citation: new([new(true, new(), "1", vale.Id, "Lanterns", default, [])], false)));
        if (Results.SelectedItem is not PickerResult { Row.Id.Key: "lens" } second || PlaceOf(second) != 1 ||
            resultGroups[0][0].AddedVisibility != Visibility.Visible || resultGroups[0].SearchHint != "First hint" ||
            EmptySearchKeys.Visibility != Visibility.Collapsed)
            throw new InvalidOperationException("The mark counts over every heading, and the first group carries the keys.");
        Draw(Scene(hint: "First hint"));
        if (EmptySearchKeys.Text != "First hint" || EmptySearchKeys.Visibility != Visibility.Visible)
            throw new InvalidOperationException("An empty picker needs visible keys even without a result group.");
        Draw(Scene(hint: "First hint", says: [new([], 1, PickerSayKind.Done, "Copied")]));
        if (EmptySearchKeys.Visibility != Visibility.Collapsed || NoticeBar.Message != "Copied" || NoticeBar.IsClosable ||
            Grid.GetRow(NoticeBar) != Grid.GetRow(Results))
            throw new InvalidOperationException("The receipt takes the reminder's place and leaves the list where it is.");

        Draw(Scene(buttons: [more, off], panel: new PickerPanelMenu("", [new(["more", "format"], "Everything")], "Actions", Marked: "format")));
        if (MenuArea.Visibility != Visibility.Visible || Results.Visibility != Visibility.Collapsed || MenuList.Items.Count != 3 ||
            MenuList.SelectedItem is not ListViewItem { Tag: "format" })
            throw new InvalidOperationException("The choices lie over the list, with the engine's mark.");
        var commands = new PickerPanelMenu("", [new(["more", "format", "cite"])], "Actions", Marked: "more");
        var choices = Scene(buttons: [more, off, cite], panel: commands, main: "more");
        foreach (var size in new[] { TextSize.Smaller, TextSize.Default, TextSize.Larger })
        {
            Draw(choices with { TextSize = size, Panel = commands with { Preview = new(null, null, null) } });
            if (Grid.GetColumnSpan(MenuList) != 1 || Grid.GetColumn(SampleViewport) != 1 ||
                Grid.GetRow(SampleViewport) != Grid.GetRow(MenuList))
                throw new InvalidOperationException("Keep the sample beside the choices at every text size.");
        }
        Draw(choices);
        if (Grid.GetColumnSpan(MenuList) != 2)
            throw new InvalidOperationException("Menus without a sample use the whole width.");
        MenuFilter.Text = "c";
        SendFilter();
        menuSteps.Add(1);
        AcceptMenu(commands);
        var filtered = commands with { Filter = "c" };
        Draw(choices with { Panel = filtered });
        if (menuMark?.Id != "cite" || menuReturn?.Button.Id != "cite")
            throw new InvalidOperationException("Down and Return must wait for the filtered mark, skipping disabled actions.");
        Draw(choices with { Panel = filtered with { Marked = "cite" }, Main = "cite", Buttons = [more, off, cite with { Label = "Changed" }] });
        if (menuMark is not null || menuReturn is not null)
            throw new InvalidOperationException("Changing the action while its mark is pending must cancel Return.");

        var work = new PickerReference(true, new(), "first", new("vale", "test"), "Shore", LocatorTerm.Page, []);
        var shelf = Scene(citation: new([work], false, Text: "(Vale, 2026)"));
        Search.Text = "";
        Draw(shelf);
        if (referencesOpen || PanelArea.Visibility != Visibility.Collapsed)
            throw new InvalidOperationException("Adding a reference must leave the shelf folded.");
        ToggleReferences();
        if (!referencesOpen || Grid.GetRow(PreviewStrip) >= Grid.GetRow(PanelArea) ||
            Grid.GetRow(ShelfSurface) != Grid.GetRow(PreviewStrip) || Grid.GetRowSpan(ShelfSurface) != 2 ||
            SuggestionArea.Visibility != Visibility.Collapsed)
            throw new InvalidOperationException("The shelf must head its references.");
        ToggleReferences();
        Draw(shelf);
        if (referencesOpen || Grid.GetRow(PreviewStrip) <= Grid.GetRow(Results) || Grid.GetRowSpan(ShelfSurface) != 1)
            throw new InvalidOperationException("A refreshed preview must stay below the results after collapse.");

        Draw(Scene(stays: true));
        if (MenuArea.Visibility != Visibility.Collapsed || Results.Visibility != Visibility.Visible ||
            AppWindow.Presenter is not OverlappedPresenter { IsAlwaysOnTop: true })
            throw new InvalidOperationException("The list comes back, in a window that stays.");
        ResetScene();
        Search.Text = "";
        if (session != 0 || AppWindow.Presenter is not OverlappedPresenter { IsAlwaysOnTop: false })
            throw new InvalidOperationException("A new opening starts from nothing.");

        Search.Text = "tidal pools";
        ShowFailure();
        OpenForTarget(summoned: false);
        if (Search.Text != "tidal pools" || initialTyping is not ["tidal pools"])
            throw new InvalidOperationException("Reconnect must repeat the search that was still on screen.");
        OpenForTarget();
        if (Search.Text.Length != 0 || initialTyping.Count != 0)
            throw new InvalidOperationException("A new summon must not inherit another document's search.");
        ResetScene();
    }

    // The window's own handlers, without an engine, a clipboard or Word.
    private void CheckDeliveryCancellation()
    {
        long pressedTurn = 0;
        bool Wanted() => pressedTurn == Interlocked.Read(ref deliveryTurn);
        void Pressed()
        {
            pressedTurn = Interlocked.Read(ref deliveryTurn);
            if (!Wanted())
                throw new InvalidOperationException("A new press starts a delivery of its own.");
        }

        ActivationChanged(true);
        Pressed();
        ActivationChanged(false, ownWindow: true);
        ActivationChanged(true);
        if (!Wanted())
            throw new InvalidOperationException("Moving to Preview retired Return.");
        ActivationChanged(false);
        ActivationChanged(true);
        if (Wanted())
            throw new InvalidOperationException("Reactivating a pinned picker revived Return.");
        Pressed();
        HidePopup(forDelivery: true);
        ActivationChanged(false);
        if (!Wanted())
            throw new InvalidOperationException("The picker's own focus handoff cancelled the paste.");
        summonPending = true; // Do not open an engine. Even a coalesced summon cancels immediately.
        Summon(fromShortcut: true);
        summonPending = false;
        if (Wanted())
            throw new InvalidOperationException("The paste worker kept permission after a summon.");
        editorRequest = "first";
        Pressed();
        EditorChanged("second");
        if (Wanted())
            throw new InvalidOperationException("A different editor inherited the press.");
        editorRequest = null;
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
        const double fieldInset = 4; // WinUI's ListViewItemPresenter
        if (edge != Results.Padding.Left + header.Margin.Left + caption.Margin.Left ||
            edge != Results.Padding.Left + paper.Padding.Left || edge - Results.Padding.Left - fieldInset != 16 ||
            Results.Padding.Right + fieldInset != CitationFooter.Padding.Right)
            throw new InvalidOperationException("Align the heading and title, with selection from 16 before them to the Paste edge.");
        if (Search.Padding.Top != 8 || Search.Padding.Bottom != 8 ||
            SearchArea.RowDefinitions.Count != 0 || SearchArea.Padding.Bottom + caption.Margin.Top != 12)
            throw new InvalidOperationException("Keep one search row, 12 px before the heading.");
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
            if (RowHeight(size) != height)
                throw new InvalidOperationException("Density sets a minimum independent of text scaling.");

        var title = (TextBlock)row.FindName("RowTitle");
        var line = (TextBlock)row.FindName("RowSentence");
        var about = (TextBlock)row.FindName("RowAbout");
        var source = new PickerRow(1, ["Ada Vale"], ["Ada Vale"], "", "", new("lamp", "papers"),
            PickerRowKind.Book, "Book", [], [], new string('T', 140), About: "A summary");
        var again = new PickerResult(source with
        {
            Title = "(Vale, 2026, p. 71)", FullByline = "Lanterns", Bylines = ["Lanterns"],
            Citation = new DisplayTree([new DisplayNode([], [new DisplayRun("(Vale, 2026, p. 71)", Italic: true)])]),
        });
        ShowRowWords(row, again);
        if (!again.ToString().Contains(again.Row.FullByline) ||
            title.Inlines.Count != 1 || title.Inlines[0] is not Run { Text: "(Vale, 2026, p. 71)", FontStyle: Windows.UI.Text.FontStyle.Italic })
            throw new InvalidOperationException("A whole citation keeps its formatting, locator and spoken byline.");
        var match = new PickerSentence("In the PDF", [new(false, new string('x', 120)), new(true, "lantern")]);
        var hit = new PickerResult(source with { Sentence = match });
        ShowDensity(paper, hit);
        ShowRowWords(row, hit);
        if (paper.MinHeight != ReferenceHeight || line.Visibility != Visibility.Visible || about.Visibility != Visibility.Collapsed ||
            title.MaxLines != PickerResult.TitleLines(density, ReadingScale) || row.Children[0] is not StackPanel { VerticalAlignment: VerticalAlignment.Center } ||
            !hit.ToString().Contains(source.KindLabel))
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
        density = Density.Small;
        ShowRowWords(row, plain);
        var metadata = (Grid)row.FindName("RowMetadata");
        if (Grid.GetRow(metadata) != 0 || Grid.GetColumn(metadata) != 1 || title.MaxLines != 1)
            throw new InvalidOperationException("Small rows keep the byline alongside the title.");
        density = Density.Large;
        ShowDensity(paper, plain);
        ShowRowWords(row, plain);
        if (Grid.GetRow(metadata) != 1 || Grid.GetColumn(metadata) != 0 ||
            paper.MinHeight != ReferenceHeight || about.Visibility != Visibility.Visible || about.Text != source.About ||
            about.MaxLines != 2 || about.TextWrapping != TextWrapping.Wrap)
            throw new InvalidOperationException("A large row must leave two lines for its abstract.");
        ShowRowWords(row, hit);
        if (about.Visibility != Visibility.Collapsed || line.Visibility != Visibility.Visible)
            throw new InvalidOperationException("A matching sentence replaces the abstract.");
        var highlight = line.Inlines.Last();
        ShowRowWords(row, hit);
        if (!ReferenceEquals(line.Inlines.Last(), highlight))
            throw new InvalidOperationException("Moving the selection must keep an unchanged match's formatted runs.");
        ShowRowWords(row, new PickerResult(source with { Sentence = new("In the PDF", [new(true, "shore")]) }));
        if (line.Inlines.Last() is not Run { Text: "shore" })
            throw new InvalidOperationException("A recycled match must show the new search hit.");
        density = previous;
        ShowDensity(paper, plain);
        ShowRowWords(row, plain);
        if (paper.MinHeight != ReferenceHeight || line.Visibility != Visibility.Collapsed || line.Inlines.Count != 0 ||
            about.Visibility != Visibility.Collapsed)
            throw new InvalidOperationException("A recycled two-line row must keep its height without a blank third line.");

        scene = Scene(sections: [new(PickerSectionKind.Best, [hit.Row])]);
        var peek = PeekPanel(new([], "close", hit.Row.Id, new PickerPeek("Preview", false, [],
            Entry: new(new DisplayTree([]), "Entry", "Vale, 2026"), Sentence: match)));
        scene = null;
        if (peek.Child is not ScrollViewer { Content: StackPanel contents } ||
            !contents.Children.OfType<TextBlock>().Any(t => t.Text == source.Title && t.MaxLines == 0 && t.TextWrapping == TextWrapping.Wrap) ||
            !contents.Children.OfType<TextBlock>().Any(t => t.MaxLines == 0 && t.TextWrapping == TextWrapping.Wrap &&
                t.Inlines.OfType<Run>().Select(run => run.Text).SequenceEqual(match.Words.Select(word => word.Text))))
            throw new InvalidOperationException("Peek must show the full title and sentence even with a shortened entry.");
    }
}
#endif
