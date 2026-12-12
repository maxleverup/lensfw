// D:\Codex Project\QuickLensTranslate\Installer\QuickLensSetup.cs
// C# / .NET Framework 4.8 WinForms / Standalone QuickLensTranslate Installer & Uninstaller

using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Windows.Forms;
using Microsoft.Win32;

namespace QuickLensTranslateSetup
{
    internal sealed class SetupOptions
    {
        public bool Silent;
        public bool Uninstall;
        public bool CreateDesktopShortcut = true;
        public bool CreateStartMenuShortcut = true;
        public bool StartWithWindows = true;
        public bool LaunchAfterInstall = true;
        public bool NoRegistry;
        public string InstallDir = Path.Combine(
            Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
            "Programs",
            "QuickLensTranslate");
    }

    internal static class Program
    {
        private const string AppName = "QuickLensTranslate";
        private const string AppVersion = "1.0.0";
        private const string RunRegPath = @"Software\Microsoft\Windows\CurrentVersion\Run";
        private const string UninstallRegPath = @"Software\Microsoft\Windows\CurrentVersion\Uninstall\QuickLensTranslate";
        private const string PayloadResourceName = "payload.lzma";

        [STAThread]
        private static int Main(string[] args)
        {
            SetupOptions opts = ParseArgs(args);

            string selfName = Path.GetFileName(Assembly.GetExecutingAssembly().Location);
            if (!opts.Uninstall && args.Length == 0 &&
                string.Equals(selfName, "Uninstall.exe", StringComparison.OrdinalIgnoreCase))
            {
                opts.Uninstall = true;
            }

            if (opts.Uninstall)
            {
                return RunUninstall(opts);
            }

            if (opts.Silent)
            {
                try
                {
                    PerformInstall(opts, null);
                    return 0;
                }
                catch
                {
                    return 1;
                }
            }

            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            using (SetupForm form = new SetupForm(opts))
            {
                Application.Run(form);
                return form.InstallSucceeded ? 0 : 1;
            }
        }

        private static SetupOptions ParseArgs(string[] args)
        {
            SetupOptions opts = new SetupOptions();
            for (int i = 0; i < args.Length; i++)
            {
                string a = args[i] ?? string.Empty;
                if (string.Equals(a, "/S", StringComparison.OrdinalIgnoreCase) ||
                    string.Equals(a, "--silent", StringComparison.OrdinalIgnoreCase))
                {
                    opts.Silent = true;
                }
                else if (string.Equals(a, "--uninstall", StringComparison.OrdinalIgnoreCase) ||
                         string.Equals(a, "/UNINSTALL", StringComparison.OrdinalIgnoreCase))
                {
                    opts.Uninstall = true;
                }
                else if (string.Equals(a, "/NODESKTOP", StringComparison.OrdinalIgnoreCase))
                {
                    opts.CreateDesktopShortcut = false;
                }
                else if (string.Equals(a, "/NOSTARTMENU", StringComparison.OrdinalIgnoreCase))
                {
                    opts.CreateStartMenuShortcut = false;
                }
                else if (string.Equals(a, "/NOAUTOSTART", StringComparison.OrdinalIgnoreCase))
                {
                    opts.StartWithWindows = false;
                }
                else if (string.Equals(a, "/NOREG", StringComparison.OrdinalIgnoreCase))
                {
                    opts.NoRegistry = true;
                }
                else if (string.Equals(a, "/NOLAUNCH", StringComparison.OrdinalIgnoreCase))
                {
                    opts.LaunchAfterInstall = false;
                }
                else if (a.StartsWith("/DIR=", StringComparison.OrdinalIgnoreCase))
                {
                    string custom = a.Substring(5).Trim().Trim('"');
                    if (custom.Length > 0)
                    {
                        opts.InstallDir = Path.GetFullPath(custom);
                    }
                }
            }
            return opts;
        }

