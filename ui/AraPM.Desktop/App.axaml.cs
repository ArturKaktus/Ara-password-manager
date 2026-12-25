using Avalonia;
using Avalonia.Controls;
using Avalonia.Controls.ApplicationLifetimes;
using Avalonia.Markup.Xaml;
using AraPM.Desktop.Core;
using AraPM.Desktop.ViewModels;
using AraPM.Desktop.Views;

namespace AraPM.Desktop;

public partial class App : Application
{
    private RustBridgeClient? _bridge;
    private AraApi? _api;
    private AppSettings? _settings;

    public override void Initialize()
    {
        AvaloniaXamlLoader.Load(this);
    }

    public override void OnFrameworkInitializationCompleted()
    {
        _settings = AppSettings.Load();
        Localizer.SetLanguage(_settings.Language);
        ApplyTheme(_settings.Theme);
        _settings.PropertyChanged += (_, e) =>
        {
            if (e.PropertyName == nameof(AppSettings.Theme))
            {
                ApplyTheme(_settings.Theme);
            }
        };

        _bridge = new RustBridgeClient();
        _api = new AraApi(_bridge);

        var vm = new MainViewModel(_api, _bridge, _settings);
        var window = new MainWindow(vm);

        if (ApplicationLifetime is IClassicDesktopStyleApplicationLifetime desktop)
        {
            desktop.MainWindow = window;

            desktop.Exit += (_, _) =>
            {
                try
                {
                    if (_bridge != null)
                    {
                        _ = _bridge.DisposeAsync();
                    }
                }
                catch
                {

                }
            };
        }

        window.Show();

        base.OnFrameworkInitializationCompleted();
    }

    private void ApplyTheme(string theme)
    {
        RequestedThemeVariant = theme == "light"
            ? Avalonia.Styling.ThemeVariant.Light
            : Avalonia.Styling.ThemeVariant.Dark;
    }
}
