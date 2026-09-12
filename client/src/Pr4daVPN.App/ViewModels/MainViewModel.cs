using System.Collections.ObjectModel;
using System.Diagnostics;
using System.IO;
using System.Windows;
using System.Windows.Input;
using System.Windows.Threading;
using Microsoft.Win32;
using Pr4daVPN.App.Services;
using Pr4daVPN.Core.Ipc;
using Pr4daVPN.Core.Models;

namespace Pr4daVPN.App.ViewModels;

public sealed class MainViewModel : ViewModelBase, IDisposable
{
    private readonly ClientConfig _config;
    private readonly TunnelClientService _tunnelService;
    private readonly AdminApiClient _adminApi;
    private readonly DispatcherTimer _timer;

    private string _activeTab = "Dashboard"; // "Dashboard" | "Admin" | "Apps" | "Settings"
    private string _accessKey = string.Empty;
    private bool _isAdmin;
    private string _serverEndpoint = "138.2.78.202:51820";

    private TunnelState _tunnelState = TunnelState.Disconnected;
    private string _statusText = "Sẵn sàng";
    private string _statusDetail = "Chưa kết nối";
    private int _pingMs = -1;
    private string _assignedIp = "--";
    private ulong _rxSpeedBps;
    private ulong _txSpeedBps;
    private ulong _totalRxBytes;
    private ulong _totalTxBytes;
    private DateTime? _connectedSince;
    private string _durationText = "00:00:00";

    private bool _isFullTunnel = true;
    private string _newAppPath = string.Empty;

    // Admin properties
    private ObservableCollection<RelayKeyModel> _keys = [];
    private string _newKeyDescription = string.Empty;
    private int _newKeyExpiresDays = 30;
    private bool _isAdminLoading;
    private string _adminErrorMessage = string.Empty;

    // Toast notifications
    private string _toastMessage = string.Empty;
    private bool _isToastVisible;
    private DispatcherTimer? _toastTimer;

    public MainViewModel()
    {
        _config = ClientConfig.LoadOrCreate();
        _accessKey = _config.AccessKey;
        _serverEndpoint = _config.ServerEndpoint;
        _isFullTunnel = _config.Mode == TunnelMode.FullTunnel;

        CustomApps = new ObservableCollection<string>(_config.CustomApps);

        _tunnelService = new TunnelClientService(_config);
        _tunnelService.StatusUpdated += OnStatusUpdated;

        _adminApi = new AdminApiClient();
        EvaluateRole();

        _timer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(1) };
        _timer.Tick += (s, e) => UpdateSessionDuration();
        _timer.Start();

