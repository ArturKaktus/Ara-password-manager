using System;
using System.ComponentModel;
using System.IO;
using System.Text.Json;

namespace AraPM.Desktop.Core;

/// Пользовательские настройки приложения: язык интерфейса, цветовая тема,
/// флаг работы с устройством (Крипто-Какаду). Хранятся в JSON-файле
/// %APPDATA%\AraPM\settings.json и переживают перезапуск.
///
/// Изменения свойств поднимают PropertyChanged - MainWindow перестраивает
/// меню (секция Device исчезает при DeviceEnabled == false), App применяет тему.
public sealed class AppSettings : INotifyPropertyChanged
{
    public event PropertyChangedEventHandler? PropertyChanged;

    private void Raise(string name) =>
        PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(name));

    private string _language = "en";
    public string Language
    {
        get => _language;
        set
        {
            if (_language == value) return;
            _language = value;
            Raise(nameof(Language));
        }
    }

    public string Theme
    {
        get;
        set
        {
            if (field == value) return;
            field = value;
            Raise(nameof(Theme));
        }
    } = "dark";

    public bool DeviceEnabled
    {
        get;
        set
        {
            if (field == value) return;
            field = value;
            Raise(nameof(DeviceEnabled));
        }
    } = true;

    private static string SettingsPath =>
        Path.Combine(
            Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData),
            "AraPM", "settings.json");

    /// Загрузка настроек. Отсутствующий/повреждённый файл => значения по умолчанию.
    public static AppSettings Load()
    {
        var settings = new AppSettings();
        try
        {
            var path = SettingsPath;
            if (!File.Exists(path))
            {
                return settings;
            }

            var json = File.ReadAllText(path);
            var loaded = JsonSerializer.Deserialize<SettingsFile>(json);
            if (loaded == null)
            {
                return settings;
            }

            settings.Language = loaded.Language ?? "en";
            settings.Theme = loaded.Theme ?? "dark";
            settings.DeviceEnabled = loaded.DeviceEnabled;
        }
        catch (Exception)
        {
            // ignored
        }

        return settings;
    }

    /// Атомарная запись: сначала во временный файл, потом замена.
    public void Save()
    {
        try
        {
            var path = SettingsPath;
            var dir = Path.GetDirectoryName(path);
            if (dir != null)
            {
                Directory.CreateDirectory(dir);
            }

            var file = new SettingsFile
            {
                Language = Language,
                Theme = Theme,
                DeviceEnabled = DeviceEnabled,
            };
            var json = JsonSerializer.Serialize(file, new JsonSerializerOptions { WriteIndented = true });

            var tmp = path + ".tmp";
            File.WriteAllText(tmp, json);
            if (File.Exists(path))
            {
                File.Delete(path);
            }
            File.Move(tmp, path);
        }
        catch (Exception)
        {
            // ignored
        }
    }

    private sealed class SettingsFile
    {
        public string? Language { get; set; }
        public string? Theme { get; set; }
        public bool DeviceEnabled { get; set; } = true;
    }
}
