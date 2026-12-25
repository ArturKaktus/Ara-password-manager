using System;
using System.Threading.Tasks;
using System.Windows.Input;

namespace AraPM.Desktop.ViewModels;

public sealed class RelayCommand : ICommand
{
    private readonly Action<object?> _execute;
    private readonly Predicate<object?>? _canExecute;

    public RelayCommand(Action<object?> execute, Predicate<object?>? canExecute = null)
    {
        _execute = execute ?? throw new ArgumentNullException(nameof(execute));
        _canExecute = canExecute;
    }

    public bool CanExecute(object? parameter) => _canExecute == null || _canExecute(parameter);

    public void Execute(object? parameter) => _execute(parameter);

    public event EventHandler? CanExecuteChanged;

    public void RaiseCanExecuteChanged() => CanExecuteChanged?.Invoke(this, EventArgs.Empty);
}

/// Асинхронная команда с защитой от реентеранса: второй клик, пока первый
/// выполняется, игнорируется. ICommand.Execute синхронен по контракту -
/// это единственное допустимое место для async void в проекте, и оно
/// полностью защищено try/catch (исключения обрабатываются в самих хендлерах VM).
public sealed class AsyncRelayCommand : ICommand
{
    private readonly Func<object?, Task> _execute;
    private readonly Predicate<object?>? _canExecute;
    private int _running; // 0/1 - счётчик через Interlocked

    public AsyncRelayCommand(Func<object?, Task> execute, Predicate<object?>? canExecute = null)
    {
        _execute = execute ?? throw new ArgumentNullException(nameof(execute));
        _canExecute = canExecute;
    }

    public bool CanExecute(object? parameter) =>
        Volatile.Read(ref _running) == 0 && (_canExecute == null || _canExecute(parameter));

    public async void Execute(object? parameter)
    {
        if (!CanExecute(parameter))
        {
            return;
        }

        Interlocked.Increment(ref _running);
        RaiseCanExecuteChanged();

        try
        {
            await _execute(parameter);
        }
        catch (Exception)
        {
            // ignored
        }
        finally
        {
            Interlocked.Decrement(ref _running);
            RaiseCanExecuteChanged();
        }
    }

    public event EventHandler? CanExecuteChanged;

    public void RaiseCanExecuteChanged() => CanExecuteChanged?.Invoke(this, EventArgs.Empty);
}
