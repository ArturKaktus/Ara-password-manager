using System;
using System.Threading.Tasks;
using Avalonia.Controls;
using Avalonia.Threading;
using AraPM.Desktop.Core;
using AraPM.Desktop.Views;

namespace AraPM.Desktop.ViewModels;

/// Главная VM: дерево групп, таблица записей, статус устройства, меню.
///
/// MVVM-паттерн: View (MainWindow) только привязывается, маралит события
/// выбора и строит меню/контекстные меню через UiBuilder (рефлексия по
/// [UiButton]); вся асинхронная работа идёт через AraApi/RustBridgeClient.
///
/// ВАЖНО про потоки: все публичные async-меты вызваются из UI-потока и НЕ
/// используют ConfigureAwait(false) перед мутацией коллекций/статуса -
/// продолжение выполняется в захваченном UI-контексте. ConfigureAwait(false)
/// здесь приводит к вылетам Avalonia при смене языка и поиске устройства
/// (мутация ObservableCollection с фонового потока). Фоновые нотификации моста
/// маршалятся наружу через Dispatcher.UIThread.Post.
public sealed class MainViewModel : ViewModelBase
{
    private readonly AraApi _api;
    private readonly RustBridgeClient _bridge;

    public LocalizedTexts Texts { get; } = new();
    public GroupsTreeViewModel Groups { get; }
    public RecordsTableViewModel Records { get; }
    public DeviceStatusViewModel Device { get; } = new();
    public MenuViewModel Menu { get; }

    /// Настройки приложения (язык/тема/устройство). MainWindow и App
    /// подписаны на PropertyChanged этих же настроек.
    public AppSettings Settings { get; }

    /// Зеркало Settings.DeviceEnabled для привязок (IsVisible секций Device).
    public bool IsDeviceEnabled => Settings.DeviceEnabled;

    /// MainWindow проставляет себя, чтобы диалоги открывались с владельцем.
    public Window? OwnerWindow { get; set; }

    public string StatusMessage
    {
        get;
        set => SetProperty(ref field, value);
    } = "";

    public bool HasVault
    {
        get;
        set => SetProperty(ref field, value);
    }

    // Хранилище без файла: bridge держит его в памяти (vault.new), пока
    // пользователь не сохранит на диск. Флаг нужен, чтобы не вызывать
    // vault.new повторно (он ЗАНОВО обнуляет состояние).
    private bool _inMemoryVault;

    /// Гарантировать наличие хранилища перед операциями с группами/записями:
    //  если файла нет, а в памяти пусто - создать хранилище в памяти.
    private async Task<bool> EnsureVaultAsync()
    {
        if (HasVault || _inMemoryVault)
        {
            return true;
        }
        try
        {
            await _api.NewVaultAsync();
            _inMemoryVault = true;
            await RefreshAllAsync();
            return true;
        }
        catch (Exception ex)
        {
            ReportError(ex);
            return false;
        }
    }

    public MainViewModel(AraApi api, RustBridgeClient bridge, AppSettings settings)
    {
        _api = api;
        _bridge = bridge;
        Settings = settings;

        // Контекстные команды передаются сюда из MainViewModel: VM таблиц и
        // дерева знает только «что» делать, а диалоги/API/обновление - здесь.
        Groups = new GroupsTreeViewModel(
            CreateGroupAsync, RenameGroupAsync, RemoveGroupAsync);
        Records = new RecordsTableViewModel(
            api, CreateRecordInSelectedGroupAsync, CanCreateRecord,
            EditRecordAsync, DeleteRecordAsync);

        // Генератора пароля в меню нет: генерация встроена в диалог записи.
        // Кнопки поиска устройства нет: поиск стартует автоматически
        // (см. AutoSearchDeviceAsync - вызывается при первом RefreshAll и
        // при включении DeviceEnabled в настройках).
        Menu = new MenuViewModel(
            NewVaultAsync, OpenVaultAsync, SaveVaultAsync,
            WriteToDeviceAsync, ReadFromDeviceAsync,
            OpenSettingsAsync, OpenAboutAsync);

        // Нотификации устройства приходят с фонового потока read-loop моста -
        // маршалим в UI-поток через Dispatcher (правило: мутации UI только там).
        _bridge.DeviceEvent += info => Dispatcher.UIThread.Post(() => OnDeviceEvent(info));

        // Смена DeviceEnabled/Language в настройках - сигнал перестроить UI.
        // Включили работу с устройством - сразу запускаем поиск: если стоит
        // чекбокс и устройства нет, поиск должен идти постоянно.
        Settings.PropertyChanged += (_, e) =>
        {
            if (e.PropertyName == nameof(AppSettings.DeviceEnabled)
                || e.PropertyName == nameof(AppSettings.Language))
            {
                Raise(nameof(IsDeviceEnabled));
            }
            if (e.PropertyName == nameof(AppSettings.DeviceEnabled)
                && Settings.DeviceEnabled)
            {
                _ = AutoSearchDeviceAsync();
            }
        };
    }

