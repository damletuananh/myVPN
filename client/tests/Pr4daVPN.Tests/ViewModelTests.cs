using System.Windows;
using Pr4daVPN.App.Converters;
using Pr4daVPN.App.Services;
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

        Assert.Equal("👑 QUẢN TRỊ VIÊN", adminBadge);
        Assert.Equal("👤 BORDERLESS USER", userBadge);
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
    [InlineData("random-key-12345", false)]
    [InlineData("", false)]
    public void MasterKey_PrefixValidation(string key, bool expectedIsAdmin)
    {
        bool isAdmin = !string.IsNullOrWhiteSpace(key) &&
                       key.Trim().StartsWith("pr4da-master-", StringComparison.OrdinalIgnoreCase);

        Assert.Equal(expectedIsAdmin, isAdmin);
    }
}
