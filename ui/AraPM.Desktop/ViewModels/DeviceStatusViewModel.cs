using AraPM.Desktop.Core;
using Avalonia.Media;

namespace AraPM.Desktop.ViewModels;

/// Статус устройства для нижней полосы MainWindow: локализованный текст
/// состояния, имя устройства и цветной индикатор (кисть). Обновляется из
/// нотификаций device.event (MainViewModel маршалит в UI-поток).
public sealed class DeviceStatusViewModel : ViewModelBase
{
    // Кисти создаём один раз: создание объекта кисти не привязано к UI-потоку,
    // важно лишь не мутировать визуальное дерево вне UI-потока.
    private static readonly SolidColorBrush ConnectedBrush = new(Color.FromArgb(255, 46, 171, 76));   // зелёный
    private static readonly SolidColorBrush SearchingBrush = new(Color.FromArgb(255, 230, 162, 60));  // оранжевый
    private static readonly SolidColorBrush BusyBrush = new(Color.FromArgb(255, 60, 120, 216));       // синий
    private static readonly SolidColorBrush DisconnectedBrush = new(Color.FromArgb(255, 140, 140, 140)); // серый
    private static readonly SolidColorBrush ErrorBrush = new(Color.FromArgb(255, 208, 64, 64));       // красный

    public string StateText
    {
        get;
        private set => SetProperty(ref field, value);
    } = Localizer.T("status.disconnected");

    /// Сырое состояние моста ("Connected"/"Searching"/"Busy"/"Error"/иное).
    /// Нужно MainViewModel для автоскан при старте: искать, если не подключено.
    public string RawState => _rawState;

    public string DeviceName
    {
        get;
        private set => SetProperty(ref field, value);
    } = "";

    public SolidColorBrush StatusBrush
    {
        get;
        private set => SetProperty(ref field, value);
    } = DisconnectedBrush;

    /// Применение уведомления device.event (state/port/device_name/message).
    public void Apply(DeviceEventInfo? info)
    {
        if (info == null)
        {
            return;
        }
        ApplyState(info.State, info.DeviceName, info.Port);
    }

    /// Применение ответа device.status (синхронизация после события).
    public void ApplySnapshot(DeviceSnapshot snapshot) =>
        ApplyState(snapshot.State, snapshot.DeviceName, snapshot.Port);

    private void ApplyState(string state, string? deviceName, string? port)
    {
        _rawState = state; // запоминаем сырое состояние для RefreshLocalized
        (string text, SolidColorBrush brush) = state switch
        {
            "Connected" => (Localizer.T("status.connected"), ConnectedBrush),
            "Searching" => (Localizer.T("status.searching"), SearchingBrush),
            "Busy" => (Localizer.T("status.busy"), BusyBrush),
            "Error" => (Localizer.T("status.error"), ErrorBrush),
            _ => (Localizer.T("status.disconnected"), DisconnectedBrush),
        };

        StateText = text;
        StatusBrush = brush;
        DeviceName = deviceName ?? (port != null ? port : "");
    }

    /// При смене языка - перерисовать текст состояния (сырое состояние
    /// запоминается в ApplyState).
    public void RefreshLocalized() =>
        ApplyState(_rawState, DeviceName, null);

    private string _rawState = "Disconnected";
}
