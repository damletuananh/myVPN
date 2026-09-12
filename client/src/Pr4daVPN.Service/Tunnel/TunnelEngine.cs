using System.Buffers.Binary;
using System.Diagnostics;
using System.Net;
using System.Net.Sockets;
using Pr4daVPN.Core.Crypto;
using Pr4daVPN.Core.Ipc;
using Pr4daVPN.Core.Models;
using Pr4daVPN.Core.Protocol;
using Pr4daVPN.Service.Native;
using Pr4daVPN.Service.Routing;
using Pr4daVPN.Service.Watcher;

namespace Pr4daVPN.Service.Tunnel;

public sealed class TunnelEngine : IDisposable
{
    private readonly ClientConfig _config;
    private readonly RouteManager _routeManager;
    private readonly ProcessWatcher _watcher;

    private TunnelState _state = TunnelState.Disconnected;
    private string _detail = "Disconnected";
    private string? _lastError;
    private int _pingMs = -1;

    private Socket? _udpSocket;
    private EndPoint? _remoteEndpoint;
    private WintunAdapter? _adapter;
    private TunnelCipher? _cipher;
    private CancellationTokenSource? _cts;

    private ushort _sessionId;
    private IPAddress? _assignedIp;
    private ulong _txSeq;

    private ulong _rxBytes;
    private ulong _txBytes;
    private ulong _rxSpeedBps;
    private ulong _txSpeedBps;

    public event Action<StatusMessage>? StateChanged;

    public TunnelEngine(ClientConfig config)
    {
        _config = config;
        _routeManager = new RouteManager("pr4daVPN");
        _watcher = new ProcessWatcher();
        _watcher.StateChanged += OnProcessStateChanged;
    }

    public StatusMessage Snapshot() => new()
    {
        State = _state,
        Detail = _detail,
        PingMs = _pingMs,
        AssignedIp = _assignedIp?.ToString() ?? string.Empty,
        Endpoint = _config.ServerEndpoint,
        Mode = _config.Mode,
        RxBytes = _rxBytes,
        TxBytes = _txBytes,
        RxSpeedBps = _rxSpeedBps,
        TxSpeedBps = _txSpeedBps,
        ActiveRoutes = _routeManager.ActiveRouteCount,
        Error = _lastError
    };

    private void SetState(TunnelState state, string detail, string? error = null)
    {
        _state = state;
        _detail = detail;
        _lastError = error;
        StateChanged?.Invoke(Snapshot());
    }

