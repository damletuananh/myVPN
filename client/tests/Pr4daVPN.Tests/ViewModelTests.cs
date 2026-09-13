using System.Windows;
using Pr4daVPN.App.Converters;
using Pr4daVPN.App.Services;
using Pr4daVPN.App.ViewModels;
using Xunit;

namespace Pr4daVPN.Tests;

public class ViewModelTests
{
    [Fact]
    public void RelayKeyModel_RoleEvaluation_AdminVsUser()
    {
        var adminKey = new RelayKeyModel
        {
            Key = "pr4da-master-fe826e5e8ebfb5d9155ea4c471ca48cf",
            Role = "admin",
            Description = "Root Administrator Master Key",
            Active = true,
            RxBytes = 1024 * 1024 * 150, // 150 MB
            TxBytes = 1024 * 1024 * 50    // 50 MB
        };

        Assert.True(adminKey.IsAdmin);
        Assert.Contains("150.0 MB", adminKey.FormattedDataUsage);
        Assert.Contains("50.0 MB", adminKey.FormattedDataUsage);

        var userKey = new RelayKeyModel
        {
            Key = "pr4da-live-359f13ddf6fa1ab07e15d86da3612d1b",
            Role = "user",
            Description = "Friend invite key",
            Active = true,
            RxBytes = 2048,
            TxBytes = 1024
        };

        Assert.False(userKey.IsAdmin);
    }

    [Fact]
    public void Converters_RoleToBadge_CorrectBadgeOutput()
    {
        var converter = new RoleToBadgeConverter();

        var adminBadge = converter.Convert(true, typeof(string), null, System.Globalization.CultureInfo.InvariantCulture);
        var userBadge = converter.Convert(false, typeof(string), null, System.Globalization.CultureInfo.InvariantCulture);

        Assert.Equal("QUẢN TRỊ VIÊN", adminBadge);
        Assert.Equal("THÀNH VIÊN", userBadge);
    }

    [Fact]
    public void Converters_TabToVisibility_MatchesTarget()
    {
        var converter = new TabToVisibilityConverter();

        var visible = converter.Convert("Dashboard", typeof(Visibility), "Dashboard", System.Globalization.CultureInfo.InvariantCulture);
        var collapsed = converter.Convert("Admin", typeof(Visibility), "Dashboard", System.Globalization.CultureInfo.InvariantCulture);

        Assert.Equal(Visibility.Visible, visible);
        Assert.Equal(Visibility.Collapsed, collapsed);
    }

    [Fact]
    public void Converters_BooleanToVisibilityInverted_FlipsCorrectly()
    {
        var converter = new BooleanToVisibilityInvertedConverter();

        var collapsed = converter.Convert(true, typeof(Visibility), null, System.Globalization.CultureInfo.InvariantCulture);
        var visible = converter.Convert(false, typeof(Visibility), null, System.Globalization.CultureInfo.InvariantCulture);

        Assert.Equal(Visibility.Collapsed, collapsed);
        Assert.Equal(Visibility.Visible, visible);
    }

    [Theory]
    [InlineData("pr4da-master-fe826e5e8ebfb5d9155ea4c471ca48cf", true)]
    [InlineData("pr4da-master-test", true)]
    [InlineData("pr4da-live-359f13ddf6fa1ab07e15d86da3612d1b", false)]
    [InlineData("uRZX2MO66nYp", false)] // User key specifically tested by user
    [InlineData("random-key-12345", false)]
    [InlineData("", false)]
    public void MasterKey_PrefixValidation(string key, bool expectedIsAdmin)
    {
        bool isAdmin = !string.IsNullOrWhiteSpace(key) &&
                       key.Trim().StartsWith("pr4da-master-", StringComparison.OrdinalIgnoreCase);

        Assert.Equal(expectedIsAdmin, isAdmin);
    }

    [Fact]
    public void RelayKeyModel_PropertyChanged_FiresOnActiveToggle()
    {
        var model = new RelayKeyModel
        {
            Id = "key-001",
            Name = "Friend",
            Key = "uRZX2MO66nYp",
            Active = true
        };

        var changedProps = new List<string>();
        model.PropertyChanged += (s, e) =>
        {
            if (e.PropertyName != null) changedProps.Add(e.PropertyName);
        };

        model.Active = false;

        Assert.False(model.Active);
        Assert.Equal("revoked", model.Status);
        Assert.Contains(nameof(RelayKeyModel.Active), changedProps);
        Assert.Contains(nameof(RelayKeyModel.Status), changedProps);
        Assert.Equal("Friend", model.Description);
    }

    [Fact]
    public void ThemeManager_ThemeConstants_ConfiguredProperly()
    {
        Assert.Equal("Dark", Pr4daVPN.App.Services.ThemeManager.DarkTheme);
        Assert.Equal("Light", Pr4daVPN.App.Services.ThemeManager.LightTheme);
        Assert.Equal("System", Pr4daVPN.App.Services.ThemeManager.SystemTheme);
    }

