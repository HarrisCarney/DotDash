// The icon by the clock. Plain C# 5, like Deck.cs.
using System;
using System.Drawing;
using System.IO;
using System.Reflection;
using System.Windows.Forms;

namespace Dotdash
{
    public static class Tray
    {
        static NotifyIcon icon;

        /// Shows the icon and keeps the program running until Quit is chosen.
        public static void Run(string dir, string setupUrl, string address, Action<string> open)
        {
            Application.EnableVisualStyles();
            var menu = new ContextMenuStrip();
            var title = new ToolStripMenuItem(address); title.Enabled = false;
            var setup = new ToolStripMenuItem("Open setup page", null, delegate { open(setupUrl); });
            setup.Font = new Font(setup.Font, FontStyle.Bold); // what a double-click does
            var start = new ToolStripMenuItem("Start with Windows");
            start.Click += delegate
            {
                try { StartsWithWindows(dir, !File.Exists(Shortcut)); }
                catch (Exception e) { MessageBox.Show("Windows would not change that: " + e.Message, "Dotdash"); }
            };
            menu.Opening += delegate { start.Checked = File.Exists(Shortcut); };
            menu.Items.AddRange(new ToolStripItem[] { title, new ToolStripSeparator(), setup, start, new ToolStripSeparator(),
                new ToolStripMenuItem("Quit", null, delegate { Application.Exit(); }) });

            RenameShortcut(dir);
            using (var picture = new Icon(Path.Combine(dir, "icon.ico"), SystemInformation.SmallIconSize))
            {
                icon = new NotifyIcon();
                icon.Icon = picture;
                icon.Text = "Dotdash: " + address;
                icon.ContextMenuStrip = menu;
                icon.DoubleClick += delegate { open(setupUrl); };
                icon.Visible = true;
                Application.Run();
                icon.Visible = false; icon.Dispose();
            }
        }

        static string InStartup(string name) { return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Startup), name); }
        static string Shortcut { get { return InStartup("Dotdash.lnk"); } }

        /// Dotdash used to be called Side Panel. Replaces a startup shortcut from then, so it is not started twice.
        static void RenameShortcut(string dir)
        {
            string old = InStartup("Side Panel.lnk");
            try { if (File.Exists(old)) { StartsWithWindows(dir, true); File.Delete(old); } }
            catch { } // the old one still works; try again next time
        }

        /// Adds or removes a shortcut in the Startup folder. It also shows up in Task Manager's Startup apps.
        public static void StartsWithWindows(string dir, bool on)
        {
            if (!on) { File.Delete(Shortcut); return; }
            object shell = Activator.CreateInstance(Type.GetTypeFromProgID("WScript.Shell"));
            object link = shell.GetType().InvokeMember("CreateShortcut", BindingFlags.InvokeMethod, null, shell, new object[] { Shortcut });
            Action<string, object> set = delegate(string name, object value) { link.GetType().InvokeMember(name, BindingFlags.SetProperty, null, link, new[] { value }); };
            set("TargetPath", Path.Combine(Environment.SystemDirectory, @"WindowsPowerShell\v1.0\powershell.exe"));
            set("Arguments", "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File \"" + Path.Combine(dir, "start.ps1") + "\" -Quiet");
            set("WorkingDirectory", dir);
            set("WindowStyle", 7); // minimised, until start.ps1 drops the window altogether
            set("Description", "Dotdash");
            set("IconLocation", Path.Combine(dir, "icon.ico"));
            link.GetType().InvokeMember("Save", BindingFlags.InvokeMethod, null, link, null);
        }
    }
}
