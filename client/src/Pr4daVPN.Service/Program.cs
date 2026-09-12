using Pr4daVPN.Core.Models;
using Pr4daVPN.Service.Ipc;
using Pr4daVPN.Service.Tunnel;

namespace Pr4daVPN.Service;

internal static class Program
{
    private static async Task Main(string[] args)
    {
        Console.WriteLine("==========================================================");
        Console.WriteLine("  pr4daVPN Windows Core Service v1.0.0");
        Console.WriteLine("==========================================================");

        var config = ClientConfig.LoadOrCreate();
        Console.WriteLine($"[+] Loaded config (Endpoint: {config.ServerEndpoint}, Mode: {config.Mode})");

        using var engine = new TunnelEngine(config);
        using var pipeServer = new PipeServer(engine, config);

        pipeServer.Start();
        Console.WriteLine("[+] Named Pipe Server listening on \\\\.\\pipe\\pr4daVPN");

        engine.StateChanged += status =>
        {
            Console.WriteLine($"[*] State: {status.State} | Ping: {status.PingMs}ms | IP: {status.AssignedIp} | {status.Detail}");
        };

        if (args.Contains("--connect", StringComparer.OrdinalIgnoreCase))
        {
            Console.WriteLine("[+] Auto-connecting to tunnel...");
            _ = Task.Run(() => engine.ConnectAsync());
        }

        var tcs = new TaskCompletionSource();
        Console.CancelKeyPress += (s, e) =>
        {
            e.Cancel = true;
            Console.WriteLine("[!] Shutting down pr4daVPN Service...");
            tcs.TrySetResult();
        };

        Console.WriteLine("[+] Service running. Press Ctrl+C to stop.");
        await tcs.Task;

        await engine.DisconnectAsync();
        Console.WriteLine("[+] Clean shutdown complete.");
    }
}
