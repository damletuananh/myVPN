using System.Text.Json;

namespace Pr4daVPN.Core.Models;

public enum TunnelMode
{
    FullTunnel = 0, // Unblock Everything (0.0.0.0/0)
    CustomApp = 1   // Selective App Tunnel
}

public sealed class ClientConfig
{
    public string ServerEndpoint { get; set; } = "138.2.78.202:51820";
    public string AccessKey { get; set; } = string.Empty;
    public TunnelMode Mode { get; set; } = TunnelMode.FullTunnel;
    public List<string> CustomApps { get; set; } = ["RobloxPlayerBeta.exe", "RobloxPlayerLauncher.exe", "VALORANT-Win64-Shipping.exe", "Steam.exe"];
    public bool AutoReconnect { get; set; } = true;

    private static readonly string ConfigDir = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.CommonApplicationData),
        "pr4daVPN");
    private static readonly string ConfigPath = Path.Combine(ConfigDir, "config.json");

    public static ClientConfig LoadOrCreate()
    {
        try
        {
            if (File.Exists(ConfigPath))
            {
                string json = File.ReadAllText(ConfigPath);
                var config = JsonSerializer.Deserialize<ClientConfig>(json);
                if (config != null) return config;
            }
        }
        catch { }

        var def = new ClientConfig();
        def.Save();
        return def;
    }

    public void Save()
    {
        try
        {
            Directory.CreateDirectory(ConfigDir);
            string json = JsonSerializer.Serialize(this, new JsonSerializerOptions { WriteIndented = true });
            File.WriteAllText(ConfigPath, json);
        }
        catch { }
    }
}
