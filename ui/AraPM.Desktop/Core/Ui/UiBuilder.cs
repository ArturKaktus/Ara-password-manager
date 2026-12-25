using System;
using System.Collections.Generic;
using System.Linq;
using System.Reflection;
using System.Windows.Input;
using Avalonia.Controls;

namespace AraPM.Desktop.Core.Ui;

/// Все кнопки и пункты меню приложения строятся ЗДЕСЬ рефлексией:
/// сборщик сканирует тип-источник (VM или окно) на свойства с атрибутом
/// [UiButton], берёт из свойства ICommand и создаёт Button/MenuItem с
/// заголовком из Localizer.T(TextKey). Группа (Menu) определяет, куда
/// попадёт контрол: верхнее меню, контекстное меню, панель диалога и т.д.
///
/// Правила:
///  - вызывайте билдеры только из UI-потока (они создают контролы);
///  - заголовки пересобираются при смене языка (вызов заново);
///  - CanExecute команд уважается: Avalonia сам отключает пункты/кнопки,
///    а VM поднимает CanExecuteChanged при смене выбора.
public static class UiBuilder
{
    // Группы верхнего меню MainWindow в фиксированном порядке.
    private static readonly string[] MenuGroups = ["file", "device", "tools"];

    /// Верхнее меню: MenuItem'ы, сгруппированные по Menu-группам
    /// (file/device/tools). allowedGroups фильтрует (например, без "device",
    /// когда работа с устройством выключена в настройках).
    public static List<MenuItem> BuildMenuItems(
        object source, IReadOnlyCollection<string>? allowedGroups = null)
    {
        var result = new List<MenuItem>();
        foreach (var group in MenuGroups)
        {
            if (allowedGroups != null && !allowedGroups.Contains(group))
            {
                continue;
            }

            var items = BuildItemsInGroup(source, group);
            if (items.Count == 0)
            {
                continue;
            }

            var header = new MenuItem { Header = LocalizerText(group) };
            foreach (var item in items)
            {
                header.Items.Add(item); // Items - только для чтения, добавляем поэлементно
            }
            result.Add(header);
        }
        return result;
    }

    /// Контекстное меню (дерево групп / таблица записей). DataContext
    /// контекстного меню ставится явно - источник (VM) хранит выбор
    /// (SelectedNode / SelectedRow), от которого зависят CanExecute.
    public static ContextMenu BuildContextMenu(object source, string group)
    {
        var menu = new ContextMenu { DataContext = source };
        foreach (var item in BuildItemsInGroup(source, group))
        {
            menu.Items.Add(item);
        }
        return menu;
    }

    /// Одна кнопка с локализованным заголовком, создаваемая динамически
    /// (WindowManager строит окна из контекста, а не из XAML, поэтому
    /// [UiButton]-атрибуты там не используются).
    public static void AddButton(StackPanel host, string textKey, ICommand command)
    {
        host.Children.Add(new Button
        {
            Content = Localizer.T(textKey),
            Command = command,
        });
    }

    /// Добавляет кнопки группы group напрямую в хост-панель (низ диалога,
    /// боковая секция настроек и т.п.). ВАЖНО: кнопки создаются ЗДЕСЬ и
    /// сразу встают в хост - переносить уже привязанный контрол нельзя
    /// (Avalonia бросит "already has a visual parent").
    public static void AddButtonsTo(StackPanel host, object source, string group = "")
    {
        foreach (var button in BuildButtonsInGroup(source, group))
        {
            host.Children.Add(button);
        }
    }

    private static string LocalizerText(string group) =>
        // Ключ заголовка группы меню: "menu.file" и т.п.
        Core.Localizer.T("menu." + group);

    private static IEnumerable<(PropertyInfo Prop, UiButtonAttribute Attr)> Scan(object source)
    {
        return source
            .GetType()
            .GetProperties(BindingFlags.Public | BindingFlags.Instance)
            .Select(p => (Prop: p, Attr: p.GetCustomAttribute<UiButtonAttribute>()))
            .Where(x => x.Attr != null)
            .Select(x => (x.Prop, x.Attr!));
    }

    private static List<MenuItem> BuildItemsInGroup(object source, string group)
    {
        var items = new List<MenuItem>();
        foreach (var (prop, attr) in Scan(source)
                     .Where(x => x.Item2.Menu == group)
                     .OrderBy(x => x.Item2.Order)
                     .ThenBy(x => x.Prop.Name, StringComparer.Ordinal))
        {
            if (prop.GetValue(source) is not ICommand command)
            {
                continue;
            }

            items.Add(new MenuItem
            {
                Header = Core.Localizer.T(attr.TextKey),
                Command = command,
                IsVisible = !attr.Hidden,
            });
        }
        return items;
    }

    private static List<Button> BuildButtonsInGroup(object source, string group)
    {
        var buttons = new List<Button>();
        foreach (var (prop, attr) in Scan(source)
                     .Where(x => x.Item2.Menu == group)
                     .OrderBy(x => x.Item2.Order)
                     .ThenBy(x => x.Prop.Name, StringComparer.Ordinal))
        {
            if (prop.GetValue(source) is not ICommand command)
            {
                continue;
            }

            buttons.Add(new Button
            {
                Content = Core.Localizer.T(attr.TextKey),
                Command = command,
                IsVisible = !attr.Hidden,
            });
        }
        return buttons;
    }
}
