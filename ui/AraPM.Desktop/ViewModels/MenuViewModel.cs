using System;
using System.Windows.Input;
using AraPM.Desktop.Core.Ui;

namespace AraPM.Desktop.ViewModels;

/// Команды верхнего меню MainWindow. Сами кнопки в XAML не описаны:
/// UiBuilder в рантайме находит свойства с [UiButton] рефлексией и строит
/// MenuItem'ы с локализованными заголовками (группы: file/device/tools).
///
/// Генератора паролей в меню больше нет - генерация встроена в диалог
/// создания/редактирования записи. Кнопки «Поиск устройства» тоже нет:
/// поиск запускается автоматически при старте приложения (если в настройках
/// включена работа с устройством) и при включении этого флага. Секция
/// device исчезает из меню, если работа с устройством выключена
/// (MainWindow фильтрует группы при пересборке меню).
///
/// Обработчики инжектит MainViewModel; все они сами перехватывают исключения
/// и пишут локализованные сообщения в StatusMessage.
public sealed class MenuViewModel : ViewModelBase
{
    public MenuViewModel(
        Func<Task> newVault,
        Func<Task> openVault,
        Func<Task> saveVault,
        Func<Task> writeToDevice,
        Func<Task> readFromDevice,
        Func<Task> openSettings,
        Func<Task> openAbout)
    {
        NewVaultCommand = new AsyncRelayCommand(_ => newVault());
        OpenVaultCommand = new AsyncRelayCommand(_ => openVault());
        SaveVaultCommand = new AsyncRelayCommand(_ => saveVault());
        WriteToDeviceCommand = new AsyncRelayCommand(_ => writeToDevice());
        ReadFromDeviceCommand = new AsyncRelayCommand(_ => readFromDevice());
        OpenSettingsCommand = new AsyncRelayCommand(_ => openSettings());
        OpenAboutCommand = new AsyncRelayCommand(_ => openAbout());
    }

    [UiButton("menu.new_vault", Menu = "file", Order = 1)]
    public ICommand NewVaultCommand { get; }

    [UiButton("menu.open_vault", Menu = "file", Order = 2)]
    public ICommand OpenVaultCommand { get; }

    [UiButton("menu.save_vault", Menu = "file", Order = 3)]
    public ICommand SaveVaultCommand { get; }

    [UiButton("menu.write_device", Menu = "device", Order = 1)]
    public ICommand WriteToDeviceCommand { get; }

    [UiButton("menu.read_device", Menu = "device", Order = 2)]
    public ICommand ReadFromDeviceCommand { get; }

    [UiButton("menu.settings", Menu = "tools", Order = 1)]
    public ICommand OpenSettingsCommand { get; }

    [UiButton("menu.about", Menu = "tools", Order = 2)]
    public ICommand OpenAboutCommand { get; }
}
