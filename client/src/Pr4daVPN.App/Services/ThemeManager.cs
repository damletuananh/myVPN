using System.Windows;
using System.Windows.Media;
using Microsoft.Win32;

namespace Pr4daVPN.App.Services;

public static class ThemeManager
{
    public const string DarkTheme = "Dark";
    public const string LightTheme = "Light";
    public const string SystemTheme = "System";

    public static string ConfiguredTheme { get; private set; } = DarkTheme;
    public static string CurrentTheme { get; private set; } = DarkTheme;

    public static event Action<string>? ThemeChanged;

    static ThemeManager()
    {
        try
        {
            SystemEvents.UserPreferenceChanged += (s, e) =>
            {
                if (string.Equals(ConfiguredTheme, SystemTheme, StringComparison.OrdinalIgnoreCase))
                {
                    if (Application.Current?.Dispatcher != null)
                    {
                        if (Application.Current.Dispatcher.CheckAccess())
                        {
                            ApplyTheme(SystemTheme);
                        }
                        else
                        {
                            Application.Current.Dispatcher.BeginInvoke(() => ApplyTheme(SystemTheme));
                        }
                    }
                }
            };
        }
        catch { }
    }

    public static bool IsSystemDarkTheme()
    {
        try
        {
            using var key = Registry.CurrentUser.OpenSubKey(
                @"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
            var value = key?.GetValue("AppsUseLightTheme");
            if (value is int intVal)
            {
                return intVal == 0;
            }
        }
        catch { }
        return true; // Mặc định nền tối nếu không truy vấn được registry
    }

    public static void ApplyTheme(string theme)
    {
        if (Application.Current == null) return;

        if (Application.Current.Dispatcher != null && !Application.Current.Dispatcher.CheckAccess())
        {
            Application.Current.Dispatcher.Invoke(() => ApplyTheme(theme));
            return;
        }

        if (string.Equals(theme, SystemTheme, StringComparison.OrdinalIgnoreCase))
        {
            ConfiguredTheme = SystemTheme;
        }
        else if (string.Equals(theme, LightTheme, StringComparison.OrdinalIgnoreCase))
        {
            ConfiguredTheme = LightTheme;
        }
        else
        {
            ConfiguredTheme = DarkTheme;
        }

        bool isLight = ConfiguredTheme switch
        {
            SystemTheme => !IsSystemDarkTheme(),
            LightTheme => true,
            _ => false
        };

        CurrentTheme = isLight ? LightTheme : DarkTheme;

        var dict = Application.Current.Resources;

        if (isLight)
        {
            // === ELEVĀRE (Light Architectural Brutalism) ===
            SetColor(dict, "BgDarkColor", "#EAE6DF");
            SetColor(dict, "SurfaceDarkColor", "#F3EFEA");
            SetColor(dict, "CardBgColor", "#FBF9F6");
            SetColor(dict, "CardBorderColor", "#D5CFC4");

            SetColor(dict, "TextPrimaryColor", "#111215");
            SetColor(dict, "TextSecondaryColor", "#5C5852");
            SetColor(dict, "TextMutedColor", "#8C867D");

            SetColor(dict, "AccentCyanColor", "#C2410C"); // Architectural Terracotta / Burnt Sienna
            SetColor(dict, "AccentEmeraldColor", "#059669");
            SetColor(dict, "AccentAmberColor", "#D97706");
            SetColor(dict, "AccentRedColor", "#DC2626");

            SetColor(dict, "InputBgColor", "#EDE9E2");
            SetColor(dict, "InputBorderColor", "#C8C2B7");
            SetColor(dict, "PillBgColor", "#E2DDD4");
            SetColor(dict, "RingCoreBgColor", "#F0ECE5");
            SetColor(dict, "RingOuterBgColor", "#E4DFD6");
        }
        else
        {
            // === VANTA (Vantablack Digital Editorial) ===
            SetColor(dict, "BgDarkColor", "#0A0A0C");
            SetColor(dict, "SurfaceDarkColor", "#111114");
            SetColor(dict, "CardBgColor", "#141416");
            SetColor(dict, "CardBorderColor", "#242428");

            SetColor(dict, "TextPrimaryColor", "#FFFFFF");
            SetColor(dict, "TextSecondaryColor", "#9E9EA8");
            SetColor(dict, "TextMutedColor", "#63636E");

            SetColor(dict, "AccentCyanColor", "#FF3B30"); // Signature Electric Vermilion
            SetColor(dict, "AccentEmeraldColor", "#10B981");
            SetColor(dict, "AccentAmberColor", "#F59E0B");
            SetColor(dict, "AccentRedColor", "#EF4444");

            SetColor(dict, "InputBgColor", "#0D0D10");
            SetColor(dict, "InputBorderColor", "#2A2A30");
            SetColor(dict, "PillBgColor", "#1E1E24");
            SetColor(dict, "RingCoreBgColor", "#161619");
            SetColor(dict, "RingOuterBgColor", "#1B1B20");
        }

        ThemeChanged?.Invoke(CurrentTheme);
    }

    public static string ToggleTheme()
    {
        string next = CurrentTheme == DarkTheme ? LightTheme : DarkTheme;
        ApplyTheme(next);
        return next;
    }

    private static void SetColor(ResourceDictionary dict, string key, string hex)
    {
        var color = (Color)ColorConverter.ConvertFromString(hex);
        dict[key] = color;

        // Also update the SolidColorBrush associated with the color
        string brushKey = key.Replace("Color", "Brush");
        if (dict.Contains(brushKey) && dict[brushKey] is SolidColorBrush brush)
        {
            if (brush.IsFrozen)
            {
                dict[brushKey] = new SolidColorBrush(color);
            }
            else
            {
                brush.Color = color;
            }
        }
        else
        {
            dict[brushKey] = new SolidColorBrush(color);
        }
    }
}
