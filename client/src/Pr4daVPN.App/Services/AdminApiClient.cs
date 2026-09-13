using System.Net.Http;
using System.Net.Http.Headers;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;
using Pr4daVPN.App.ViewModels;

namespace Pr4daVPN.App.Services;

public sealed class RelayKeyModel : ViewModelBase
{
    private string _id = string.Empty;
    private string _key = string.Empty;
    private string _name = string.Empty;
    private string _description = string.Empty;
    private string _role = "user"; // "admin" | "user"
    private string _status = "active"; // "active" | "revoked"
    private bool _active = true;
    private ulong _txBytes;
    private ulong _rxBytes;
    private DateTime _createdAt = DateTime.UtcNow;
    private DateTime? _expiresAt;
    private bool _isOnline;

    [JsonPropertyName("id")]
    public string Id
    {
        get => _id;
        set => SetProperty(ref _id, value);
    }

    [JsonPropertyName("name")]
    public string Name
    {
        get => _name;
        set
        {
            if (SetProperty(ref _name, value))
            {
                OnPropertyChanged(nameof(Description));
                OnPropertyChanged(nameof(SortName));
            }
        }
    }

    [JsonPropertyName("description")]
    public string Description
    {
        get => !string.IsNullOrWhiteSpace(_description) ? _description : _name;
        set
        {
            if (SetProperty(ref _description, value))
            {
                OnPropertyChanged(nameof(SortName));
            }
        }
    }

    [JsonPropertyName("role")]
    public string Role
    {
        get => _role;
        set
        {
            if (SetProperty(ref _role, value))
            {
                OnPropertyChanged(nameof(IsAdmin));
                OnPropertyChanged(nameof(CanModify));
                OnPropertyChanged(nameof(FormattedExpires));
            }
        }
    }

    [JsonPropertyName("key")]
    public string Key
    {
        get => _key;
        set
        {
            if (SetProperty(ref _key, value))
            {
                OnPropertyChanged(nameof(IsAdmin));
                OnPropertyChanged(nameof(CanModify));
                OnPropertyChanged(nameof(FormattedExpires));
            }
        }
    }

    [JsonPropertyName("status")]
    public string Status
    {
        get => _status;
        set
        {
            if (SetProperty(ref _status, value))
            {
                _active = string.Equals(value, "active", StringComparison.OrdinalIgnoreCase);
                OnPropertyChanged(nameof(Active));
            }
        }
    }

    [JsonPropertyName("active")]
    public bool Active
    {
        get => _active;
        set
        {
            if (SetProperty(ref _active, value))
            {
                _status = value ? "active" : "revoked";
                OnPropertyChanged(nameof(Status));
            }
        }
    }

    [JsonPropertyName("createdAt")]
    public DateTime CreatedAt
    {
        get => _createdAt;
        set
        {
            if (SetProperty(ref _createdAt, value))
            {
                OnPropertyChanged(nameof(FormattedCreated));
            }
        }
    }

    [JsonPropertyName("expiresAt")]
    public DateTime? ExpiresAt
    {
        get => _expiresAt;
        set
        {
            if (SetProperty(ref _expiresAt, value))
            {
                OnPropertyChanged(nameof(FormattedExpires));
                OnPropertyChanged(nameof(SortExpiry));
            }
        }
    }

    [JsonPropertyName("txBytes")]
    public ulong TxBytes
    {
        get => _txBytes;
        set
        {
            if (SetProperty(ref _txBytes, value))
            {
                OnPropertyChanged(nameof(FormattedDataUsage));
            }
        }
    }

    [JsonPropertyName("rxBytes")]
    public ulong RxBytes
    {
        get => _rxBytes;
        set
        {
            if (SetProperty(ref _rxBytes, value))
            {
                OnPropertyChanged(nameof(FormattedDataUsage));
            }
        }
    }

    [JsonPropertyName("bytesUsed")]
    public ulong BytesUsed
    {
        get => _rxBytes + _txBytes;
        set
        {
            if (_rxBytes == 0 && _txBytes == 0 && value > 0)
            {
                _rxBytes = value;
                OnPropertyChanged(nameof(FormattedDataUsage));
            }
        }
    }