    // ----- данные
    /// Полное обновление: состояние хранилища → дерево → записи выбранной группы.
    public async Task RefreshAllAsync()
    {
        try
        {
            var snapshot = await _api.GetStateAsync();

            uint? previousSelectedId = Groups.SelectedNode?.Id;

            HasVault = snapshot.FilePath != null;
            Groups.Rebuild(snapshot.Groups);

            // После перестройки старые ссылки на узлы невалидны -
            // ищем новый узел по Id прежнего выбора.
            GroupTreeNode? selected = previousSelectedId is uint id
                ? GroupsTreeViewModel.FindById(Groups.RootNodes, id)
                : null;
            Groups.SelectedNode = selected;

            await Records.LoadForGroupAsync(selected?.Id ?? 0);

            StatusMessage = HasVault
                ? Localizer.T("app.title")
                : _inMemoryVault
                    ? Localizer.T("msg.vault_in_memory")
                    : Localizer.T("status.no_vault");

            // Автоскан устройства: при первом RefreshAll (и после включения
            // флага в настройках) запускаем поиск, если устройство не занято.
            await AutoSearchDeviceAsync();
        }
        catch (Exception ex)
        {
            ReportError(ex);
        }
    }

    /// Выбор группы (вызывается из SelectionChanged TreeView в UI-потоке).
    public async Task SelectGroupAsync(GroupTreeNode node)
    {
        Groups.SelectedNode = node;
        try
        {
            await Records.LoadForGroupAsync(node.Id);
        }
        catch (Exception ex)
        {
            ReportError(ex);
        }
    }

    private async Task ReloadRecordsAsync()
    {
        var selected = Groups.SelectedNode;
        if (selected != null)
        {
            await Records.LoadForGroupAsync(selected.Id);
        }
    }

    private void ReportError(Exception ex) =>
        StatusMessage = ex switch
        {
            RpcException rpc => rpc.Message,
            BridgeNotFoundException notFound => notFound.Message,
            BridgeDisconnectedException disconnected => disconnected.Message,
            _ => Localizer.T("error.generic"),
        };

    // ----- устройство
    /// Если работа с устройством выключена в настройках - команды блокируются
    /// с локализованным сообщением (меню Device при этом скрыто, см. MainWindow).
    private bool DeviceAllowed()
    {
        if (!Settings.DeviceEnabled)
        {
            StatusMessage = Localizer.T("error.device_disabled");
            return false;
        }
        return true;
    }

    private void OnDeviceEvent(DeviceEventInfo? info)
    {
        try
        {
            Device.Apply(info);
            // Событие уже обновило текст; дополнительно сверяемся со статусом
            // (имя устройства/порт приходят только в ответе device.status).
            _ = RefreshDeviceStatusAsync();
        }
        catch (Exception)
        {
            // Нотификация не должна ронять приложение ни при каких данных.
        }
    }

