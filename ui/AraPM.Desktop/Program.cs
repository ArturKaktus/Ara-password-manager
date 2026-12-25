using Avalonia;

namespace AraPM.Desktop;

internal static class Program
{
    [STAThread]
    static int Main(string[] args)
    {
        BuildAvaloniaApp().StartWithClassicDesktopLifetime(args);
        return 0;
    }

    public static AppBuilder BuildAvaloniaApp()
    {
        var builder = AppBuilder.Configure<App>()
            .UsePlatformDetect()
            .WithInterFont()
            .LogToTrace();

#if DEBUG
        builder = builder.WithDeveloperTools();
#endif

        return builder;
    }
}
