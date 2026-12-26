using System;
using System.Collections.Concurrent;
using System.Diagnostics;
using System.IO;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;
using System.Threading;
using System.Threading.Tasks;

namespace AraPM.Desktop.Core;

// Типизированные исключения моста:
// RpcException   - ответная ошибка JSON-RPC (код + сообщение + машинный slug);
// BridgeNotFound - ara-bridge.exe не найден;
// BridgeDisconnected - процесс умер/не ответил (в т.ч. таймаут ответа).
public sealed class RpcException : Exception
{
    public RpcException(long code, string message, string? machineCode = null) : base(message)
    {
        Code = code;
        MachineCode = machineCode;
    }

    public long Code { get; }
    public string? MachineCode { get; }
}

public sealed class BridgeNotFoundException : Exception
{
    public BridgeNotFoundException(string message) : base(message) { }
}

public sealed class BridgeDisconnectedException : Exception
{
    public BridgeDisconnectedException(string message) : base(message) { }
}

/// Клиент моста ara-bridge: newline-delimited JSON-RPC 2.0 поверх stdin/stdout.
///
/// Почему мост изолирован в отдельном процессе: вся криптография и работа
/// с устройством - в Rust; UI-процесс не держит ключей и не падает вместе
/// с ядром. Протокол: одна строка = один JSON-объект; ответы склеиваются
/// по `id`, а смена состояния устройства приходит нотификациями
/// `device.event` (без id).
///
/// Потоки: вызывающий поток пишет запросы под семафором; выделенный read-loop
/// разбирает stdout. Нотификации доставляются подписчикам НА ФОНОВОМ потоке -
/// потребитель обязан маршалировать в UI-поток (см. MainViewModel).
public sealed class RustBridgeClient : IAsyncDisposable
{
    private const int DefaultTimeoutMs = 30_000;
    private const int MaxWalkUpLevels = 6;

    private readonly object _startLock = new();
    private readonly CancellationTokenSource _cts = new();
    private readonly ConcurrentDictionary<long, TaskCompletionSource<JsonElement>> _pending = new();
    private readonly SemaphoreSlim _writeLock = new(1, 1);

    private Process? _process;
    private StreamWriter? _stdin;
    private StreamReader? _stdout;
    private Task? _readTask;
    private long _nextId;
    private volatile bool _started;
    private volatile bool _disposed;

    /// Срабатывает на фоновом потоке чтения! Подписчики маршалируют сами.
    public event Action<DeviceEventInfo?>? DeviceEvent;

    public RustBridgeClient()
    {
        // Путь не резолвим в конструкторе: процесс стартует лениво при первом
        // вызове, чтобы отсутствие бинарника не роняло старт приложения.
    }

    /// Поиск исполняемого файла моста:
    /// 1) переменная окружения ARA_BRIDGE_PATH;
    /// 2) <appdir>/Native/ara-bridge[.exe] (build.ps1 копирует туда);
    /// 3) рядом с самим исполняемым файлом (так мост лежит в .app-бандле
    ///    macOS и в flatpak-сборке Linux);
    /// 4) поиск вверх от AppContext.BaseDirectory: rust/target/release/...
    ///    (максимум 6 уровней).
    /// Имя бинарника зависит от ОС: на Windows это ara-bridge.exe.
    public static string? ResolveBridgePath()
    {
        var fromEnv = Environment.GetEnvironmentVariable("ARA_BRIDGE_PATH");
        if (!string.IsNullOrEmpty(fromEnv) && File.Exists(fromEnv))
        {
            return Path.GetFullPath(fromEnv);
        }

        string bridgeName = OperatingSystem.IsWindows() ? "ara-bridge.exe" : "ara-bridge";

        var native = Path.Combine(AppContext.BaseDirectory, "Native", bridgeName);
        if (File.Exists(native))
        {
            return native;
        }

        var beside = Path.Combine(AppContext.BaseDirectory, bridgeName);
        if (File.Exists(beside))
        {
            return beside;
        }

        var dir = new DirectoryInfo(AppContext.BaseDirectory);
        for (int i = 0; i < MaxWalkUpLevels && dir != null; i++)
        {
            var candidate = Path.Combine(dir.FullName, "rust", "target", "release", bridgeName);
            if (File.Exists(candidate))
            {
                return candidate;
            }
            dir = dir.Parent;
        }

        return null;
    }

