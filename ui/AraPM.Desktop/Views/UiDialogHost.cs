using System;
using System.Threading.Tasks;
using AraPM.Desktop.Core;
using AraPM.Desktop.ViewModels;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Controls.ApplicationLifetimes;
using Avalonia.Platform.Storage;

namespace AraPM.Desktop.Views;

/// Вспомогательные хелперы для диалогов: показ окна с владельцем и
/// выбор файла через StorageProvider (платформенные пикиры).
///
/// Все диалоги приложения строятся через WindowManager из WindowContext:
/// здесь собраны типизированные сценарии (подтверждение, ввод текста,
/// пароль, редактирование записи, настройки). В XAML-файлах диалогов
/// больше нет - единая раскладка и семантика «Ок»/«Отмена» гарантируются
/// менеджером (см. WindowManager.cs).
public static class UiDialogHost
{
    /// Показывает Window как диалог с указанным владельцем. В Avalonia 12
    /// ShowDialog требует владельца; если он не задан - берём главное окно
    /// из desktop-lifetime. Осталось для окон с собственной разметкой
    /// (AboutWindow).
    public static async Task ShowDialogAsync(Window? owner, Window dialog)
    {
        Window? target = owner ??
            (Application.Current?.ApplicationLifetime
                as IClassicDesktopStyleApplicationLifetime)?.MainWindow;

        if (target == null)
        {
            throw new InvalidOperationException("No owner window available for dialog.");
        }

        await dialog.ShowDialog(target).ConfigureAwait(true);
    }

    /// Подтверждение (в Avalonia 12 нет MessageBox): true = «Ок».
    public static async Task<bool> ShowConfirmAsync(Window? owner, string message)
    {
        var ctx = new WindowContext
        {
            Title = Localizer.T("dlg.confirm_title"),
            Note = message,
            // Подтверждение: просто закрываем окно (делегат без ошибок).
            OnOk = () => null,
        };
        return await WindowManager.ShowAsync(ctx, owner).ConfigureAwait(true);
    }

    /// Ввод строки (название группы): null = отмена или пусто. titleKey -
    /// заголовок окна; по умолчанию общий «Ввод» (для создания группы
    /// передаётся «Создание группы»).
    public static async Task<string?> ShowTextInputAsync(
        Window? owner, string promptKey, string? titleKey = null)
    {
        var field = new WindowField { Kind = WindowFieldKind.Text };
        var ctx = new WindowContext
        {
            Title = Localizer.T(titleKey ?? "dlg.text_input_title"),
            Note = Localizer.T(promptKey),
            Fields = [field],
            // Пустое значение не подтверждаем - окно остаётся открытым.
            OnOk = () => string.IsNullOrWhiteSpace(field.Value)
                ? Localizer.T("error.empty_title")
                : null,
        };
        bool ok = await WindowManager.ShowAsync(ctx, owner).ConfigureAwait(true);
        return ok ? field.Value.Trim() : null;
    }

    /// Пароль: null = отмена. requireConfirm => второе поле подтверждения;
    /// несовпадение показывает сообщение и не закрывает окно.
    public static async Task<string?> ShowPasswordDialogAsync(
        Window? owner, string promptKey, bool requireConfirm)
    {
        var password = new WindowField
        {
            Kind = WindowFieldKind.Secret,
        };
        WindowField? confirm = requireConfirm
            ? new WindowField
            {
                Label = Localizer.T("dlg.confirm_password"),
                Kind = WindowFieldKind.Secret,
            }
            : null;

        var fields = new List<WindowField> { password };
        if (confirm != null)
        {
            fields.Add(confirm);
        }

        var ctx = new WindowContext
        {
            Title = Localizer.T("dlg.window_title"),
            Note = Localizer.T(promptKey),
            Fields = fields,
            OnOk = () =>
            {
                if (string.IsNullOrEmpty(password.Value))
                {
                    // Пустой пароль не принимаем - диалог остаётся открытым.
                    return Localizer.T("dlg.password_required");
                }
                if (confirm != null && confirm.Value != password.Value)
                {
                    // Пароли не совпали: чистим подтверждение и просим повторить.
                    confirm.EditorSetter?.Invoke("");
                    return Localizer.T("dlg.password_mismatch");
                }
                return null;
            },
        };
        bool ok = await WindowManager.ShowAsync(ctx, owner).ConfigureAwait(true);
        return ok ? password.Value : null;
    }

