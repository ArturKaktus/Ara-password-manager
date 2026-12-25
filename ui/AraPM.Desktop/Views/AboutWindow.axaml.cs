using System;
using System.Diagnostics;
using System.Reflection;
using System.Windows.Input;
using AraPM.Desktop.Core;
using AraPM.Desktop.Core.Ui;
using AraPM.Desktop.ViewModels;
using Avalonia.Controls;

namespace AraPM.Desktop.Views;

public partial class AboutWindow : Window
{
    private TextBlock _statusLabel = null!;
    private StackPanel _buttonsHost = null!;

    public string TitleLabel => Localizer.T("dlg.about_title");
    public string AppName => Localizer.T("app.title");

    // Автор - карточка: имя и роль (1-я строка) + ссылка на GitHub (2-я).
    public string AuthorLabel => Localizer.T("about.author_label");
    public string AuthorNameRole =>
        $"{Localizer.T("about.author.name")} ({Localizer.T("about.author.role")})";
    public string AuthorUrl => Localizer.T("about.author.url");

    // Участники - карточка на каждого (пока один).
    public string ContributorsLabel => Localizer.T("about.contributors_label");
    public string ContributorNameRole =>
        $"{Localizer.T("about.contributor.name")} ({Localizer.T("about.contributor.role")})";
    public string ContributorUrl => Localizer.T("about.contributor.url");

    public string VersionLine =>
        $"{Localizer.T("about.version_label")}: {CurrentVersion}";
    public string AvailableLine =>
        $"{Localizer.T("about.available_label")}: {Localizer.T("about.available")}";

    public static string CurrentVersion
    {
        get
        {
            Version? v = Assembly.GetExecutingAssembly().GetName().Version;
            return v?.ToString(3) ?? "1.0.0";
        }
    }

    // Кнопки обновления ВРЕМЕННО скрыты (механизм не реализован):
    // команды остаются, контролы не показываются (Hidden = true).
    [UiButton("btn.check_update", Order = 1, Hidden = true)]
    public ICommand CheckUpdateCommand { get; }

    [UiButton("btn.update", Order = 2, Hidden = true)]
    public ICommand UpdateCommand { get; }

    [UiButton("btn.close", Order = 3)]
    public ICommand CloseCommand { get; }

    /// Команда ссылок GitHub: параметр - URL, открывается в браузере по
    /// умолчанию (Process.Start + UseShellExecute). Кнопки-ссылки в XAML
    /// передают URL через CommandParameter.
    public ICommand OpenLinkCommand { get; }

    public AboutWindow()
    {
        InitializeComponent();
        Title = Localizer.T("dlg.about_title");
        DataContext = this;

        CheckUpdateCommand = new RelayCommand(_ => ShowUpdateStub());
        UpdateCommand = new RelayCommand(_ => ShowUpdateStub());
        CloseCommand = new RelayCommand(_ => Close());
        OpenLinkCommand = new RelayCommand(OpenUrl);

        Loaded += (_, _) => Setup();
    }

    private void Setup()
    {
        _statusLabel = this.FindControl<TextBlock>("statusLabel")!;
        _buttonsHost = this.FindControl<StackPanel>("buttonsHost")!;
        UiBuilder.AddButtonsTo(_buttonsHost, this);
    }

    /// Открыть ссылку (GitHub) в браузере по умолчанию.
    private static void OpenUrl(object? parameter)
    {
        if (parameter is not string url || string.IsNullOrWhiteSpace(url))
        {
            return;
        }
        try
        {
            Process.Start(new ProcessStartInfo(url) { UseShellExecute = true });
        }
        catch
        {
            // Браузера нет / запуск заблокирован - молча игнорируем.
        }
    }

    /// Заглушка: проверка/установка обновлений не реализованы.
    private void ShowUpdateStub()
    {
        _statusLabel.Text = Localizer.T("msg.update_stub");
        _statusLabel.IsVisible = true;
    }
}
