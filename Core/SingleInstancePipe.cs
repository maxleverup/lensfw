// D:\Codex Project\QuickLensTranslate\Core\SingleInstancePipe.cs
// C# / .NET 8 WPF / Named-pipe single-instance fast trigger (<30ms wakeup)

using System;
using System.IO;
using System.IO.Pipes;
using System.Text;
using System.Threading;
using System.Threading.Tasks;

namespace QuickLensTranslate;

public sealed class SingleInstancePipe : IDisposable
{
    public const string MutexName = @"Local\QuickLensTranslate.Singleton.v1";
    public const string PipeName = "QuickLensTranslate.Trigger.v1";
    private const string TriggerPayload = "TRIGGER";

    private Mutex? _mutex;
    private bool _ownsMutex;
    private CancellationTokenSource? _cts;
    private Task? _serverTask;
    private bool _disposed;

    public static bool TrySignalExistingInstance(int timeoutMs = 200)
    {
        try
        {
            using var client = new NamedPipeClientStream(".", PipeName, PipeDirection.Out, PipeOptions.None);
            client.Connect(timeoutMs);
            byte[] data = Encoding.UTF8.GetBytes(TriggerPayload + "\n");
            client.Write(data, 0, data.Length);
            return true;
        }
        catch
        {
            return false;
        }
    }

    public bool TryAcquirePrimary()
    {
        ObjectDisposedException.ThrowIf(_disposed, this);
        _mutex = new Mutex(initiallyOwned: true, name: MutexName, out bool createdNew);
        _ownsMutex = createdNew;
        if (!createdNew)
        {
            _mutex.Dispose();
            _mutex = null;
        }
        return createdNew;
    }

    public void StartListening(Action onTrigger)
    {
        ObjectDisposedException.ThrowIf(_disposed, this);
        if (_serverTask != null) return;

        _cts = new CancellationTokenSource();
        CancellationToken token = _cts.Token;
        _serverTask = Task.Run(() => ListenLoopAsync(onTrigger, token), token);
    }

    private static async Task ListenLoopAsync(Action onTrigger, CancellationToken token)
    {
        while (!token.IsCancellationRequested)
        {
            NamedPipeServerStream? server = null;
            try
            {
                server = new NamedPipeServerStream(
                    PipeName,
                    PipeDirection.In,
                    maxNumberOfServerInstances: 4,
                    PipeTransmissionMode.Byte,
                    PipeOptions.Asynchronous);

                await server.WaitForConnectionAsync(token).ConfigureAwait(false);

                using var reader = new StreamReader(server, Encoding.UTF8, detectEncodingFromByteOrderMarks: false, bufferSize: 128, leaveOpen: true);
                string? line = await reader.ReadLineAsync(token).ConfigureAwait(false);
                if (string.Equals(line?.Trim(), TriggerPayload, StringComparison.OrdinalIgnoreCase))
                {
                    try
                    {
                        onTrigger();
                    }
                    catch
                    {
                        // Swallow callback errors so the listener never dies
                    }
                }
            }
            catch (OperationCanceledException)
            {
                break;
            }
            catch
            {
                if (token.IsCancellationRequested) break;
                try
                {
                    await Task.Delay(50, token).ConfigureAwait(false);
                }
                catch (OperationCanceledException)
                {
                    break;
                }
            }
            finally
            {
                if (server != null)
                {
                    try { server.Dispose(); } catch { }
                }
            }
        }
    }

    public void Dispose()
    {
        if (_disposed) return;
        _disposed = true;

        try { _cts?.Cancel(); } catch { }
        try { _cts?.Dispose(); } catch { }
        _cts = null;

        if (_mutex != null)
        {
            if (_ownsMutex)
            {
                try { _mutex.ReleaseMutex(); } catch { }
                _ownsMutex = false;
            }
            try { _mutex.Dispose(); } catch { }
            _mutex = null;
        }
    }
}
