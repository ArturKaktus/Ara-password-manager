using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading.Tasks;
using AraPM.Desktop.Core;
using AraPM.Desktop.Core.Ui;
using AraPM.Desktop.ViewModels;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Controls.ApplicationLifetimes;
using Avalonia.Layout;
using Avalonia.Media;

namespace AraPM.Desktop.Views;

/// Тип поля контекстного окна.
public enum WindowFieldKind
{
    /// Обычная строка (TextBox).
    Text,
    /// Секретная строка пароля: по умолчанию ЗАКРЫТА (маска); кнопка-«глазик»
    /// справа внутри поля показывает/скрывает текст (как в веб-приложениях).
    Secret,
    /// Флажок (CheckBox).
    Checkbox,
    /// Выбор из списка (ComboBox, элементы - строки).
    Choice,
}

/// Одно поле окна. Значения живут в самом поле: менеджер заполняет их
/// из редакторов при закрытии, а вызывающая сторона читает после показа.
public sealed class WindowField
{
    public string Label { get; init; } = "";

    public WindowFieldKind Kind { get; init; }

    /// Текущее значение (Text / Secret / Choice - строка).
    public string Value { get; set; } = "";

    /// Текущее значение (Checkbox).
    public bool Checked { get; set; }

    /// Варианты выбора (только для Choice).
    public IReadOnlyList<string>? Choices { get; init; }

    /// Ограничение ввода: только цифры, максимум N символов (PIN-код
    /// синхронизации устройства). Лишние символы отфильтровываются сразу,
    /// в том числе при вставке из буфера обмена.
    public int? DigitsOnlyMaxLength { get; init; }

    /// Живое обновление редактора из кода (кнопка «Сгенерировать»,
    /// очистка поля подтверждения). Назначается менеджером при постройке
    /// окна; после закрытия окна - null. Choice принимает имя элемента.
    public Action<string>? EditorSetter { get; internal set; }

    /// Живое обновление чекбокса (аналогично EditorSetter).
    public Action<bool>? EditorCheckedSetter { get; internal set; }
}

/// Секция окна. Две и более секции отображаются вкладками (TabControl),
/// одна секция или пустой Sections - обычный список полей из Fields.
public sealed class WindowSection
{
    public string Header { get; init; } = "";
    public List<WindowField> Fields { get; init; } = [];

    /// Кнопки внутри секции (например «Установить драйвер» в настройках
    /// устройств). Семантика та же, что у WindowContext.Extras: null -
    /// успех, текст ошибки показывается в статус-строке окна.
    public List<WindowExtraButton> Extras { get; init; } = [];
}

/// Дополнительная кнопка окна (например «Сгенерировать пароль»).
/// Action возвращает null при успехе либо текст ошибки - его покажет
/// статус-строка, окно при этом остаётся открытым.
public sealed class WindowExtraButton
{
    public string TextKey { get; init; } = "";
    public Func<Task<string?>>? Action { get; init; }
}

/// Контекст окна - главная сущность WindowManager: содержимое окна (поля/
/// секции) плюс делегаты кнопок «Ок» и «Отмена».
///
/// Семантика делегатов:
///  - OnOk: null => изменения подтверждены, окно закрывается;
///    ненулевая строка => изменения НЕ подтверждаются: текст показывается
///    в статус-строке, окно остаётся открытым (пустая строка "" - то же,
///    но без сообщения);
///  - OnCancel: вызывается при нажатии «Отмена» - «изменения не
///    подтверждаются» (например, сброс черновика). Может быть null.
public sealed class WindowContext
{
    public string Title { get; set; } = "";

    /// Строка-подсказка над полями (промпт диалога).
    public string? Note { get; set; }

    public List<WindowField> Fields { get; init; } = [];

    public List<WindowSection> Sections { get; init; } = [];

    public List<WindowExtraButton> Extras { get; init; } = [];

    public Func<string?>? OnOk { get; set; }

    public Action? OnCancel { get; set; }
}

