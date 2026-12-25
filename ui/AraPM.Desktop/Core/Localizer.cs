using System;
using System.Globalization;
using System.Resources;

namespace AraPM.Desktop.Core;

/// Локализация интерфейса на базе таблиц .resx:
///   - Strings.resx      - нейтральный язык (английский), «таблица ключей»;
///   - Strings.ru.resx   - русский; каждый следующий язык - Strings.<код>.resx.
/// Файлы открываются Visual Studio как таблица «ключ / значение» - строки
/// для разработчика правит там, а не в коде. Новый язык = новый .resx +
/// код в SupportedCodes и в Normalize.
///
/// ВСЕ пользовательские строки UI идут только отсюда: в XAML и коде нет
/// захардкоженных строк (исключение - значения протокола "None"/"Tab"/"Enter",
/// которые являются данными контракта моста, а не текстом интерфейса).
///
/// Коды языков внутри - "en"/"ru"; наружу (настройки) принимаются и
/// полные формы "en-EN"/"ru-RU" (нормализуются). При смене языка
/// поднимается LanguageChanged - подписчики (UI-поток!) перерисовываются.
public static class Localizer
{
    /// Имя ресурса = RootNamespace + путь файла (Core\Strings.resx).
    /// Сателлитные сборки (Strings.ru.resources и т.п.) SDK создаёт сам.
    private static readonly ResourceManager _strings =
        new("AraPM.Desktop.Core.Strings", typeof(Localizer).Assembly);

    public static string Language { get; private set; } = "en";

    /// Срабатывает в потоке инициатора смены языка - подписчики сами
    /// маршаллируют в UI-поток (Dispatcher.UIThread).
    public static event Action? LanguageChanged;

    /// Коды поддерживаемых языков (внутренние): en, ru. Новый язык -
    /// добавь код сюда, файл Strings.<код>.resx и ветку в Normalize.
    public static IReadOnlyList<string> SupportedCodes { get; } = ["en", "ru"];

    public static void SetLanguage(string code)
    {
        string normalized = Normalize(code);
        if (normalized == Language)
        {
            return;
        }
        Language = normalized;
        LanguageChanged?.Invoke();
    }

    /// Принимает "en"/"en-EN"/"en-US" и "ru"/"ru-RU" (регистронезависимо).
    private static string Normalize(string code)
    {
        string prefix = code.Length >= 2 ? code[..2] : code;
        return prefix.ToLowerInvariant() switch
        {
            "ru" => "ru",
            _ => "en",
        };
    }

    /// CultureInfo языка интерфейса. Для английского - InvariantCulture:
    /// нейтральный Strings.resx всегда доступен, сателлит не нужен.
    private static CultureInfo Culture(string code) =>
        code == "ru" ? new CultureInfo("ru") : CultureInfo.InvariantCulture;

    /// Отображаемое имя языка для текущего языка интерфейса
    /// (используется в списке языков настроек).
    public static string DisplayName(string code) =>
        code == "ru" ? T("lang.ru") : T("lang.en");

    /// Обратное отображение: по видимому имени - код языка.
    /// Настройки хранят код, а пользователь выбирает имя.
    public static string CodeForDisplayName(string display)
    {
        foreach (string code in SupportedCodes)
        {
            if (string.Equals(DisplayName(code), display, StringComparison.Ordinal))
            {
                return code;
            }
        }
        return "en";
    }

    public static string T(string key)
    {
        // Перевод текущего языка; нейтральный файл - страховка; ключ
        // не найден - показываем ключ (лучше, чем падение).
        string? value = _strings.GetString(key, Culture(Language));
        return value ?? _strings.GetString(key, CultureInfo.InvariantCulture) ?? key;
    }

    /// T с аргументами форматирования: Localizer.T("msg.x", count).
    /// Номера плейсхолдеров {0}, {1} в переводах должны совпадать
    /// с нейтральным файлом.
    public static string T(string key, params object[] args)
    {
        string template = T(key);
        try
        {
            return string.Format(template, args);
        }
        catch (FormatException)
        {
            return template;
        }
    }
}