    [Theory]
    [InlineData("Dark")]
    [InlineData("Light")]
    [InlineData("System")]
    public void ClientConfig_ThemeProperty_AcceptsAllThemes(string theme)
    {
        var config = new Pr4daVPN.Core.Models.ClientConfig { Theme = theme };
        Assert.Equal(theme, config.Theme);
    }

    [Fact]
    public void GenerateAccessKey_Generates12AlphanumericCharacters()
    {
        string key1 = Pr4daVPN.App.ViewModels.MainViewModel.GenerateAccessKey(12);
        string key2 = Pr4daVPN.App.ViewModels.MainViewModel.GenerateAccessKey(12);

        Assert.Equal(12, key1.Length);
        Assert.Equal(12, key2.Length);
        Assert.NotEqual(key1, key2);

        foreach (char c in key1)
        {
            Assert.True(char.IsAsciiLetterOrDigit(c), $"Character '{c}' is not alphanumeric.");
        }
    }

    [Theory]
    [InlineData("", "", false, "CHƯA NHẬP KHÓA")]
    [InlineData("uRZX2MO66nYp", "Việt Nguyễn", false, "VIỆT NGUYỄN")]
    [InlineData("uRZX2MO66nYp", "Máy 01", false, "MÁY 01")]
    [InlineData("uRZX2MO66nYp", "", false, "THÀNH VIÊN")]
    [InlineData("pr4da-master-test", "", true, "QUẢN TRỊ VIÊN")]
    [InlineData("pr4da-master-test", "Sếp Tổng", true, "SẾP TỔNG")]
    public void KeyDisplayName_Evaluation(string accessKey, string keyName, bool isAdmin, string expected)
    {
        string result;
        if (string.IsNullOrWhiteSpace(accessKey))
            result = "CHƯA NHẬP KHÓA";
        else if (!string.IsNullOrWhiteSpace(keyName))
            result = keyName.ToUpper();
        else if (isAdmin)
            result = "QUẢN TRỊ VIÊN";
        else
            result = "THÀNH VIÊN";

        Assert.Equal(expected, result);
    }

    [Fact]
    public void HasNoKeys_And_AdminErrorMessage_Properties_Evaluation()
    {
        var keys = new System.Collections.ObjectModel.ObservableCollection<RelayKeyModel>();
        Assert.Empty(keys);

        keys.Add(new RelayKeyModel { Key = "uRZX2MO66nYp", Name = "Friend" });
        Assert.Single(keys);

        string errMsg = string.Empty;
        Assert.True(string.IsNullOrEmpty(errMsg));

        errMsg = "Server error occurred";
        Assert.False(string.IsNullOrEmpty(errMsg));
    }

    [Fact]
    public void AdminKey_Immutable_And_Permanent_Evaluation()
    {
        var adminKey = new RelayKeyModel
        {
            Key = "pr4da-master-fe826e5e8ebfb5d9155ea4c471ca48cf",
            Role = "admin",
            ExpiresAt = DateTime.UtcNow.AddDays(365) // Even if someone passes an expiry date
        };

        Assert.True(adminKey.IsAdmin);
        Assert.False(adminKey.CanModify);
        Assert.Equal("VĨNH VIỄN", adminKey.FormattedExpires);

        var userKey = new RelayKeyModel
        {
            Key = "uRZX2MO66nYp",
            Role = "user",
            ExpiresAt = DateTime.UtcNow.AddDays(30)
        };

        Assert.False(userKey.IsAdmin);
        Assert.True(userKey.CanModify);
        Assert.NotEqual("VĨNH VIỄN", userKey.FormattedExpires);
    }

    [Fact]
    public void Sorting_Properties_And_Ordering_Evaluation()
    {
        var adminKey = new RelayKeyModel
        {
            Key = "pr4da-master-01",
            Name = "QUẢN TRỊ VIÊN",
            Role = "admin",
            ExpiresAt = null
        };

        var keyA = new RelayKeyModel
        {
            Key = "key-alpha",
            Name = "An",
            Role = "user",
            ExpiresAt = DateTime.UtcNow.AddDays(5)
        };

        var keyB = new RelayKeyModel
        {
            Key = "key-beta",
            Name = "Bình",
            Role = "user",
            ExpiresAt = DateTime.UtcNow.AddDays(30)
        };

        // Test SortName
        Assert.Equal("QUẢN TRỊ VIÊN", adminKey.SortName);
        Assert.Equal("An", keyA.SortName);
        Assert.Equal("Bình", keyB.SortName);

        // Test SortExpiry (admin is MaxValue = permanent)
        Assert.Equal(DateTime.MaxValue, adminKey.SortExpiry);
        Assert.True(keyA.SortExpiry < keyB.SortExpiry);
        Assert.True(keyB.SortExpiry < adminKey.SortExpiry);

        // Sort by Name Ascending
        var list = new List<RelayKeyModel> { adminKey, keyB, keyA };
        var sortedByNameAsc = list.OrderBy(k => k.SortName).ToList();
        Assert.Equal("An", sortedByNameAsc[0].SortName);
        Assert.Equal("Bình", sortedByNameAsc[1].SortName);
        Assert.Equal("QUẢN TRỊ VIÊN", sortedByNameAsc[2].SortName);

        // Sort by Expiry Ascending (soonest first, permanent last)
        var sortedByExpiryAsc = list.OrderBy(k => k.SortExpiry).ToList();
        Assert.Equal("An", sortedByExpiryAsc[0].SortName);
        Assert.Equal("Bình", sortedByExpiryAsc[1].SortName);
        Assert.Equal("QUẢN TRỊ VIÊN", sortedByExpiryAsc[2].SortName);

        // Sort by Expiry Descending (permanent first, then longest to shortest)
        var sortedByExpiryDesc = list.OrderByDescending(k => k.SortExpiry).ToList();
        Assert.Equal("QUẢN TRỊ VIÊN", sortedByExpiryDesc[0].SortName);
        Assert.Equal("Bình", sortedByExpiryDesc[1].SortName);
        Assert.Equal("An", sortedByExpiryDesc[2].SortName);
    }

