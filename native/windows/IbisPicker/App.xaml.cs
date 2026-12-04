using Microsoft.UI.Xaml;

namespace IbisPicker;

public partial class App : Application
{
    private PickerWindow? window;

    public App() => InitializeComponent();

    protected override void OnLaunched(LaunchActivatedEventArgs args)
    {
        window = new PickerWindow();
        if (!Environment.GetCommandLineArgs().Skip(1).Contains(WindowsLoginItem.StartupArgument, StringComparer.OrdinalIgnoreCase))
            window.ShowPopup();
    }
}
