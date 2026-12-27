#if DEBUG
using Microsoft.UI.Xaml;

namespace IbisPicker;

public sealed partial class WelcomeWindow
{
    // Exercise the Windows side of the contract without writing preferences or registering a global shortcut.
    internal static void CheckIntroduction()
    {
        var session = new WelcomeSession();
        var changes = new List<SettingsChangeRequest>();
        WelcomeWindow Open() => new(session, true, (_, request) => changes.Add(request), (_, _, _) => { }, () => { },
            new(() => "Ctrl+Shift+Y", (_, _) => { }, _ => { }), () => { }, () => { });

        var state = new WelcomeState([], true, [], false, OnboardingMomentId.Cite, true, "apa", false, true, "apa");
        var welcome = Open();
        welcome.Present(new(WelcomeEffect.None, state), new WelcomeActionStart(true, false));
        if (welcome.Dock.Children.Count != Words.Places.Length || welcome.Stage.Visibility != Visibility.Collapsed ||
            welcome.PageScroll.Visibility != Visibility.Visible || welcome.Sheet.Child is null ||
            !session.ShownSample || state.Practiced || state.Cited.Length != 0)
            throw new InvalidOperationException("First run must offer every place immediately, with one sample and no practice.");

        welcome.Highlight(1);
        welcome.PreviewPage(2);
        if (welcome.selected != 1 || welcome.previewed != 2 || session.State != state)
            throw new InvalidOperationException("Pointing at another sheet must not move keyboard focus.");

        state = state with { Opening = false, Question = false, Place = OnboardingPlaceId.Latex,
            Instruction = PracticeProgress.Opened, Style = "cite", Output = "cite" };
        welcome.Present(new(WelcomeEffect.None, state), new WelcomeActionBack());
        if (welcome.Practice is not { Output: "cite", Words: "Shannon" } || welcome.Alternative.Visibility != Visibility.Visible)
            throw new InvalidOperationException("Back must restore the skipped practice and its place.");
        welcome.Close();
        if (session.State != state || changes.Count != 0)
            throw new InvalidOperationException("Closing Welcome must preserve the moment without saving.");

        welcome = Open();
        state = state with { Moment = OnboardingMomentId.Ready, Instruction = null };
        welcome.Present(new(WelcomeEffect.None, state), new WelcomeActionNext());
        welcome.Present(new(WelcomeEffect.Finish, state), new WelcomeActionNext());
        if (changes is not [SettingsChangeRequestFinishWelcome { Place: WritingPlace.Latex, Practiced: false }] ||
            welcome.Next.IsEnabled || welcome.Rows.IsClosed)
            throw new InvalidOperationException("Wait for Done to save the selected place once.");
        welcome.Rows.Complete(changes[0], Text("requestFailed"));
        if (welcome.Rows.IsClosed || !welcome.Next.IsEnabled || session.State != state)
            throw new InvalidOperationException("A refused save must leave Done available to retry.");
        welcome.Present(new(WelcomeEffect.Finish, state), new WelcomeActionNext());
        welcome.Rows.Complete(changes[1], null);
        if (session.State is not null || !welcome.Rows.IsClosed)
            throw new InvalidOperationException("Only a successful finish starts over.");

        welcome = Open();
        welcome.Present(new(WelcomeEffect.Close, state with { FirstRun = false }), new WelcomeActionNext());
        if (session.State is not null || !welcome.Rows.IsClosed || changes.Count != 2)
            throw new InvalidOperationException("Help replay must not change settings.");
    }
}
#endif