    private async Task RefreshDeviceStatusAsync()
    {
        try
        {
            var snapshot = await _api.DeviceStatusAsync();
            Device.ApplySnapshot(snapshot);
        }
        catch (Exception)
        {
            // Событие уже отразило смену состояния - молча игнорируем.
        }
    }

    // Кнопки поиска в меню нет - поиск всегда запущен, если включена работа
    // с устройством: при старте приложения и при смене флага DeviceEnabled.
    private async Task SearchDeviceAsync()
    {
        if (!DeviceAllowed())
        {
            return;
        }
        try
        {
            await _api.StartDeviceSearchAsync();
            StatusMessage = Localizer.T("msg.search_started");
        }
        catch (Exception ex)
        {
            ReportError(ex);
        }
    }

    // Флаг: запускать поиск только один раз за сессию флага (RefreshAll
    // вызывается и после операций над хранилищем - повторный скан не нужен).
    private bool _autoSearchStarted;

    private async Task AutoSearchDeviceAsync()
    {
        if (_autoSearchStarted || !Settings.DeviceEnabled)
        {
            return;
        }
        // Ищем только если устройство не подключено и не в работе.
        if (Device.RawState is "Connected" or "Busy" or "Searching")
        {
            return;
        }
        _autoSearchStarted = true;
        await SearchDeviceAsync();
    }

    public async Task WriteToDeviceAsync()
    {
        if (!DeviceAllowed())
        {
            return;
        }
        try
        {
            // Официальный протокол требует 4-значный PIN синхронизации
            // (не пароль хранилища и не пароль .kkd).
            string? pin = await UiDialogHost.ShowPinDialogAsync(OwnerWindow, "dlg.device_pin_prompt");
            if (pin == null)
            {
                return;
            }
            var outcome = await _api.SyncWriteToDeviceAsync(pin);
            StatusMessage = outcome.Result switch
            {
                "success" => Localizer.T("msg.sync_write_success"),
                "no_records" => Localizer.T("error.no_records"),
                "no_device" => Localizer.T("error.device_not_connected"),
                _ => Localizer.T("error.generic"),
            };
        }
        catch (Exception ex)
        {
            ReportError(ex);
        }
    }

    public async Task ReadFromDeviceAsync()
    {
        if (!DeviceAllowed())
        {
            return;
        }
        try
        {
            string? pin = await UiDialogHost.ShowPinDialogAsync(OwnerWindow, "dlg.device_pin_prompt");
            if (pin == null)
            {
                return;
            }
            var outcome = await _api.SyncReadFromDeviceAsync(pin);
            StatusMessage = outcome.Result switch
            {
                "success" => Localizer.T("msg.sync_read_success", outcome.Records.Count),
                "no_device" => Localizer.T("error.device_not_connected"),
                _ => Localizer.T("error.generic"),
            };
            // Бэкенд замещает хранилище прочитанным (папки + записи) -
            // перечитываем снимок, чтобы дерево и записи обновились.
            if (outcome.Result == "success")
            {
                await RefreshAllAsync();
            }
        }
        catch (Exception ex)
        {
            ReportError(ex);
        }
    }

    // ----- группы
    /// «Создать группу» из контекстного меню дерева. Работает и без файла:
    /// при отсутствии хранилища создаём его в памяти (EnsureVaultAsync),
    /// синтетический корень после этого - уже реальный корень (Id = 1).
    public async Task CreateGroupAsync(GroupTreeNode parent)
    {
        if (!await EnsureVaultAsync())
        {
            return;
        }

        try
        {
            // Заголовок окна - «Создание группы» (не общий «Ввод»).
            string? name = await UiDialogHost.ShowTextInputAsync(
                OwnerWindow, "dlg.group_title_prompt", "dlg.create_group_title");
            if (string.IsNullOrWhiteSpace(name))
            {
                return;
            }

            await _api.AddGroupAsync(parent.Id, name.Trim());
            await RefreshAllAsync();
            StatusMessage = Localizer.T("msg.group_created");
        }
        catch (Exception ex)
        {
            ReportError(ex);
        }
    }

