using System.Net.Http;
using System.Net.Http.Headers;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace Pr4daVPN.App.Services;

public sealed class RelayKeyModel
{
    [JsonPropertyName("key")]
    public string Key { get; set; } = string.Empty;

    [JsonPropertyName("role")]
    public string Role { get; set; } = "user"; // "admin" | "user"

    [JsonPropertyName("description")]
    public string Description { get; set; } = string.Empty;

    [JsonPropertyName("createdAt")]
    public DateTime CreatedAt { get; set; }

    [JsonPropertyName("expiresAt")]
    public DateTime? ExpiresAt { get; set; }

    [JsonPropertyName("active")]
    public bool Active { get; set; } = true;

    [JsonPropertyName("txBytes")]
    public ulong TxBytes { get; set; }

    [JsonPropertyName("rxBytes")]
    public ulong RxBytes { get; set; }

    // UI helpers
    public bool IsAdmin => Role.Equals("admin", StringComparison.OrdinalIgnoreCase);
    public string FormattedCreated => CreatedAt.ToLocalTime().ToString("yyyy-MM-dd HH:mm");
    public string FormattedExpires => ExpiresAt.HasValue ? ExpiresAt.Value.ToLocalTime().ToString("yyyy-MM-dd") : "Vĩnh viễn";
    public string FormattedDataUsage => $"↓ {FormatBytes(RxBytes)}  ↑ {FormatBytes(TxBytes)}";

    private static string FormatBytes(ulong bytes)
    {
        if (bytes >= 1024 * 1024 * 1024) return $"{bytes / (1024.0 * 1024 * 1024):0.0} GB";
        if (bytes >= 1024 * 1024) return $"{bytes / (1024.0 * 1024):0.0} MB";
        if (bytes >= 1024) return $"{bytes / 1024.0:0.0} KB";
        return $"{bytes} B";
    }
}

public sealed class RelayServerStatus
{
    [JsonPropertyName("service")]
    public string Service { get; set; } = string.Empty;

    [JsonPropertyName("version")]
    public string Version { get; set; } = string.Empty;

    [JsonPropertyName("uptimeSeconds")]
    public long UptimeSeconds { get; set; }

    [JsonPropertyName("activeTunnels")]
    public int ActiveTunnels { get; set; }

    [JsonPropertyName("totalSessions")]
    public int TotalSessions { get; set; }

    [JsonPropertyName("allocatedIps")]
    public int AllocatedIps { get; set; }

    [JsonPropertyName("maxIps")]
    public int MaxIps { get; set; }
}

public sealed class CreateKeyRequest
{
    [JsonPropertyName("description")]
    public string Description { get; set; } = string.Empty;

    [JsonPropertyName("expiresInDays")]
    public int ExpiresInDays { get; set; } = 30;
}

public sealed class UpdateKeyRequest
{
    [JsonPropertyName("active")]
    public bool Active { get; set; }
}

public sealed class AdminApiClient
{
    private readonly HttpClient _http;
    private string _masterKey = string.Empty;
    private string _serverHost = "138.2.78.202";
    private int _apiPort = 51821;

    public AdminApiClient()
    {
        _http = new HttpClient { Timeout = TimeSpan.FromSeconds(3) };
    }

    public void Configure(string serverHost, string masterKey, int apiPort = 51821)
    {
        _serverHost = serverHost.Split(':')[0];
        _masterKey = masterKey.Trim();
        _apiPort = apiPort;
    }

    private IEnumerable<string> GetCandidateBaseUrls()
    {
        // 1. Inside tunnel gateway (10.77.0.1)
        yield return $"http://10.77.0.1:{_apiPort}/api/v1";
        // 2. Direct VPS host
        yield return $"http://{_serverHost}:{_apiPort}/api/v1";
        // 3. Localhost fallback
        yield return $"http://127.0.0.1:{_apiPort}/api/v1";
    }

    private async Task<HttpResponseMessage> SendWithFallbackAsync(Func<string, HttpRequestMessage> createReq)
    {
        List<Exception> errors = [];
        foreach (var baseUrl in GetCandidateBaseUrls())
        {
            try
            {
                using var req = createReq(baseUrl);
                var resp = await _http.SendAsync(req);
                return resp;
            }
            catch (Exception ex)
            {
                errors.Add(ex);
            }
        }
        throw new AggregateException("Cannot reach Admin API on any gateway endpoint", errors);
    }

    public async Task<RelayServerStatus?> GetStatusAsync()
    {
        try
        {
            var resp = await SendWithFallbackAsync(url => new HttpRequestMessage(HttpMethod.Get, $"{url}/status"));
            if (resp.IsSuccessStatusCode)
            {
                string json = await resp.Content.ReadAsStringAsync();
                return JsonSerializer.Deserialize<RelayServerStatus>(json);
            }
        }
        catch { }
        return null;
    }

    public async Task<List<RelayKeyModel>> GetKeysAsync()
    {
        var resp = await SendWithFallbackAsync(url =>
        {
            var req = new HttpRequestMessage(HttpMethod.Get, $"{url}/keys");
            req.Headers.Authorization = new AuthenticationHeaderValue("Bearer", _masterKey);
            return req;
        });

        resp.EnsureSuccessStatusCode();
        string json = await resp.Content.ReadAsStringAsync();
        return JsonSerializer.Deserialize<List<RelayKeyModel>>(json) ?? [];
    }

    public async Task<RelayKeyModel?> CreateKeyAsync(string description, int expiresInDays = 30)
    {
        var payload = new CreateKeyRequest
        {
            Description = description,
            ExpiresInDays = expiresInDays
        };
        string body = JsonSerializer.Serialize(payload);

        var resp = await SendWithFallbackAsync(url =>
        {
            var req = new HttpRequestMessage(HttpMethod.Post, $"{url}/keys")
            {
                Content = new StringContent(body, Encoding.UTF8, "application/json")
            };
            req.Headers.Authorization = new AuthenticationHeaderValue("Bearer", _masterKey);
            return req;
        });

        resp.EnsureSuccessStatusCode();
        string resJson = await resp.Content.ReadAsStringAsync();
        return JsonSerializer.Deserialize<RelayKeyModel>(resJson);
    }

    public async Task<bool> ToggleKeyStatusAsync(string key, bool active)
    {
        var payload = new UpdateKeyRequest { Active = active };
        string body = JsonSerializer.Serialize(payload);

        var resp = await SendWithFallbackAsync(url =>
        {
            var req = new HttpRequestMessage(HttpMethod.Put, $"{url}/keys/{key}")
            {
                Content = new StringContent(body, Encoding.UTF8, "application/json")
            };
            req.Headers.Authorization = new AuthenticationHeaderValue("Bearer", _masterKey);
            return req;
        });

        return resp.IsSuccessStatusCode;
    }

    public async Task<bool> DeleteKeyAsync(string key)
    {
        var resp = await SendWithFallbackAsync(url =>
        {
            var req = new HttpRequestMessage(HttpMethod.Delete, $"{url}/keys/{key}");
            req.Headers.Authorization = new AuthenticationHeaderValue("Bearer", _masterKey);
            return req;
        });

        return resp.IsSuccessStatusCode;
    }
}
