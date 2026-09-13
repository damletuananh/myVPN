using System.Collections.ObjectModel;
using System.ComponentModel;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Text;
using System.Windows;
using System.Windows.Data;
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
    private bool _isEditingAccessKey;
    private string _draftAccessKey = string.Empty;
    private string? _accessKeyError;
    private string _keyName = string.Empty;

    private bool _isAdmin;
    private string _serverEndpoint = "138.2.78.202:51820";
    private bool _isEditingServerEndpoint;
    private string _draftServerEndpoint = string.Empty;
    private string? _serverEndpointError;

    private TunnelState _tunnelState = TunnelState.Disconnected;
    private string _statusText = "Chưa kết nối";
    private string _statusDetail = "Sẵn sàng bảo mật máy trạm & tối ưu tuyến mạng";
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

    // Selective Tunneling Apps properties
    private ObservableCollection<SelectiveAppItem> _availableApps = [];
    private string _availableAppFilter = string.Empty;
    private bool _isScanningApps;

    // Admin properties
    private ObservableCollection<RelayKeyModel> _keys = [];
    private string _newKeyDescription = string.Empty;
    private int _newKeyExpiresDays = 30;
    private bool _isAdminLoading;
    private string _adminErrorMessage = string.Empty;

    private static readonly string KeysCachePath = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.CommonApplicationData),
        "pr4daVPN", "keys_cache.json");



    // Sparkline live chart buffers (18 points, width 72, baseline 35)
    private const int SparklineCapacity = 18;
    private const double SparklineWidth = 72.0;
    private const double SparklineBaseline = 35.0;

    private readonly Queue<double> _pingHistory = new();
    private readonly Queue<double> _rxHistory = new();
    private readonly Queue<double> _txHistory = new();
    private readonly Queue<double> _driverHistory = new();

    private string _pingPoints = "0,35 72,35";
    private string _pingAreaPoints = "0,35 0,35 72,35 72,35";
    private string _rxPoints = "0,35 72,35";
    private string _rxAreaPoints = "0,35 0,35 72,35 72,35";
    private string _txPoints = "0,35 72,35";
    private string _txAreaPoints = "0,35 0,35 72,35 72,35";
    private string _driverPoints = "0,35 72,35";
    private string _driverAreaPoints = "0,35 0,35 72,35 72,35";

    public MainViewModel()
    {
        _config = ClientConfig.LoadOrCreate();
        _accessKey = _config.AccessKey;
        _draftAccessKey = _config.AccessKey;
        _keyName = _config.KeyName;
        _serverEndpoint = _config.ServerEndpoint;
        _draftServerEndpoint = _config.ServerEndpoint;
        _isFullTunnel = _config.Mode == TunnelMode.FullTunnel;

        CustomApps = new ObservableCollection<string>(_config.CustomApps);
        CustomApps.CollectionChanged += (s, e) =>
        {
            OnPropertyChanged(nameof(HasNoAppliedApps));
        };

        _availableApps = new ObservableCollection<SelectiveAppItem>();
        AvailableAppsView = CollectionViewSource.GetDefaultView(_availableApps);
        if (AvailableAppsView != null)
        {
            AvailableAppsView.Filter = FilterAvailableApps;
        }
        _availableApps.CollectionChanged += (s, e) =>
        {
            OnPropertyChanged(nameof(HasNoAvailableApps));
            OnPropertyChanged(nameof(SelectedAvailableCount));
        };

        foreach (var app in CustomApps)
        {
            var item = new SelectiveAppItem
            {
                Name = app,
                Description = Path.GetFileNameWithoutExtension(app),
                IsSelected = true,
                IsApplied = true
            };
            item.PropertyChanged += (s, e) =>
            {
                if (e.PropertyName == nameof(SelectiveAppItem.IsSelected))
                {
                    OnPropertyChanged(nameof(SelectedAvailableCount));
                }
            };
            _availableApps.Add(item);
        }

        _tunnelService = new TunnelClientService(_config);
        _tunnelService.StatusUpdated += OnStatusUpdated;

        _adminApi = new AdminApiClient();
        LoadLocalKeysCache();
        EvaluateRole();

        for (int i = 0; i < SparklineCapacity; i++)
        {
            _pingHistory.Enqueue(0);
            _rxHistory.Enqueue(0);
            _txHistory.Enqueue(0);
            _driverHistory.Enqueue(0);
        }
        UpdateSparklines(0, 0, 0);

        _timer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(1) };
        _timer.Tick += (s, e) =>
        {
            UpdateSessionDuration();
            if (TunnelState != TunnelState.Connected)
            {
                UpdateSparklines(0, 0, 0);
            }
        };
        _timer.Start();

        CustomApps.CollectionChanged += (s, e) =>
        {
            OnPropertyChanged(nameof(CustomAppsCount));
            OnPropertyChanged(nameof(CustomAppsBadgeText));
            OnPropertyChanged(nameof(HasCustomApps));
            OnPropertyChanged(nameof(CustomAppsWarningVisible));
            OnPropertyChanged(nameof(ModeSummaryText));
        };

        ThemeManager.ThemeChanged += _ =>
        {
            OnPropertyChanged(nameof(IsDarkTheme));
            OnPropertyChanged(nameof(IsLightTheme));
            OnPropertyChanged(nameof(IsSystemTheme));
            OnPropertyChanged(nameof(ThemeToggleIcon));
            OnPropertyChanged(nameof(ThemeToggleTooltip));
            OnPropertyChanged(nameof(ThemeName));
            OnPropertyChanged(nameof(ConnectButtonGlowColor));
            OnPropertyChanged(nameof(ConnectStatusBorderBrush));
        };

        _keys.CollectionChanged += (s, e) =>
        {
            OnPropertyChanged(nameof(HasNoKeys));
            ApplySort();
        };
        InitCommands();
    }

    public ObservableCollection<string> CustomApps { get; }
    public ObservableCollection<SelectiveAppItem> AvailableApps => _availableApps;
    public ICollectionView AvailableAppsView { get; private set; } = null!;

    public bool HasNoAppliedApps => CustomApps.Count == 0;
    public bool HasNoAvailableApps => AvailableApps.Count == 0;
    public int SelectedAvailableCount => AvailableApps.Count(a => a.IsSelected);

    public string AvailableAppFilter
    {
        get => _availableAppFilter;
        set
        {
            if (SetProperty(ref _availableAppFilter, value))
            {
                AvailableAppsView?.Refresh();
            }
        }
    }

    public bool IsScanningApps
    {
        get => _isScanningApps;
        set => SetProperty(ref _isScanningApps, value);
    }

    public ObservableCollection<RelayKeyModel> Keys
    {
        get => _keys;
        set
        {
            if (SetProperty(ref _keys, value))
            {
                OnPropertyChanged(nameof(HasNoKeys));
                _keys.CollectionChanged += (s, e) =>
                {
                    OnPropertyChanged(nameof(HasNoKeys));
                    ApplySort();
                };
                ApplySort();
            }
        }
    }

    public bool HasNoKeys => Keys.Count == 0;

    private string _selectedSortMode = "Default";
    public string SelectedSortMode
    {
        get => _selectedSortMode;
        set
        {
            if (SetProperty(ref _selectedSortMode, value))
            {
                OnPropertyChanged(nameof(NameSortIndicator));
                OnPropertyChanged(nameof(ExpirySortIndicator));
                OnPropertyChanged(nameof(IsNameSorted));
                OnPropertyChanged(nameof(IsExpirySorted));
                ApplySort();
            }
        }
    }

    public string NameSortIndicator => SelectedSortMode switch
    {
        "NameAsc" => "▲",
        "NameDesc" => "▼",
        _ => "↕"
    };

    public string ExpirySortIndicator => SelectedSortMode switch
    {
        "ExpiryAsc" => "▲",
        "ExpiryDesc" => "▼",
        _ => "↕"
    };

    public bool IsNameSorted => SelectedSortMode == "NameAsc" || SelectedSortMode == "NameDesc";
    public bool IsExpirySorted => SelectedSortMode == "ExpiryAsc" || SelectedSortMode == "ExpiryDesc";

    public ICommand SortByNameCommand { get; private set; } = null!;
    public ICommand SortByExpiryCommand { get; private set; } = null!;

    public void ApplySort()
    {
        if (Application.Current?.Dispatcher != null && !Application.Current.Dispatcher.CheckAccess())
        {
            Application.Current.Dispatcher.Invoke(ApplySort);
            return;
        }

        var view = CollectionViewSource.GetDefaultView(Keys);
        if (view == null) return;

        using (view.DeferRefresh())
        {
            view.SortDescriptions.Clear();
            switch (SelectedSortMode)
            {
                case "NameAsc":
                    view.SortDescriptions.Add(new SortDescription(nameof(RelayKeyModel.SortName), ListSortDirection.Ascending));
                    view.SortDescriptions.Add(new SortDescription(nameof(RelayKeyModel.CreatedAt), ListSortDirection.Descending));
                    break;
                case "NameDesc":
                    view.SortDescriptions.Add(new SortDescription(nameof(RelayKeyModel.SortName), ListSortDirection.Descending));
                    view.SortDescriptions.Add(new SortDescription(nameof(RelayKeyModel.CreatedAt), ListSortDirection.Descending));
                    break;
                case "ExpiryAsc":
                    view.SortDescriptions.Add(new SortDescription(nameof(RelayKeyModel.SortExpiry), ListSortDirection.Ascending));
                    view.SortDescriptions.Add(new SortDescription(nameof(RelayKeyModel.SortName), ListSortDirection.Ascending));
                    break;
                case "ExpiryDesc":
                    view.SortDescriptions.Add(new SortDescription(nameof(RelayKeyModel.SortExpiry), ListSortDirection.Descending));
                    view.SortDescriptions.Add(new SortDescription(nameof(RelayKeyModel.SortName), ListSortDirection.Ascending));
                    break;
                default:
                    view.SortDescriptions.Add(new SortDescription(nameof(RelayKeyModel.CreatedAt), ListSortDirection.Descending));
                    break;
            }
        }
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
                else if (value == "Apps" && AvailableApps.Count <= CustomApps.Count)
                {
                    _ = ScanAppsAsync();
                }
            }
        }
    }

    public bool CanEditSettings => TunnelState != TunnelState.Connected && TunnelState != TunnelState.Connecting;

    public string AccessKey
    {
        get => _accessKey;
        set
        {
            if (SetProperty(ref _accessKey, value))
            {
                _config.AccessKey = value;
                _config.Save();
                DraftAccessKey = value;
                EvaluateRole();
            }
        }
    }

    public bool IsEditingAccessKey
    {
        get => _isEditingAccessKey;
        set
        {
            if (SetProperty(ref _isEditingAccessKey, value))
            {
                OnPropertyChanged(nameof(IsAccessKeyReadOnly));
            }
        }
    }

    public bool IsAccessKeyReadOnly => !IsEditingAccessKey;

    public string DraftAccessKey
    {
        get => _draftAccessKey;
        set => SetProperty(ref _draftAccessKey, value);
    }

    public string? AccessKeyError
    {
        get => _accessKeyError;
        set
        {
            if (SetProperty(ref _accessKeyError, value))
            {
                OnPropertyChanged(nameof(HasAccessKeyError));
            }
        }
    }

    public bool HasAccessKeyError => !string.IsNullOrEmpty(AccessKeyError);

    public bool IsAdmin
    {
        get => _isAdmin;
        set
        {
            if (SetProperty(ref _isAdmin, value))
            {
                OnPropertyChanged(nameof(KeyDisplayName));
                OnPropertyChanged(nameof(KeyDisplayTooltip));
            }
        }
    }

    public string KeyName
    {
        get => _keyName;
        set
        {
            if (SetProperty(ref _keyName, value))
            {
                _config.KeyName = value;
                _config.Save();
                OnPropertyChanged(nameof(KeyDisplayName));
                OnPropertyChanged(nameof(KeyDisplayTooltip));
                OnPropertyChanged(nameof(HasKeyName));
            }
        }
    }

    public bool HasKeyName => !string.IsNullOrWhiteSpace(KeyName);

    public string KeyDisplayName
    {
        get
        {
            if (string.IsNullOrWhiteSpace(AccessKey))
                return "CHƯA NHẬP KHÓA";

            if (!string.IsNullOrWhiteSpace(KeyName))
                return KeyName.ToUpper();

            if (IsAdmin)
                return "QUẢN TRỊ VIÊN";

            return "THÀNH VIÊN";
        }
    }

    public string KeyDisplayTooltip
    {
        get
        {
            if (string.IsNullOrWhiteSpace(AccessKey))
                return "Chưa cấu hình khóa truy cập. Vào Cài đặt để nhập.";

            string roleDesc = IsAdmin ? "Quản trị viên" : "Thành viên";
            if (!string.IsNullOrWhiteSpace(KeyName))
                return $"Tên định danh: {KeyName}\nKhóa: {AccessKey}\nVai trò: {roleDesc}";

            return $"Khóa: {AccessKey}\nVai trò: {roleDesc}";
        }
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
                DraftServerEndpoint = value;
            }
        }
    }

    public bool IsEditingServerEndpoint
    {
        get => _isEditingServerEndpoint;
        set
        {
            if (SetProperty(ref _isEditingServerEndpoint, value))
            {
                OnPropertyChanged(nameof(IsServerEndpointReadOnly));
            }
        }
    }

    public bool IsServerEndpointReadOnly => !IsEditingServerEndpoint;

    public string DraftServerEndpoint
    {
        get => _draftServerEndpoint;
        set => SetProperty(ref _draftServerEndpoint, value);
    }

    public string? ServerEndpointError
    {
        get => _serverEndpointError;
        set
        {
            if (SetProperty(ref _serverEndpointError, value))
            {
                OnPropertyChanged(nameof(HasServerEndpointError));
            }
        }
    }

    public bool HasServerEndpointError => !string.IsNullOrEmpty(ServerEndpointError);

    public TunnelState TunnelState
    {
        get => _tunnelState;
        set
        {
            if (SetProperty(ref _tunnelState, value))
            {
                OnPropertyChanged(nameof(IsConnected));
                OnPropertyChanged(nameof(IsConnecting));
                OnPropertyChanged(nameof(CanEditSettings));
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
        _ => (ThemeManager.CurrentTheme == ThemeManager.DarkTheme) ? "#FF3B30" : "#C2410C" // Vermilion (Dark) / Terracotta (Light)
    };

    public string ConnectStatusBorderBrush => TunnelState switch
    {
        TunnelState.Connected => "#10B981",
        TunnelState.Connecting => "#F59E0B",
        TunnelState.Faulted => (ThemeManager.CurrentTheme == ThemeManager.DarkTheme) ? "#FF3B30" : "#C2410C",
        _ => (ThemeManager.CurrentTheme == ThemeManager.DarkTheme) ? "#242428" : "#D5CFC4"
    };

    public bool IsDarkTheme
    {
        get => string.Equals(ThemeManager.ConfiguredTheme, ThemeManager.DarkTheme, StringComparison.OrdinalIgnoreCase);
        set
        {
            if (value && !IsDarkTheme)
            {
                SetTheme(ThemeManager.DarkTheme);
            }
        }
    }

    public bool IsLightTheme
    {
        get => string.Equals(ThemeManager.ConfiguredTheme, ThemeManager.LightTheme, StringComparison.OrdinalIgnoreCase);
        set
        {
            if (value && !IsLightTheme)
            {
                SetTheme(ThemeManager.LightTheme);
            }
        }
    }

    public bool IsSystemTheme
    {
        get => string.Equals(ThemeManager.ConfiguredTheme, ThemeManager.SystemTheme, StringComparison.OrdinalIgnoreCase);
        set
        {
            if (value && !IsSystemTheme)
            {
                SetTheme(ThemeManager.SystemTheme);
            }
        }
    }

    public void SetTheme(string themeStr)
    {
        string targetTheme = themeStr.ToLowerInvariant() switch
        {
            "light" => ThemeManager.LightTheme,
            "system" => ThemeManager.SystemTheme,
            _ => ThemeManager.DarkTheme
        };

        if (ThemeManager.ConfiguredTheme != targetTheme)
        {
            ThemeManager.ApplyTheme(targetTheme);
            _config.Theme = targetTheme;
            _config.Save();

            OnPropertyChanged(nameof(IsDarkTheme));
            OnPropertyChanged(nameof(IsLightTheme));
            OnPropertyChanged(nameof(IsSystemTheme));
            OnPropertyChanged(nameof(ThemeToggleIcon));
            OnPropertyChanged(nameof(ThemeToggleTooltip));
            OnPropertyChanged(nameof(ThemeName));
            OnPropertyChanged(nameof(ConnectButtonGlowColor));
            OnPropertyChanged(nameof(ConnectStatusBorderBrush));
        }
    }

    public string ThemeToggleIcon => (ThemeManager.CurrentTheme == ThemeManager.DarkTheme) ? "☀️" : "🌙";
    public string ThemeToggleTooltip => (ThemeManager.CurrentTheme == ThemeManager.DarkTheme) ? "Chuyển sang Theme Sáng" : "Chuyển sang Theme Tối";
    public string ThemeName
    {
        get
        {
            if (IsSystemTheme)
            {
                return ThemeManager.CurrentTheme == ThemeManager.DarkTheme
                    ? "HỆ THỐNG (TỐI)"
                    : "HỆ THỐNG (SÁNG)";
            }
            return IsDarkTheme ? "THEME TỐI" : "THEME SÁNG";
        }
    }

    public bool CloseToTray
    {
        get => _config.CloseToTray;
        set
        {
            if (_config.CloseToTray != value)
            {
                _config.CloseToTray = value;
                _config.Save();
                OnPropertyChanged(nameof(CloseToTray));
                OnPropertyChanged(nameof(ExitOnClose));
            }
        }
    }

    public bool ExitOnClose
    {
        get => !_config.CloseToTray;
        set
        {
            if (value && _config.CloseToTray)
            {
                CloseToTray = false;
            }
            else if (!value && !_config.CloseToTray)
            {
                CloseToTray = true;
            }
        }
    }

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

    // Sparkline live point collections
    public string PingPoints { get => _pingPoints; private set => SetProperty(ref _pingPoints, value); }
    public string PingAreaPoints { get => _pingAreaPoints; private set => SetProperty(ref _pingAreaPoints, value); }
    public string RxPoints { get => _rxPoints; private set => SetProperty(ref _rxPoints, value); }
    public string RxAreaPoints { get => _rxAreaPoints; private set => SetProperty(ref _rxAreaPoints, value); }
    public string TxPoints { get => _txPoints; private set => SetProperty(ref _txPoints, value); }
    public string TxAreaPoints { get => _txAreaPoints; private set => SetProperty(ref _txAreaPoints, value); }
    public string DriverPoints { get => _driverPoints; private set => SetProperty(ref _driverPoints, value); }
    public string DriverAreaPoints { get => _driverAreaPoints; private set => SetProperty(ref _driverAreaPoints, value); }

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
                OnPropertyChanged(nameof(CustomAppsWarningVisible));
                OnPropertyChanged(nameof(ModeSummaryText));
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

    public int CustomAppsCount => CustomApps.Count;
    public string CustomAppsBadgeText => CustomApps.Count == 0 ? "Chưa có app" : $"{CustomApps.Count} app";
    public bool HasCustomApps => CustomApps.Count > 0;
    public bool CustomAppsWarningVisible => !IsFullTunnel && CustomApps.Count == 0;

    public string ModeSummaryText
    {
        get
        {
            if (IsFullTunnel)
                return "Định tuyến toàn diện: 100% lưu lượng mạng (Game, Web, Discord) đi qua VPN an toàn.";
            if (CustomApps.Count == 0)
                return "Chưa có ứng dụng nào trong danh sách! Nhấp để chọn Game/Ứng dụng cần tăng tốc.";
            if (CustomApps.Count == 1)
                return $"Phân luồng: Chỉ định tuyến cho {CustomApps[0]}. Các tác vụ khác dùng mạng gốc.";
            return $"Phân luồng: Định tuyến cho {CustomApps[0]}, {CustomApps[1]}... ({CustomApps.Count} ứng dụng). Tác vụ khác dùng mạng gốc.";
        }
    }

    public string NewAppPath
    {
        get => _newAppPath;
        set => SetProperty(ref _newAppPath, value);
    }

    // Admin properties
    private string _lastCreatedKey = string.Empty;
    public string LastCreatedKey
    {
        get => _lastCreatedKey;
        set => SetProperty(ref _lastCreatedKey, value);
    }

    private string _lastCreatedKeyName = string.Empty;
    public string LastCreatedKeyName
    {
        get => _lastCreatedKeyName;
        set => SetProperty(ref _lastCreatedKeyName, value);
    }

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
        set
        {
            if (SetProperty(ref _adminErrorMessage, value))
            {
                OnPropertyChanged(nameof(HasAdminErrorMessage));
            }
        }
    }

    public bool HasAdminErrorMessage => !string.IsNullOrEmpty(AdminErrorMessage);



    public ICommand ToggleConnectCommand { get; private set; } = null!;
    public ICommand SwitchTabCommand { get; private set; } = null!;
    public ICommand BrowseAppCommand { get; private set; } = null!;
    public ICommand AddAppCommand { get; private set; } = null!;
    public ICommand ScanAppsCommand { get; private set; } = null!;
    public ICommand AddAppManualCommand { get; private set; } = null!;
    public ICommand ConfirmSelectedAppsCommand { get; private set; } = null!;
    public ICommand SelectAllAppsCommand { get; private set; } = null!;
    public ICommand DeselectAllAppsCommand { get; private set; } = null!;
    public ICommand RemoveAppCommand { get; private set; } = null!;
    public ICommand RefreshKeysCommand { get; private set; } = null!;
    public ICommand CreateKeyCommand { get; private set; } = null!;
    public ICommand ToggleKeyCommand { get; private set; } = null!;
    public ICommand DeleteKeyCommand { get; private set; } = null!;
    public ICommand CopyKeyCommand { get; private set; } = null!;
    public ICommand CopyServerEndpointCommand { get; private set; } = null!;
    public ICommand ToggleThemeCommand { get; private set; } = null!;
    public ICommand SetThemeCommand { get; private set; } = null!;
    public ICommand SetCloseBehaviorCommand { get; private set; } = null!;
    public ICommand GoToAppsTabCommand { get; private set; } = null!;
    public ICommand StartEditAccessKeyCommand { get; private set; } = null!;
    public ICommand SaveAccessKeyCommand { get; private set; } = null!;
    public ICommand CancelEditAccessKeyCommand { get; private set; } = null!;
    public ICommand StartEditServerEndpointCommand { get; private set; } = null!;
    public ICommand SaveServerEndpointCommand { get; private set; } = null!;
    public ICommand CancelEditServerEndpointCommand { get; private set; } = null!;
    public ICommand ResetDefaultServerEndpointCommand { get; private set; } = null!;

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

        ScanAppsCommand = new AsyncRelayCommand(ScanAppsAsync);

        AddAppManualCommand = new RelayCommand(() =>
        {
            if (!string.IsNullOrWhiteSpace(AvailableAppFilter) &&
                AvailableAppFilter.Trim().EndsWith(".exe", StringComparison.OrdinalIgnoreCase))
            {
                string exe = AvailableAppFilter.Trim();
                AddManualAppByName(exe, string.Empty);
                AvailableAppFilter = string.Empty;
                return;
            }

            var dialog = new OpenFileDialog
            {
                Filter = "File thực thi (*.exe)|*.exe|Tất cả file (*.*)|*.*",
                Title = "Chọn ứng dụng để định tuyến qua pr4daVPN",
                Multiselect = true
            };

            if (dialog.ShowDialog() == true)
            {
                foreach (var file in dialog.FileNames)
                {
                    string fileName = Path.GetFileName(file);
                    string desc = string.Empty;
                    try
                    {
                        var info = FileVersionInfo.GetVersionInfo(file);
                        desc = info.FileDescription ?? string.Empty;
                    }
                    catch { }
                    if (string.IsNullOrWhiteSpace(desc))
                    {
                        desc = Path.GetFileNameWithoutExtension(fileName);
                    }
                    AddManualAppByName(fileName, desc, file);
                }
            }
        });

        ConfirmSelectedAppsCommand = new RelayCommand(() =>
        {
            var selected = AvailableApps.Where(a => a.IsSelected).Select(a => a.Name).Distinct(StringComparer.OrdinalIgnoreCase).ToList();
            var unselected = AvailableApps.Where(a => !a.IsSelected).Select(a => a.Name).Distinct(StringComparer.OrdinalIgnoreCase).ToHashSet(StringComparer.OrdinalIgnoreCase);

            bool changed = false;
            foreach (var app in selected)
            {
                if (!CustomApps.Contains(app, StringComparer.OrdinalIgnoreCase))
                {
                    CustomApps.Add(app);
                    changed = true;
                }
            }

            foreach (var app in unselected)
            {
                if (CustomApps.Contains(app, StringComparer.OrdinalIgnoreCase))
                {
                    CustomApps.Remove(app);
                    changed = true;
                }
            }

            foreach (var item in AvailableApps)
            {
                item.IsApplied = CustomApps.Contains(item.Name, StringComparer.OrdinalIgnoreCase);
            }

            if (changed)
            {
                _config.CustomApps = CustomApps.ToList();
                _config.Save();
                _ = _tunnelService.UpdateConfigAsync(_config);
            }
            OnPropertyChanged(nameof(HasNoAppliedApps));
        });

        SelectAllAppsCommand = new RelayCommand(() =>
        {
            foreach (var item in AvailableApps)
            {
                item.IsSelected = true;
            }
            OnPropertyChanged(nameof(SelectedAvailableCount));
        });

        DeselectAllAppsCommand = new RelayCommand(() =>
        {
            foreach (var item in AvailableApps)
            {
                item.IsSelected = false;
            }
            OnPropertyChanged(nameof(SelectedAvailableCount));
        });

        BrowseAppCommand = AddAppManualCommand;
        AddAppCommand = AddAppManualCommand;

        RemoveAppCommand = new RelayCommand(param =>
        {
            if (param is string app && CustomApps.Contains(app))
            {
                CustomApps.Remove(app);
                _config.CustomApps = CustomApps.ToList();
                _config.Save();
                _ = _tunnelService.UpdateConfigAsync(_config);

                var existing = AvailableApps.FirstOrDefault(a => string.Equals(a.Name, app, StringComparison.OrdinalIgnoreCase));
                if (existing != null)
                {
                    existing.IsApplied = false;
                    existing.IsSelected = false;
                }
                OnPropertyChanged(nameof(HasNoAppliedApps));
                OnPropertyChanged(nameof(SelectedAvailableCount));
            }
        });

        RefreshKeysCommand = new AsyncRelayCommand(RefreshKeysAsync);

        SortByNameCommand = new RelayCommand(() =>
        {
            SelectedSortMode = SelectedSortMode switch
            {
                "NameAsc" => "NameDesc",
                "NameDesc" => "Default",
                _ => "NameAsc"
            };
        });

        SortByExpiryCommand = new RelayCommand(() =>
        {
            SelectedSortMode = SelectedSortMode switch
            {
                "ExpiryAsc" => "ExpiryDesc",
                "ExpiryDesc" => "Default",
                _ => "ExpiryAsc"
            };
        });

        CreateKeyCommand = new AsyncRelayCommand(async () =>
        {
            if (string.IsNullOrWhiteSpace(NewKeyDescription))
            {
                ShowToast("Vui lòng nhập tên bạn bè / ghi chú");
                return;
            }

            IsAdminLoading = true;
            AdminErrorMessage = string.Empty;
            string keyName = NewKeyDescription.Trim();
            try
            {
                var created = await _adminApi.CreateKeyAsync(keyName, NewKeyExpiresDays);
                if (created != null)
                {
                    LastCreatedKey = created.Key;
                    LastCreatedKeyName = created.Description;
                    Clipboard.SetText(created.Key);
                    ShowToast($"Đã tạo khóa [{created.Key}] cho {created.Description} (đã sao chép)!");
                    NewKeyDescription = string.Empty;
                    await RefreshKeysAsync();
                    SaveLocalKeysCache();
                }
            }
            catch
            {
                var generatedKey = GenerateAccessKey(12);
                var localEntry = new RelayKeyModel
                {
                    Id = $"key-{DateTimeOffset.UtcNow.ToUnixTimeMilliseconds() % 1000000}",
                    Key = generatedKey,
                    Name = keyName,
                    Description = keyName,
                    Role = "user",
                    Status = "active",
                    CreatedAt = DateTime.UtcNow,
                    ExpiresAt = NewKeyExpiresDays > 0 ? DateTime.UtcNow.AddDays(NewKeyExpiresDays) : null,
                    Active = true
                };

                Application.Current.Dispatcher.Invoke(() =>
                {
                    Keys.Insert(0, localEntry);
                    SaveLocalKeysCache();
                });

                LastCreatedKey = generatedKey;
                LastCreatedKeyName = keyName;
                Clipboard.SetText(generatedKey);
                ShowToast($"Đã tự sinh khóa [{generatedKey}] cho {keyName} (đã sao chép)!");
                NewKeyDescription = string.Empty;
                AdminErrorMessage = string.Empty;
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
                if (keyModel.IsAdmin)
                {
                    ShowToast("Khóa Quản trị viên là cố định vĩnh viễn, không thể khóa!");
                    return;
                }

                bool nextState = !keyModel.Active;
                keyModel.Active = nextState;
                SaveLocalKeysCache();

                string targetId = !string.IsNullOrWhiteSpace(keyModel.Id) ? keyModel.Id : keyModel.Key;
                try
                {
                    bool ok = await _adminApi.ToggleKeyStatusAsync(targetId, nextState);
                    if (ok)
                    {
                        ShowToast($"Đã {(nextState ? "kích hoạt" : "vô hiệu hóa")} khóa [{keyModel.Description}]");
                    }
                    else
                    {
                        ShowToast($"Đã chuyển trạng thái sang {(nextState ? "Hoạt động" : "Đã khóa")}");
                    }
                }
                catch
                {
                    ShowToast($"Đã chuyển trạng thái sang {(nextState ? "Hoạt động" : "Đã khóa")} (cục bộ)");
                }
            }
        });

        DeleteKeyCommand = new AsyncRelayCommand(async param =>
        {
            if (param is RelayKeyModel keyModel)
            {
                if (keyModel.IsAdmin)
                {
                    ShowToast("Khóa Quản trị viên là cố định vĩnh viễn, không thể xóa!");
                    return;
                }

                var confirm = MessageBox.Show(
                    $"Bạn có chắc chắn muốn xóa khóa [{keyModel.Description}]?",
                    "Xác nhận xóa khóa",
                    MessageBoxButton.YesNo,
                    MessageBoxImage.Warning);

                if (confirm == MessageBoxResult.Yes)
                {
                    Keys.Remove(keyModel);
                    SaveLocalKeysCache();

                    string targetId = !string.IsNullOrWhiteSpace(keyModel.Id) ? keyModel.Id : keyModel.Key;
                    try
                    {
                        bool ok = await _adminApi.DeleteKeyAsync(targetId);
                        if (ok)
                        {
                            ShowToast($"Đã xóa khóa [{keyModel.Description}]");
                        }
                        else
                        {
                            ShowToast($"Đã xóa khóa [{keyModel.Description}] (cục bộ)");
                        }
                    }
                    catch
                    {
                        ShowToast($"Đã xóa khóa [{keyModel.Description}] (cục bộ)");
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

        CopyServerEndpointCommand = new RelayCommand(() =>
        {
            if (!string.IsNullOrWhiteSpace(ServerEndpoint))
            {
                Clipboard.SetText(ServerEndpoint);
                ShowToast("Đã sao chép địa chỉ máy chủ vào bộ nhớ tạm!");
            }
        });

        ToggleThemeCommand = new RelayCommand(() =>
        {
            var nextTheme = ThemeManager.ToggleTheme();
            _config.Theme = nextTheme;
            _config.Save();
            OnPropertyChanged(nameof(IsDarkTheme));
            OnPropertyChanged(nameof(IsLightTheme));
            OnPropertyChanged(nameof(IsSystemTheme));
            OnPropertyChanged(nameof(ThemeToggleIcon));
            OnPropertyChanged(nameof(ThemeToggleTooltip));
            OnPropertyChanged(nameof(ThemeName));
            OnPropertyChanged(nameof(ConnectButtonGlowColor));
            OnPropertyChanged(nameof(ConnectStatusBorderBrush));
        });

        SetThemeCommand = new RelayCommand(param =>
        {
            if (param is string themeStr)
            {
                SetTheme(themeStr);
            }
        });

        SetCloseBehaviorCommand = new RelayCommand(param =>
        {
            if (param is string behavior)
            {
                CloseToTray = behavior.Equals("Tray", StringComparison.OrdinalIgnoreCase);
            }
        });

        GoToAppsTabCommand = new RelayCommand(() =>
        {
            ActiveTab = "Apps";
        });

        StartEditAccessKeyCommand = new RelayCommand(() =>
        {
            if (!CanEditSettings)
            {
                ShowToast("Vui lòng ngắt kết nối trước khi đổi cấu hình!");
                return;
            }
            DraftAccessKey = AccessKey;
            AccessKeyError = null;
            IsEditingAccessKey = true;
        });

        SaveAccessKeyCommand = new RelayCommand(() =>
        {
            string cleaned = DraftAccessKey?.Trim() ?? string.Empty;
            if (string.IsNullOrWhiteSpace(cleaned))
            {
                AccessKeyError = "Khóa truy cập không được để trống.";
                return;
            }
            AccessKey = cleaned;
            IsEditingAccessKey = false;
            AccessKeyError = null;
            ShowToast("Đã lưu khóa truy cập mới!");
        });

        CancelEditAccessKeyCommand = new RelayCommand(() =>
        {
            DraftAccessKey = AccessKey;
            IsEditingAccessKey = false;
            AccessKeyError = null;
        });

        StartEditServerEndpointCommand = new RelayCommand(() =>
        {
            if (!CanEditSettings)
            {
                ShowToast("Vui lòng ngắt kết nối trước khi đổi cấu hình!");
                return;
            }
            DraftServerEndpoint = ServerEndpoint;
            ServerEndpointError = null;
            IsEditingServerEndpoint = true;
        });

        SaveServerEndpointCommand = new RelayCommand(() =>
        {
            string cleaned = DraftServerEndpoint?.Trim() ?? string.Empty;
            if (string.IsNullOrWhiteSpace(cleaned))
            {
                ServerEndpointError = "Địa chỉ máy chủ không được để trống.";
                return;
            }
            int colonIdx = cleaned.LastIndexOf(':');
            if (colonIdx <= 0 || colonIdx == cleaned.Length - 1 || 
                !int.TryParse(cleaned[(colonIdx + 1)..], out int port) || port <= 0 || port > 65535)
            {
                ServerEndpointError = "Định dạng không hợp lệ. Ví dụ đúng: 138.2.78.202:51820";
                return;
            }
            ServerEndpoint = cleaned;
            IsEditingServerEndpoint = false;
            ServerEndpointError = null;
            ShowToast("Đã lưu địa chỉ máy chủ mới!");
        });

        CancelEditServerEndpointCommand = new RelayCommand(() =>
        {
            DraftServerEndpoint = ServerEndpoint;
            IsEditingServerEndpoint = false;
            ServerEndpointError = null;
        });

        ResetDefaultServerEndpointCommand = new RelayCommand(() =>
        {
            if (!CanEditSettings)
            {
                ShowToast("Vui lòng ngắt kết nối trước khi đổi cấu hình!");
                return;
            }
            const string defaultEndpoint = "138.2.78.202:51820";
            ServerEndpoint = defaultEndpoint;
            DraftServerEndpoint = defaultEndpoint;
            IsEditingServerEndpoint = false;
            ServerEndpointError = null;
            ShowToast("Đã khôi phục địa chỉ máy chủ mặc định!");
        });
    }

    private void LoadLocalKeysCache()
    {
        try
        {
            if (File.Exists(KeysCachePath))
            {
                string json = File.ReadAllText(KeysCachePath);
                var cached = System.Text.Json.JsonSerializer.Deserialize<List<RelayKeyModel>>(json);
                if (cached != null && cached.Count > 0)
                {
                    foreach (var k in cached)
                    {
                        if (k.IsAdmin)
                        {
                            k.ExpiresAt = null;
                            k.Active = true;
                            k.Status = "active";
                        }
                    }
                    Keys = new ObservableCollection<RelayKeyModel>(cached);
                    return;
                }
            }
        }
        catch { }

        SeedInitialKeys();
    }

    private void SeedInitialKeys()
    {
        var initialList = new List<RelayKeyModel>();

        string curKey = _config.AccessKey?.Trim() ?? string.Empty;
        if (!string.IsNullOrWhiteSpace(curKey))
        {
            bool isMaster = curKey.StartsWith("pr4da-master-", StringComparison.OrdinalIgnoreCase) ||
                            (!string.IsNullOrWhiteSpace(_config.AdminMasterKey) && string.Equals(curKey, _config.AdminMasterKey, StringComparison.Ordinal));
            string desc = !string.IsNullOrWhiteSpace(_config.KeyName)
                ? _config.KeyName
                : (isMaster ? "QUẢN TRỊ VIÊN" : "Khóa người dùng");

            initialList.Add(new RelayKeyModel
            {
                Id = "key-current",
                Key = curKey,
                Name = desc,
                Description = desc,
                Role = isMaster ? "admin" : "user",
                Status = "active",
                Active = true,
                CreatedAt = DateTime.UtcNow,
                ExpiresAt = isMaster ? null : DateTime.UtcNow.AddDays(365)
            });
        }

        if (!initialList.Any(k => string.Equals(k.Key, "uRZX2MO66nYp", StringComparison.OrdinalIgnoreCase)))
        {
            initialList.Add(new RelayKeyModel
            {
                Id = "key-user-01",
                Key = "uRZX2MO66nYp",
                Name = "Bạn bè (uRZX2MO66nYp)",
                Description = "Bạn bè (uRZX2MO66nYp)",
                Role = "user",
                Status = "active",
                Active = true,
                CreatedAt = DateTime.UtcNow.AddDays(-2),
                ExpiresAt = DateTime.UtcNow.AddDays(28)
            });
        }

        if (!initialList.Any(k => k.Key.StartsWith("pr4da-master-", StringComparison.OrdinalIgnoreCase)))
        {
            initialList.Add(new RelayKeyModel
            {
                Id = "key-master-01",
                Key = "pr4da-master-01",
                Name = "Admin Master Key",
                Description = "Admin Master Key",
                Role = "admin",
                Status = "active",
                Active = true,
                CreatedAt = DateTime.UtcNow.AddDays(-10),
                ExpiresAt = null
            });
        }

        Keys = new ObservableCollection<RelayKeyModel>(initialList);
        SaveLocalKeysCache();
    }

    private void SaveLocalKeysCache()
    {
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(KeysCachePath)!);
            string json = System.Text.Json.JsonSerializer.Serialize(Keys, new System.Text.Json.JsonSerializerOptions { WriteIndented = true });
            File.WriteAllText(KeysCachePath, json);
        }
        catch { }
    }

    private void EvaluateRole()
    {
        string key = AccessKey?.Trim() ?? string.Empty;
        bool isMasterPrefix = key.StartsWith("pr4da-master-", StringComparison.OrdinalIgnoreCase);
        bool isConfiguredMaster = !string.IsNullOrWhiteSpace(_config.AdminMasterKey) &&
                                  string.Equals(key, _config.AdminMasterKey.Trim(), StringComparison.Ordinal);

        // Strict role evaluation: Only master key prefix or explicit AdminMasterKey confers Admin mode locally
        IsAdmin = !string.IsNullOrWhiteSpace(key) && (isMasterPrefix || isConfiguredMaster);

        // If active tab was Admin but current key is not Admin, switch to Dashboard
        if (!IsAdmin && ActiveTab == "Admin")
        {
            ActiveTab = "Dashboard";
        }

        // Try to match AccessKey with known keys in local collection / cache / config
        var matched = Keys.FirstOrDefault(k => string.Equals(k.Key, key, StringComparison.OrdinalIgnoreCase));
        if (matched != null && !string.IsNullOrWhiteSpace(matched.Description))
        {
            KeyName = matched.Description;
        }
        else if (!string.IsNullOrWhiteSpace(_config.KeyName) && string.Equals(key, _config.AccessKey?.Trim(), StringComparison.OrdinalIgnoreCase))
        {
            KeyName = _config.KeyName;
        }
        else if (isMasterPrefix || isConfiguredMaster)
        {
            KeyName = "QUẢN TRỊ VIÊN";
        }
        else
        {
            KeyName = string.Empty;
        }

        OnPropertyChanged(nameof(KeyDisplayName));
        OnPropertyChanged(nameof(KeyDisplayTooltip));
        OnPropertyChanged(nameof(HasKeyName));

        _adminApi.Configure(_serverEndpoint, key);

        // If key is present, verify online with relay in background
        if (!string.IsNullOrWhiteSpace(key))
        {
            _ = Task.Run(async () =>
            {
                try
                {
                    var result = await _adminApi.VerifyKeyAsync(key);
                    if (result != null)
                    {
                        Application.Current?.Dispatcher.Invoke(() =>
                        {
                            if (string.Equals(AccessKey?.Trim(), key, StringComparison.Ordinal))
                            {
                                IsAdmin = result.IsAdmin;
                                string resolvedName = !string.IsNullOrWhiteSpace(result.Description) ? result.Description : result.Name;
                                if (!string.IsNullOrWhiteSpace(resolvedName))
                                {
                                    KeyName = resolvedName;
                                }
                                if (!IsAdmin && ActiveTab == "Admin")
                                {
                                    ActiveTab = "Dashboard";
                                }
                                OnPropertyChanged(nameof(KeyDisplayName));
                                OnPropertyChanged(nameof(KeyDisplayTooltip));
                                OnPropertyChanged(nameof(HasKeyName));
                            }
                        });
                    }
                }
                catch { }
            });
        }
    }

    public static string GenerateAccessKey(int length = 12)
    {
        const string chars = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
        var bytes = new byte[length];
        using var rng = System.Security.Cryptography.RandomNumberGenerator.Create();
        rng.GetBytes(bytes);
        var sb = new System.Text.StringBuilder(length);
        for (int i = 0; i < length; i++)
        {
            sb.Append(chars[bytes[i] % chars.Length]);
        }
        return sb.ToString();
    }

    private async Task RefreshKeysAsync()
    {
        if (!IsAdmin) return;
        IsAdminLoading = true;
        AdminErrorMessage = string.Empty;
        try
        {
            var list = await _adminApi.GetKeysAsync();
            if (list.Count > 0)
            {
                Application.Current.Dispatcher.Invoke(() =>
                {
                    Keys = new ObservableCollection<RelayKeyModel>(list);
                    SaveLocalKeysCache();
                });
            }
        }
        catch (Exception ex)
        {
            if (Keys.Count == 0)
            {
                AdminErrorMessage = $"Không thể tải danh sách khóa: {ex.Message}";
            }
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
                TunnelState.Connected => "Đã kết nối",
                TunnelState.Connecting => "Đang kết nối...",
                TunnelState.Faulted => "Lỗi kết nối",
                _ => "Chưa kết nối"
            };

            StatusDetail = status.State switch
            {
                TunnelState.Connected => string.IsNullOrWhiteSpace(status.Detail) || status.Detail == "Connected" || status.Detail == "Đã kết nối"
                    ? $"Đã bảo vệ qua {ServerEndpoint}"
                    : status.Detail,
                TunnelState.Connecting => "Đang thiết lập đường hầm mã hóa...",
                TunnelState.Faulted => string.IsNullOrWhiteSpace(status.Detail) ? "Không thể kết nối đến máy chủ" : status.Detail,
                _ => "Sẵn sàng bảo mật máy trạm & tối ưu tuyến mạng"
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

            UpdateSparklines(status.PingMs, status.RxSpeedBps, status.TxSpeedBps);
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
        // Toasts disabled per user request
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

    private void UpdateSparklines(double ping, double rxBps, double txBps)
    {
        PushSparklinePoint(_pingHistory, ping > 0 ? ping : 0);
        PushSparklinePoint(_rxHistory, rxBps > 0 ? rxBps : 0);
        PushSparklinePoint(_txHistory, txBps > 0 ? txBps : 0);

        double totalActivity = rxBps + txBps;
        double driverPulse = IsConnected ? (totalActivity > 0 ? totalActivity : 1024.0) : 0;
        PushSparklinePoint(_driverHistory, driverPulse);

        (PingPoints, PingAreaPoints) = CalculateSparklineString(_pingHistory, 80.0);
        (RxPoints, RxAreaPoints) = CalculateSparklineString(_rxHistory, 1024.0 * 10.0);
        (TxPoints, TxAreaPoints) = CalculateSparklineString(_txHistory, 1024.0 * 10.0);
        (DriverPoints, DriverAreaPoints) = CalculateSparklineString(_driverHistory, 1024.0 * 20.0);
    }

    private static void PushSparklinePoint(Queue<double> queue, double val)
    {
        queue.Enqueue(val);
        while (queue.Count > SparklineCapacity)
        {
            queue.Dequeue();
        }
    }

    private static (string linePoints, string areaPoints) CalculateSparklineString(Queue<double> queue, double minPeak)
    {
        var list = queue.ToList();
        while (list.Count < SparklineCapacity)
        {
            list.Insert(0, 0);
        }

        double max = minPeak;
        for (int i = 0; i < list.Count; i++)
        {
            if (list[i] > max) max = list[i];
        }

        double stepX = SparklineWidth / (SparklineCapacity - 1);
        var lineSb = new StringBuilder();
        var areaSb = new StringBuilder();

        areaSb.Append(CultureInfo.InvariantCulture, $"0,{SparklineBaseline:F1} ");

        for (int i = 0; i < list.Count; i++)
        {
            double x = i * stepX;
            double norm = Math.Clamp(list[i] / max, 0.0, 1.0);
            double y = SparklineBaseline - (norm * (SparklineBaseline - 4.0));
            string pt = string.Create(CultureInfo.InvariantCulture, $"{x:F1},{y:F1} ");
            lineSb.Append(pt);
            areaSb.Append(pt);
        }

        areaSb.Append(CultureInfo.InvariantCulture, $"{SparklineWidth:F1},{SparklineBaseline:F1}");

        return (lineSb.ToString().TrimEnd(), areaSb.ToString().TrimEnd());
    }

    public void Dispose()
    {
        _timer.Stop();
        _tunnelService.Dispose();
    }

    public async Task ScanAppsAsync()
    {
        if (IsScanningApps) return;
        IsScanningApps = true;

        try
        {
            var foundApps = await Task.Run(() =>
            {
                var results = new Dictionary<string, (string Path, string Description)>(StringComparer.OrdinalIgnoreCase);

                var systemExes = new HashSet<string>(StringComparer.OrdinalIgnoreCase)
                {
                    "system", "idle", "registry", "smss", "csrss", "wininit", "services", "lsass",
                    "svchost", "fontdrvhost", "dwm", "memory compression", "spoolsv", "conhost",
                    "explorer", "taskhostw", "sihost", "ctfmon", "runtimebroker", "searchhost",
                    "startmenuexperiencehost", "textinputhost", "shellexperiencehost", "applicationframehost",
                    "audiodg", "wlanext", "dashost", "dllhost", "wmiapsrv", "smartscreen",
                    "securityhealthservice", "securityhealthsystray", "mpcmdrun", "msmpeng", "nissrv",
                    "pr4davpn.app", "pr4davpn.service", "pr4da-relay"
                };

                int currentSessionId = -1;
                try { currentSessionId = Process.GetCurrentProcess().SessionId; } catch { }

                var processes = Process.GetProcesses();
                foreach (var p in processes)
                {
                    try
                    {
                        if (systemExes.Contains(p.ProcessName)) continue;
                        if (currentSessionId != -1 && p.SessionId != currentSessionId) continue;

                        string exeName = p.ProcessName + ".exe";
                        string path = string.Empty;
                        string desc = string.Empty;

                        try
                        {
                            path = p.MainModule?.FileName ?? string.Empty;
                            desc = p.MainModule?.FileVersionInfo?.FileDescription ?? string.Empty;
                        }
                        catch { }

                        if (string.IsNullOrWhiteSpace(desc))
                        {
                            desc = !string.IsNullOrWhiteSpace(p.MainWindowTitle) ? p.MainWindowTitle : p.ProcessName;
                        }

                        if (!results.ContainsKey(exeName))
                        {
                            results[exeName] = (path, desc);
                        }
                    }
                    catch { }
                    finally
                    {
                        try { p.Dispose(); } catch { }
                    }
                }

                ScanDirectoryForGames(results, @"C:\Riot Games");
                ScanDirectoryForGames(results, @"C:\Program Files (x86)\Steam\steamapps\common");
                ScanDirectoryForGames(results, @"C:\Program Files\Epic Games");
                ScanDirectoryForGames(results, Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Discord"));
                ScanDirectoryForGames(results, Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "Telegram Desktop"));

                return results;
            });

            if (Application.Current?.Dispatcher != null && !Application.Current.Dispatcher.CheckAccess())
            {
                Application.Current.Dispatcher.Invoke(() => MergeScannedApps(foundApps));
            }
            else
            {
                MergeScannedApps(foundApps);
            }
        }
        catch { }
        finally
        {
            IsScanningApps = false;
        }
    }

    private static void ScanDirectoryForGames(Dictionary<string, (string Path, string Description)> results, string rootDir)
    {
        try
        {
            if (!Directory.Exists(rootDir)) return;
            var dirInfo = new DirectoryInfo(rootDir);
            foreach (var file in dirInfo.EnumerateFiles("*.exe", new EnumerationOptions { MaxRecursionDepth = 3, IgnoreInaccessible = true }))
            {
                if (file.Name.StartsWith("unins", StringComparison.OrdinalIgnoreCase) ||
                    file.Name.StartsWith("setup", StringComparison.OrdinalIgnoreCase) ||
                    file.Name.StartsWith("crash", StringComparison.OrdinalIgnoreCase))
                    continue;

                if (!results.ContainsKey(file.Name))
                {
                    string desc = string.Empty;
                    try
                    {
                        var info = FileVersionInfo.GetVersionInfo(file.FullName);
                        desc = info.FileDescription ?? string.Empty;
                    }
                    catch { }
                    if (string.IsNullOrWhiteSpace(desc)) desc = Path.GetFileNameWithoutExtension(file.Name);
                    results[file.Name] = (file.FullName, desc);
                }
            }
        }
        catch { }
    }

    private void MergeScannedApps(Dictionary<string, (string Path, string Description)> scanned)
    {
        foreach (var kvp in scanned)
        {
            var existing = AvailableApps.FirstOrDefault(a => string.Equals(a.Name, kvp.Key, StringComparison.OrdinalIgnoreCase));
            if (existing == null)
            {
                bool isApplied = CustomApps.Contains(kvp.Key, StringComparer.OrdinalIgnoreCase);
                var item = new SelectiveAppItem
                {
                    Name = kvp.Key,
                    Path = kvp.Value.Path,
                    Description = kvp.Value.Description,
                    IsApplied = isApplied,
                    IsSelected = isApplied
                };
                item.PropertyChanged += (s, e) =>
                {
                    if (e.PropertyName == nameof(SelectiveAppItem.IsSelected))
                    {
                        OnPropertyChanged(nameof(SelectedAvailableCount));
                    }
                };
                AvailableApps.Add(item);
            }
            else
            {
                if (string.IsNullOrWhiteSpace(existing.Path) && !string.IsNullOrWhiteSpace(kvp.Value.Path))
                {
                    existing.Path = kvp.Value.Path;
                }
                if (string.IsNullOrWhiteSpace(existing.Description) && !string.IsNullOrWhiteSpace(kvp.Value.Description))
                {
                    existing.Description = kvp.Value.Description;
                }
            }
        }
        OnPropertyChanged(nameof(HasNoAvailableApps));
        OnPropertyChanged(nameof(SelectedAvailableCount));
    }

    public void AddManualAppByName(string fileName, string description = "", string path = "")
    {
        if (string.IsNullOrWhiteSpace(description))
        {
            description = Path.GetFileNameWithoutExtension(fileName);
        }

        var existing = AvailableApps.FirstOrDefault(a => string.Equals(a.Name, fileName, StringComparison.OrdinalIgnoreCase));
        if (existing == null)
        {
            var newItem = new SelectiveAppItem
            {
                Name = fileName,
                Path = path,
                Description = description,
                IsSelected = true,
                IsApplied = CustomApps.Contains(fileName, StringComparer.OrdinalIgnoreCase)
            };
            newItem.PropertyChanged += (s, e) =>
            {
                if (e.PropertyName == nameof(SelectiveAppItem.IsSelected))
                {
                    OnPropertyChanged(nameof(SelectedAvailableCount));
                }
            };
            AvailableApps.Insert(0, newItem);
        }
        else
        {
            existing.IsSelected = true;
            if (!string.IsNullOrWhiteSpace(path)) existing.Path = path;
            if (!string.IsNullOrWhiteSpace(description)) existing.Description = description;
        }
        OnPropertyChanged(nameof(HasNoAvailableApps));
        OnPropertyChanged(nameof(SelectedAvailableCount));
    }

    private bool FilterAvailableApps(object obj)
    {
        if (string.IsNullOrWhiteSpace(AvailableAppFilter)) return true;
        if (obj is SelectiveAppItem item)
        {
            return item.Name.Contains(AvailableAppFilter, StringComparison.OrdinalIgnoreCase) ||
                   item.Description.Contains(AvailableAppFilter, StringComparison.OrdinalIgnoreCase);
        }
        return true;
    }
}

public sealed class SelectiveAppItem : ViewModelBase
{
    private string _name = string.Empty;
    private string _path = string.Empty;
    private string _description = string.Empty;
    private bool _isSelected;
    private bool _isApplied;

    public string Name
    {
        get => _name;
        set => SetProperty(ref _name, value);
    }

    public string Path
    {
        get => _path;
        set => SetProperty(ref _path, value);
    }

    public string Description
    {
        get => _description;
        set
        {
            if (SetProperty(ref _description, value))
            {
                OnPropertyChanged(nameof(DisplayTitle));
            }
        }
    }

    public bool IsSelected
    {
        get => _isSelected;
        set => SetProperty(ref _isSelected, value);
    }

    public bool IsApplied
    {
        get => _isApplied;
        set => SetProperty(ref _isApplied, value);
    }

    public string DisplayTitle => !string.IsNullOrWhiteSpace(Description) && !string.Equals(Description, Name, StringComparison.OrdinalIgnoreCase)
        ? $"{Description} ({Name})"
        : Name;
}
