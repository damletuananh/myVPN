using System.IO.Pipes;
using System.Security.AccessControl;
using System.Security.Principal;
using System.Text;
using System.Text.Json;
using Pr4daVPN.Core.Ipc;
using Pr4daVPN.Core.Models;
using Pr4daVPN.Service.Tunnel;

namespace Pr4daVPN.Service.Ipc;

public sealed class PipeServer : IDisposable
{
    private readonly TunnelEngine _engine;
    private readonly ClientConfig _config;
    private readonly CancellationTokenSource _cts = new();
    private StreamWriter? _currentWriter;

    public PipeServer(TunnelEngine engine, ClientConfig config)
    {
        _engine = engine;
        _config = config;
        _engine.StateChanged += OnEngineStateChanged;
    }

    public void Start()
    {
        _ = Task.Run(() => ListenLoopAsync(_cts.Token));
    }

    private void OnEngineStateChanged(StatusMessage status)
    {
        PushStatus(status);
    }

    private void PushStatus(StatusMessage status)
    {
        try
        {
            if (_currentWriter != null)
            {
                string json = JsonSerializer.Serialize(status);
                _currentWriter.WriteLine(json);
            }
        }
        catch { }
    }

    private async Task ListenLoopAsync(CancellationToken ct)
    {
        while (!ct.IsCancellationRequested)
        {
            try
            {
                // Create named pipe accessible by standard users
                var pipeSecurity = new PipeSecurity();
                var sid = new SecurityIdentifier(WellKnownSidType.BuiltinUsersSid, null);
                pipeSecurity.AddAccessRule(new PipeAccessRule(sid, PipeAccessRights.ReadWrite, AccessControlType.Allow));

                using var pipe = NamedPipeServerStreamAcl.Create(
                    IpcConstants.PipeName,
                    PipeDirection.InOut,
                    NamedPipeServerStream.MaxAllowedServerInstances,
                    PipeTransmissionMode.Byte,
                    PipeOptions.Asynchronous,
                    4096,
                    4096,
                    pipeSecurity);

                await pipe.WaitForConnectionAsync(ct);

                using var reader = new StreamReader(pipe, Encoding.UTF8, false, 4096, leaveOpen: true);
                using var writer = new StreamWriter(pipe, new UTF8Encoding(false), 4096, leaveOpen: true) { AutoFlush = true };
                _currentWriter = writer;

                // Push initial status snapshot
                PushStatus(_engine.Snapshot());

                while (!ct.IsCancellationRequested)
                {
                    string? line = await reader.ReadLineAsync(ct);
                    if (line == null) break; // Client disconnected normally

                    try
                    {
                        var cmd = JsonSerializer.Deserialize<CommandMessage>(line);
                        if (cmd != null)
                        {
                            await HandleCommandAsync(cmd, ct);
                        }
                    }
                    catch (Exception ex)
                    {
                        Console.Error.WriteLine($"[PipeServer] Invalid command: {ex.Message}");
                    }
                }

                _currentWriter = null;
            }
            catch (OperationCanceledException) { break; }
            catch (IOException ex) when (ex.Message.Contains("Pipe is broken", StringComparison.OrdinalIgnoreCase) || ex.HResult == unchecked((int)0x8007006D))
            {
                // Normal client disconnect (ERROR_BROKEN_PIPE 109)
            }
            catch (Exception ex)
            {
                Console.Error.WriteLine($"[PipeServer] Pipe error: {ex.Message}");
                await Task.Delay(500, ct);
            }
        }
    }

    private async Task HandleCommandAsync(CommandMessage cmd, CancellationToken ct)
    {
        switch (cmd.Verb.ToLowerInvariant())
        {
            case "connect":
                if (cmd.Config != null)
                {
                    _config.ServerEndpoint = cmd.Config.ServerEndpoint;
                    _config.AccessKey = cmd.Config.AccessKey;
                    _config.Mode = cmd.Config.Mode;
                    _config.CustomApps = cmd.Config.CustomApps;
                    _config.Save();
                }
                _ = Task.Run(() => _engine.ConnectAsync());
                PushStatus(_engine.Snapshot());
                break;

            case "disconnect":
                await _engine.DisconnectAsync();
                break;

            case "status":
                PushStatus(_engine.Snapshot());
                break;

            case "set-config":
                if (cmd.Config != null)
                {
                    _config.ServerEndpoint = cmd.Config.ServerEndpoint;
                    _config.AccessKey = cmd.Config.AccessKey;
                    _config.Mode = cmd.Config.Mode;
                    _config.CustomApps = cmd.Config.CustomApps;
                    _config.Save();
                }
                PushStatus(_engine.Snapshot());
                break;
        }
    }

    public void Dispose()
    {
        _cts.Cancel();
        _cts.Dispose();
    }
}