    public async Task ConnectAsync(CancellationToken externalCt = default)
    {
        if (_state is TunnelState.Connected or TunnelState.Connecting) return;

        SetState(TunnelState.Connecting, "Connecting to relay...");
        _cts = new CancellationTokenSource();
        var ct = _cts.Token;

        try
        {
            // 1. Resolve Remote Endpoint
            string[] epParts = _config.ServerEndpoint.Split(':');
            if (epParts.Length != 2 || !int.TryParse(epParts[1], out int port))
                throw new ArgumentException("Invalid server endpoint format, expected host:port");

            IPAddress remoteIp;
            if (IPAddress.TryParse(epParts[0], out var directIp))
            {
                remoteIp = directIp;
            }
            else
            {
                using var dnsCts = CancellationTokenSource.CreateLinkedTokenSource(ct);
                dnsCts.CancelAfter(TimeSpan.FromSeconds(5));
                var ipAddresses = await Dns.GetHostAddressesAsync(epParts[0], dnsCts.Token);
                if (ipAddresses.Length == 0) throw new InvalidOperationException("Failed to resolve relay host address");
                remoteIp = ipAddresses[0];
            }

            _remoteEndpoint = new IPEndPoint(remoteIp, port);

            _udpSocket = new Socket(AddressFamily.InterNetwork, SocketType.Dgram, ProtocolType.Udp)
            {
                SendBufferSize = 2 * 1024 * 1024,
                ReceiveBufferSize = 2 * 1024 * 1024
            };
            _udpSocket.Bind(new IPEndPoint(IPAddress.Any, 0));

            // 2. Perform Handshake
            SetState(TunnelState.Connecting, "Exchanging cryptographic handshake...");
            var handshakeSw = Stopwatch.StartNew();

            var req = new HandshakeRequest
            {
                Key = _config.AccessKey,
                ClientNonce = (ulong)Random.Shared.NextInt64()
            };

            byte[] reqBytes = req.Encode();
            await _udpSocket.SendToAsync(reqBytes, SocketFlags.None, _remoteEndpoint, ct);

            byte[] respBuf = new byte[1024];
            using var handshakeCts = CancellationTokenSource.CreateLinkedTokenSource(ct);
            handshakeCts.CancelAfter(TimeSpan.FromSeconds(5));
            SocketReceiveFromResult recvResult;
            try
            {
                recvResult = await _udpSocket.ReceiveFromAsync(respBuf, SocketFlags.None, _remoteEndpoint, handshakeCts.Token);
            }
            catch (OperationCanceledException) when (!ct.IsCancellationRequested)
            {
                throw new TimeoutException("Máy chủ Relay không phản hồi sau 5 giây. Vui lòng kiểm tra lại kết nối mạng hoặc trạng thái máy chủ.");
            }

            handshakeSw.Stop();
            _pingMs = (int)handshakeSw.ElapsedMilliseconds;

            var resp = HandshakeResponse.Decode(respBuf.AsSpan(0, recvResult.ReceivedBytes));
            if (resp.Status != ProtocolConstants.StatusSuccess)
            {
                string reason = resp.Status switch
                {
                    ProtocolConstants.StatusInvalidKey => "Access Key is invalid",
                    ProtocolConstants.StatusRevokedKey => "Access Key has been revoked by admin",
                    ProtocolConstants.StatusServerFull => "Relay server is currently full",
                    _ => $"Handshake rejected with status {resp.Status}"
                };
                throw new InvalidOperationException(reason);
            }

            _sessionId = resp.SessionID;
            _assignedIp = resp.AssignedIP;
            _cipher = new TunnelCipher(_config.AccessKey);

            // 3. Initialize Wintun Adapter
            SetState(TunnelState.Connecting, "Configuring Wintun adapter...");
            _adapter = new WintunAdapter("pr4daVPN");

            if (!_routeManager.ConfigureInterface(_assignedIp, resp.SubnetMask))
            {
                throw new InvalidOperationException("Failed to configure Wintun virtual adapter interface IP");
            }

            // 4. Install Routes
            if (_config.Mode == TunnelMode.FullTunnel)
            {
                SetState(TunnelState.Connecting, "Injecting full tunnel routes (0.0.0.0/0)...");
                _routeManager.InstallFullTunnel(_config.ServerEndpoint, _assignedIp);
            }
            else
            {
                SetState(TunnelState.Connecting, "Activating custom application watcher...");
                _watcher.SetTargets(_config.CustomApps);
                _watcher.Start();
            }

            // 5. Start Packet Pump Tasks
            _ = Task.Run(() => PumpWintunToUdpAsync(ct), ct);
            _ = Task.Run(() => PumpUdpToWintunAsync(ct), ct);
            _ = Task.Run(() => HeartbeatLoopAsync(ct), ct);

            SetState(TunnelState.Connected, $"Connected to relay ({_config.ServerEndpoint})");
        }
        catch (Exception ex)
        {
            Console.Error.WriteLine($"[TunnelEngine] Connection error: {ex}");
            await DisconnectAsync();
            SetState(TunnelState.Faulted, "Connection failed", ex.Message);
        }
    }

    private void OnProcessStateChanged(bool isRunning)
    {
        if (_config.Mode != TunnelMode.CustomApp || _assignedIp == null) return;

        if (isRunning)
        {
            // Install gaming/application CIDRs
            // Preset common gaming/application networks (Roblox, Riot Direct, Steam)
            string[] commonGameCidrs = [
                "128.116.0.0/16", // Roblox
                "209.206.40.0/21", // Roblox
                "43.229.64.0/22",  // Riot Direct SEA
                "45.7.36.0/22",    // Riot Direct SEA
                "162.249.72.0/22", // Riot Direct SEA
                "162.254.192.0/21" // Valve Steam SEA
            ];
            foreach (var cidr in commonGameCidrs)
            {
                _routeManager.InstallCidr(cidr, _assignedIp);
            }
            SetState(TunnelState.Connected, "Accelerating detected target application");
        }
        else
        {
            _routeManager.ClearRoutes();
            SetState(TunnelState.Connected, "Waiting for target application to launch...");
        }
    }