        internal static bool HasDotNet8DesktopRuntime()
        {
            string[] candidates = new string[]
            {
                Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles), "dotnet", "shared", "Microsoft.WindowsDesktop.App"),
                Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFilesX86), "dotnet", "shared", "Microsoft.WindowsDesktop.App")
            };

            for (int i = 0; i < candidates.Length; i++)
            {
                string dir = candidates[i];
                if (!Directory.Exists(dir)) continue;
                try
                {
                    string[] versions = Directory.GetDirectories(dir, "8.*");
                    if (versions.Length > 0) return true;
                }
                catch
                {
                }
            }
            return false;
        }

        internal static void StopRunningProcesses()
        {
            string[] names = new string[] { "QuickLensTranslate", "QuickLensTrigger" };
            for (int n = 0; n < names.Length; n++)
            {
                Process[] list = Process.GetProcessesByName(names[n]);
                for (int i = 0; i < list.Length; i++)
                {
                    Process p = list[i];
                    try
                    {
                        if (!p.HasExited)
                        {
                            p.Kill();
                            p.WaitForExit(3000);
                        }
                    }
                    catch
                    {
                    }
                    finally
                    {
                        p.Dispose();
                    }
                }
            }
            Thread.Sleep(250);
        }

        internal static void PerformInstall(SetupOptions opts, Action<int, string> report)
        {
            string installDir = Path.GetFullPath(opts.InstallDir.TrimEnd('\\', '/'));
            if (installDir.Length < 4)
            {
                throw new InvalidOperationException("Invalid installation directory.");
            }

            if (report != null) report(10, "Stopping running processes...");
            StopRunningProcesses();

            if (report != null) report(25, "Extracting application files...");
            Directory.CreateDirectory(installDir);

            string normalizedRoot = installDir.EndsWith("\\", StringComparison.Ordinal)
                ? installDir
                : installDir + "\\";

            long totalBytes = 0;
            Assembly asm = Assembly.GetExecutingAssembly();
            byte[] bundleBytes;
            using (Stream resStream = asm.GetManifestResourceStream(PayloadResourceName))
            {
                if (resStream == null)
                {
                    throw new InvalidOperationException("Embedded setup payload (payload.lzma) was not found.");
                }
                bundleBytes = LzmaDecoder.DecompressAlone(resStream);
            }

            using (MemoryStream ms = new MemoryStream(bundleBytes, false))
            using (BinaryReader br = new BinaryReader(ms, Encoding.UTF8))
            {
                int count = br.ReadInt32();
                if (count <= 0 || count > 200)
                {
                    throw new InvalidDataException("Invalid setup payload data.");
                }

                for (int i = 0; i < count; i++)
                {
                    int nameLen = br.ReadInt32();
                    int dataLen = br.ReadInt32();
                    if (nameLen <= 0 || nameLen > 512 || dataLen < 0 || dataLen > 64 * 1024 * 1024)
                    {
                        throw new InvalidDataException("Invalid file entry in setup payload.");
                    }

                    string relPath = Encoding.UTF8.GetString(br.ReadBytes(nameLen)).Replace('/', '\\');
                    byte[] fileBytes = br.ReadBytes(dataLen);
                    if (fileBytes.Length != dataLen)
                    {
                        throw new EndOfStreamException("Incomplete data while extracting: " + relPath);
                    }

                    string destPath = Path.GetFullPath(Path.Combine(installDir, relPath));
                    if (!destPath.StartsWith(normalizedRoot, StringComparison.OrdinalIgnoreCase))
                    {
                        throw new InvalidOperationException("Invalid target file path: " + relPath);
                    }

                    string parentDir = Path.GetDirectoryName(destPath);
                    if (!string.IsNullOrEmpty(parentDir))
                    {
                        Directory.CreateDirectory(parentDir);
                    }

                    File.WriteAllBytes(destPath, fileBytes);
                    totalBytes += dataLen;

                    int pct = 30 + (int)(((i + 1) * 42.0) / count);
                    if (report != null) report(pct, "Installing: " + Path.GetFileName(destPath));
                }
            }

            if (report != null) report(76, "Creating uninstaller...");
            string selfExe = asm.Location;
            string uninstallExe = Path.Combine(installDir, "Uninstall.exe");
            if (!string.Equals(Path.GetFullPath(selfExe), Path.GetFullPath(uninstallExe), StringComparison.OrdinalIgnoreCase))
            {
                File.Copy(selfExe, uninstallExe, true);
                totalBytes += new FileInfo(uninstallExe).Length;
            }

            string triggerExe = Path.Combine(installDir, "QuickLensTrigger.exe");
            string mainExe = Path.Combine(installDir, "QuickLensTranslate.exe");

            if (report != null) report(85, "Creating shortcuts...");
            if (opts.CreateDesktopShortcut)
            {
                string desktopLnk = Path.Combine(
                    Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory),
                    "QuickLensTranslate.lnk");
                CreateShortcut(desktopLnk, triggerExe, mainExe + ",0", installDir, "In-place screen region translator (Google Lens)");
            }

            if (opts.CreateStartMenuShortcut)
            {
                string startMenuLnk = Path.Combine(
                    Environment.GetFolderPath(Environment.SpecialFolder.Programs),
                    "QuickLensTranslate.lnk");
                CreateShortcut(startMenuLnk, triggerExe, mainExe + ",0", installDir, "In-place screen region translator (Google Lens)");
            }

            if (!opts.NoRegistry)
            {
                if (report != null) report(92, "Updating Windows settings...");
                UpdateStartupRegistry(opts.StartWithWindows, mainExe);
                WriteUninstallRegistry(installDir, mainExe, uninstallExe, totalBytes);
            }

            if (report != null) report(100, "Installation complete!");

            if (opts.LaunchAfterInstall && File.Exists(mainExe))
            {
                ProcessStartInfo psi = new ProcessStartInfo
                {
                    FileName = mainExe,
                    WorkingDirectory = installDir,
                    UseShellExecute = false
                };
                using (Process p = Process.Start(psi))
                {
                }
            }
        }

        private static int RunUninstall(SetupOptions opts)
        {
            string installDir = ResolveUninstallDir(opts);
            if (!opts.Silent)
            {
                DialogResult confirm = MessageBox.Show(
                    "Are you sure you want to uninstall QuickLensTranslate from:\n" + installDir + "?",
                    "Uninstall " + AppName,
                    MessageBoxButtons.YesNo,
                    MessageBoxIcon.Question);
                if (confirm != DialogResult.Yes)
                {
                    return 0;
                }
            }

            try
            {
                StopRunningProcesses();

                if (!opts.NoRegistry)
                {
                    RemoveShortcutIfPresent(Path.Combine(
                        Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory),
                        "QuickLensTranslate.lnk"));
                    RemoveShortcutIfPresent(Path.Combine(
                        Environment.GetFolderPath(Environment.SpecialFolder.Programs),
                        "QuickLensTranslate.lnk"));

                    UpdateStartupRegistry(false, string.Empty);
                    try
                    {
                        Registry.CurrentUser.DeleteSubKeyTree(UninstallRegPath, false);
                    }
                    catch
                    {
                    }
                }

                if (!string.IsNullOrEmpty(installDir) && Directory.Exists(installDir))
                {
                    string selfPath = Path.GetFullPath(Assembly.GetExecutingAssembly().Location);
                    string normalizedInstall = Path.GetFullPath(installDir.TrimEnd('\\', '/'));

                    if (selfPath.StartsWith(normalizedInstall + "\\", StringComparison.OrdinalIgnoreCase))
                    {
                        TryCleanUnlockedFiles(normalizedInstall, selfPath);
                        ProcessStartInfo psi = new ProcessStartInfo
                        {
                            FileName = "cmd.exe",
                            Arguments = "/c ping 127.0.0.1 -n 3 >nul & rmdir /s /q \"" + normalizedInstall + "\"",
                            CreateNoWindow = true,
                            WindowStyle = ProcessWindowStyle.Hidden,
                            UseShellExecute = false
                        };
                        using (Process p = Process.Start(psi))
                        {
                        }
                    }
                    else
                    {
                        Directory.Delete(normalizedInstall, true);
                    }
                }

                if (!opts.Silent)
                {
                    MessageBox.Show(
                        "QuickLensTranslate has been uninstalled.",
                        AppName,
                        MessageBoxButtons.OK,
                        MessageBoxIcon.Information);
                }
                return 0;
            }
            catch (Exception ex)
            {
                if (!opts.Silent)
                {
                    MessageBox.Show(
                        "Uninstall failed: " + ex.Message,
                        AppName,
                        MessageBoxButtons.OK,
                        MessageBoxIcon.Error);
                }
                return 1;
            }
        }

        private static string ResolveUninstallDir(SetupOptions opts)
        {
            if (opts.InstallDir != null)
            {
                string explicitDir = Path.GetFullPath(opts.InstallDir);
                string defaultDir = Path.GetFullPath(Path.Combine(
                    Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                    "Programs",
                    "QuickLensTranslate"));
                if (!string.Equals(explicitDir, defaultDir, StringComparison.OrdinalIgnoreCase))
                {
                    return explicitDir;
                }
            }

            string selfDir = Path.GetDirectoryName(Assembly.GetExecutingAssembly().Location) ?? string.Empty;
            if (File.Exists(Path.Combine(selfDir, "QuickLensTranslate.exe")))
            {
                return Path.GetFullPath(selfDir);
            }

            try
            {
                using (RegistryKey key = Registry.CurrentUser.OpenSubKey(UninstallRegPath, false))
                {
                    if (key != null)
                    {
                        object raw = key.GetValue("InstallLocation");
                        string loc = raw != null ? raw.ToString() : string.Empty;
                        if (!string.IsNullOrWhiteSpace(loc))
                        {
                            return Path.GetFullPath(loc);
                        }
                    }
                }
            }
            catch
            {
            }

            return opts.InstallDir ?? selfDir;
        }

        private static void TryCleanUnlockedFiles(string rootDir, string selfPath)
        {
            string[] files = Directory.GetFiles(rootDir, "*", SearchOption.AllDirectories);
            for (int i = 0; i < files.Length; i++)
            {
                string f = files[i];
                if (string.Equals(Path.GetFullPath(f), selfPath, StringComparison.OrdinalIgnoreCase)) continue;
                try { File.Delete(f); } catch { }
            }

            string[] dirs = Directory.GetDirectories(rootDir, "*", SearchOption.AllDirectories);
            Array.Reverse(dirs);
            for (int i = 0; i < dirs.Length; i++)
            {
                try
                {
                    if (Directory.GetFileSystemEntries(dirs[i]).Length == 0)
                    {
                        Directory.Delete(dirs[i], false);
                    }
                }
                catch { }
            }
        }

        private static void RemoveShortcutIfPresent(string lnkPath)
        {
            try
            {
                if (File.Exists(lnkPath))
                {
                    File.Delete(lnkPath);
                }
            }
            catch
            {
            }
        }

        private static void CreateShortcut(string shortcutPath, string targetPath, string iconLocation, string workingDir, string description)
        {
            string parent = Path.GetDirectoryName(shortcutPath);
            if (!string.IsNullOrEmpty(parent))
            {
                Directory.CreateDirectory(parent);
            }

            Type shellType = Type.GetTypeFromProgID("WScript.Shell");
            if (shellType == null) return;

            object shell = null;
            object shortcut = null;
            try
            {
                shell = Activator.CreateInstance(shellType);
                shortcut = shellType.InvokeMember(
                    "CreateShortcut",
                    BindingFlags.InvokeMethod,
                    null,
                    shell,
                    new object[] { shortcutPath });
                Type lnkType = shortcut.GetType();
                lnkType.InvokeMember("TargetPath", BindingFlags.SetProperty, null, shortcut, new object[] { targetPath });
                lnkType.InvokeMember("WorkingDirectory", BindingFlags.SetProperty, null, shortcut, new object[] { workingDir });
                lnkType.InvokeMember("IconLocation", BindingFlags.SetProperty, null, shortcut, new object[] { iconLocation });
                lnkType.InvokeMember("Description", BindingFlags.SetProperty, null, shortcut, new object[] { description });
                lnkType.InvokeMember("Save", BindingFlags.InvokeMethod, null, shortcut, null);
            }
            finally
            {
                if (shortcut != null && Marshal.IsComObject(shortcut)) Marshal.FinalReleaseComObject(shortcut);
                if (shell != null && Marshal.IsComObject(shell)) Marshal.FinalReleaseComObject(shell);
            }
        }

        private static void UpdateStartupRegistry(bool enabled, string mainExePath)
        {
            using (RegistryKey key = Registry.CurrentUser.OpenSubKey(RunRegPath, true)
                ?? Registry.CurrentUser.CreateSubKey(RunRegPath, true))
            {
                if (key == null) return;
                if (enabled && !string.IsNullOrWhiteSpace(mainExePath))
                {
                    key.SetValue(AppName, "\"" + mainExePath + "\" --background", RegistryValueKind.String);
                }
                else
                {
                    if (key.GetValue(AppName) != null)
                    {
                        key.DeleteValue(AppName, false);
                    }
                }
            }
        }

        private static void WriteUninstallRegistry(string installDir, string mainExe, string uninstallExe, long totalBytes)
        {
            using (RegistryKey key = Registry.CurrentUser.CreateSubKey(UninstallRegPath))
            {
                if (key == null) return;
                key.SetValue("DisplayName", AppName, RegistryValueKind.String);
                key.SetValue("DisplayVersion", AppVersion, RegistryValueKind.String);
                key.SetValue("Publisher", AppName, RegistryValueKind.String);
                key.SetValue("InstallLocation", installDir, RegistryValueKind.String);
                key.SetValue("DisplayIcon", mainExe + ",0", RegistryValueKind.String);
                key.SetValue("UninstallString", "\"" + uninstallExe + "\" --uninstall", RegistryValueKind.String);
                key.SetValue("QuietUninstallString", "\"" + uninstallExe + "\" --uninstall /S", RegistryValueKind.String);
                key.SetValue("EstimatedSize", (int)Math.Max(1, totalBytes / 1024), RegistryValueKind.DWord);
                key.SetValue("NoModify", 1, RegistryValueKind.DWord);
                key.SetValue("NoRepair", 1, RegistryValueKind.DWord);
            }
        }

        private sealed class SetupForm : Form
        {
            private readonly SetupOptions _opts;
            private readonly TextBox _dirBox;
            private readonly CheckBox _chkDesktop;
            private readonly CheckBox _chkStartMenu;
            private readonly CheckBox _chkAutoStart;
            private readonly CheckBox _chkLaunch;
            private readonly ProgressBar _progress;
            private readonly Label _statusLabel;
            private readonly Button _installBtn;
            private readonly Button _closeBtn;
            private readonly Button _browseBtn;

            public bool InstallSucceeded { get; private set; }

            public SetupForm(SetupOptions opts)
            {
                _opts = opts;
                Text = "QuickLensTranslate Setup";
                FormBorderStyle = FormBorderStyle.FixedDialog;
                MaximizeBox = false;
                MinimizeBox = true;
                StartPosition = FormStartPosition.CenterScreen;
                ClientSize = new Size(500, 385);
                BackColor = Color.FromArgb(248, 250, 252);
                Font = new Font("Segoe UI", 9.5f, FontStyle.Regular);
                DoubleBuffered = true;

                try
                {
                    Icon exeIcon = Icon.ExtractAssociatedIcon(Assembly.GetExecutingAssembly().Location);
                    if (exeIcon != null) Icon = exeIcon;
                }
                catch { }

                Panel header = new Panel
                {
                    Dock = DockStyle.Top,
                    Height = 76,
                    BackColor = Color.FromArgb(15, 23, 42)
                };
                Controls.Add(header);

                PictureBox iconBox = new PictureBox
                {
                    Location = new Point(20, 18),
                    Size = new Size(40, 40),
                    SizeMode = PictureBoxSizeMode.StretchImage
                };
                try
                {
                    if (Icon != null) iconBox.Image = Icon.ToBitmap();
                }
                catch { }
                header.Controls.Add(iconBox);

                Label titleLbl = new Label
                {
                    Text = "Install QuickLensTranslate",
                    Font = new Font("Segoe UI", 13.5f, FontStyle.Bold),
                    ForeColor = Color.White,
                    AutoSize = true,
                    Location = new Point(74, 15)
                };
                header.Controls.Add(titleLbl);

                Label subLbl = new Label
                {
                    Text = "v" + AppVersion + " — In-place screen region translator (Google Lens)",
                    Font = new Font("Segoe UI", 9.2f, FontStyle.Regular),
                    ForeColor = Color.FromArgb(148, 163, 184),
                    AutoSize = true,
                    Location = new Point(74, 42)
                };
                header.Controls.Add(subLbl);

                Label dirLbl = new Label
                {
                    Text = "Destination folder:",
                    Font = new Font("Segoe UI", 9.5f, FontStyle.Bold),
                    ForeColor = Color.FromArgb(30, 41, 59),
                    AutoSize = true,
                    Location = new Point(22, 94)
                };
                Controls.Add(dirLbl);

                _dirBox = new TextBox
                {
                    Text = _opts.InstallDir,
                    Location = new Point(22, 118),
                    Size = new Size(372, 26)
                };
                Controls.Add(_dirBox);

                _browseBtn = new Button
                {
                    Text = "Browse...",
                    Location = new Point(402, 116),
                    Size = new Size(76, 28),
                    FlatStyle = FlatStyle.System
                };
                _browseBtn.Click += OnBrowseClick;
                Controls.Add(_browseBtn);

                _chkDesktop = new CheckBox
                {
                    Text = "Create Desktop shortcut",
                    Checked = _opts.CreateDesktopShortcut,
                    AutoSize = true,
                    Location = new Point(24, 162)
                };
                Controls.Add(_chkDesktop);

                _chkStartMenu = new CheckBox
                {
                    Text = "Create Start Menu shortcut",
                    Checked = _opts.CreateStartMenuShortcut,
                    AutoSize = true,
                    Location = new Point(24, 190)
                };
                Controls.Add(_chkStartMenu);

                _chkAutoStart = new CheckBox
                {
                    Text = "Start silently with Windows",
                    Checked = _opts.StartWithWindows,
                    AutoSize = true,
                    Location = new Point(24, 218)
                };
                Controls.Add(_chkAutoStart);

                _chkLaunch = new CheckBox
                {
                    Text = "Launch QuickLensTranslate after installation",
                    Checked = _opts.LaunchAfterInstall,
                    AutoSize = true,
                    Location = new Point(24, 246)
                };
                Controls.Add(_chkLaunch);

                _statusLabel = new Label
                {
                    Text = "Ready to install to the selected folder.",
                    ForeColor = Color.FromArgb(71, 85, 105),
                    AutoSize = false,
                    Location = new Point(22, 286),
                    Size = new Size(456, 20)
                };
                Controls.Add(_statusLabel);

                _progress = new ProgressBar
                {
                    Location = new Point(22, 310),
                    Size = new Size(456, 14),
                    Minimum = 0,
                    Maximum = 100,
                    Value = 0
                };
                Controls.Add(_progress);

                _installBtn = new Button
                {
                    Text = "Install",
                    Location = new Point(296, 340),
                    Size = new Size(92, 32),
                    BackColor = Color.FromArgb(14, 165, 233),
                    ForeColor = Color.White,
                    FlatStyle = FlatStyle.Flat
                };
                _installBtn.FlatAppearance.BorderSize = 0;
                _installBtn.Click += OnInstallClick;
                Controls.Add(_installBtn);

                _closeBtn = new Button
                {
                    Text = "Close",
                    Location = new Point(396, 340),
                    Size = new Size(82, 32),
                    FlatStyle = FlatStyle.System
                };
                _closeBtn.Click += OnCloseClick;
                Controls.Add(_closeBtn);

                AcceptButton = _installBtn;
                CancelButton = _closeBtn;
            }

            private void OnBrowseClick(object sender, EventArgs e)
            {
                using (FolderBrowserDialog dlg = new FolderBrowserDialog())
                {
                    dlg.Description = "Select QuickLensTranslate installation folder";
                    dlg.SelectedPath = _dirBox.Text;
                    if (dlg.ShowDialog(this) == DialogResult.OK && !string.IsNullOrWhiteSpace(dlg.SelectedPath))
                    {
                        _dirBox.Text = Path.Combine(dlg.SelectedPath, "QuickLensTranslate");
                    }
                }
            }

            private void OnCloseClick(object sender, EventArgs e)
            {
                Close();
            }

            private void OnInstallClick(object sender, EventArgs e)
            {
                if (InstallSucceeded)
                {
                    Close();
                    return;
                }

                if (!HasDotNet8DesktopRuntime())
                {
                    DialogResult res = MessageBox.Show(
                        ".NET 8 Desktop Runtime (x64) was not detected on this PC. Would you like to open the Microsoft download page?\n\n(Yes: open download page and continue, No: install anyway, Cancel: abort)",
                        AppName,
                        MessageBoxButtons.YesNoCancel,
                        MessageBoxIcon.Warning);
                    if (res == DialogResult.Cancel) return;
                    if (res == DialogResult.Yes)
                    {
                        try
                        {
                            ProcessStartInfo psi = new ProcessStartInfo("https://dotnet.microsoft.com/en-us/download/dotnet/8.0")
                            {
                                UseShellExecute = true
                            };
                            using (Process p = Process.Start(psi))
                            {
                            }
                        }
                        catch { }
                    }
                }

                _opts.InstallDir = _dirBox.Text;
                _opts.CreateDesktopShortcut = _chkDesktop.Checked;
                _opts.CreateStartMenuShortcut = _chkStartMenu.Checked;
                _opts.StartWithWindows = _chkAutoStart.Checked;
                _opts.LaunchAfterInstall = _chkLaunch.Checked;

                SetInputsEnabled(false);

                Thread worker = new Thread(RunInstallBackground);
                worker.IsBackground = true;
                worker.Start();
            }

            private void RunInstallBackground()
            {
                try
                {
                    PerformInstall(_opts, ReportProgressSafe);
                    BeginInvoke(new Action(OnInstallFinishedSuccess));
                }
                catch (Exception ex)
                {
                    BeginInvoke(new Action<string>(OnInstallFailed), ex.Message);
                }
            }

            private void ReportProgressSafe(int pct, string msg)
            {
                if (IsDisposed || !IsHandleCreated) return;
                BeginInvoke(new Action<int, string>(UpdateProgressUi), pct, msg);
            }

            private void UpdateProgressUi(int pct, string msg)
            {
                _progress.Value = Math.Max(0, Math.Min(100, pct));
                _statusLabel.Text = msg;
            }

            private void OnInstallFinishedSuccess()
            {
                InstallSucceeded = true;
                _progress.Value = 100;
                _statusLabel.Text = "Installation complete! QuickLensTranslate is ready.";
                _installBtn.Text = "Finish";
                _installBtn.Enabled = true;
                _closeBtn.Enabled = false;
                AcceptButton = _installBtn;
            }

            private void OnInstallFailed(string error)
            {
                SetInputsEnabled(true);
                _statusLabel.Text = "Installation failed: " + error;
                MessageBox.Show("Could not install QuickLensTranslate:\n" + error, AppName, MessageBoxButtons.OK, MessageBoxIcon.Error);
            }

            private void SetInputsEnabled(bool enabled)
            {
                _dirBox.Enabled = enabled;
                _browseBtn.Enabled = enabled;
                _chkDesktop.Enabled = enabled;
                _chkStartMenu.Enabled = enabled;
                _chkAutoStart.Enabled = enabled;
                _chkLaunch.Enabled = enabled;
                _installBtn.Enabled = enabled;
                _closeBtn.Enabled = enabled;
            }
        }
    }
}