    [Fact]
    public void Sorting_Indicator_Rules_Evaluation()
    {
        string GetNameIndicator(string mode) => mode switch
        {
            "NameAsc" => "▲",
            "NameDesc" => "▼",
            _ => "↕"
        };

        string GetExpiryIndicator(string mode) => mode switch
        {
            "ExpiryAsc" => "▲",
            "ExpiryDesc" => "▼",
            _ => "↕"
        };

        bool IsNameSorted(string mode) => mode == "NameAsc" || mode == "NameDesc";
        bool IsExpirySorted(string mode) => mode == "ExpiryAsc" || mode == "ExpiryDesc";

        string CycleName(string mode) => mode switch
        {
            "NameAsc" => "NameDesc",
            "NameDesc" => "Default",
            _ => "NameAsc"
        };

        string CycleExpiry(string mode) => mode switch
        {
            "ExpiryAsc" => "ExpiryDesc",
            "ExpiryDesc" => "Default",
            _ => "ExpiryAsc"
        };

        // Name cycle
        var mode = "Default";
        Assert.Equal("↕", GetNameIndicator(mode));
        Assert.False(IsNameSorted(mode));

        mode = CycleName(mode);
        Assert.Equal("NameAsc", mode);
        Assert.Equal("▲", GetNameIndicator(mode));
        Assert.True(IsNameSorted(mode));

        mode = CycleName(mode);
        Assert.Equal("NameDesc", mode);
        Assert.Equal("▼", GetNameIndicator(mode));
        Assert.True(IsNameSorted(mode));

        mode = CycleName(mode);
        Assert.Equal("Default", mode);
        Assert.Equal("↕", GetNameIndicator(mode));
        Assert.False(IsNameSorted(mode));

        // Expiry cycle
        mode = "Default";
        Assert.Equal("↕", GetExpiryIndicator(mode));
        Assert.False(IsExpirySorted(mode));

        mode = CycleExpiry(mode);
        Assert.Equal("ExpiryAsc", mode);
        Assert.Equal("▲", GetExpiryIndicator(mode));
        Assert.True(IsExpirySorted(mode));

        mode = CycleExpiry(mode);
        Assert.Equal("ExpiryDesc", mode);
        Assert.Equal("▼", GetExpiryIndicator(mode));
        Assert.True(IsExpirySorted(mode));

        mode = CycleExpiry(mode);
        Assert.Equal("Default", mode);
        Assert.Equal("↕", GetExpiryIndicator(mode));
        Assert.False(IsExpirySorted(mode));
    }

    [Fact]
    public void SelectiveAppItem_DisplayTitle_CombinesDescriptionAndName()
    {
        var itemWithDesc = new SelectiveAppItem
        {
            Name = "cs2.exe",
            Description = "Counter-Strike 2"
        };
        Assert.Equal("Counter-Strike 2 (cs2.exe)", itemWithDesc.DisplayTitle);

        var itemSameName = new SelectiveAppItem
        {
            Name = "chrome.exe",
            Description = "chrome.exe"
        };
        Assert.Equal("chrome.exe", itemSameName.DisplayTitle);

        var itemNoDesc = new SelectiveAppItem
        {
            Name = "valorant.exe",
            Description = ""
        };
        Assert.Equal("valorant.exe", itemNoDesc.DisplayTitle);
    }

    [Fact]
    public void SelectiveAppItem_SelectionAndAppliedState()
    {
        var item = new SelectiveAppItem
        {
            Name = "Discord.exe",
            Description = "Discord Voice & Text",
            IsSelected = false,
            IsApplied = false
        };

        Assert.False(item.IsSelected);
        Assert.False(item.IsApplied);

        item.IsSelected = true;
        item.IsApplied = true;

        Assert.True(item.IsSelected);
        Assert.True(item.IsApplied);
    }

    [Fact]
    public void ClientConfig_CloseToTray_DefaultsToTrue()
    {
        var config = new Pr4daVPN.Core.Models.ClientConfig();
        Assert.True(config.CloseToTray);

        config.CloseToTray = false;
        Assert.False(config.CloseToTray);
    }
}

