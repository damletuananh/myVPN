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
    public string Theme { get; set; } = "Dark"; // "Dark" (VANTA) | "Light" (ELEVARE) | "System" (Sync with OS)
    public bool IsAdminMode { get; set; } = false; // Only true when authenticated with an admin key
    public string? AdminMasterKey { get; set; }
    public string KeyName { get; set; } = string.Empty; // Friendly name assigned by admin (e.g. "Tuan", "Alex")
    public bool CloseToTray { get; set; } = true; // Minimize to system tray instead of exiting on window close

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
                if (config != null)
                {
                    // Sanitize IsAdminMode: Never grant admin to regular user keys
                    bool isMaster = !string.IsNullOrWhiteSpace(config.AccessKey) &&
                                    (config.AccessKey.Trim().StartsWith("pr4da-master-", StringComparison.OrdinalIgnoreCase) ||
                                     (!string.IsNullOrWhiteSpace(config.AdminMasterKey) && config.AccessKey.Trim() == config.AdminMasterKey.Trim()));
                    if (!isMaster)
                    {
                        config.IsAdminMode = false;
                    }
                    return config;
                }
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
