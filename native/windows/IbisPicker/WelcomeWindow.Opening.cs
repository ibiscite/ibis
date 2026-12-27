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
    private readonly List<Border> pages = [];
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
        Stage.Visibility = Visibility.Visible;
        PageScroll.Visibility = Back.Visibility = Instruction.Visibility = Styles.Visibility = Next.Visibility =
            Line.Visibility = Visibility.Collapsed;
        Dock.Visibility = Show(State.Question);
        Bar.Visibility = Alternative.Visibility = Show(!State.Question);
        if (State.Question)
        {
            Heading.Text = Text(Words.Opening.Question);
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
        pages.Clear();
        var tiles = Tiles(3, (Words.Places.Length + 2) / 3);
        foreach (var (index, place) in Words.Places.Index())
        {
            var page = new Border
            {
                Width = 262, MinHeight = 178, Padding = new Thickness(DesignTokens.GapSection),
                Child = Document(place, sample: true, small: true),
            };
            page.PointerEntered += (_, _) => Highlight(index);
            page.Tapped += (_, _) => Choose(index);
            pages.Add(page);
            AddTile(tiles, index, page);
            var button = new Button { Content = Text(place.Title), ContentTemplate = Layout.Resources["WelcomeActionLabel"] as DataTemplate };
            AutomationProperties.SetAutomationId(button, $"Place{place.Id}");
            AutomationProperties.SetHelpText(button, $"{Text(place.Document)}. {place.Citation}");
            button.PointerEntered += (_, _) => Highlight(index);
            button.GotFocus += (_, _) => Highlight(index);
            button.Click += (_, _) => Choose(index);
            Dock.Children.Add(button);
        }
        Stage.Child = tiles;
        Highlight(Math.Max(0, Array.FindIndex(Words.Places, p => p.Id == State.Place)));
        FocusAfterLayout((Button)Dock.Children[selected]);
    }

    private void Highlight(int index)
    {
        selected = index;
        for (int i = 0; i < pages.Count; i++)
        {
            pages[i].Style = Look(i == index ? "SelectedPaper" : "Paper");
            ((Button)Dock.Children[i]).Style = (Style)Application.Current.Resources[i == index ? "AccentButtonStyle" : "SubtleButtonStyle"];
        }
    }

    private void Choose(int index)
    {
        if (!Still && !navigating)
            ConnectedAnimationService.GetForCurrentView().PrepareToAnimate("WelcomePage", pages[index]);
        Step(new WelcomeActionChoose(Words.Places[index].Id));
    }

    private void NavigateDock(KeyRoutedEventArgs args)
    {
        int right = Layout.FlowDirection == FlowDirection.RightToLeft ? -1 : 1;
        int delta = args.Key switch
        {
            VirtualKey.Left => -right,
            VirtualKey.Right => right,
            VirtualKey.Up => -3,
            VirtualKey.Down => 3,
            _ => 0,
        };
        if (delta != 0)
        {
            int index = (selected + delta + pages.Count) % pages.Count;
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
