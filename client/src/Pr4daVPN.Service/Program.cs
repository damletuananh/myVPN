using Pr4daVPN.Core.Models;
using Pr4daVPN.Service.Ipc;
using Pr4daVPN.Service.Tunnel;

namespace Pr4daVPN.Service;

internal static class Program
{
    [System.Runtime.InteropServices.DllImport("kernel32.dll", SetLastError = true)]
    private static extern IntPtr GetStdHandle(int nStdHandle);

    [System.Runtime.InteropServices.DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool GetConsoleMode(IntPtr hConsoleHandle, out uint lpMode);

    [System.Runtime.InteropServices.DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool SetConsoleMode(IntPtr hConsoleHandle, uint dwMode);

    private const int STD_INPUT_HANDLE = -10;
    private const uint ENABLE_QUICK_EDIT_MODE = 0x0040;
    private const uint ENABLE_EXTENDED_FLAGS = 0x0080;

    private static void DisableConsoleQuickEdit()
    {
        try
        {
            IntPtr handle = GetStdHandle(STD_INPUT_HANDLE);
            if (GetConsoleMode(handle, out uint mode))
            {
                mode &= ~ENABLE_QUICK_EDIT_MODE;
                mode |= ENABLE_EXTENDED_FLAGS;
                SetConsoleMode(handle, mode);
            }
        }
        catch { }
    }

    private static bool IsAdministrator()
    {
        using var identity = System.Security.Principal.WindowsIdentity.GetCurrent();
        var principal = new System.Security.Principal.WindowsPrincipal(identity);
        return principal.IsInRole(System.Security.Principal.WindowsBuiltInRole.Administrator);
    }

    private static async Task Main(string[] args)
    {
        DisableConsoleQuickEdit();

        Console.WriteLine("==========================================================");
        Console.WriteLine("  pr4daVPN Windows Core Service v1.0.0");
        Console.WriteLine("==========================================================");

        if (!IsAdministrator())
        {
            Console.ForegroundColor = ConsoleColor.Yellow;
            Console.WriteLine("[!] Yêu cầu quyền Administrator để tạo card Wintun.");
            Console.WriteLine("[*] Đang tự động nâng cấp quyền (UAC)...");
            Console.ResetColor();

            try
            {
                var psi = new System.Diagnostics.ProcessStartInfo
                {
                    FileName = Environment.ProcessPath ?? Environment.GetCommandLineArgs()[0],
                    UseShellExecute = true,
                    Verb = "runas",
                    Arguments = string.Join(" ", args)
                };
                System.Diagnostics.Process.Start(psi);
                return;
            }
            catch
            {
                Console.ForegroundColor = ConsoleColor.Red;
                Console.WriteLine("[-] Lỗi: Bạn đã từ chối cấp quyền Administrator.");
                Console.WriteLine("[-] Vui lòng chuột phải vào Pr4daVPN.Service.exe và chọn 'Run as administrator'!");
                Console.ResetColor();
                Console.WriteLine("Nhấn phím bất kỳ để thoát...");
                Console.ReadKey();
                return;
            }
        }

        var config = ClientConfig.LoadOrCreate();
        Console.WriteLine($"[+] Loaded config (Endpoint: {config.ServerEndpoint}, Mode: {config.Mode})");

        using var engine = new TunnelEngine(config);
        using var pipeServer = new PipeServer(engine, config);

        pipeServer.Start();
        Console.WriteLine("[+] Named Pipe Server listening on \\\\.\\pipe\\pr4daVPN");

        engine.StateChanged += status =>
        {
            _ = Task.Run(() =>
            {
                string err = string.IsNullOrEmpty(status.Error) ? "" : $" | Error: {status.Error}";
                Console.WriteLine($"[*] State: {status.State} | Ping: {status.PingMs}ms | IP: {status.AssignedIp} | {status.Detail}{err}");
            });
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
