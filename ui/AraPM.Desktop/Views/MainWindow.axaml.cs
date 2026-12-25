using System;
using System.ComponentModel;
using Avalonia.Controls;
using Avalonia.Interactivity;
using AraPM.Desktop.Core;
using AraPM.Desktop.Core.Ui;
using AraPM.Desktop.ViewModels;

namespace AraPM.Desktop.Views;

/// MainWindow: тонкая оболочка над MainViewModel.
/// Отвечает только за:
///  - построение меню и контекстных меню через UiBuilder (рефлексия по
///    [UiButton]-атрибутам) - в XAML нет ни одной кнопки;
///  - заголовки колонок таблицы из Localizer (DataGrid-колонки - не визуалы,
///    привязки Header в них ненадёжны, поэтому ставим из кода);
///  - маршалинг SelectionChanged TreeView в SelectGroupAsync;
///  - подписки на LanguageChanged и PropertyChanged настроек
///    (с отпиской при Unloaded - иначе утечка через статический эвент).
public partial class MainWindow : Window
{
    private MainViewModel _vm = null!;
    private TreeView _tree = null!;
    private DataGrid _grid = null!;
    private Border _recordsArea = null!;
    private Menu _menu = null!;

    // Пустой конструктор нужен только для проверки XAML-загрузчиком
    // (AVLN3001); реальное окно создаётся конструктором с MainViewModel.
    public MainWindow()
    {
    }

    public MainWindow(MainViewModel vm)
    {
        InitializeComponent();

        // Контекст ставим до Loaded: XAML-привязки стартуют сразу.
        _vm = vm;
        _vm.OwnerWindow = this;
        DataContext = _vm;

        Loaded += OnLoaded;
        Unloaded += OnUnloaded;
    }

    private void OnLoaded(object? sender, RoutedEventArgs e)
    {
        if (_vm == null)
        {
            return; // окно, созданное XAML-загрузчиком, - не наш случай
        }

        _menu = this.FindControl<Menu>("mainMenu")!;
        _tree = this.FindControl<TreeView>("tree")!;
        _grid = this.FindControl<DataGrid>("recordsGrid")!;
        _recordsArea = this.FindControl<Border>("recordsArea")!;

        RebuildMenus();
        ApplyColumnHeaders();

        _tree.SelectionChanged += OnSelectionChanged;
        Localizer.LanguageChanged += OnLanguageChanged;
        _vm.Settings.PropertyChanged += OnSettingsChanged;

        Title = Localizer.T("app.title");

        // Первичная загрузка состояния выполняется на UI-потоке; асинхронная
        // работа уходит в фон (вызовы AraApi не блокируют UI).
        _ = _vm.RefreshAllAsync();
    }

    private void OnUnloaded(object? sender, RoutedEventArgs e)
    {
        if (_tree != null)
        {
            _tree.SelectionChanged -= OnSelectionChanged;
        }
        Localizer.LanguageChanged -= OnLanguageChanged;
        if (_vm?.Settings != null)
        {
            _vm.Settings.PropertyChanged -= OnSettingsChanged;
        }
    }

    // ------------------------------------------------------------- построение UI
    /// Меню и контекстные меню пересобираются целиком: при старте, при смене
    /// языка и при смене настроек (выкл. устройств скрывает секцию Device).
    private void RebuildMenus()
    {
        // Секция Device попадает в меню только при включённой работе с устройством.
        string[] groups = _vm.IsDeviceEnabled
            ? ["file", "device", "tools"]
            : ["file", "tools"];

        _menu.Items.Clear();
        foreach (MenuItem item in UiBuilder.BuildMenuItems(_vm.Menu, groups))
        {
            _menu.Items.Add(item);
        }

        // Контекстные меню: DataContext = источник (VM с выбранным узлом/строкой),
        // команды пересобираются с актуальными заголовками.
        // Меню записей вешается на ОБЁРТКУ (recordsArea), а не на саму
        // таблицу: тогда оно открывается при ПКМ в любом месте области -
        // на строках, в пустом фоне и между колонками.
        _tree.ContextMenu = UiBuilder.BuildContextMenu(_vm.Groups, "tree");
        _recordsArea.ContextMenu = UiBuilder.BuildContextMenu(_vm.Records, "records");
    }

    /// Заголовки колонок: Title / Login / Password / URL (порядок фиксирован).
    private void ApplyColumnHeaders()
    {
        if (_grid.Columns.Count != 4)
        {
            return;
        }
        _grid.Columns[0].Header = Localizer.T("col.title");
        _grid.Columns[1].Header = Localizer.T("col.login");
        _grid.Columns[2].Header = Localizer.T("col.password");
        _grid.Columns[3].Header = Localizer.T("col.url");
    }

    // ------------------------------------------------------------- события
    private void OnSelectionChanged(object? sender, SelectionChangedEventArgs e)
    {
        // Событие приходит уже в UI-потоке - маршалинг не нужен.
        if (e.AddedItems is { Count: > 0 } added && added[0] is GroupTreeNode node)
        {
            _ = _vm.SelectGroupAsync(node);
        }
        else if (e.RemovedItems is { Count: > 0 })
        {
            // Выбор снят - записи текущей группы скрывать не нужно,
            // но контекстное меню должно потерять активную строку.
            _vm.Groups.SelectedNode = null;
            _vm.Records.SelectedRow = null;
        }
    }

    private void OnLanguageChanged()
    {
        // Localizer.LanguageChanged - Action (без аргументов); событие
        // поднимается в UI-потоке, маршалинг не нужен. Пересобираем меню
        // (заголовки) и колонки.
        _vm.RefreshLocalized();
        RebuildMenus();
        ApplyColumnHeaders();
        Title = Localizer.T("app.title");
    }

    private void OnSettingsChanged(object? sender, PropertyChangedEventArgs e)
    {
        if (e.PropertyName == nameof(AppSettings.DeviceEnabled)
            || e.PropertyName == nameof(AppSettings.Language))
        {
            // Перестроение меню: секция Device исчезает/появляется.
            RebuildMenus();
        }
    }
}
