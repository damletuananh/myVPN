using System.Diagnostics;
using System.Net;

namespace Pr4daVPN.Service.Routing;

public sealed class RouteManager
{
    private readonly string _adapterName;
    private readonly List<string> _installedRoutes = [];

    public RouteManager(string adapterName = "pr4daVPN")
    {
        _adapterName = adapterName;
    }

    public bool ConfigureInterface(IPAddress ip, IPAddress mask, int mtu = 1400)
    {
        try
        {
            // 1. Assign IP address
            RunCommand("netsh", $"interface ip set address name=\"{_adapterName}\" static {ip} {mask} none");

            // 2. Set MTU
            RunCommand("netsh", $"interface ipv4 set subinterface \"{_adapterName}\" mtu={mtu} store=active");

            return true;
        }
        catch (Exception ex)
        {
            Console.Error.WriteLine($"[RouteManager] Failed to configure interface: {ex.Message}");
            return false;
        }
    }

    public void InstallFullTunnel(IPAddress gatewayIp)
    {
        ClearRoutes();

        // The two /1 routes trick: 0.0.0.0/1 and 128.0.0.0/1
        // Covers 100% of IPv4 space without touching or overwriting the physical default gateway!
        InstallRoute("0.0.0.0", "128.0.0.0", gatewayIp.ToString(), 5);
        InstallRoute("128.0.0.0", "128.0.0.0", gatewayIp.ToString(), 5);
    }

    public void InstallCidr(string cidr, IPAddress gatewayIp)
    {
        string[] parts = cidr.Split('/');
        if (parts.Length != 2) return;

        string ip = parts[0];
        int prefix = int.Parse(parts[1]);
        string mask = PrefixToMask(prefix);

        InstallRoute(ip, mask, gatewayIp.ToString(), 10);
    }

    private void InstallRoute(string dest, string mask, string gateway, int metric)
    {
        string routeKey = $"{dest} {mask} {gateway}";
        try
        {
            RunCommand("route", $"add {dest} mask {mask} {gateway} metric {metric}");
            lock (_installedRoutes)
            {
                _installedRoutes.Add(routeKey);
            }
        }
        catch (Exception ex)
        {
            Console.Error.WriteLine($"[RouteManager] Failed to install route {dest}/{mask}: {ex.Message}");
        }
    }

    public void ClearRoutes()
    {
        lock (_installedRoutes)
        {
            foreach (var route in _installedRoutes)
            {
                try
                {
                    string[] parts = route.Split(' ');
                    if (parts.Length >= 3)
                    {
                        RunCommand("route", $"delete {parts[0]} mask {parts[1]} {parts[2]}");
                    }
                }
                catch { }
            }
            _installedRoutes.Clear();
        }
    }

    public int ActiveRouteCount
    {
        get
        {
            lock (_installedRoutes)
            {
                return _installedRoutes.Count;
            }
        }
    }

    private static string PrefixToMask(int prefix)
    {
        uint mask = prefix == 0 ? 0 : uint.MaxValue << (32 - prefix);
        return new IPAddress(BitConverter.GetBytes(IPAddress.HostToNetworkOrder((int)mask))).ToString();
    }

    private static void RunCommand(string fileName, string args)
    {
        using var proc = new Process
        {
            StartInfo = new ProcessStartInfo
            {
                FileName = fileName,
                Arguments = args,
                UseShellExecute = false,
                CreateNoWindow = true,
                RedirectStandardOutput = true,
                RedirectStandardError = true
            }
        };
        proc.Start();
        proc.WaitForExit(3000);
    }
}