    /// Один RPC-вызов с таймаутом (по умолчанию 30 с).
    public async Task<T> CallAsync<T>(string method, object? parameters = null, int timeoutMs = DefaultTimeoutMs)
    {
        ObjectDisposedException.ThrowIf(_disposed, this);
        EnsureStarted();

        if (_process is { HasExited: true })
        {
            throw new BridgeDisconnectedException(Localizer.T("error.bridge_disconnected"));
        }

        long id = Interlocked.Increment(ref _nextId);
        var tcs = new TaskCompletionSource<JsonElement>(TaskCreationOptions.RunContinuationsAsynchronously);
        _pending[id] = tcs;

        // Запрос: одна строка JSON + '\n'. Писать разрешено только под
        // семафором - иначе строки двух параллельных вызовов бы перемешались.
        // ВАЖНО: поле называется "params" (не "parameters") - именно его
        // читает Rust-мост; под "parameters" все параметры терялись и
        // мост отвечал "invalid type: null".
        var request = new { jsonrpc = "2.0", id, method, @params = parameters };
        await WriteLineAsync(JsonSerializer.Serialize(request, RequestJson)).ConfigureAwait(false);

        using var timeoutCts = new CancellationTokenSource(timeoutMs);
        using var linkedCts = CancellationTokenSource.CreateLinkedTokenSource(timeoutCts.Token, _cts.Token);

        try
        {
            // Ответ (или RpcException из error-ответа) придёт из read-loop.
            JsonElement element = await tcs.Task.WaitAsync(linkedCts.Token).ConfigureAwait(false);
            return element.Deserialize<T>(ResponseJson)
                   ?? throw new RpcException(0, $"{method}: empty result");
        }
        catch (OperationCanceledException)
        {
            _pending.TryRemove(id, out _);
            // Таймаут/отмена = мост не ответил; для UI это «потеря связи».
            throw new BridgeDisconnectedException(
                $"{Localizer.T("error.bridge_disconnected")} ({method}, {timeoutMs / 1000}s)");
        }
    }