    [JsonPropertyName("isOnline")]
    public bool IsOnline
    {
        get => _isOnline;
        set => SetProperty(ref _isOnline, value);
    }

    // UI helpers
    public bool IsAdmin => Role.Equals("admin", StringComparison.OrdinalIgnoreCase) || Key.StartsWith("pr4da-master-", StringComparison.OrdinalIgnoreCase);
    public bool CanModify => !IsAdmin;
    public string FormattedCreated => CreatedAt.ToLocalTime().ToString("yyyy-MM-dd HH:mm");
    public string FormattedExpires => IsAdmin ? "VĨNH VIỄN" : (ExpiresAt.HasValue ? ExpiresAt.Value.ToLocalTime().ToString("yyyy-MM-dd") : "VĨNH VIỄN");
    public string FormattedDataUsage => $"↓ {FormatBytes(RxBytes)}  ↑ {FormatBytes(TxBytes)}";
    public string SortName => !string.IsNullOrWhiteSpace(Description) ? Description.Trim() : (!string.IsNullOrWhiteSpace(Name) ? Name.Trim() : Key);
    public DateTime SortExpiry => IsAdmin || !ExpiresAt.HasValue ? DateTime.MaxValue : ExpiresAt.Value;

    private static string FormatBytes(ulong bytes)
    {
        if (bytes >= 1024 * 1024 * 1024) return $"{bytes / (1024.0 * 1024 * 1024):0.0} GB";
        if (bytes >= 1024 * 1024) return $"{bytes / (1024.0 * 1024):0.0} MB";
        if (bytes >= 1024) return $"{bytes / 1024.0:0.0} KB";
        return $"{bytes} B";
    }
}

public sealed class KeyVerifyResult
{
    [JsonPropertyName("valid")]
    public bool Valid { get; set; }

    [JsonPropertyName("key")]
    public string Key { get; set; } = string.Empty;

    [JsonPropertyName("role")]
    public string Role { get; set; } = "user";

    [JsonPropertyName("status")]
    public string Status { get; set; } = "active";

    [JsonPropertyName("isAdmin")]
    public bool IsAdmin { get; set; }

    [JsonPropertyName("name")]
    public string Name { get; set; } = string.Empty;

    [JsonPropertyName("description")]
    public string Description { get; set; } = string.Empty;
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
    [JsonPropertyName("name")]
    public string Name { get; set; } = string.Empty;

    [JsonPropertyName("description")]
    public string Description { get; set; } = string.Empty;

    [JsonPropertyName("role")]
    public string Role { get; set; } = "user";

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
        _http = new HttpClient { Timeout = TimeSpan.FromSeconds(1.5) };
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

    public async Task<KeyVerifyResult?> VerifyKeyAsync(string key)
    {
        if (string.IsNullOrWhiteSpace(key)) return null;
        try
        {
            var resp = await SendWithFallbackAsync(url =>
            {
                var req = new HttpRequestMessage(HttpMethod.Get, $"{url}/auth/verify?key={Uri.EscapeDataString(key.Trim())}");
                req.Headers.Authorization = new AuthenticationHeaderValue("Bearer", key.Trim());
                return req;
            });

            if (resp.IsSuccessStatusCode)
            {
                string json = await resp.Content.ReadAsStringAsync();
                return JsonSerializer.Deserialize<KeyVerifyResult>(json);
            }
        }
        catch { }
        return null;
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
        HttpResponseMessage? resp = null;
        try
        {
            resp = await SendWithFallbackAsync(url =>
            {
                var req = new HttpRequestMessage(HttpMethod.Get, $"{url}/admin/keys");
                req.Headers.Authorization = new AuthenticationHeaderValue("Bearer", _masterKey);
                return req;
            });
        }
        catch
        {
            // Fallback to /keys
            resp = await SendWithFallbackAsync(url =>
            {
                var req = new HttpRequestMessage(HttpMethod.Get, $"{url}/keys");
                req.Headers.Authorization = new AuthenticationHeaderValue("Bearer", _masterKey);
                return req;
            });
        }

        resp.EnsureSuccessStatusCode();
        string json = await resp.Content.ReadAsStringAsync();
        return JsonSerializer.Deserialize<List<RelayKeyModel>>(json) ?? [];
    }