    /// PIN синхронизации устройства: ровно 4 цифры, поле - Secret.
    /// null = отмена; при неверной форме окно остаётся открытым.
    public static async Task<string?> ShowPinDialogAsync(Window? owner, string promptKey)
    {
        var pin = new WindowField
        {
            Kind = WindowFieldKind.Secret,
            // Только цифры, максимум 4 символа - форма PIN по протоколу.
            DigitsOnlyMaxLength = 4,
        };
        var ctx = new WindowContext
        {
            Title = Localizer.T("dlg.device_pin_title"),
            Note = Localizer.T(promptKey),
            Fields = [pin],
            // Форма PIN по протоколу: ровно 4 ASCII-цифры.
            OnOk = () => pin.Value.Length == 4 &&
                            pin.Value.All(c => c is >= '0' and <= '9')
                ? null
                : Localizer.T("error.pin_invalid"),
        };
        bool ok = await WindowManager.ShowAsync(ctx, owner).ConfigureAwait(true);
        return ok ? pin.Value : null;
    }

    /// Редактирование/создание записи: null = отмена; иначе - принятые значения.
    public static async Task<RecordEditResult?> ShowRecordEditAsync(
        Window? owner, AraApi api, RecordRow? row)
    {
        bool isNew = row == null;

        var title = new WindowField { Label = Localizer.T("dlg.record_title"), Kind = WindowFieldKind.Text, Value = row?.Title ?? "" };
        var login = new WindowField { Label = Localizer.T("dlg.record_login"), Kind = WindowFieldKind.Text, Value = row?.Login ?? "" };
        var url = new WindowField { Label = Localizer.T("dlg.record_url"), Kind = WindowFieldKind.Text, Value = row?.Url ?? "" };
        var password = new WindowField
        {
            Label = Localizer.T("dlg.record_password"),
            Kind = WindowFieldKind.Secret,
            Value = row?.Password ?? "",
        };

        // Значения after_* - из контракта моста (данные протокола, не
        // текст интерфейса - не локализуются).
        string[] afterOptions = ["None", "Tab", "Enter"];
        var afterLogin = new WindowField
        {
            Label = Localizer.T("dlg.after_login"),
            Kind = WindowFieldKind.Choice,
            Choices = afterOptions,
            Value = row?.AfterLogin ?? "None",
        };
        var afterPassword = new WindowField
        {
            Label = Localizer.T("dlg.after_password"),
            Kind = WindowFieldKind.Choice,
            Choices = afterOptions,
            Value = row?.AfterPassword ?? "None",
        };
        var afterUrl = new WindowField
        {
            Label = Localizer.T("dlg.after_url"),
            Kind = WindowFieldKind.Choice,
            Choices = afterOptions,
            Value = row?.AfterUrl ?? "None",
        };

        var ctx = new WindowContext
        {
            Title = Localizer.T(isNew ? "dlg.new_record_title" : "dlg.edit_record_title"),
            Fields = [title, login, password, url, afterLogin, afterPassword, afterUrl],
            // Генерация пароля: результат только в поле ввода, в статус-строку
            // ничего секретного не пишем.
            Extras =
            [
                new WindowExtraButton
                {
                    TextKey = "btn.generate",
                    Action = async () =>
                    {
                        try
                        {
                            var result = await api.GeneratePasswordAsync(new GeneratorOptionsDto()).ConfigureAwait(false);
                            password.Value = result.Value;
                            password.EditorSetter?.Invoke(result.Value);
                            return null;
                        }
                        catch (Exception)
                        {
                            // Детали ошибки могут содержать данные окружения -
                            // показываем общий текст.
                            return Localizer.T("error.generic");
                        }
                    },
                },
            ],
            // В режиме СОЗДАНИЯ название обязательно (бэкенд добавляет
            // запись только с названием).
            OnOk = () => isNew && string.IsNullOrWhiteSpace(title.Value)
                ? Localizer.T("error.empty_title")
                : null,
        };

        bool ok = await WindowManager.ShowAsync(ctx, owner).ConfigureAwait(true);
        if (!ok)
        {
            return null;
        }
        return new RecordEditResult
        {
            IsNew = isNew,
            Title = title.Value.Trim(),
            Login = login.Value,
            Url = url.Value,
            Password = password.Value,
            AfterLogin = afterLogin.Value,
            AfterPassword = afterPassword.Value,
            AfterUrl = afterUrl.Value,
        };
    }

