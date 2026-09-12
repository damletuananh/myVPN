using System.Text.Json.Serialization;
using Pr4daVPN.Core.Models;

namespace Pr4daVPN.Core.Ipc;

public static class IpcConstants
{
    public const string PipeName = "pr4daVPN";
    public const int ProtocolVersion = 1;
}

[JsonConverter(typeof(JsonStringEnumConverter))]
public enum TunnelState
{
    Disconnected = 0,
    Connecting = 1,
    Connected = 2,
    Faulted = 3
}

public sealed class CommandMessage
{
    [JsonPropertyName("v")]
    public int Version { get; set; } = IpcConstants.ProtocolVersion;

    [JsonPropertyName("verb")]
    public string Verb { get; set; } = "status"; // "connect", "disconnect", "status", "set-config"

    [JsonPropertyName("config")]
    public ClientConfig? Config { get; set; }
}

public sealed class StatusMessage
{
    [JsonPropertyName("v")]
    public int Version { get; set; } = IpcConstants.ProtocolVersion;

    [JsonPropertyName("state")]
    public TunnelState State { get; set; } = TunnelState.Disconnected;

    [JsonPropertyName("detail")]
    public string Detail { get; set; } = "Disconnected";

    [JsonPropertyName("pingMs")]
    public int PingMs { get; set; } = -1;

    [JsonPropertyName("assignedIp")]
    public string AssignedIp { get; set; } = string.Empty;

    [JsonPropertyName("endpoint")]
    public string Endpoint { get; set; } = string.Empty;

    [JsonPropertyName("mode")]
    public TunnelMode Mode { get; set; } = TunnelMode.FullTunnel;

    [JsonPropertyName("rxBytes")]
    public ulong RxBytes { get; set; }

    [JsonPropertyName("txBytes")]
    public ulong TxBytes { get; set; }

    [JsonPropertyName("rxSpeedBps")]
    public ulong RxSpeedBps { get; set; }

    [JsonPropertyName("txSpeedBps")]
    public ulong TxSpeedBps { get; set; }

    [JsonPropertyName("activeRoutes")]
    public int ActiveRoutes { get; set; }

    [JsonPropertyName("error")]
    public string? Error { get; set; }
}
