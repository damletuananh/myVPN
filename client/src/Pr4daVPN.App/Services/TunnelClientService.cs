using System.Diagnostics;
using System.IO;
using System.IO.Pipes;
using System.Security.Principal;
using System.Text.Json;
using Pr4daVPN.Core.Ipc;
using Pr4daVPN.Core.Models;
using Pr4daVPN.Service.Tunnel;

namespace Pr4daVPN.App.Services;

public sealed class TunnelClientService : IDisposable
{
    private readonly ClientConfig _config;
    private TunnelEngine? _directEngine;
    private CancellationTokenSource? _pollCts;
    private bool _isUsingDirectEngine;

    public event Action<StatusMessage>? StatusUpdated;

    public TunnelClientService(ClientConfig config)
    {
        _config = config;
    }

    public static bool IsAdministrator()
    {
        using var identity = WindowsIdentity.GetCurrent();
        var principal = new WindowsPrincipal(identity);
        return principal.IsInRole(WindowsBuiltInRole.Administrator);
    }

    public async Task<StatusMessage> GetStatusAsync()
    {
        if (_isUsingDirectEngine && _directEngine != null)
        {
            return _directEngine.Snapshot();
        }

        try
        {
            var res = await SendCommandAsync(new CommandMessage { Verb = "status" });
            if (res != null) return res;
        }
        catch { }

        return new StatusMessage
        {
            State = TunnelState.Disconnected,
            Detail = "Service not responding",
            Endpoint = _config.ServerEndpoint,
            Mode = _config.Mode
        };
    }

    public async Task ConnectAsync()
    {
        // Try pipe command first
        bool pipeSuccess = false;
        try
        {
            var resp = await SendCommandAsync(new CommandMessage
            {
                Verb = "connect",
                Config = _config
            });
            if (resp != null) pipeSuccess = true;
        }
        catch { }

        if (pipeSuccess)
        {
            StartPolling();
            return;
        }

        // If Pipe service not active, fallback to direct engine if running as admin
        if (IsAdministrator())
        {
            _isUsingDirectEngine = true;
            _directEngine?.Dispose();
            _directEngine = new TunnelEngine(_config);
            _directEngine.StateChanged += status =>
            {
                StatusUpdated?.Invoke(status);
            };
            _ = Task.Run(() => _directEngine.ConnectAsync());
            StartPolling();
        }
        else
        {
            StatusUpdated?.Invoke(new StatusMessage
            {
                State = TunnelState.Faulted,
                Detail = "Elevated permissions required",
                Error = "Vui lòng chạy pr4daVPN với quyền Administrator hoặc khởi động Pr4daVPN.Service"
            });
        }
    }

    public async Task DisconnectAsync()
    {
        StopPolling();

        if (_isUsingDirectEngine && _directEngine != null)
        {
            await _directEngine.DisconnectAsync();
            _directEngine.Dispose();
            _directEngine = null;
            _isUsingDirectEngine = false;
            StatusUpdated?.Invoke(new StatusMessage
            {
                State = TunnelState.Disconnected,
                Detail = "Disconnected",
                Endpoint = _config.ServerEndpoint,
                Mode = _config.Mode
            });
            return;
        }

        try
        {
            await SendCommandAsync(new CommandMessage { Verb = "disconnect" });
        }
        catch { }

        StatusUpdated?.Invoke(new StatusMessage
        {
            State = TunnelState.Disconnected,
            Detail = "Disconnected",
            Endpoint = _config.ServerEndpoint,
            Mode = _config.Mode
        });
    }

    public async Task UpdateConfigAsync(ClientConfig newConfig)
    {
        _config.ServerEndpoint = newConfig.ServerEndpoint;
        _config.AccessKey = newConfig.AccessKey;
        _config.Mode = newConfig.Mode;
        _config.CustomApps = newConfig.CustomApps;
        _config.AutoReconnect = newConfig.AutoReconnect;
        _config.Save();

        try
        {
            await SendCommandAsync(new CommandMessage
            {
                Verb = "set-config",
                Config = _config
            });
        }
        catch { }
    }

    private async Task<StatusMessage?> SendCommandAsync(CommandMessage cmd, int timeoutMs = 2500)
    {
        using var client = new NamedPipeClientStream(".", IpcConstants.PipeName, PipeDirection.InOut);
        using var cts = new CancellationTokenSource(timeoutMs);
        await client.ConnectAsync(cts.Token);

        using var reader = new StreamReader(client);
        using var writer = new StreamWriter(client) { AutoFlush = true };

        string json = JsonSerializer.Serialize(cmd);
        await writer.WriteLineAsync(json);

        string? response = await reader.ReadLineAsync(cts.Token);
        if (string.IsNullOrEmpty(response)) return null;

        return JsonSerializer.Deserialize<StatusMessage>(response);
    }

    private void StartPolling()
    {
        StopPolling();
        _pollCts = new CancellationTokenSource();
        var token = _pollCts.Token;

        _ = Task.Run(async () =>
        {
            while (!token.IsCancellationRequested)
            {
                try
                {
                    var status = await GetStatusAsync();
                    StatusUpdated?.Invoke(status);
                }
                catch { }

                try
                {
                    await Task.Delay(1000, token);
                }
                catch
                {
                    break;
                }
            }
        }, token);
    }

    private void StopPolling()
    {
        _pollCts?.Cancel();
        _pollCts?.Dispose();
        _pollCts = null;
    }

    public void Dispose()
    {
        StopPolling();
        _directEngine?.Dispose();
    }
}