/// Единая точка создания окон с кнопками «Ок»/«Отмена».
///
/// Окно строится ДИНАМИЧЕСКИ из WindowContext (в XAML-файлах диалогов
/// больше нет): поля, секции-вкладки и дополнительные кнопки описаны
/// данными. Раскладка общая для всех окон: подсказка сверху, поля по
/// центру, статус ошибок и кнопки «Отмена»/«Ок» - снизу справа
/// (соглашение проекта). Кнопки строятся через UiBuilder.AddButton.
///
/// Результат: true - пользователь подтвердил («Ок» с принятым делегатом);
/// значения полей читай из WindowContext ПОСЛЕ ShowAsync.
public static class WindowManager
{
    public static async Task<bool> ShowAsync(WindowContext ctx, Window? owner = null)
    {
        Window? target = owner ??
            (Application.Current?.ApplicationLifetime
                as IClassicDesktopStyleApplicationLifetime)?.MainWindow;

        if (target == null)
        {
            throw new InvalidOperationException("No owner window available for dialog.");
        }

        bool confirmed = false;
        Window window = null!; // окно создаётся ниже, но команды ссылаются на него

        // ------------------------------------------------- редакторы полей
        var editors = new List<(WindowField Field, Control Editor)>();

        Control BuildEditor(WindowField field)
        {
            switch (field.Kind)
            {
                case WindowFieldKind.Text:
                {
                    var box = new TextBox { Text = field.Value };
                    field.EditorSetter = v => box.Text = v;
                    editors.Add((field, box));
                    return box;
                }
                case WindowFieldKind.Secret:
                {
                    // Пароль по умолчанию ЗАКРЫТ (маска). Класс "revealPasswordButton"
                    // - встроенный механизм Avalonia: фреймворк сам добавляет кнопку-глазик
                    // (InnerRightContent), которая переключает RevealPassword.
                    var box = new TextBox
                    {
                        Text = field.Value,
                        PasswordChar = '•',
                        RevealPassword = false,
                        Classes = { "revealPasswordButton" }
                    };
                    field.EditorSetter = v => box.Text = v;
                    ApplyInputRestriction(field, box);
                    editors.Add((field, box));
                    return box;
                }
                case WindowFieldKind.Checkbox:
                {
                    var check = new CheckBox { IsChecked = field.Checked };
                    field.EditorCheckedSetter = v => check.IsChecked = v;
                    editors.Add((field, check));
                    return check;
                }
                case WindowFieldKind.Choice:
                {
                    var combo = new ComboBox
                    {
                        ItemsSource = field.Choices ?? Array.Empty<string>(),
                        SelectedItem = field.Value,
                    };
                    field.EditorSetter = v => combo.SelectedItem = v;
                    editors.Add((field, combo));
                    return combo;
                }
                default:
                    throw new ArgumentOutOfRangeException(nameof(field.Kind));
            }
        }

        // Ограничение ввода: только цифры, максимум N символов (PIN-код
        // синхронизации устройства). Фильтруем в TextChanged - ограничение
        // действует и на вставку из буфера обмена; повторная проверка после
        // присваивания завершает цепочку (значение уже чистое).
        void ApplyInputRestriction(WindowField field, TextBox box)
        {
            int? limit = field.DigitsOnlyMaxLength;
            if (limit == null)
            {
                return;
            }
            int cap = limit.Value;
            box.TextChanged += (_, _) =>
            {
                string text = box.Text ?? "";
                string filtered = new string(
                    text.Where(c => c is >= '0' and <= '9').Take(cap).ToArray());
                if (filtered != text)
                {
                    box.Text = filtered;
                }
            };
        }

        // ------------------------------------------------- контент (поля/секции)
        var statusLabel = new TextBlock
        {
            IsVisible = false,
            // Ошибки валидации - без секретов; отступы - как у кнопок.
            Margin = new Thickness(12, 0, 12, 4),
        };

        StackPanel BuildContent(IReadOnlyList<WindowField> fields)
        {
            var panel = new StackPanel { Spacing = 8 };
            foreach (WindowField field in fields)
            {
                if (field.Label.Length > 0)
                {
                    panel.Children.Add(new TextBlock { Text = field.Label });
                }
                panel.Children.Add(BuildEditor(field));
            }
            return panel;
        }

        // Секция = её поля + кнопки секции (например «Установить драйвер»
        // на вкладке «Устройства»). Ошибки кнопок - в общую статус-строку.
        Control BuildSectionContent(WindowSection section)
        {
            var panel = BuildContent(section.Fields);
            if (section.Extras.Count == 0)
            {
                return panel;
            }
            var row = new StackPanel
            {
                Orientation = Orientation.Horizontal,
                HorizontalAlignment = HorizontalAlignment.Right,
                Spacing = 8,
            };
            foreach (WindowExtraButton extra in section.Extras)
            {
                if (extra.Action == null)
                {
                    continue;
                }
                var command = new AsyncRelayCommand(async _ =>
                {
                    string? error = await extra.Action();
                    statusLabel.IsVisible = error != null;
                    if (error != null)
                    {
                        statusLabel.Text = error;
                    }
                });
                UiBuilder.AddButton(row, extra.TextKey, command);
            }
            panel.Children.Add(row);
            return panel;
        }

        // Содержимое - на всю ширину окна: поля растягиваются от края
        // до края (панель была прижата влево - поля получались узкими).
        var content = new StackPanel { Spacing = 8 };

        if (ctx.Note != null)
        {
            content.Children.Add(new TextBlock { Text = ctx.Note });
        }

        if (ctx.Sections.Count >= 2)
        {
            // Секции - вкладками, вкладки слева.
            var tabs = new TabControl { TabStripPlacement = Dock.Left };
            foreach (WindowSection section in ctx.Sections)
            {
                tabs.Items.Add(new TabItem { Header = section.Header, Content = BuildSectionContent(section) });
            }
            content.Children.Add(tabs);
        }
        else if (ctx.Sections.Count == 1)
        {
            content.Children.Add(BuildSectionContent(ctx.Sections[0]));
        }
        else
        {
            content.Children.Add(BuildContent(ctx.Fields));
        }

        // ------------------------------------------- статус ошибок и кнопки
        var buttonsHost = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            HorizontalAlignment = HorizontalAlignment.Right,
            // Отступы от рамок окна: кнопки не прижимаются к краям.
            Margin = new Thickness(12, 8, 12, 12),
            Spacing = 8,
        };

