using System.Diagnostics;

namespace Pr4daVPN.Service.Watcher;

public sealed class ProcessWatcher : IDisposable
{
    private readonly HashSet<string> _targetNames = new(StringComparer.OrdinalIgnoreCase);
    private readonly Timer _timer;
    private bool _wasRunning;

    public event Action<bool>? StateChanged;

    public ProcessWatcher()
    {
        _timer = new Timer(CheckProcesses, null, Timeout.Infinite, Timeout.Infinite);
    }

    public void SetTargets(IEnumerable<string> targets)
    {
        lock (_targetNames)
        {
            _targetNames.Clear();
            foreach (var t in targets)
            {
                string name = Path.GetFileNameWithoutExtension(t);
                _targetNames.Add(name);
            }
        }
    }

    public void Start()
    {
        _timer.Change(TimeSpan.Zero, TimeSpan.FromSeconds(2));
    }

    public void Stop()
    {
        _timer.Change(Timeout.Infinite, Timeout.Infinite);
    }

    private void CheckProcesses(object? state)
    {
        bool isRunning = false;
        lock (_targetNames)
        {
            if (_targetNames.Count == 0) return;

            foreach (var target in _targetNames)
            {
                var procs = Process.GetProcessesByName(target);
                if (procs.Length > 0)
                {
                    isRunning = true;
                    break;
                }
            }
        }

        if (isRunning != _wasRunning)
        {
            _wasRunning = isRunning;
            StateChanged?.Invoke(isRunning);
        }
    }

    public void Dispose()
    {
        _timer.Dispose();
    }
}