    // JsonPropertyName на DTO перебивает политику имени - wire-имена точны.
    private static readonly JsonSerializerOptions RequestJson = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
        DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull,
    };

    private static readonly JsonSerializerOptions ResponseJson = new()
    {
        PropertyNameCaseInsensitive = true,
    };

    private void EnsureStarted()
    {
        lock (_startLock)
        {
            if (_started || _disposed)
            {
                return;
            }

            string? path = ResolveBridgePath()
                ?? throw new BridgeNotFoundException(Localizer.T("error.bridge_not_found"));

            var psi = new ProcessStartInfo(path)
            {
                UseShellExecute = false,
                CreateNoWindow = true,
                RedirectStandardInput = true,
                RedirectStandardOutput = true,
                RedirectStandardError = true,
            };

            // Журнал ядра (ara-core::logging): мост по умолчанию пишет ara.log
            // в свой рабочий каталог, но UI стартует процесс с произвольным CWD.
            // Задаём стабильный путь рядом с settings.json (%APPDATA%\AraPM).
            // Уже выставленный пользователем ARA_LOG_FILE уважаем.
            if (string.IsNullOrEmpty(Environment.GetEnvironmentVariable("ARA_LOG_FILE")))
            {
                var logDir = Path.Combine(
                    Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData),
                    "AraPM");
                try
                {
                    Directory.CreateDirectory(logDir);
                    psi.EnvironmentVariables["ARA_LOG_FILE"] = Path.Combine(logDir, "ara.log");
                }
                catch (Exception)
                {
                    // Каталог не создался - мост пишет в свой CWD; UI не роняем.
                }
            }

            var proc = Process.Start(psi)
                ?? throw new BridgeDisconnectedException("Failed to start ara-bridge.exe");

            _process = proc;
            _stdin = new StreamWriter(proc.StandardInput.BaseStream, new UTF8Encoding(false));
            _stdout = new StreamReader(proc.StandardOutput.BaseStream, new UTF8Encoding(false));

            _ = Task.Run(async () =>
            {
                try
                {
                    while (await proc.StandardError.ReadLineAsync().ConfigureAwait(false) is not null) { }
                }
                catch (IOException) { }
            });

            _started = true;
            _readTask = Task.Run(() => ReadLoopAsync());
        }
    }

    private async Task WriteLineAsync(string json)
    {
        await _writeLock.WaitAsync(_cts.Token).ConfigureAwait(false);
        try
        {
            await _stdin!.WriteAsync(json + "\n").ConfigureAwait(false);
            await _stdin!.FlushAsync().ConfigureAwait(false);
        }
        finally
        {
            _writeLock.Release();
        }
    }

    /// Read-loop: разбирает строки stdout до самого конца.
    private async Task ReadLoopAsync()
    {
        try
        {
            while (true)
            {
                string? line = await _stdout!.ReadLineAsync(_cts.Token).ConfigureAwait(false);
                if (line is null)
                {
                    break; // EOF: мост завершился
                }
                if (line.Trim().Length == 0)
                {
                    continue;
                }
                HandleLine(line);
            }
        }
        catch (OperationCanceledException) { }
        catch (IOException) { }
        finally
        {
            // Процесс ушёл - все незавершённые вызовы обязаны получить ошибку,
            // иначе висели бы вечно.
            foreach (var kvp in _pending)
            {
                if (_pending.TryRemove(kvp.Key, out var tcs))
                {
                    tcs.TrySetException(new BridgeDisconnectedException(Localizer.T("error.bridge_disconnected")));
                }
            }
        }
    }

    private void HandleLine(string line)
    {
        try
        {
            using var doc = JsonDocument.Parse(line);
            var root = doc.RootElement;

            // Нотификация device.event (без id): смена состояния устройства.
            if (root.TryGetProperty("method", out var methodEl)
                && methodEl.ValueKind == JsonValueKind.String
                && methodEl.GetString() == "device.event"
                && !root.TryGetProperty("id", out _))
            {
                DeviceEventInfo? info = null;
                if (root.TryGetProperty("params", out var p))
                {
                    info = p.Deserialize<DeviceEventInfo>(ResponseJson);
                }
                DeviceEvent?.Invoke(info);
                return;
            }

            // Ответ на запрос: склеиваем по id.
            if (root.TryGetProperty("id", out var idEl)
                && idEl.ValueKind == JsonValueKind.Number
                && idEl.TryGetInt64(out long id)
                && _pending.TryRemove(id, out var tcs))
            {
                if (root.TryGetProperty("error", out var error))
                {
                    long code = error.TryGetProperty("code", out var codeEl) && codeEl.ValueKind == JsonValueKind.Number
                        ? codeEl.GetInt64()
                        : 0;
                    string message = error.TryGetProperty("message", out var msgEl) ? msgEl.GetString() ?? "" : "";
                    string? machineCode = error.TryGetProperty("machine_code", out var mcEl) ? mcEl.GetString() : null;
                    tcs.TrySetException(new RpcException(code, message, machineCode));
                }
                else if (root.TryGetProperty("result", out var result))
                {
                    tcs.TrySetResult(result.Clone());
                }
                else
                {
                    tcs.TrySetException(new RpcException(0, "Malformed bridge response"));
                }
            }
            // Прочие строки (parse-error с null id и т.п.) игнорируем:
            // ничего не логируем - на проводе возможны данные хранилища.
        }
        catch (JsonException)
        {
            // Мост выдал не-JSON - молча пропускаем строку.
        }
    }

    public async Task ShutdownAsync()
    {
        try
        {
            if (_started && _process is { HasExited: false })
            {
                await WriteLineAsync("{\"jsonrpc\":\"2.0\",\"id\":-1,\"method\":\"core.shutdown\"}").ConfigureAwait(false);
            }
        }
        catch (Exception)
        {
            // Мост уже мёртв - это нормально на shutdown.
        }

        await DisposeAsync().ConfigureAwait(false);
    }

    public async ValueTask DisposeAsync()
    {
        if (_disposed)
        {
            return;
        }
        _disposed = true;

        _cts.Cancel();

        // Останавливаем висящие вызовы.
        foreach (var kvp in _pending)
        {
            if (_pending.TryRemove(kvp.Key, out var tcs))
            {
                tcs.TrySetException(new BridgeDisconnectedException(Localizer.T("error.bridge_disconnected")));
            }
        }

        if (_process != null && !_process.HasExited)
        {
            try
            {
                _process.Kill(entireProcessTree: true);
            }
            catch (Exception)
            {
                // Уже мёртв / нет прав - не критично.
            }
        }

        try
        {
            if (_readTask != null)
            {
                await _readTask.ConfigureAwait(false);
            }
        }
        catch (Exception) { }

        _stdin?.Dispose();
        _stdout?.Dispose();
        _process?.Dispose();
        _cts.Dispose();
        _writeLock.Dispose();
    }
}