    public async Task<RelayKeyModel?> CreateKeyAsync(string description, int expiresInDays = 30)
    {
        var payload = new CreateKeyRequest
        {
            Name = description,
            Description = description,
            Role = "user",
            ExpiresInDays = expiresInDays
        };
        string body = JsonSerializer.Serialize(payload);

        HttpResponseMessage? resp = null;
        try
        {
            resp = await SendWithFallbackAsync(url =>
            {
                var req = new HttpRequestMessage(HttpMethod.Post, $"{url}/admin/keys")
                {
                    Content = new StringContent(body, Encoding.UTF8, "application/json")
                };
                req.Headers.Authorization = new AuthenticationHeaderValue("Bearer", _masterKey);
                return req;
            });
        }
        catch
        {
            // Fallback to /keys
            resp = await SendWithFallbackAsync(url =>
            {
                var req = new HttpRequestMessage(HttpMethod.Post, $"{url}/keys")
                {
                    Content = new StringContent(body, Encoding.UTF8, "application/json")
                };
                req.Headers.Authorization = new AuthenticationHeaderValue("Bearer", _masterKey);
                return req;
            });
        }

        resp.EnsureSuccessStatusCode();
        string resJson = await resp.Content.ReadAsStringAsync();
        return JsonSerializer.Deserialize<RelayKeyModel>(resJson);
    }

    public async Task<bool> ToggleKeyStatusAsync(string idOrKey, bool active)
    {
        var payload = new UpdateKeyRequest { Active = active };
        string body = JsonSerializer.Serialize(payload);

        // Try /admin/keys/{id}/toggle
        try
        {
            var resp = await SendWithFallbackAsync(url =>
            {
                var req = new HttpRequestMessage(HttpMethod.Put, $"{url}/admin/keys/{Uri.EscapeDataString(idOrKey)}/toggle")
                {
                    Content = new StringContent(body, Encoding.UTF8, "application/json")
                };
                req.Headers.Authorization = new AuthenticationHeaderValue("Bearer", _masterKey);
                return req;
            });
            if (resp.IsSuccessStatusCode) return true;
        }
        catch { }

        // Fallback to /admin/keys/{id}
        try
        {
            var resp = await SendWithFallbackAsync(url =>
            {
                var req = new HttpRequestMessage(HttpMethod.Put, $"{url}/admin/keys/{Uri.EscapeDataString(idOrKey)}")
                {
                    Content = new StringContent(body, Encoding.UTF8, "application/json")
                };
                req.Headers.Authorization = new AuthenticationHeaderValue("Bearer", _masterKey);
                return req;
            });
            if (resp.IsSuccessStatusCode) return true;
        }
        catch { }

        // Fallback to /keys/{id}/toggle
        try
        {
            var resp = await SendWithFallbackAsync(url =>
            {
                var req = new HttpRequestMessage(HttpMethod.Put, $"{url}/keys/{Uri.EscapeDataString(idOrKey)}/toggle")
                {
                    Content = new StringContent(body, Encoding.UTF8, "application/json")
                };
                req.Headers.Authorization = new AuthenticationHeaderValue("Bearer", _masterKey);
                return req;
            });
            return resp.IsSuccessStatusCode;
        }
        catch { }

        return false;
    }

    public async Task<bool> DeleteKeyAsync(string idOrKey)
    {
        // Try /admin/keys/{id}
        try
        {
            var resp = await SendWithFallbackAsync(url =>
            {
                var req = new HttpRequestMessage(HttpMethod.Delete, $"{url}/admin/keys/{Uri.EscapeDataString(idOrKey)}");
                req.Headers.Authorization = new AuthenticationHeaderValue("Bearer", _masterKey);
                return req;
            });
            if (resp.IsSuccessStatusCode) return true;
        }
        catch { }

        // Fallback to /keys/{id}
        try
        {
            var resp = await SendWithFallbackAsync(url =>
            {
                var req = new HttpRequestMessage(HttpMethod.Delete, $"{url}/keys/{Uri.EscapeDataString(idOrKey)}");
                req.Headers.Authorization = new AuthenticationHeaderValue("Bearer", _masterKey);
                return req;
            });
            return resp.IsSuccessStatusCode;
        }
        catch { }

        return false;
    }
}