    /// «Переименовать группу» - только для некорневых узлов (CanExecute).
    public async Task RenameGroupAsync(GroupTreeNode node)
    {
        if (node.IsRoot || node.IsSynthetic)
        {
            return;
        }

        try
        {
            string? name = await UiDialogHost.ShowTextInputAsync(OwnerWindow, "dlg.group_title_prompt");
            if (string.IsNullOrWhiteSpace(name))
            {
                return;
            }

            await _api.RenameGroupAsync(node.Id, name.Trim());
            await RefreshAllAsync();
            StatusMessage = Localizer.T("msg.group_renamed");
        }
        catch (Exception ex)
        {
            ReportError(ex);
        }
    }

    /// «Удалить группу» с подтверждением (в вопросе заголовка папки нет паролей).
    public async Task RemoveGroupAsync(GroupTreeNode node)
    {
        if (node.IsRoot || node.IsSynthetic)
        {
            return;
        }

        try
        {
            // Подтверждение через WindowManager (в Avalonia 12 нет MessageBox;
            // в тексте вопроса паролей нет).
            bool confirmed = await UiDialogHost.ShowConfirmAsync(
                OwnerWindow, Localizer.T("dlg.delete_group_confirm", node.Title));
            if (!confirmed)
            {
                return;
            }

            var result = await _api.RemoveGroupAsync(node.Id);
            await RefreshAllAsync();
            StatusMessage = Localizer.T("msg.group_deleted", result.RemovedRecords);
        }
        catch (Exception ex)
        {
            ReportError(ex);
        }
    }

    // ----- записи
    // Создание доступно при любом выбранном узле (в т.ч. синтетическом корне):
    // хранилище при необходимости создаётся в памяти в CreateRecordAsync.
    private bool CanCreateRecord() =>
        Groups.SelectedNode != null;

    /// «Создать запись» в выбранной группе: диалог записи в режиме НОВОЙ
    /// записи (title обязателен, есть кнопка генерации пароля), затем
    /// add + update (бэкенд добавляет запись только с названием).
    public async Task CreateRecordInSelectedGroupAsync()
    {
        var selected = Groups.SelectedNode;
        if (selected == null || !await EnsureVaultAsync())
        {
            return;
        }

        try
        {
            RecordEditResult? result = await UiDialogHost.ShowRecordEditAsync(OwnerWindow, _api, row: null);
            if (result == null)
            {
                return;
            }

            var dto = await _api.AddRecordAsync(selected.Id, result.Title.Trim());

            var patch = new RecordPatchDto
            {
                Id = dto.Id,
                Login = result.Login,
                Password = result.Password,
                Url = result.Url,
                AfterLogin = result.AfterLogin,
                AfterPassword = result.AfterPassword,
                AfterUrl = result.AfterUrl,
            };
            await _api.UpdateRecordAsync(dto.Id, patch);

            await ReloadRecordsAsync();
            StatusMessage = Localizer.T("msg.record_created");
        }
        catch (Exception ex)
        {
            ReportError(ex);
        }
    }

    /// «Редактировать запись» по выбранной строке таблицы.
    public async Task EditRecordAsync(RecordRow? row)
    {
        if (row == null)
        {
            return;
        }

        try
        {
            RecordEditResult? result = await UiDialogHost.ShowRecordEditAsync(OwnerWindow, _api, row);
            if (result == null)
            {
                return;
            }

            var patch = new RecordPatchDto
            {
                Id = row.Id,
                Title = result.Title,
                Login = result.Login,
                Password = result.Password,
                Url = result.Url,
                AfterLogin = result.AfterLogin,
                AfterPassword = result.AfterPassword,
                AfterUrl = result.AfterUrl,
            };

            await _api.UpdateRecordAsync(row.Id, patch);
            await ReloadRecordsAsync();
            StatusMessage = Localizer.T("msg.records_updated");
        }
        catch (Exception ex)
        {
            ReportError(ex);
        }
    }

