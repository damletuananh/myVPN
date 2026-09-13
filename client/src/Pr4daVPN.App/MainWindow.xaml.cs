using System;
using System.ComponentModel;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Threading;
using Pr4daVPN.App.ViewModels;

namespace Pr4daVPN.App;

public partial class MainWindow : Window
{
    private const double IndicatorWidth = 40.0;
    private MainViewModel? _viewModel;

    public MainWindow()
    {
        InitializeComponent();
        Loaded += OnLoaded;
    }

    private void OnLoaded(object sender, RoutedEventArgs e)
    {
        if (DataContext is MainViewModel vm)
        {
            _viewModel = vm;
            _viewModel.PropertyChanged += OnViewModelPropertyChanged;
        }

        NavBarGrid.SizeChanged += (s, args) => UpdateIndicator(animate: false);

        // Initial layout may need a frame to calculate element actual widths
        Dispatcher.BeginInvoke(new Action(() => UpdateIndicator(animate: false)), DispatcherPriority.Loaded);
    }

    private void OnViewModelPropertyChanged(object? sender, PropertyChangedEventArgs e)
    {
        if (e.PropertyName == nameof(MainViewModel.ActiveTab) || e.PropertyName == nameof(MainViewModel.IsAdmin))
        {
            Dispatcher.BeginInvoke(new Action(() => UpdateIndicator(animate: true)), DispatcherPriority.Normal);
        }
    }

    private void UpdateIndicator(bool animate)
    {
        if (_viewModel == null || NavBarGrid == null || NavIndicator == null || NavIndicatorTransform == null)
            return;

        Button? targetBtn = _viewModel.ActiveTab switch
        {
            "Dashboard" => NavBtnDashboard,
            "Apps" => NavBtnApps,
            "Admin" => NavBtnAdmin,
            "Settings" => NavBtnSettings,
            _ => NavBtnDashboard
        };

        if (targetBtn == null || targetBtn.Visibility != Visibility.Visible)
        {
            targetBtn = NavBtnDashboard;
        }

        if (targetBtn == null || targetBtn.ActualWidth <= 0)
        {
            Dispatcher.BeginInvoke(new Action(() => UpdateIndicator(animate)), DispatcherPriority.Loaded);
            return;
        }

        // Center under the TextBlock if available for exact text alignment, else fallback to Button center
        double targetX;
        var textBlock = FindVisualChild<TextBlock>(targetBtn);
        if (textBlock != null && textBlock.ActualWidth > 0)
        {
            try
            {
                Point textPt = textBlock.TransformToAncestor(NavBarGrid).Transform(new Point(0, 0));
                targetX = textPt.X + (textBlock.ActualWidth - IndicatorWidth) / 2.0;
            }
            catch
            {
                Point btnPt = targetBtn.TransformToAncestor(NavBarGrid).Transform(new Point(0, 0));
                targetX = btnPt.X + (targetBtn.ActualWidth - IndicatorWidth) / 2.0;
            }
        }
        else
        {
            Point btnPt = targetBtn.TransformToAncestor(NavBarGrid).Transform(new Point(0, 0));
            targetX = btnPt.X + (targetBtn.ActualWidth - IndicatorWidth) / 2.0;
        }

        // Switch color based on tab (Admin uses AccentAmberBrush, others use AccentCyanBrush)
        if (_viewModel.ActiveTab == "Admin")
        {
            NavIndicator.SetResourceReference(Border.BackgroundProperty, "AccentAmberBrush");
        }
        else
        {
            NavIndicator.SetResourceReference(Border.BackgroundProperty, "AccentCyanBrush");
        }

        NavIndicator.Width = IndicatorWidth;

        if (animate)
        {
            var anim = new DoubleAnimation
            {
                To = targetX,
                Duration = TimeSpan.FromMilliseconds(260),
                EasingFunction = new CubicEase { EasingMode = EasingMode.EaseOut }
            };
            NavIndicatorTransform.BeginAnimation(TranslateTransform.XProperty, anim);
        }
        else
        {
            NavIndicatorTransform.BeginAnimation(TranslateTransform.XProperty, null);
            NavIndicatorTransform.X = targetX;
        }
    }

    private static T? FindVisualChild<T>(DependencyObject parent) where T : DependencyObject
    {
        int count = VisualTreeHelper.GetChildrenCount(parent);
        for (int i = 0; i < count; i++)
        {
            var child = VisualTreeHelper.GetChild(parent, i);
            if (child is T typedChild)
                return typedChild;

            var childOfChild = FindVisualChild<T>(child);
            if (childOfChild != null)
                return childOfChild;
        }
        return null;
    }

    private void OnTitleBarMouseDown(object sender, MouseButtonEventArgs e)
    {
        if (e.ChangedButton == MouseButton.Left)
        {
            DragMove();
        }
    }

    private void OnMinimizeClick(object sender, RoutedEventArgs e)
    {
        WindowState = WindowState.Minimized;
    }

    private void OnCloseClick(object sender, RoutedEventArgs e)
    {
        Close();
    }

    protected override void OnClosed(EventArgs e)
    {
        base.OnClosed(e);
        if (_viewModel != null)
        {
            _viewModel.PropertyChanged -= OnViewModelPropertyChanged;
        }
        if (DataContext is IDisposable disposable)
        {
            disposable.Dispose();
        }
    }
}