    /// Настройки: язык и тема (вкладка «Интерфейс») + флаг устройства
    /// (вкладка «Устройства»). Applying - делегат «Ок»: записывает значения
    /// в AppSettings, сохраняет на диск и переключает язык; «Отмена» ничего
    /// не меняет («изменения не подтверждаются»).
    public static async Task ShowSettingsAsync(Window? owner, AppSettings settings)
    {
        string lightLabel = Localizer.T("settings.theme.light");
        string darkLabel = Localizer.T("settings.theme.dark");

        var language = new WindowField
        {
            Label = Localizer.T("settings.language"),
            Kind = WindowFieldKind.Choice,
            // Выбор по отображаемому имени, код хранится в настройках.
            Choices = [Localizer.DisplayName("en"), Localizer.DisplayName("ru")],
            Value = Localizer.DisplayName(settings.Language),
        };
        var theme = new WindowField
        {
            Label = Localizer.T("settings.theme"),
            Kind = WindowFieldKind.Choice,
            Choices = [lightLabel, darkLabel],
            Value = settings.Theme == "light" ? lightLabel : darkLabel,
        };
        var devices = new WindowField
        {
            Label = Localizer.T("settings.devices_enabled"),
            Kind = WindowFieldKind.Checkbox,
            Checked = settings.DeviceEnabled,
        };

        var ctx = new WindowContext
        {
            Title = Localizer.T("dlg.settings_title"),
            Sections =
            [
                new WindowSection
                {
                    Header = Localizer.T("settings.section.interface"),
                    Fields = { language, theme },
                },
                new WindowSection
                {
                    Header = Localizer.T("settings.section.devices"),
                    Fields = { devices },
                    // Установка драйвера устройства: файлы лежат в папке
                    // Drivers рядом с приложением, pnputil запросит
                    // администратора (UAC).
                    Extras =
                    [
                        new WindowExtraButton
                        {
                            TextKey = "btn.install_driver",
                            Action = async () => await DriverInstaller.InstallAsync().ConfigureAwait(false),
                        },
                    ],
                },
            ],
            // «Ок»: применить настройки (Save + PropertyChanged поднимут
            // перестроение меню/темы в главном окне).
            OnOk = () =>
            {
                string code = Localizer.CodeForDisplayName(language.Value);
                if (code != settings.Language)
                {
                    settings.Language = code;
                    Localizer.SetLanguage(code); // поднимет LanguageChanged - VM обновятся
                }
                settings.Theme = theme.Value == lightLabel ? "light" : "dark";
                settings.DeviceEnabled = devices.Checked;
                settings.Save(); // %APPDATA%\AraPM\settings.json
                return null;
            },
            // «Отмена»: черновик значений отбрасывается сам - AppSettings
            // не тронут до нажатия «Ок».
        };
        await WindowManager.ShowAsync(ctx, owner).ConfigureAwait(true);
    }

    /// Сохранение: файл с фильтром *.kkd, null = отмена.
    public static async Task<string?> PickSavePathAsync(Window? owner)
    {
        var provider = owner?.StorageProvider;
        if (provider == null)
        {
            return null;
        }

        var file = await provider.SaveFilePickerAsync(new FilePickerSaveOptions
        {
            Title = Localizer.T("dlg.save_title"),
            SuggestedFileName = "vault.kkd",
            FileTypeChoices =
            [
                new FilePickerFileType("Kakadu vault") { Patterns = ["*.kkd"] },
            ],
        }).ConfigureAwait(true);

        return file?.Path.LocalPath;
    }

    /// Открытие: существующий файл *.kkd, null = отмена.
    public static async Task<string?> PickOpenPathAsync(Window? owner)
    {
        var provider = owner?.StorageProvider;
        if (provider == null)
        {
            return null;
        }

        var files = await provider.OpenFilePickerAsync(new FilePickerOpenOptions
        {
            Title = Localizer.T("dlg.open_title"),
            AllowMultiple = false,
            FileTypeFilter =
            [
                new FilePickerFileType("Kakadu vault") { Patterns = ["*.kkd"] },
            ],
        }).ConfigureAwait(true);

        var file = files.Count == 1 ? files[0] : null;
        return file?.Path.LocalPath;
    }
}

/// Принятые значения окна редактирования записи (читаются после показа).
public sealed class RecordEditResult
{
    public bool IsNew { get; init; }
    public string Title { get; init; } = "";
    public string Login { get; init; } = "";
    public string Url { get; init; } = "";
    public string Password { get; init; } = "";
    public string AfterLogin { get; init; } = "None";
    public string AfterPassword { get; init; } = "None";
    public string AfterUrl { get; init; } = "None";
}
