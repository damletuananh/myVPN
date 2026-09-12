using System.Diagnostics;
using System.Net;
using System.Net.NetworkInformation;
using System.Net.Sockets;

namespace Pr4daVPN.Service.Routing;

public sealed class RouteManager
{
    private readonly string _adapterName;
    private readonly List<string> _installedRoutes = [];
    private readonly List<string> _disabledIpv6Adapters = [];

    public RouteManager(string adapterName = "pr4daVPN")
    {
        _adapterName = adapterName;
        AppDomain.CurrentDomain.ProcessExit += (_, _) => ClearRoutes();
    }

    public int GetWintunInterfaceIndex()
    {
        foreach (var ni in NetworkInterface.GetAllNetworkInterfaces())
        {
            if (ni.Name.Equals(_adapterName, StringComparison.OrdinalIgnoreCase) ||
                ni.Description.Contains(_adapterName, StringComparison.OrdinalIgnoreCase))
            {
                try
                {
                    var ipProps = ni.GetIPProperties().GetIPv4Properties();
                    if (ipProps != null) return ipProps.Index;
                }
                catch { }
            }
        }
        return -1;
    }

    public (string? gateway, int ifIndex) GetPhysicalGateway()
    {
        foreach (var ni in NetworkInterface.GetAllNetworkInterfaces())
        {
            if (ni.OperationalStatus != OperationalStatus.Up) continue;
            if (ni.Name.Contains(_adapterName, StringComparison.OrdinalIgnoreCase) ||
                ni.Description.Contains(_adapterName, StringComparison.OrdinalIgnoreCase)) continue;

            try
            {
                var ipProps = ni.GetIPProperties();
                var v4 = ipProps.GetIPv4Properties();
                if (v4 == null) continue;

                foreach (var gw in ipProps.GatewayAddresses)
                {
                    if (gw.Address.AddressFamily == AddressFamily.InterNetwork &&
                        !gw.Address.Equals(IPAddress.Any) &&
                        !gw.Address.ToString().StartsWith("127."))
                    {
                        return (gw.Address.ToString(), v4.Index);
                    }
                }
            }
            catch { }
        }
        return (null, -1);
    }

    public List<string> GetActivePhysicalAdapters()
    {
        var result = new List<string>();
        foreach (var ni in NetworkInterface.GetAllNetworkInterfaces())
        {
            if (ni.OperationalStatus != OperationalStatus.Up) continue;
            if (ni.NetworkInterfaceType == NetworkInterfaceType.Loopback) continue;
            if (ni.Name.Contains(_adapterName, StringComparison.OrdinalIgnoreCase) ||
                ni.Description.Contains(_adapterName, StringComparison.OrdinalIgnoreCase)) continue;

            result.Add(ni.Name);
        }
        return result;
    }

    public bool ConfigureInterface(IPAddress ip, IPAddress mask, int mtu = 1400)
    {
        // Wait up to 3 seconds for Wintun device to settle in Windows network stack
        bool configured = false;
        for (int attempt = 0; attempt < 15; attempt++)
        {
            try
            {
                var res = RunCommand("netsh", $"interface ip set address name=\"{_adapterName}\" static {ip} {mask} none");
                if (res.ExitCode == 0)
                {
                    configured = true;
                    break;
                }
            }
            catch { }
            Thread.Sleep(200);
        }

        if (!configured)
        {
            Console.Error.WriteLine($"[RouteManager] Failed to configure IP address {ip} on {_adapterName}");
            return false;
        }

        try
        {
            RunCommand("netsh", $"interface ipv4 set subinterface \"{_adapterName}\" mtu={mtu} store=active");
            RunCommand("netsh", $"interface ip set dns name=\"{_adapterName}\" static 1.1.1.1 validate=no");
            RunCommand("netsh", $"interface ip add dns name=\"{_adapterName}\" 8.8.8.8 index=2 validate=no");
        }
        catch { }

        return true;
    }