    /// «Удалить запись» по выбранной строке таблицы (с подтверждением).
    public async Task DeleteRecordAsync(RecordRow? row)
    {
        if (row == null)
        {
            return;
        }

        try
        {
            // Подтверждение через WindowManager (в Avalonia 12 нет MessageBox;
            // в тексте вопроса паролей нет).
            bool confirmed = await UiDialogHost.ShowConfirmAsync(OwnerWindow, Localizer.T("dlg.delete_confirm"));
            if (!confirmed)
            {
                return;
            }

            await _api.RemoveRecordAsync(row.Id);
            await ReloadRecordsAsync();
            StatusMessage = Localizer.T("msg.records_deleted");
        }
        catch (Exception ex)
        {
            ReportError(ex);
        }
    }

    // ----- хранилище
    /// «Новое хранилище»: просто чистка всех данных - хранилище начинается
    /// заново в памяти. Файл при этом не создаётся: сохранение на диск
    /// выполняется отдельно командой «Сохранить».
    public async Task NewVaultAsync()
    {
        try
        {
            await _api.NewVaultAsync();
            _inMemoryVault = true;
            await RefreshAllAsync();
            StatusMessage = Localizer.T("msg.vault_cleared");
        }
        catch (Exception ex)
        {
            ReportError(ex);
        }
    }

    public async Task OpenVaultAsync()
    {
        try
        {
            string? path = await UiDialogHost.PickOpenPathAsync(OwnerWindow);
            if (path == null)
            {
                return;
            }

            string? password = await UiDialogHost.ShowPasswordDialogAsync(
                OwnerWindow, "dlg.open_password_prompt", requireConfirm: false);
            if (password == null)
            {
                return;
            }

            await _api.OpenVaultAsync(path, password);
            _inMemoryVault = false; // файл заменён открытым
            await RefreshAllAsync();
            StatusMessage = Localizer.T("msg.vault_opened");
        }
        catch (Exception ex)
        {
            ReportError(ex);
        }
    }

    public async Task SaveVaultAsync()
    {
        try
        {
            if (!HasVault && !_inMemoryVault)
            {
                await _api.NewVaultAsync();
                _inMemoryVault = true;
            }

            string? path = await UiDialogHost.PickSavePathAsync(OwnerWindow);
            if (path == null)
            {
                return;
            }

            string? password = await UiDialogHost.ShowPasswordDialogAsync(
                OwnerWindow, "dlg.new_password_prompt", requireConfirm: true);
            if (password == null)
            {
                return;
            }

            await _api.SaveVaultAsync(path, password);
            _inMemoryVault = false; // теперь есть файл
            await RefreshAllAsync();
            StatusMessage = Localizer.T("msg.vault_saved");
        }
        catch (Exception ex)
        {
            ReportError(ex);
        }
    }

    // ----- настройки
    public async Task OpenSettingsAsync()
    {
        await UiDialogHost.ShowSettingsAsync(OwnerWindow, Settings);
        // Apply (делегат «Ок» внутри контекста) сам сохраняет настройки и
        // поднимает PropertyChanged; MainWindow по нему перестроит
        // меню/тему, статус-бар обновится здесь.
        Raise(nameof(IsDeviceEnabled));
    }

    // ----- о программе
    public async Task OpenAboutAsync()
    {
        var dialog = new AboutWindow();
        await UiDialogHost.ShowDialogAsync(OwnerWindow, dialog);
    }

    // ----- локализация
    /// Вызывается при Localizer.LanguageChanged (MainWindow подписан и
    /// отписывается при закрытии - защита от утечек). Все коллекции уже
    /// обновлены к этому моменту - перерисовываем только локализованные строки.
    public void RefreshLocalized()
    {
        Texts.Refresh();
        Device.RefreshLocalized();
        Groups.RefreshLocalized();
        Raise(nameof(StatusMessage));
        Raise(nameof(HasVault));
        Raise(nameof(IsDeviceEnabled));
    }
}
