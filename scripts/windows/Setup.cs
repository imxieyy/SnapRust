// Both downloads use the same MSI, upgrade identity and uninstall entry.
using System;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Windows.Forms;

[assembly: AssemblyTitle("SnapRust 安装程序")]
[assembly: AssemblyProduct("SnapRust")]
[assembly: AssemblyCompany("SnapRust")]

internal static class Setup
{
    private const string Title = "安装 SnapRust";

    [STAThread]
    private static int Main(string[] args)
    {
        bool quiet = args.Length == 1 && String.Equals(args[0], "/quiet", StringComparison.OrdinalIgnoreCase);
        if (!quiet && args.Length != 0) return 87;
        if (!quiet && MessageBox.Show(
                "将为当前用户安装 SnapRust，并添加开始菜单快捷方式。\n\n请先从托盘退出正在运行的 SnapRust。确定继续吗？",
                Title, MessageBoxButtons.OKCancel, MessageBoxIcon.Information) != DialogResult.OK)
            return 1602;

        int result;
        try
        {
            result = RunInstaller(quiet);
        }
        catch (Exception ex)
        {
            if (!quiet) MessageBox.Show("无法启动安装程序。请改用 MSI 安装包。\n" + ex.Message,
                                        Title, MessageBoxButtons.OK, MessageBoxIcon.Error);
            return 1603;
        }
        if (!quiet && result != 1602)
        {
            string message = result == 0 ? "安装完成。请从开始菜单打开 SnapRust。" :
                result == 3010 ? "安装完成。请在方便时重启电脑。" :
                "安装未完成（错误 " + result + "）。请退出旧版并检查同名文件，或改用 MSI 安装包。";
            MessageBox.Show(message, Title, MessageBoxButtons.OK,
                result == 0 || result == 3010 ? MessageBoxIcon.Information : MessageBoxIcon.Warning);
        }
        return result;
    }

    private static int RunInstaller(bool quiet)
    {
        string path = Path.Combine(Path.GetTempPath(), "SnapRust-" + Guid.NewGuid().ToString("N") + ".msi");
        // Only remove a file we created. Windows Installer opens its own read handle.
        var output = new FileStream(path, FileMode.CreateNew, FileAccess.Write, FileShare.None);
        try
        {
            using (output)
            using (Stream input = Assembly.GetExecutingAssembly().GetManifestResourceStream("SnapRust.msi"))
                input.CopyTo(output);

            var info = new ProcessStartInfo {
                FileName = Path.Combine(Environment.SystemDirectory, "msiexec.exe"),
                WorkingDirectory = Environment.SystemDirectory,
                UseShellExecute = false,
                Arguments = "/i \"" + path + "\" /norestart " + (quiet ? "/qn" : "/passive")
            };
            using (Process installer = Process.Start(info))
            {
                installer.WaitForExit();
                return installer.ExitCode;
            }
        }
        finally
        {
            try { File.Delete(path); }
            catch (IOException) { }
            catch (UnauthorizedAccessException) { }
        }
    }
}