        // Дополнительные кнопки (например «Сгенерировать») - левее «Отмены».
        foreach (WindowExtraButton extra in ctx.Extras)
        {
            if (extra.Action == null)
            {
                continue;
            }
            var command = new AsyncRelayCommand(async _ =>
            {
                string? error = await extra.Action();
                statusLabel.IsVisible = error != null;
                if (error != null)
                {
                    statusLabel.Text = error;
                }
            });
            UiBuilder.AddButton(buttonsHost, extra.TextKey, command);
        }

        var cancelCommand = new RelayCommand(_ =>
        {
            // «Отмена»: изменения не подтверждаем - дёргаем делегат контекста.
            ctx.OnCancel?.Invoke();
            window.Close();
        });

        var okCommand = new RelayCommand(_ =>
        {
            ReadBack();
            string? error = ctx.OnOk?.Invoke();
            if (error == null)
            {
                confirmed = true;
                window.Close();
                return;
            }
            // Изменения не подтверждены: окно остаётся открытым.
            statusLabel.Text = error;
            statusLabel.IsVisible = true;
        });

        UiBuilder.AddButton(buttonsHost, "btn.cancel", cancelCommand);
        UiBuilder.AddButton(buttonsHost, "btn.ok", okCommand);

        // ------------------------------------------------- окно и раскладка
        window = new Window
        {
            Title = ctx.Title,
            Width = 480,
            // Высота - по содержимому; ширина фиксирована (соглашение диалогов).
            SizeToContent = SizeToContent.Height,
            MinHeight = 200,
        };

        // DockPanel: сначала низ (кнопки), потом статус НАД ними, центр - поля.
        var root = new DockPanel { LastChildFill = true };
        DockPanel.SetDock(buttonsHost, Dock.Bottom);
        root.Children.Add(buttonsHost);
        DockPanel.SetDock(statusLabel, Dock.Bottom);
        root.Children.Add(statusLabel);
        root.Children.Add(new Border
        {
            Child = content,
            Margin = new Thickness(12, 12, 12, 8),
            VerticalAlignment = VerticalAlignment.Top,
        });

        window.Content = root;

        // Синхронизация значений полей с редакторами (до OnOk и после).
        void ReadBack()
        {
            foreach ((WindowField field, Control editor) in editors)
            {
                switch (field.Kind)
                {
                    case WindowFieldKind.Text:
                    case WindowFieldKind.Secret:
                        field.Value = editor is TextBox box ? box.Text ?? "" : field.Value;
                        break;
                    case WindowFieldKind.Checkbox:
                        field.Checked = editor is CheckBox check && check.IsChecked == true;
                        break;
                    case WindowFieldKind.Choice:
                        field.Value = editor is ComboBox combo
                            ? combo.SelectedItem as string ?? field.Value
                            : field.Value;
                        break;
                }
            }
        }

        await window.ShowDialog(target);
        // Значения актуальны даже при отмене (пользователь мог что-то ввести).
        ReadBack();
        return confirmed;
    }
}