        InitCommands();
    }

    public ObservableCollection<string> CustomApps { get; }

    public ObservableCollection<RelayKeyModel> Keys
    {
        get => _keys;
        set => SetProperty(ref _keys, value);
    }

    public string ActiveTab
    {
        get => _activeTab;
        set
        {
            if (SetProperty(ref _activeTab, value))
            {
                if (value == "Admin" && IsAdmin)
                {
                    _ = RefreshKeysAsync();
                }
            }
        }
    }

    public string AccessKey
    {
        get => _accessKey;
        set
        {
            if (SetProperty(ref _accessKey, value))
            {
                _config.AccessKey = value;
                _config.Save();
                EvaluateRole();
            }
        }
    }

    public bool IsAdmin
    {
        get => _isAdmin;
        set => SetProperty(ref _isAdmin, value);
    }

    public string ServerEndpoint
    {
        get => _serverEndpoint;
        set
        {
            if (SetProperty(ref _serverEndpoint, value))
            {
                _config.ServerEndpoint = value;
                _config.Save();
            }
        }
    }

    public TunnelState TunnelState
    {
        get => _tunnelState;
        set
        {
            if (SetProperty(ref _tunnelState, value))
            {
                OnPropertyChanged(nameof(IsConnected));
                OnPropertyChanged(nameof(IsConnecting));
                OnPropertyChanged(nameof(ConnectButtonText));
                OnPropertyChanged(nameof(ConnectButtonGlowColor));
                OnPropertyChanged(nameof(ConnectStatusBorderBrush));
            }
        }
    }

    public bool IsConnected => TunnelState == TunnelState.Connected;
    public bool IsConnecting => TunnelState == TunnelState.Connecting;

    public string ConnectButtonText => TunnelState switch
    {
        TunnelState.Connected => "NGẮT KẾT NỐI",
        TunnelState.Connecting => "ĐANG NỐI...",
        _ => "KẾT NỐI"
    };

    public string ConnectButtonGlowColor => TunnelState switch
    {
        TunnelState.Connected => "#10B981", // Emerald Neon
        TunnelState.Connecting => "#F59E0B", // Amber Neon
        _ => "#00F0FF"                      // Cyan Neon
    };

    public string ConnectStatusBorderBrush => TunnelState switch
    {
        TunnelState.Connected => "#10B981",
        TunnelState.Connecting => "#F59E0B",
        TunnelState.Faulted => "#EF4444",
        _ => "#1E293B"
    };

    public string StatusText
    {
        get => _statusText;
        set => SetProperty(ref _statusText, value);
    }

    public string StatusDetail
    {
        get => _statusDetail;
        set => SetProperty(ref _statusDetail, value);
    }

    public int PingMs
    {
        get => _pingMs;
        set
        {
            if (SetProperty(ref _pingMs, value))
            {
                OnPropertyChanged(nameof(PingDisplay));
                OnPropertyChanged(nameof(PingColor));
            }
        }
    }

    public string PingDisplay => PingMs >= 0 ? $"{PingMs} ms" : "--";

    public string PingColor => PingMs switch
    {
        < 0 => "#6B7280",
        < 50 => "#10B981", // Green
        < 120 => "#F59E0B", // Amber
        _ => "#EF4444"      // Red
    };

    public string AssignedIp
    {
        get => _assignedIp;
        set => SetProperty(ref _assignedIp, value);
    }

    public string RxSpeedFormatted => FormatSpeed(_rxSpeedBps);
    public string TxSpeedFormatted => FormatSpeed(_txSpeedBps);
    public string TotalRxFormatted => FormatBytes(_totalRxBytes);
    public string TotalTxFormatted => FormatBytes(_totalTxBytes);

    public string DurationText
    {
        get => _durationText;
        set => SetProperty(ref _durationText, value);
    }

    public bool IsFullTunnel
    {
        get => _isFullTunnel;
        set
        {
            if (SetProperty(ref _isFullTunnel, value))
            {
                OnPropertyChanged(nameof(IsCustomApp));
                if (value)
                {
                    _config.Mode = TunnelMode.FullTunnel;
                    _config.Save();
                    _ = _tunnelService.UpdateConfigAsync(_config);
                }
            }
        }
    }

    public bool IsCustomApp
    {
        get => !_isFullTunnel;
        set
        {
            if (value && _isFullTunnel)
            {
                IsFullTunnel = false;
                _config.Mode = TunnelMode.CustomApp;
                _config.Save();
                _ = _tunnelService.UpdateConfigAsync(_config);
            }
        }
    }

    public string NewAppPath
    {
        get => _newAppPath;
        set => SetProperty(ref _newAppPath, value);
    }

    // Admin properties
    public string NewKeyDescription
    {
        get => _newKeyDescription;
        set => SetProperty(ref _newKeyDescription, value);
    }

    public int NewKeyExpiresDays
    {
        get => _newKeyExpiresDays;
        set => SetProperty(ref _newKeyExpiresDays, value);
    }

    public bool IsAdminLoading
    {
        get => _isAdminLoading;
        set => SetProperty(ref _isAdminLoading, value);
    }

    public string AdminErrorMessage
    {
        get => _adminErrorMessage;
        set => SetProperty(ref _adminErrorMessage, value);
    }

    public string ToastMessage
    {
        get => _toastMessage;
        set => SetProperty(ref _toastMessage, value);
    }

    public bool IsToastVisible
    {
        get => _isToastVisible;
        set => SetProperty(ref _isToastVisible, value);
    }

    public ICommand ToggleConnectCommand { get; private set; } = null!;
    public ICommand SwitchTabCommand { get; private set; } = null!;
    public ICommand BrowseAppCommand { get; private set; } = null!;
    public ICommand AddAppCommand { get; private set; } = null!;
    public ICommand RemoveAppCommand { get; private set; } = null!;
    public ICommand RefreshKeysCommand { get; private set; } = null!;
    public ICommand CreateKeyCommand { get; private set; } = null!;
    public ICommand ToggleKeyCommand { get; private set; } = null!;
    public ICommand DeleteKeyCommand { get; private set; } = null!;
    public ICommand CopyKeyCommand { get; private set; } = null!;

    private void InitCommands()
    {
        ToggleConnectCommand = new AsyncRelayCommand(async () =>
        {
            if (TunnelState == TunnelState.Connected || TunnelState == TunnelState.Connecting)
            {
                StatusText = "Đang ngắt kết nối...";
                await _tunnelService.DisconnectAsync();
            }
            else
            {
                if (string.IsNullOrWhiteSpace(AccessKey))
                {
                    ShowToast("Vui lòng nhập Access Key trước khi kết nối!");
                    ActiveTab = "Settings";
                    return;
                }

                StatusText = "Đang kết nối...";
                TunnelState = TunnelState.Connecting;
                await _tunnelService.ConnectAsync();
            }
        });

        SwitchTabCommand = new RelayCommand(tab =>
        {
            if (tab is string tabName)
            {
                ActiveTab = tabName;
            }
        });

        BrowseAppCommand = new RelayCommand(() =>
        {
            var dialog = new OpenFileDialog
            {
                Filter = "Executable files (*.exe)|*.exe|All files (*.*)|*.*",
                Title = "Chọn ứng dụng để định tuyến qua pr4daVPN"
            };

            if (dialog.ShowDialog() == true)
            {
                string fileName = Path.GetFileName(dialog.FileName);
                if (!CustomApps.Contains(fileName, StringComparer.OrdinalIgnoreCase))
                {
                    CustomApps.Add(fileName);
                    _config.CustomApps = CustomApps.ToList();
                    _config.Save();
                    _ = _tunnelService.UpdateConfigAsync(_config);
                    ShowToast($"Đã thêm {fileName}");
                }
            }
        });

        AddAppCommand = new RelayCommand(() =>
        {
            if (string.IsNullOrWhiteSpace(NewAppPath)) return;
            string app = NewAppPath.Trim();
            if (!app.EndsWith(".exe", StringComparison.OrdinalIgnoreCase)) app += ".exe";

            if (!CustomApps.Contains(app, StringComparer.OrdinalIgnoreCase))
            {
                CustomApps.Add(app);
                _config.CustomApps = CustomApps.ToList();
                _config.Save();
                _ = _tunnelService.UpdateConfigAsync(_config);
                ShowToast($"Đã thêm {app}");
            }
            NewAppPath = string.Empty;
        });

        RemoveAppCommand = new RelayCommand(param =>
        {
            if (param is string app && CustomApps.Contains(app))
            {
                CustomApps.Remove(app);
                _config.CustomApps = CustomApps.ToList();
                _config.Save();
                _ = _tunnelService.UpdateConfigAsync(_config);
                ShowToast($"Đã gỡ {app}");
            }
        });

        RefreshKeysCommand = new AsyncRelayCommand(RefreshKeysAsync);

        CreateKeyCommand = new AsyncRelayCommand(async () =>
        {
            if (string.IsNullOrWhiteSpace(NewKeyDescription))
            {
                ShowToast("Vui lòng nhập tên/mô tả cho khóa mới");
                return;
            }

            IsAdminLoading = true;
            AdminErrorMessage = string.Empty;
            try
            {
                var created = await _adminApi.CreateKeyAsync(NewKeyDescription.Trim(), NewKeyExpiresDays);
                if (created != null)
                {
                    ShowToast($"Đã tạo khóa mới cho: {created.Description}");
                    NewKeyDescription = string.Empty;
                    await RefreshKeysAsync();
                }
            }
            catch (Exception ex)
            {
                AdminErrorMessage = $"Lỗi tạo key: {ex.Message}";
            }
            finally
            {
                IsAdminLoading = false;
            }
        });

        ToggleKeyCommand = new AsyncRelayCommand(async param =>
        {
            if (param is RelayKeyModel keyModel)
            {
                try
                {
                    bool nextState = !keyModel.Active;
                    bool ok = await _adminApi.ToggleKeyStatusAsync(keyModel.Key, nextState);
                    if (ok)
                    {
                        keyModel.Active = nextState;
                        ShowToast($"Đã {(nextState ? "kích hoạt" : "vô hiệu hóa")} khóa");
                        await RefreshKeysAsync();
                    }
                }
                catch (Exception ex)
                {
                    ShowToast($"Lỗi cập nhật: {ex.Message}");
                }
            }
        });

        DeleteKeyCommand = new AsyncRelayCommand(async param =>
        {
            if (param is RelayKeyModel keyModel)
            {
                var confirm = MessageBox.Show(
                    $"Bạn có chắc chắn muốn xóa khóa [{keyModel.Description}]?",
                    "Xác nhận xóa khóa",
                    MessageBoxButton.YesNo,
                    MessageBoxImage.Warning);

                if (confirm == MessageBoxResult.Yes)
                {
                    try
                    {
                        bool ok = await _adminApi.DeleteKeyAsync(keyModel.Key);
                        if (ok)
                        {
                            ShowToast("Đã xóa khóa thành công");
                            await RefreshKeysAsync();
                        }
                    }
                    catch (Exception ex)
                    {
                        ShowToast($"Lỗi xóa: {ex.Message}");
                    }
                }
            }
        });

        CopyKeyCommand = new RelayCommand(param =>
        {
            string? keyToCopy = param as string ?? AccessKey;
            if (!string.IsNullOrWhiteSpace(keyToCopy))
            {
                Clipboard.SetText(keyToCopy);
                ShowToast("Đã sao chép khóa vào bộ nhớ tạm!");
            }
        });
    }

    private void EvaluateRole()
    {
        IsAdmin = !string.IsNullOrWhiteSpace(AccessKey) &&
                  AccessKey.Trim().StartsWith("pr4da-master-", StringComparison.OrdinalIgnoreCase);

        _adminApi.Configure(_serverEndpoint, AccessKey);
    }

    private async Task RefreshKeysAsync()
    {
        if (!IsAdmin) return;
        IsAdminLoading = true;
        AdminErrorMessage = string.Empty;
        try
        {
            var list = await _adminApi.GetKeysAsync();
            Application.Current.Dispatcher.Invoke(() =>
            {
                Keys = new ObservableCollection<RelayKeyModel>(list);
            });
        }
        catch (Exception ex)
        {
            AdminErrorMessage = $"Không thể tải danh sách khóa: {ex.Message}";
        }
        finally
        {
            IsAdminLoading = false;
        }
    }

    private void OnStatusUpdated(StatusMessage status)
    {
        Application.Current.Dispatcher.Invoke(() =>
        {
            TunnelState = status.State;
            StatusDetail = status.Detail;
            PingMs = status.PingMs;
            AssignedIp = string.IsNullOrEmpty(status.AssignedIp) ? "--" : status.AssignedIp;

            _rxSpeedBps = status.RxSpeedBps;
            _txSpeedBps = status.TxSpeedBps;
            _totalRxBytes = status.RxBytes;
            _totalTxBytes = status.TxBytes;

            OnPropertyChanged(nameof(RxSpeedFormatted));
            OnPropertyChanged(nameof(TxSpeedFormatted));
            OnPropertyChanged(nameof(TotalRxFormatted));
            OnPropertyChanged(nameof(TotalTxFormatted));

            StatusText = status.State switch
            {
                TunnelState.Connected => "Đã bảo vệ & Vượt rào cản",
                TunnelState.Connecting => "Đang thiết lập kết nối...",
                TunnelState.Faulted => "Lỗi kết nối",
                _ => "Sẵn sàng kết nối"
            };

            if (status.State == TunnelState.Connected && _connectedSince == null)
            {
                _connectedSince = DateTime.UtcNow;
            }
            else if (status.State != TunnelState.Connected)
            {
                _connectedSince = null;
                DurationText = "00:00:00";
            }
        });
    }

    private void UpdateSessionDuration()
    {
        if (_connectedSince.HasValue)
        {
            var diff = DateTime.UtcNow - _connectedSince.Value;
            DurationText = diff.ToString(@"hh\:mm\:ss");
        }
    }

    public void ShowToast(string message)
    {
        ToastMessage = message;
        IsToastVisible = true;
        _toastTimer?.Stop();
        _toastTimer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(2.5) };
        _toastTimer.Tick += (s, e) =>
        {
            IsToastVisible = false;
            _toastTimer.Stop();
        };
        _toastTimer.Start();
    }

    private static string FormatSpeed(ulong bytesPerSec)
    {
        double kb = bytesPerSec / 1024.0;
        if (kb >= 1024) return $"{kb / 1024.0:0.0} MB/s";
        return $"{kb:0.0} KB/s";
    }

    private static string FormatBytes(ulong bytes)
    {
        double mb = bytes / (1024.0 * 1024.0);
        if (mb >= 1024) return $"{mb / 1024.0:0.00} GB";
        return $"{mb:0.0} MB";
    }

    public void Dispose()
    {
        _timer.Stop();
        _toastTimer?.Stop();
        _tunnelService.Dispose();
    }
}
