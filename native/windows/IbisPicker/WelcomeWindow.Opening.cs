using System.Runtime.InteropServices;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media.Animation;
using Windows.System;

namespace IbisPicker;

public sealed partial class WelcomeWindow
{
    private readonly DispatcherTimer openingTimer = new();
    private int previewed = -1;
    private int selected;

    [DllImport("user32.dll", EntryPoint = "SystemParametersInfoW")]
    private static extern bool SystemParametersInfo(uint action, uint parameter, out int value, uint flags);

    private bool Still => !system.AnimationsEnabled ||
        (SystemParametersInfo(0x0046 /* SPI_GETSCREENREADER */, 0, out int reader, 0) && reader != 0) ||
        AutomationPeer.ListenerExists(AutomationEvents.LiveRegionChanged);

    private void DrawOpening()
    {
        openingTimer.Stop();
        openingTimer.Tick -= NextScene;
        Stage.Visibility = Show(!State.Question);
        PageScroll.Visibility = Show(State.Question);
        Back.Visibility = Instruction.Visibility = Styles.Visibility = Next.Visibility =
            Line.Visibility = Visibility.Collapsed;
        Dock.Visibility = Show(State.Question);
        Bar.Visibility = Alternative.Visibility = Show(!State.Question);
        if (State.Question)
        {
            Heading.Text = Text(Words.Opening.Question);
            Stage.Child = null;
            Sheet.Visibility = Visibility.Visible;
            Sheet.MinHeight = 224;
            Setup.Visibility = Visibility.Collapsed;
            Beside.Width = new GridLength(1, GridUnitType.Star);
            Controls.Width = GridLength.Auto;
            Desk.ColumnSpacing = 0;
            PageScroll.ChangeView(null, 0, null, disableAnimation: true);
            DrawDock();
            return;
        }
        Alternative.Content = Text(Words.Opening.Skip);
        FocusAfterLayout(Alternative);
        openingTimer.Tick += NextScene;
        DrawScene();
    }

    private void NextScene(object? sender, object args)
    {
        openingTimer.Stop();
        if (Rows.IsClosed || State.Question)
            return;
        if (Still || ++session.Scene >= 3 + Words.Places.Length)
            Step(new WelcomeActionQuestion());
        else
            DrawScene();
    }

    private void DrawScene()
    {
        var opening = Words.Opening;
        int scene = session.Scene;
        Heading.Text = Text(scene switch { 0 => opening.Idea, 1 => opening.Kept, 2 => opening.Found, _ => opening.Everywhere });
        if (scene == 0)
        {
            Stage.Child = new BitmapIcon
            {
                UriSource = new Uri("ms-appx:///Assets/WelcomeMark.png"),
                ShowAsMonochrome = false, Width = 136, Height = 136, FlowDirection = FlowDirection.LeftToRight,
            };
        }
        else if (scene == 1)
        {
            var key = Label(Rows.LiveShortcut ?? OpeningShortcut.Shown(Rows.Saved?.Shortcut ?? OpeningShortcut.Default), 24);
            key.HorizontalAlignment = HorizontalAlignment.Center;
            var shelf = Tiles(2, (opening.Shelf.Length + 1) / 2);
            foreach (var (index, paper) in opening.Shelf.Index())
                AddTile(shelf, index, Paper(paper, false));
            Stage.Child = Stack(DesignTokens.GapSection, key, shelf);
        }
        else if (scene == 2)
            Stage.Child = Paper(opening.Shelf.First(paper => paper.Chosen), true);
        else
        {
            var place = Words.Places[scene - 3];
            Stage.Child = Stack(DesignTokens.GapGroup, Label(Text(place.Title)),
                new Border { Style = Look("Paper"), Child = Document(place, sample: true), Width = 530, MinHeight = 280 });
        }
        Stage.Child.Transitions = new TransitionCollection { new EntranceThemeTransition() };
        openingTimer.Interval = TimeSpan.FromMilliseconds(scene switch { 0 => 1950, 1 => 2700, 2 => 1650, _ => 1150 });
        openingTimer.Start();

        Border Paper(OnboardingPaper paper, bool large) => new()
        {
            Style = Look("Paper"), Width = large ? 510 : 400,
            Padding = new Thickness(large ? DesignTokens.GapPage : DesignTokens.GapRelated),
            Child = Stack(DesignTokens.GapTight, Label(paper.Title, large ? 26 : 14), Quiet($"{paper.Author}   {paper.Year}")),
        };
    }