    public void InstallFullTunnel(string serverEndpoint, IPAddress assignedIp)
    {
        ClearRoutes();

        string serverHost = serverEndpoint.Split(':')[0];
        int wintunIndex = GetWintunInterfaceIndex();
        var (physGw, physIndex) = GetPhysicalGateway();

        Console.WriteLine($"[RouteManager] Wintun IF: {wintunIndex} | Physical GW: {physGw} (IF {physIndex})");

        // 1. Add host route for VPS relay endpoint via physical network
        // This is CRITICAL so encrypted UDP packets do not loop into the tunnel!
        if (!string.IsNullOrEmpty(physGw) && physIndex > 0)
        {
            InstallRoute(serverHost, "255.255.255.255", physGw, 1, physIndex);
        }

        // 2. Dual /1 routes trick: 0.0.0.0/1 and 128.0.0.0/1 via Wintun
        // Covers 100% of IPv4 internet traffic with higher specificity than 0.0.0.0/0!
        string wintunGw = assignedIp.ToString();
        if (wintunIndex > 0)
        {
            InstallRoute("0.0.0.0", "128.0.0.0", wintunGw, 1, wintunIndex);
            InstallRoute("128.0.0.0", "128.0.0.0", wintunGw, 1, wintunIndex);
        }
        else
        {
            InstallRoute("0.0.0.0", "128.0.0.0", wintunGw, 1);
            InstallRoute("128.0.0.0", "128.0.0.0", wintunGw, 1);
        }

        // 3. IPv6 Leak Protection: Disable ms_tcpip6 on active physical network adapters during full tunnel session
        var activeAdapters = GetActivePhysicalAdapters();
        foreach (var adapter in activeAdapters)
        {
            try
            {
                string safeName = adapter.Replace("'", "''");
                var r = RunCommand("powershell", $"-NoProfile -ExecutionPolicy Bypass -Command \"Disable-NetAdapterBinding -Name '{safeName}' -ComponentID ms_tcpip6 -ErrorAction Stop\"");
                if (r.ExitCode == 0)
                {
                    lock (_disabledIpv6Adapters)
                    {
                        if (!_disabledIpv6Adapters.Contains(adapter))
                        {
                            _disabledIpv6Adapters.Add(adapter);
                        }
                    }
                    Console.WriteLine($"[RouteManager] IPv6 leak protection active: disabled ms_tcpip6 on '{adapter}'");
                }
                else
                {
                    Console.Error.WriteLine($"[RouteManager] Could not disable IPv6 on '{adapter}': {r.Error.Trim()}");
                }
            }
            catch (Exception ex)
            {
                Console.Error.WriteLine($"[RouteManager] Could not disable IPv6 on '{adapter}': {ex.Message}");
            }
        }
    }

    public void InstallCidr(string cidr, IPAddress gatewayIp)
    {
        string[] parts = cidr.Split('/');
        if (parts.Length != 2) return;

        string ip = parts[0];
        int prefix = int.Parse(parts[1]);
        string mask = PrefixToMask(prefix);
        int wintunIndex = GetWintunInterfaceIndex();

        InstallRoute(ip, mask, gatewayIp.ToString(), 1, wintunIndex > 0 ? wintunIndex : null);
    }

    private void InstallRoute(string dest, string mask, string gateway, int metric, int? ifIndex = null)
    {
        string ifClause = ifIndex.HasValue && ifIndex.Value > 0 ? $" IF {ifIndex.Value}" : string.Empty;
        string cmdArgs = $"add {dest} mask {mask} {gateway} metric {metric}{ifClause}";
        string routeKey = $"{dest} {mask} {gateway}";

        try
        {
            var res = RunCommand("route", cmdArgs);
            if (res.ExitCode == 0)
            {
                lock (_installedRoutes)
                {
                    _installedRoutes.Add(routeKey);
                }
                Console.WriteLine($"[RouteManager] Installed route: {dest}/{mask} -> {gateway}{ifClause}");
            }
            else
            {
                Console.Error.WriteLine($"[RouteManager] route add failed: {res.Error.Trim()}");
            }
        }
        catch (Exception ex)
        {
            Console.Error.WriteLine($"[RouteManager] Failed to install route {dest}/{mask}: {ex.Message}");
        }
    }

    public void ClearRoutes()
    {
        // 1. Re-enable IPv6 on physical interfaces if disabled
        lock (_disabledIpv6Adapters)
        {
            foreach (var adapter in _disabledIpv6Adapters)
            {
                try
                {
                    string safeName = adapter.Replace("'", "''");
                    RunCommand("powershell", $"-NoProfile -ExecutionPolicy Bypass -Command \"Enable-NetAdapterBinding -Name '{safeName}' -ComponentID ms_tcpip6 -ErrorAction SilentlyContinue\"");
                    Console.WriteLine($"[RouteManager] Restored IPv6 on adapter '{adapter}'");
                }
                catch { }
            }
            _disabledIpv6Adapters.Clear();
        }

        // 2. Clear installed IPv4 routes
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

    private static (int ExitCode, string Output, string Error) RunCommand(string fileName, string args)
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
        string stdout = proc.StandardOutput.ReadToEnd();
        string stderr = proc.StandardError.ReadToEnd();
        proc.WaitForExit(3000);
        return (proc.ExitCode, stdout, stderr);
    }
}
