using System.Text.Json.Serialization;

namespace AraPM.Desktop.Core;

// DTO контракта моста. Имена JSON-полей совпадают с Rust-стороной
// (см. rust/ara-bridge/src/rpc.rs и rust/ara-core/src/models.rs):
// Group - id/pid/title; Record - id/pid/title/login/password/url/after_*,
// где after_* - строки "None" | "Tab" | "Enter" (TrailingSymbol, PascalCase).

/// Папка (группа) дерева хранилища. pid = 0 означает корень.
public sealed class GroupDto
{
    [JsonPropertyName("id")] public uint Id { get; init; }
    [JsonPropertyName("pid")] public uint Pid { get; init; }
    [JsonPropertyName("title")] public string Title { get; init; } = "";
}

/// Запись пароля. after_* - символы-разделители, которые устройство
/// вставляет после соответствующего поля при копировании.
public sealed class RecordDto
{
    [JsonPropertyName("id")] public uint Id { get; init; }
    [JsonPropertyName("pid")] public uint Pid { get; init; }
    [JsonPropertyName("title")] public string Title { get; init; } = "";
    [JsonPropertyName("login")] public string Login { get; init; } = "";
    [JsonPropertyName("password")] public string Password { get; init; } = "";
    [JsonPropertyName("url")] public string Url { get; init; } = "";
    [JsonPropertyName("after_login")] public string AfterLogin { get; init; } = "None";
    [JsonPropertyName("after_password")] public string AfterPassword { get; init; } = "None";
    [JsonPropertyName("after_url")] public string AfterUrl { get; init; } = "None";
}

/// Снимок состояния хранилища (vault.new / vault.open / vault.save / vault.state).
public sealed class VaultSnapshot
{
    [JsonPropertyName("file_path")] public string? FilePath { get; init; }
    [JsonPropertyName("groups")] public List<GroupDto> Groups { get; init; } = [];
    [JsonPropertyName("records")] public List<RecordDto> Records { get; init; } = [];
}

/// Состояние устройства (device.status и params уведомления device.event).
public sealed class DeviceSnapshot
{
    [JsonPropertyName("state")] public string State { get; init; } = "";
    [JsonPropertyName("port")] public string? Port { get; init; }
    [JsonPropertyName("device_name")] public string? DeviceName { get; init; }
}

/// Уведомление device.event (params). port/device_name/message могут отсутствовать.
public sealed class DeviceEventInfo
{
    [JsonPropertyName("state")] public string State { get; init; } = "";
    [JsonPropertyName("port")] public string? Port { get; init; }
    [JsonPropertyName("device_name")] public string? DeviceName { get; init; }
    [JsonPropertyName("message")] public string? Message { get; init; }
}

/// Результат device.syncWrite: "success" | "no_records" | "no_device" | "error".
public sealed class SyncWriteOutcome
{
    [JsonPropertyName("result")] public string Result { get; init; } = "";
}

/// Результат device.syncRead: "success" | "no_device" | "error" + записи.
public sealed class SyncReadOutcome
{
    [JsonPropertyName("result")] public string Result { get; init; } = "";
    [JsonPropertyName("records")] public List<RecordDto> Records { get; init; } = [];
}

/// Параметры password.generate (все поля с дефолтами на стороне Rust).
public sealed class GeneratorOptionsDto
{
    [JsonPropertyName("length")] public int Length { get; init; } = 16;
    [JsonPropertyName("lower")] public bool Lower { get; init; } = true;
    [JsonPropertyName("upper")] public bool Upper { get; init; } = true;
    [JsonPropertyName("digits")] public bool Digits { get; init; } = true;
    [JsonPropertyName("symbols")] public bool Symbols { get; init; } = true;
    [JsonPropertyName("exclude_ambiguous")] public bool ExcludeAmbiguous { get; init; }
}

/// Результат password.generate.
public sealed class GeneratorResultDto
{
    [JsonPropertyName("value")] public string Value { get; init; } = "";
}

/// Результат password.strength.
public sealed class StrengthResultDto
{
    [JsonPropertyName("length")] public int Length { get; init; }
    [JsonPropertyName("entropy_bits")] public int EntropyBits { get; init; }
    [JsonPropertyName("has_lower")] public bool HasLower { get; init; }
    [JsonPropertyName("has_upper")] public bool HasUpper { get; init; }
    [JsonPropertyName("has_digit")] public bool HasDigit { get; init; }
    [JsonPropertyName("has_symbol")] public bool HasSymbol { get; init; }
    [JsonPropertyName("verdict")] public string Verdict { get; init; } = "";
}

/// Патч record.update: отсутствующее (null) поле = «не менять».
/// after_* - строки "None"/"Tab"/"Enter" или null.
public sealed class RecordPatchDto
{
    [JsonPropertyName("id")] public uint Id { get; set; }
    [JsonPropertyName("title")] public string? Title { get; set; }
    [JsonPropertyName("login")] public string? Login { get; set; }
    [JsonPropertyName("password")] public string? Password { get; set; }
    [JsonPropertyName("url")] public string? Url { get; set; }
    [JsonPropertyName("after_login")] public string? AfterLogin { get; set; }
    [JsonPropertyName("after_password")] public string? AfterPassword { get; set; }
    [JsonPropertyName("after_url")] public string? AfterUrl { get; set; }
}

/// Результат group.remove.
public sealed class RemoveGroupResultDto
{
    [JsonPropertyName("removed_records")] public int RemovedRecords { get; init; }
}

/// Результат record.remove.
public sealed class SimpleOkDto
{
    [JsonPropertyName("ok")] public bool Ok { get; init; }
}

/// Результат device.startSearch.
public sealed class StartedDto
{
    [JsonPropertyName("started")] public bool Started { get; init; }
}

/// Результат device.command.
public sealed class DeviceCommandResultDto
{
    [JsonPropertyName("response")] public string Response { get; init; } = "";
}

/// Обёртка record.list.
public sealed class RecordListDto
{
    [JsonPropertyName("records")] public List<RecordDto> Records { get; init; } = [];
}
