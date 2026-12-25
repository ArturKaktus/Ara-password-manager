using System;
using System.Threading.Tasks;

namespace AraPM.Desktop.Core;

/// Типизированный фасад над RustBridgeClient: один метод на один RPC-метод.
/// Ошибки моста (машинные slug'и вроде wrong_password) превращаются в
/// человекочитаемые и локализованные сообщения - UI показывает их в статусе.
public sealed class AraApi
{
    private readonly RustBridgeClient _bridge;

    public AraApi(RustBridgeClient bridge)
    {
        _bridge = bridge;
    }

    // ----- хранилище
    public Task<VaultSnapshot> NewVaultAsync() =>
        CallAsync<VaultSnapshot>("vault.new");

    public Task<VaultSnapshot> OpenVaultAsync(string path, string password) =>
        CallAsync<VaultSnapshot>("vault.open", new { path, password });

    public Task<VaultSnapshot> SaveVaultAsync(string path, string password) =>
        CallAsync<VaultSnapshot>("vault.save", new { path, password });

    public Task<VaultSnapshot> GetStateAsync() =>
        CallAsync<VaultSnapshot>("vault.state");

    // ----- группы
    public Task<GroupDto> AddGroupAsync(uint pid, string title) =>
        CallAsync<GroupDto>("group.add", new { pid, title });

    public Task<GroupDto> RenameGroupAsync(uint id, string title) =>
        CallAsync<GroupDto>("group.rename", new { id, title });

    public Task<RemoveGroupResultDto> RemoveGroupAsync(uint id) =>
        CallAsync<RemoveGroupResultDto>("group.remove", new { id });

    // ----- записи
    public Task<RecordDto> AddRecordAsync(uint pid, string title) =>
        CallAsync<RecordDto>("record.add", new { pid, title });

    public Task<RecordDto> UpdateRecordAsync(uint id, RecordPatchDto patch)
    {
        patch.Id = id;
        return CallAsync<RecordDto>("record.update", patch);
    }

    public Task<SimpleOkDto> RemoveRecordAsync(uint id) =>
        CallAsync<SimpleOkDto>("record.remove", new { id });

    public Task<RecordListDto> ListRecordsAsync(uint pid) =>
        CallAsync<RecordListDto>("record.list", new { pid });

    // ----- генератор/сила
    public Task<GeneratorResultDto> GeneratePasswordAsync(GeneratorOptionsDto options) =>
        CallAsync<GeneratorResultDto>("password.generate", options);

    public Task<StrengthResultDto> CheckStrengthAsync(string value) =>
        CallAsync<StrengthResultDto>("password.strength", new { value });

    // ----- устройство
    public Task<DeviceSnapshot> DeviceStatusAsync() =>
        CallAsync<DeviceSnapshot>("device.status");

    public Task<StartedDto> StartDeviceSearchAsync() =>
        CallAsync<StartedDto>("device.startSearch");

    public Task<DeviceCommandResultDto> SendDeviceCommandAsync(string text) =>
        CallAsync<DeviceCommandResultDto>("device.command", new { text });

    // Официальный протокол Crypto Kakadu: синхронизация требует
    // 4-значный PIN (он же «PIN» в диалоге, не пароль хранилища).
    public Task<SyncWriteOutcome> SyncWriteToDeviceAsync(string pin) =>
        CallAsync<SyncWriteOutcome>("device.syncWrite", new { pin });

    // Чтение с устройства может занимать время - таймаут 30 с.
    public Task<SyncReadOutcome> SyncReadFromDeviceAsync(string pin) =>
        CallAsync<SyncReadOutcome>("device.syncRead", new { pin }, timeoutMs: 30_000);

    // ----- internals
    private async Task<T> CallAsync<T>(string method, object? parameters = null, int timeoutMs = 30_000)
    {
        try
        {
            return await _bridge.CallAsync<T>(method, parameters, timeoutMs).ConfigureAwait(false);
        }
        catch (RpcException ex)
        {
            throw Friendly(ex);
        }
    }

    /// Ошибки ядра приходят как "slug: текст" (см. domain_error в rpc.rs)
    /// или с machine_code (device_manager). Известные slug'и локаализуем,
    /// остальные показываются как есть.
    private static RpcException Friendly(RpcException ex)
    {
        string slug = ex.MachineCode ?? FirstSegment(ex.Message);
        string localized = slug switch
        {
            "wrong_password" => Localizer.T("error.wrong_password"),
            "vault_not_opened" => Localizer.T("error.vault_not_opened"),
            "not_found" => Localizer.T("error.not_found"),
            "device_not_connected" => Localizer.T("error.device_not_connected"),
            _ => ex.Message,
        };
        return new RpcException(ex.Code, localized, ex.MachineCode);
    }

    private static string FirstSegment(string s)
    {
        int i = s.IndexOf(": ", StringComparison.Ordinal);
        return i < 0 ? s : s[..i];
    }
}
