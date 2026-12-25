using System.Diagnostics;
using System.IO;
using System.Threading.Tasks;

namespace AraPM.Desktop.Core;

/// Установка драйвера устройства «STM Virtual COM Port»
/// (STMicroelectronics, USB\VID_0483&PID_5740). Файлы драйвера лежат
/// в папке Drivers рядом с приложением; установка идёт через pnputil
/// с правами администратора - пользователь подтверждает запрос UAC.
///
/// Контракт как у кнопок WindowManager: null - успех, иначе текст ошибки.
public static class DriverInstaller
{
    private const string InfFileName = "stmcdc.inf";

    public static async Task<string?> InstallAsync()
    {
        string dir = Path.Combine(AppContext.BaseDirectory, "Drivers");
        string inf = Path.Combine(dir, InfFileName);
        if (!File.Exists(inf))
        {
            return Localizer.T("settings.driver_not_found");
        }

        var start = new ProcessStartInfo("pnputil.exe", $"/add-driver \"{inf}\" /install")
        {
            // От имени администратора: установка драйвера требует UAC.
            UseShellExecute = true,
            Verb = "runas",
            WindowStyle = ProcessWindowStyle.Hidden,
        };

        Process process;
        try
        {
            process = Process.Start(start)!;
        }
        catch (Exception)
        {
            // Пользователь отменил UAC - установка не выполнена.
            return Localizer.T("settings.driver_install_failed");
        }

        await process.WaitForExitAsync().ConfigureAwait(false);

        try
        {
            // Код возврата pnputil:
            // 0 - пакет добавлен.
            // 3010 - пакет добавлен, требуется перезагрузка.
            return process.ExitCode == 0 || process.ExitCode == 3010
                ? null
                : Localizer.T("settings.driver_install_failed");
        }
        catch (Exception)
        {
            // Код недоступен (процесс запущен через ShellExecute) -
            // если UAC принят и процесс завершился, считаем успехом.
            return null;
        }
    }
}