    private async Task PumpWintunToUdpAsync(CancellationToken ct)
    {
        var waitHandle = new AutoResetEvent(false) { SafeWaitHandle = new Microsoft.Win32.SafeHandles.SafeWaitHandle(_adapter!.ReadWaitEvent, false) };
        byte[] udpPacket = new byte[2048];

        while (!ct.IsCancellationRequested)
        {
            ReadOnlySpan<byte> ipPacket = _adapter.ReceivePacket(out IntPtr packetPtr);
            if (ipPacket.IsEmpty)
            {
                waitHandle.WaitOne(50);
                continue;
            }

            try
            {
                ulong seq = Interlocked.Increment(ref _txSeq);
                udpPacket[0] = ProtocolConstants.PacketTypeData;
                BinaryPrimitives.WriteUInt16BigEndian(udpPacket.AsSpan(1, 2), _sessionId);
                BinaryPrimitives.WriteUInt64BigEndian(udpPacket.AsSpan(3, 8), seq);

                int cipherLen = ipPacket.Length;
                _cipher!.Encrypt(seq, ipPacket, udpPacket.AsSpan(0, 11),
                    udpPacket.AsSpan(11, cipherLen), udpPacket.AsSpan(11 + cipherLen, 16));

                int totalLen = 11 + cipherLen + 16;
                await _udpSocket!.SendToAsync(udpPacket.AsMemory(0, totalLen), SocketFlags.None, _remoteEndpoint!, ct);

                Interlocked.Add(ref _txBytes, (ulong)totalLen);
            }
            finally
            {
                _adapter.ReleaseReceivePacket(packetPtr);
            }
        }
    }

    private async Task PumpUdpToWintunAsync(CancellationToken ct)
    {
        byte[] udpBuf = new byte[2048];
        byte[] plainBuf = new byte[2048];

        while (!ct.IsCancellationRequested)
        {
            try
            {
                var result = await _udpSocket!.ReceiveFromAsync(udpBuf, SocketFlags.None, _remoteEndpoint!, ct);
                if (result.ReceivedBytes < ProtocolConstants.DataHeaderLen + ProtocolConstants.AuthTagLen)
                    continue;

                byte type = udpBuf[0];
                if (type == ProtocolConstants.PacketTypeHeartbeat)
                {
                    continue; // Handled
                }

                if (type != ProtocolConstants.PacketTypeData) continue;

                ulong seq = BinaryPrimitives.ReadUInt64BigEndian(udpBuf.AsSpan(3, 8));
                int cipherLen = result.ReceivedBytes - ProtocolConstants.DataHeaderLen - ProtocolConstants.AuthTagLen;

                _cipher!.Decrypt(
                    seq,
                    udpBuf.AsSpan(11, cipherLen),
                    udpBuf.AsSpan(11 + cipherLen, 16),
                    udpBuf.AsSpan(0, 11),
                    plainBuf.AsSpan(0, cipherLen)
                );

                _adapter!.SendPacket(plainBuf.AsSpan(0, cipherLen));
                Interlocked.Add(ref _rxBytes, (ulong)result.ReceivedBytes);
            }
            catch (OperationCanceledException) { break; }
            catch { }
        }
    }

    private async Task HeartbeatLoopAsync(CancellationToken ct)
    {
        byte[] hbBuf = new byte[11];
        hbBuf[0] = ProtocolConstants.PacketTypeHeartbeat;

        ulong lastRx = _rxBytes;
        ulong lastTx = _txBytes;

        while (!ct.IsCancellationRequested)
        {
            try
            {
                await Task.Delay(2000, ct);

                // Throughput speed computation
                ulong curRx = _rxBytes;
                ulong curTx = _txBytes;
                _rxSpeedBps = (curRx - lastRx) / 2;
                _txSpeedBps = (curTx - lastTx) / 2;
                lastRx = curRx;
                lastTx = curTx;

                // Send heartbeat to keep NAT mapping alive
                var sw = Stopwatch.StartNew();
                await _udpSocket!.SendToAsync(hbBuf, SocketFlags.None, _remoteEndpoint!, ct);
                sw.Stop();
                if (sw.ElapsedMilliseconds > 0)
                {
                    _pingMs = (int)sw.ElapsedMilliseconds;
                }

                StateChanged?.Invoke(Snapshot());
            }
            catch (OperationCanceledException) { break; }
            catch { }
        }
    }

    public async Task DisconnectAsync()
    {
        _cts?.Cancel();
        _watcher.Stop();
        _routeManager.ClearRoutes();

        _udpSocket?.Close();
        _udpSocket = null;

        _adapter?.Dispose();
        _adapter = null;

        _cipher?.Dispose();
        _cipher = null;

        SetState(TunnelState.Disconnected, "Disconnected");
        await Task.CompletedTask;
    }

    public void Dispose()
    {
        _ = DisconnectAsync();
        _watcher.Dispose();
        _cts?.Dispose();
    }
}
