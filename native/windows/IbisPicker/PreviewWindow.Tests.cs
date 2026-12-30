#if DEBUG
namespace IbisPicker;

public sealed partial class PreviewWindow
{
    // Deliver the requested reply synchronously, with the option to change
    // the reader between sending a request and receiving its result.
    private sealed class PageReplies() : PreviewEngine(_ => throw new InvalidOperationException())
    {
        internal readonly List<PreviewWireActRequest> Sent = [];
        internal Action? BeforeReply;
        internal PreviewWireScreen Drawing = new(false, [], true, 1, "", false, false, "", 3,
            new(1, 0), true, false, 0, false, PreviewWireAction.Cite,
            Selection: new(9, "41", [], "East wind"));
        internal PreviewWireEffect Answer = new PreviewWireEffectCopy("“East wind” (Vale, 2020, p. 52)", Notice: "Copied");

        protected override Task<PreviewWireReply> Call<T>(EngineMethod<T, PreviewWireReply> method, T request,
            CancellationToken token)
        {
            if (request is PreviewWirePlaceRequest input)
            {
                if (input.Input is PreviewWireInputField field) Drawing = Drawing with { Field = field.Text };
                return Task.FromResult<PreviewWireReply>(new PreviewWireReplyScreen(Drawing));
            }
            if (request is not PreviewWireActRequest action)
                throw new InvalidOperationException("Unexpected Reader request.");
            if (action.Preview == true)
                return Task.FromResult<PreviewWireReply>(new PreviewWireReplyCitation("Cite", [], "one", "Vale, 2020"));
            Sent.Add(action);
            if (action.Action is PreviewWireAction.CopyWithCitation or PreviewWireAction.Cite)
            {
                Drawing = Drawing with { Number = 4, Submit = PreviewWireAction.Resume };
                return Task.FromResult<PreviewWireReply>(new PreviewWireReplyEffect([], new PreviewWireEffectPage("Page?")));
            }
            if (action.Action != PreviewWireAction.Resume)
                throw new InvalidOperationException("The page answer started another command.");
            BeforeReply?.Invoke();
            return Task.FromResult<PreviewWireReply>(new PreviewWireReplyEffect([], Answer));
        }
    }

    internal static void CheckPageAnswers()
    {
        var replies = new PageReplies();
        var copies = new List<string>();
        var reader = new PreviewWindow(new("key", Key: "tides"), pickerTurn: _ => throw new InvalidOperationException())
        {
            engine = replies,
            writeCopy = (text, _, _) => { copies.Add(text); return true; },
            document = new(replies, 1, "tides", "one", "Tides", null, null, 2, null, null,
                new("tides", "fixture"), new(new(1, 0), "one"), null),
            page = new(1, 600000, 800000, 0, "41", "41", "41"),
        };
        try
        {
            reader.UpdateActions();
            void Ask(bool cite = false)
            {
                replies.Sent.Clear();
                replies.BeforeReply = null;
                replies.Drawing = replies.Drawing with { Number = 3, Field = "", Submit = PreviewWireAction.Cite };
                reader.screen = replies.Drawing;
                reader.pages.Text = "";
                if (cite) reader.citationRevision = "one";
                var ask = reader.RunAction(cite ? "cite" : "copy-with-citation");
                if (!ask.IsCompletedSuccessfully || reader.screen?.Submit != PreviewWireAction.Resume ||
                    replies.Sent is not [{ Selection: 9, Screen: 3 }] ||
                    replies.Sent[0].Action != (cite ? PreviewWireAction.Cite : PreviewWireAction.CopyWithCitation))
                    throw new InvalidOperationException("Erasing the printed number must ask for a page on this passage.");
                reader.pages.Text = "52";
            }

            Ask();
            if (copies.Count != 0) throw new InvalidOperationException("Copied before the page answer.");
            reader.SubmitPages(false);
            reader.SubmitPages(true);
            if (reader.pageSubmission is not { IsCompletedSuccessfully: true } ||
                replies.Sent is not [_, { Action: PreviewWireAction.Resume, Selection: 9, Page: 1, Screen: 4 }] ||
                copies is not ["“East wind” (Vale, 2020, p. 52)"])
                throw new InvalidOperationException("Return must finish the requested quotation exactly once.");

            Ask();
            reader.screen = null;
            reader.SubmitPages(false);
            if (replies.Sent.Count != 1 || reader.screen is not null)
                throw new InvalidOperationException("A stale page answer reached the engine.");

            Ask();
            replies.BeforeReply = reader.ForgetSelection;
            reader.SubmitPages(false);
            if (reader.pageSubmission is not { IsCompletedSuccessfully: true } || replies.Sent.Count != 2 || copies.Count != 1)
                throw new InvalidOperationException("A late quotation escaped after its selection changed.");

            Ask();
            var first = reader.document!;
            replies.BeforeReply = () => reader.document = first with { Connection = new object() };
            reader.SubmitPages(false);
            if (copies.Count != 1)
                throw new InvalidOperationException("A document number reused on a new connection received an old quote.");
            reader.document = first;

            Ask(cite: true);
            int refreshed = 0;
            reader.refreshPicker = () => refreshed++;
            replies.Answer = new PreviewWireEffectAdded(PreviewWireNext.Deliver, "Added");
            replies.BeforeReply = () =>
            {
                reader.screen = null;
                reader.refreshPicker = () => throw new InvalidOperationException("Refreshed the replacement picker.");
            };
            reader.SubmitPages(false);
            if (reader.pageSubmission is not { IsCompletedSuccessfully: true } || refreshed != 1 ||
                reader.Notice.Message == "Added" || copies.Count != 1)
                throw new InvalidOperationException("A late addition must refresh only the original picker once.");

            Ask(cite: true);
            reader.refreshPicker = () => refreshed++;
            reader.SubmitPages(false);
            if (reader.pageSubmission is not { IsCompletedSuccessfully: true } || refreshed != 2 ||
                reader.Notice.Message != "Added")
                throw new InvalidOperationException("A current addition must notify the picker just once and show its receipt.");
        }
        finally
        {
            reader.document = null;
            reader.Close();
        }
    }
}
#endif