    private static Grid Tiles(int columns, int rows)
    {
        var grid = new Grid { ColumnSpacing = DesignTokens.GapGroup, RowSpacing = DesignTokens.GapGroup };
        for (int i = 0; i < columns; i++)
            grid.ColumnDefinitions.Add(new ColumnDefinition());
        for (int i = 0; i < rows; i++)
            grid.RowDefinitions.Add(new RowDefinition());
        return grid;
    }

    private static void AddTile(Grid grid, int index, FrameworkElement tile)
    {
        Grid.SetColumn(tile, index % grid.ColumnDefinitions.Count);
        Grid.SetRow(tile, index / grid.ColumnDefinitions.Count);
        grid.Children.Add(tile);
    }

    private void DrawDock()
    {
        Dock.Children.Clear();
        Dock.ColumnDefinitions.Clear();
        previewed = -1;
        foreach (var (index, place) in Words.Places.Index())
        {
            var button = new Button
            {
                Content = Text(place.Title), ContentTemplate = (DataTemplate)Layout.Resources["WelcomeActionLabel"],
                HorizontalAlignment = HorizontalAlignment.Stretch, FontSize = 14 * TypeScale,
            };
            AutomationProperties.SetAutomationId(button, $"Place{place.Id}");
            AutomationProperties.SetHelpText(button, $"{Text(place.Document)}. {place.Citation}");
            button.PointerEntered += (_, _) => PreviewPage(index);
            button.PointerExited += (_, _) => PreviewPage(selected);
            button.GotFocus += (_, _) => Highlight(index);
            button.Click += (_, _) => Choose(index);
            Dock.Children.Add(button);
        }
        FitDock();
        Highlight(Math.Max(0, Array.FindIndex(Words.Places, p => p.Id == (State.Place ?? Words.Opening.SamplePlace))));
        FocusAfterLayout((Button)Dock.Children[selected]);
    }

    private void FitDock()
    {
        int columns = Layout.ActualWidth >= 780 * ReadingScale ? Words.Places.Length : 3;
        if (Dock.ColumnDefinitions.Count == columns)
            return;
        Dock.ColumnDefinitions.Clear();
        Dock.RowDefinitions.Clear();
        for (int i = 0; i < columns; i++)
            Dock.ColumnDefinitions.Add(new ColumnDefinition());
        for (int i = 0; i < Dock.Children.Count; i++)
        {
            if (i % columns == 0)
                Dock.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            var button = (Button)Dock.Children[i];
            Grid.SetRow(button, i / columns);
            Grid.SetColumn(button, i % columns);
        }
    }

    // Pointing previews a different sheet. Arrow keys and Return still belong to
    // the focused button, even if the pointer rests on another page.
    private void PreviewPage(int index)
    {
        if (previewed == index || !State.Opening || !State.Question)
            return;
        previewed = index;
        bool land = State.FirstRun && !session.ShownSample && !Still;
        session.ShownSample = true;
        Sheet.Child = Document(Words.Places[index], sample: true, land: land);
    }

    private void Highlight(int index)
    {
        selected = index;
        PreviewPage(index);
        for (int i = 0; i < Dock.Children.Count; i++)
            ((Button)Dock.Children[i]).Style = (Style)Application.Current.Resources[i == index ? "AccentButtonStyle" : "SubtleButtonStyle"];
    }

    private void Choose(int index) => Step(new WelcomeActionChoose(Words.Places[index].Id));

    private void NavigateDock(KeyRoutedEventArgs args)
    {
        int right = Layout.FlowDirection == FlowDirection.RightToLeft ? -1 : 1;
        int delta = args.Key switch
        {
            VirtualKey.Left => -right,
            VirtualKey.Right => right,
            VirtualKey.Up => Dock.RowDefinitions.Count == 1 ? -1 : -Dock.ColumnDefinitions.Count,
            VirtualKey.Down => Dock.RowDefinitions.Count == 1 ? 1 : Dock.ColumnDefinitions.Count,
            _ => 0,
        };
        if (delta != 0)
        {
            int index = (selected + delta + Dock.Children.Count) % Dock.Children.Count;
            Highlight(index);
            ((Button)Dock.Children[index]).Focus(FocusState.Keyboard);
            args.Handled = true;
        }
        else if (args.Key == VirtualKey.Enter)
        {
            args.Handled = true;
            Choose(selected);
        }
    }
}
