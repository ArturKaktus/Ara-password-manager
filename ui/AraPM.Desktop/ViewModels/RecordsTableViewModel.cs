using System;
using System.Collections.ObjectModel;
using System.Threading.Tasks;
using System.Windows.Input;
using AraPM.Desktop.Core;
using AraPM.Desktop.Core.Ui;

namespace AraPM.Desktop.ViewModels;

/// Строка таблицы записей. Реальный пароль хранится в Password и НИКОГДА
/// не показывается и не логируется: в таблицу отдаётся PasswordShown -
/// маска по умолчанию, открытый текст - только после явного переключения
/// (контекстное меню «Показать/Скрыть пароль» по выбранной строке).
///
/// Кнопок в строках больше нет (колонка Actions удалена): создание /
/// редактирование / удаление - контекстное меню таблицы (см. ниже).
public sealed class RecordRow : ViewModelBase
{
    private bool _passwordVisible;

    public RecordRow(RecordDto dto)
    {
        Id = dto.Id;
        Title = dto.Title;
        Login = dto.Login;
        Url = dto.Url;
        Password = dto.Password;
        AfterLogin = dto.AfterLogin;
        AfterPassword = dto.AfterPassword;
        AfterUrl = dto.AfterUrl;
    }

    public uint Id { get; }
    public string Title { get; }
    public string Login { get; }
    public string Url { get; }
    public string Password { get; } // только для редактирования/отправки мосту
    public string AfterLogin { get; }
    public string AfterPassword { get; }
    public string AfterUrl { get; }

    public bool IsPasswordVisible
    {
        get => _passwordVisible;
        set
        {
            if (SetProperty(ref _passwordVisible, value))
            {
                Raise(nameof(PasswordShown));
            }
        }
    }

    /// То, что реально видно в колонке Password: маска по умолчанию.
    public string PasswordShown => IsPasswordVisible ? Password : Mask(Password);

    // Маска не раскрывает длину полностью (не более 24 символов).
    private static string Mask(string s) =>
        s.Length == 0 ? "" : new string('\u2022', Math.Min(s.Length, 24));
}

/// Таблица записей выбранной группы. Список формируется по SelectedNode
/// дерева (MainViewModel.SelectGroupAsync => LoadForGroupAsync).
///
/// Контекстное меню таблицы (собирается UiBuilder'ом по [UiButton],
/// группа "records"): создать / редактировать / удалить запись,
/// показать/скрыть пароль выбранной строки. Обработчики инжектит
/// MainViewModel (он знает про диалоги, API и обновление данных).
///
/// Все мутации Rows происходят в UI-потоке: LoadForGroupAsync вызывается
/// из MainViewModel, который выполняется на UI-потоке и НЕ использует
/// ConfigureAwait(false) перед мутацией коллекций (иначе - вылеты Avalonia).
public sealed class RecordsTableViewModel : ViewModelBase
{
    private readonly AraApi _api;
    private readonly Func<Task>? _createRecord;
    private readonly Func<bool>? _canCreateRecord;
    private readonly Func<RecordRow?, Task>? _editRecord;
    private readonly Func<RecordRow?, Task>? _deleteRecord;

    private RecordRow? _selectedRow;

    public RecordsTableViewModel(
        AraApi api,
        Func<Task>? createRecord,
        Func<bool>? canCreateRecord,
        Func<RecordRow?, Task>? editRecord,
        Func<RecordRow?, Task>? deleteRecord)
    {
        _api = api;
        _createRecord = createRecord;
        _canCreateRecord = canCreateRecord;
        _editRecord = editRecord;
        _deleteRecord = deleteRecord;

        CreateRecordCommand = new AsyncRelayCommand(
            _ => _createRecord?.Invoke() ?? Task.CompletedTask,
            _ => _canCreateRecord == null || _canCreateRecord());
        EditRecordCommand = new AsyncRelayCommand(
            _ => _editRecord?.Invoke(SelectedRow) ?? Task.CompletedTask,
            _ => SelectedRow != null);
        DeleteRecordCommand = new AsyncRelayCommand(
            _ => _deleteRecord?.Invoke(SelectedRow) ?? Task.CompletedTask,
            _ => SelectedRow != null);
        ShowPasswordCommand = new RelayCommand(
            _ =>
            {
                if (SelectedRow is { IsPasswordVisible: false } row)
                {
                    row.IsPasswordVisible = true;
                }
                RaiseCommandAvailability(); // пересчёт CanExecute для следующего открытия меню
            },
            _ => SelectedRow is { IsPasswordVisible: false });
        HidePasswordCommand = new RelayCommand(
            _ =>
            {
                if (SelectedRow is { IsPasswordVisible: true } row)
                {
                    row.IsPasswordVisible = false;
                }
                RaiseCommandAvailability();
            },
            _ => SelectedRow is { IsPasswordVisible: true });
    }

    public ObservableCollection<RecordRow> Rows { get; } = new();

    /// Выбранная строка (привязка DataGrid.SelectedItem, TwoWay).
    public RecordRow? SelectedRow
    {
        get => _selectedRow;
        set
        {
            if (SetProperty(ref _selectedRow, value))
            {
                Raise(nameof(SelectedRow));
                RaiseCommandAvailability();
            }
        }
    }

    // Конкретные типы (не ICommand) - чтобы поднимать CanExecuteChanged
    // при смене выбора; UiBuilder читает их как ICommand.
    [UiButton("ctx.create_record", Menu = "records", Order = 1)]
    public AsyncRelayCommand CreateRecordCommand { get; }

    [UiButton("ctx.edit_record", Menu = "records", Order = 2)]
    public AsyncRelayCommand EditRecordCommand { get; }

    [UiButton("ctx.delete_record", Menu = "records", Order = 3)]
    public AsyncRelayCommand DeleteRecordCommand { get; }

    [UiButton("ctx.show_password", Menu = "records", Order = 4)]
    public RelayCommand ShowPasswordCommand { get; }

    [UiButton("ctx.hide_password", Menu = "records", Order = 5)]
    public RelayCommand HidePasswordCommand { get; }

    /// Загрузка записей группы. Вызывается только из UI-потока
    /// (MainViewModel) - коллекции мутируются там же, маршалинг не нужен.
    public async Task LoadForGroupAsync(uint pid)
    {
        var list = await _api.ListRecordsAsync(pid);

        Rows.Clear();
        foreach (var dto in list.Records)
        {
            Rows.Add(new RecordRow(dto));
        }
        SelectedRow = null; // при смене группы выбор строки сбрасывается
    }

    private void RaiseCommandAvailability()
    {
        CreateRecordCommand.RaiseCanExecuteChanged();
        EditRecordCommand.RaiseCanExecuteChanged();
        DeleteRecordCommand.RaiseCanExecuteChanged();
        ShowPasswordCommand.RaiseCanExecuteChanged();
        HidePasswordCommand.RaiseCanExecuteChanged();
    }
}
