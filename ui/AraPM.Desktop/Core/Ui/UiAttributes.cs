using System;

namespace AraPM.Desktop.Core.Ui;

/// Ставится на свойство-команду (ICommand) в VM или окне; сборщик в рантайме
/// находит все такие свойства рефлексией и строит контролы с локализованными
/// заголовками. Так в XAML/коде нет ни одной захардкоженной кнопки:
/// новая кнопка = новое свойство + атрибут.
///
/// Значения Menu (куда ставить контрол):
///   "file" | "device" | "tools" - группы верхнего меню MainWindow;
///   "tree" | "records"         - контекстные меню дерева и таблицы;
///   ""                          - панель кнопок диалога (низ справа);
///   "generate"                  - кнопка генерации пароля в диалоге записи.
/// Секции настроек («Интерфейс»/«Устройства») больше НЕ кнопки: это
/// вкладки TabControl в окне настроек (WindowManager), заголовки
/// ставятся из Localizer.
[AttributeUsage(AttributeTargets.Property)]
public sealed class UiButtonAttribute : Attribute
{
    /// Ключ localized-строки в словарях Localizer (en-EN / ru-RU).
    public string TextKey { get; }

    /// Группа размещения (см. описание выше). Пустая строка - панель диалога.
    public string Menu { get; set; } = "";

    /// Порядок внутри группы (меньше - раньше).
    public int Order { get; set; } = 100;

    /// Временное скрытие контрола: код и команда остаются, но контрол
    /// не показывается (например, кнопки обновления в окне «О программе»
    public bool Hidden { get; set; }

    public UiButtonAttribute(string textKey) => TextKey = textKey;
}
