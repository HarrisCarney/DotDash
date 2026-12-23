// Dotdash: a phone control panel for this PC. Plain C# 5 so Windows' built-in PowerShell can compile it.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.Globalization;
using System.IO;
using System.IO.MemoryMappedFiles;
using System.Linq;
using System.Net;
using System.Net.NetworkInformation;
using System.Net.Sockets;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Web.Script.Serialization;

namespace Dotdash
{
    public class AppItem { public string name { get; set; } public string target { get; set; } }

    public class Config
    {
        public int port { get; set; }
        public string key { get; set; }
        public List<AppItem> apps { get; set; }
    }

    public static class Program
    {
        static string dir, cfgPath;
        static Config cfg;
        static readonly object cfgLock = new object();
        static long lastSeen;       // last authorised request, in ms

        static long Now() { return Stopwatch.GetTimestamp() * 1000 / Stopwatch.Frequency; }
        static JavaScriptSerializer Json() { var j = new JavaScriptSerializer(); j.MaxJsonLength = 8000000; return j; }

        public static void Run(string appDir, bool openBrowser)
        {
            dir = appDir;
            cfgPath = Path.Combine(dir, "config.json");
            LoadConfig();
            string setupUrl = "http://127.0.0.1:" + cfg.port + "/setup#" + cfg.key;

            var main = Listen(cfg.port);
            if (main == null)
            {
                // Port busy: almost always Dotdash already running by the clock, so just show its setup page.
                if (openBrowser) Open(setupUrl);
                return;
            }
            // Port 80 is what browsers use when an address has no number in it. Without it, panel.local needs ":8765".
            var plain = cfg.port == 80 ? null : Listen(80);
            nameUrl = "http://" + LocalName.Host + (plain != null || cfg.port == 80 ? "" : ":" + cfg.port);
            AppDomain.CurrentDomain.ProcessExit += delegate { Talk.Set(false); var x = smiProcess; try { if (x != null) x.Kill(); } catch { } };
            Console.CancelKeyPress += delegate { Talk.Set(false); };

            Background(StatsLoop);
            Background(WatchdogLoop);
            Background(PingLoop);
            Background(NvidiaLoop);
            Background(delegate { Accept(main); });
            if (plain != null) Background(delegate { Accept(plain); });
            LocalName.Start();
            if (openBrowser) Open(setupUrl);

            // The icon by the clock takes over from the window.
            Console.SetOut(TextWriter.Null); Console.SetError(TextWriter.Null);
            Native.FreeConsole();
            Tray.Run(dir, setupUrl, nameUrl.Substring(7), Open);
            Environment.Exit(0);
        }

        static string nameUrl; // the address with a name in it, http://panel.local

        static TcpListener Listen(int port)
        {
            var l = new TcpListener(IPAddress.Any, port);
            try { l.ExclusiveAddressUse = true; } catch { }
            try { l.Start(); return l; } catch (SocketException) { return null; }
        }
        static void Accept(TcpListener l)
        {
            while (true)
            {
                try { TcpClient c = l.AcceptTcpClient(); ThreadPool.QueueUserWorkItem(delegate { Handle(c); }); }
                catch (SocketException) { Thread.Sleep(200); } // a caller that hung up, or the network coming back after sleep
            }
        }

        static void Background(ThreadStart f) { var t = new Thread(f); t.IsBackground = true; t.Start(); }

        static void Open(string target)
        {
            var p = new ProcessStartInfo(target);
            p.UseShellExecute = true;
            try { if (File.Exists(target)) p.WorkingDirectory = Path.GetDirectoryName(target); } catch { }
            using (Process.Start(p)) { }
        }

        static void LoadConfig()
        {
            if (File.Exists(cfgPath))
            {
                try { cfg = Json().Deserialize<Config>(File.ReadAllText(cfgPath)); }
                catch { File.Copy(cfgPath, cfgPath + ".broken", true); }
            }
            if (cfg == null) cfg = new Config();
            if (cfg.port <= 0 || cfg.port > 65535) cfg.port = 8765;
            if (cfg.apps == null) cfg.apps = new List<AppItem>();
            if (string.IsNullOrEmpty(cfg.key) || cfg.key.Length < 20)
            {
                var b = new byte[16];
                using (var r = RandomNumberGenerator.Create()) r.GetBytes(b);
                cfg.key = BitConverter.ToString(b).Replace("-", "").ToLowerInvariant();
            }
            SaveConfig();
        }
        static void SaveConfig() { File.WriteAllText(cfgPath, Json().Serialize(cfg)); }

        // ---------- web server ----------

        static void Handle(TcpClient client)
        {
            try
            {
                using (client)
                {
                    client.ReceiveTimeout = 5000; client.SendTimeout = 5000;
                    var s = client.GetStream();
                    bool local = IPAddress.IsLoopback(((IPEndPoint)client.Client.RemoteEndPoint).Address);
                    var head = new StringBuilder();
                    int b;
                    while ((b = s.ReadByte()) >= 0)
                    {
                        head.Append((char)b);
                        if (head.Length > 16384) return;
                        if (b == '\n' && head.Length >= 4 && head.ToString(head.Length - 4, 4) == "\r\n\r\n") break;
                    }
                    var lines = head.ToString().Split(new[] { "\r\n" }, StringSplitOptions.None);
                    var first = lines[0].Split(' ');
                    if (first.Length < 2) return;
                    int len = 0; string key = "";
                    foreach (var l in lines.Skip(1))
                    {
                        int i = l.IndexOf(':'); if (i < 0) continue;
                        string n = l.Substring(0, i).Trim().ToLowerInvariant(), v = l.Substring(i + 1).Trim();
                        if (n == "content-length") int.TryParse(v, out len);
                        if (n == "x-key") key = v;
                    }
                    if (len < 0 || len > 200000) { Send(s, 413, "text/plain", "Too large"); return; }
                    var body = new byte[len];
                    for (int got = 0; got < len; ) { int r = s.Read(body, got, len - got); if (r <= 0) return; got += r; }
                    Route(s, first[0], first[1].Split('?')[0], first[1], key, Encoding.UTF8.GetString(body), local);
                }
            }
            catch (IOException) { }
            catch (SocketException) { }
            catch (Exception e) { Console.WriteLine("  Problem: " + e.Message); }
        }

        static bool KeyOk(string k)
        {
            if (k.Length != cfg.key.Length) return false;
            int d = 0; for (int i = 0; i < k.Length; i++) d |= k[i] ^ cfg.key[i];
            return d == 0;
        }

        static void Route(Stream s, string method, string path, string full, string key, string body, bool local)
        {
            if (method == "GET")
            {
                if (path == "/") { SendFile(s, "panel.html", "text/html; charset=utf-8"); return; }
                if (path == "/setup" && local) { SendFile(s, "setup.html", "text/html; charset=utf-8"); return; }
                if (path == "/qrcode.js") { SendFile(s, "qrcode.js", "text/javascript; charset=utf-8"); return; }
                if (path == "/outfit.woff2") { SendFile(s, "outfit.woff2", "font/woff2"); return; }
                if (path == "/home-icon.png") { SendFile(s, "home-icon.png", "image/png"); return; }
                if (path == "/icon.ico") { SendFile(s, "icon.ico", "image/x-icon"); return; }
            }
            if (!path.StartsWith("/api/")) { Send(s, 404, "text/plain", "Not found"); return; }
            if (!KeyOk(key)) { Send(s, 401, "text/plain", "Wrong or missing key"); return; }

            if (method == "GET" && path == "/api/state")
            {
                if (!local || full.Contains("panel=1")) Interlocked.Exchange(ref lastSeen, Now());
                SendJson(s, State()); return;
            }
            if (method == "GET" && path == "/api/icon")
            {
                int n; AppItem app = null;
                if (int.TryParse(Regex.Match(full, @"[?&]i=(\d{1,3})").Groups[1].Value, out n))
                    lock (cfgLock) { if (n < cfg.apps.Count) app = cfg.apps[n]; }
                string type = null; byte[] img = null;
                try { if (app != null) img = Artwork.Get(app.target, out type); } catch { }
                if (img == null) Send(s, 404, "text/plain", "No picture"); else SendBytes(s, 200, type, img);
                return;
            }
            if (method == "POST" && path == "/api/do")
            {
                Interlocked.Exchange(ref lastSeen, Now());
                var q = Json().Deserialize<Dictionary<string, object>>(body);
                string err = Do(Convert.ToString(q["a"]), q.ContainsKey("i") ? Convert.ToInt32(q["i"]) : -1);
                if (err != null) SendJson(s, new Dictionary<string, object> { { "error", err } });
                else SendJson(s, State());
                return;
            }
            // Choosing which programs the phone may start is only possible from this PC.
            if (path.StartsWith("/api/setup") && local)
            {
                if (method == "POST")
                {
                    var list = Json().Deserialize<List<AppItem>>(body) ?? new List<AppItem>();
                    list = list.Where(a => a != null && !string.IsNullOrWhiteSpace(a.name) && !string.IsNullOrWhiteSpace(a.target)).Take(24).ToList();
                    lock (cfgLock) { cfg.apps = list; SaveConfig(); }
                }
                var o = new Dictionary<string, object>();
                o["apps"] = cfg.apps;
                if (path == "/api/setup/all") o["found"] = Finder.Find();
                o["phone"] = "http://" + LanAddress() + ":" + cfg.port + "/#" + cfg.key;
                if (LocalName.Running) o["named"] = nameUrl + "/#" + cfg.key;
                SendJson(s, o); return;
            }
            Send(s, 404, "text/plain", "Not found");
        }

        static string LanAddress()
        {
            try
            {
                using (var u = new Socket(AddressFamily.InterNetwork, SocketType.Dgram, ProtocolType.Udp))
                {
                    u.Connect("192.0.2.1", 9); // sends nothing; only asks Windows which network card it would use
                    return ((IPEndPoint)u.LocalEndPoint).Address.ToString();
                }
            }
            catch { return "127.0.0.1"; }
        }

        static void SendJson(Stream s, object o) { Send(s, 200, "application/json; charset=utf-8", Json().Serialize(o)); }
        static void SendFile(Stream s, string f, string type) { SendBytes(s, 200, type, File.ReadAllBytes(Path.Combine(dir, f))); }
        static void Send(Stream s, int code, string type, string text) { SendBytes(s, code, type, Encoding.UTF8.GetBytes(text)); }
        static void SendBytes(Stream s, int code, string type, byte[] data)
        {
            string h = "HTTP/1.1 " + code + (code == 200 ? " OK" : " Error") + "\r\nContent-Type: " + type + "\r\nContent-Length: " + data.Length +
                "\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n";
            var hb = Encoding.ASCII.GetBytes(h);
            s.Write(hb, 0, hb.Length); s.Write(data, 0, data.Length); s.Flush();
        }

        // ---------- actions ----------

        static string Do(string a, int i)
        {
            try
            {
                switch (a)
                {
                    case "mic": Audio.ToggleMic(); return null;
                    case "mute": Audio.ToggleSpeakers(); return null;
                    case "volup": Audio.Step(0.04f); return null;
                    case "voldown": Audio.Step(-0.04f); return null;
                    case "play": Native.Tap(0xB3); return null;
                    case "next": Native.Tap(0xB0); return null;
                    case "prev": Native.Tap(0xB1); return null;
                    case "talk1": Talk.Set(true); return null;
                    case "talk0": Talk.Set(false); return null;
                    case "launch":
                        AppItem app = null;
                        lock (cfgLock) { if (i >= 0 && i < cfg.apps.Count) app = cfg.apps[i]; }
                        if (app == null) return "That app is no longer in the list";
                        try { Open(app.target); } catch (Exception) { return "Windows could not open " + app.name; }
                        return null;
                }
                return "Unknown button";
            }
            catch (Exception e) { return e is COMException ? "No audio device found" : e.Message; }
        }

        // ---------- readings ----------

        static float? cpu, cpuT, gpu, gpuT, fps, low, ms, ramUsed, ramTotal, watts, down, up, ping;
        static volatile float?[] smi = new float?[5]; // load, temp, memory used, memory total, watts
        static long gameStart, gameSeen;
        static bool Watching { get { return Now() - Interlocked.Read(ref lastSeen) < 10000; } }
        static object R1(float? v) { return v.HasValue ? (object)Math.Round((double)v.Value, 1) : null; }
        static bool afterburner; static volatile string rivaState = "closed";

        static object R(float? v) { return v.HasValue ? (object)(int)Math.Round(v.Value) : null; }

        static Dictionary<string, object> State()
        {
            var o = new Dictionary<string, object>();
            o["cpu"] = R(cpu); o["cpuT"] = R(cpuT); o["gpu"] = R(gpu); o["gpuT"] = R(gpuT); o["fps"] = R(fps); 
            o["low"] = R(low); o["ms"] = R1(ms); o["ram"] = R1(ramUsed); o["ramMax"] = R1(ramTotal);
            var g = smi; o["vram"] = R1(g[2] / 1024); o["vramMax"] = R1(g[3] / 1024); o["watts"] = R(watts);
            o["down"] = R1(down); o["up"] = R1(up); o["ping"] = R(ping);
            o["game"] = gameStart > 0 ? (object)((Now() - gameStart) / 1000) : null;
            o["ab"] = afterburner; o["riva"] = rivaState; o["talk"] = Talk.On;
            bool? mic = null, mute = null; float? vol = null;
            try { mic = Audio.MicMuted(); } catch { }
            try { Audio.Speakers(out vol, out mute); } catch { }
            o["micOff"] = mic; o["mute"] = mute; o["vol"] = vol.HasValue ? R(vol.Value * 100) : null;
            lock (cfgLock) o["apps"] = cfg.apps.Select(x => x.name).ToList();
            return o;
        }

        static void StatsLoop()
        {
            long idle0 = 0, total0 = 0;
            while (true)
            {
                try
                {
                    long idle, kernel, user;
                    if (Native.GetSystemTimes(out idle, out kernel, out user))
                    {
                        long total = kernel + user; // kernel time already includes idle time
                        if (total0 != 0 && total > total0) cpu = Math.Max(0, Math.Min(100, 100f * (1 - (float)(idle - idle0) / (total - total0))));
                        idle0 = idle; total0 = total;
                    }
                    var m = new Native.MEMORYSTATUSEX(); m.dwLength = (uint)Marshal.SizeOf(typeof(Native.MEMORYSTATUSEX));
                    if (Native.GlobalMemoryStatusEx(ref m)) { ramTotal = m.a / 1073741824f; ramUsed = (m.a - m.b) / 1073741824f; }
                }
                catch { }

                Afterburner.Reading r = null;
                try { r = Afterburner.Read(); } catch { }
                afterburner = r != null;
                RivaTuner.Reading t = null; rivaState = "ok";
                try { t = RivaTuner.Read(); if (t == null) rivaState = "nogame"; }
                catch (FileNotFoundException) { rivaState = "closed"; }
                catch (UnauthorizedAccessException) { rivaState = "denied"; }
                catch { rivaState = "closed"; }
                fps = t != null ? t.fps : r == null ? null : r.fps;
                cpuT = r == null ? null : r.cpuT;
                float? g = r == null ? null : r.gpu, gt = r == null ? null : r.gpuT;
                var n = smi; // the NVIDIA driver fills in whatever Afterburner does not report
                gpu = g ?? n[0]; gpuT = gt ?? n[1];
                low = r == null ? null : r.low; ms = t != null ? t.ms : r == null ? null : r.ms;
                watts = n[4] ?? (r == null ? null : r.watts);
                if (fps.HasValue) { gameSeen = Now(); if (gameStart == 0) gameStart = gameSeen; }
                else if (Now() - gameSeen > 60000) gameStart = 0;
                try { Network(); } catch { down = up = null; }
                Thread.Sleep(1000);
            }
        }

        static string nicId; static long nicIn, nicOut, nicAt, nicPick;
        static void Network()
        {
            if (nicId == null || Now() - nicPick > 30000)
            {
                string lan = LanAddress(); nicPick = Now();
                var pick = NetworkInterface.GetAllNetworkInterfaces().FirstOrDefault(x => x.GetIPProperties().UnicastAddresses.Any(u => u.Address.ToString() == lan));
                string id = pick == null ? null : pick.Id;
                if (id != nicId) { nicId = id; nicAt = 0; }
            }
            if (nicId == null) { down = up = null; return; }
            var nic = NetworkInterface.GetAllNetworkInterfaces().First(x => x.Id == nicId).GetIPv4Statistics();
            long i = nic.BytesReceived, o = nic.BytesSent, t = Now();
            if (nicAt > 0 && t > nicAt) { down = Math.Max(0, (i - nicIn) * 8f / 1000f / (t - nicAt)); up = Math.Max(0, (o - nicOut) * 8f / 1000f / (t - nicAt)); } // megabits per second
            nicIn = i; nicOut = o; nicAt = t;
        }

        static void PingLoop()
        {
            while (true)
            {
                if (Watching)
                {
                    try { using (var p = new Ping()) { var a = p.Send("1.1.1.1", 1500); ping = a.Status == IPStatus.Success ? (float?)Math.Max(1, a.RoundtripTime) : null; } }
                    catch { ping = null; }
                }
                Thread.Sleep(2000);
            }
        }

        // One nvidia-smi process feeds the graphics readings, and only runs while a phone is watching.
        static volatile Process smiProcess; // stopped with Dotdash, or it would run on by itself
        static void NvidiaLoop()
        {
            while (true)
            {
                if (!Watching) { Thread.Sleep(1000); continue; }
                try
                {
                    var p = new ProcessStartInfo("nvidia-smi", "-i 0 --query-gpu=utilization.gpu,temperature.gpu,memory.used,memory.total,power.draw --format=csv,noheader,nounits -lms 1500");
                    p.UseShellExecute = false; p.RedirectStandardOutput = true; p.CreateNoWindow = true;
                    using (var x = Process.Start(p))
                    {
                        smiProcess = x; string line;
                        while ((line = x.StandardOutput.ReadLine()) != null)
                        {
                            var f = line.Split(','); var v = new float?[5]; float n;
                            for (int i = 0; i < 5 && i < f.Length; i++) if (float.TryParse(f[i].Trim(), NumberStyles.Float, CultureInfo.InvariantCulture, out n)) v[i] = n;
                            smi = v;
                            if (!Watching) { x.Kill(); break; }
                        }
                    }
                }
                catch { smi = new float?[5]; Thread.Sleep(30000); }
                Thread.Sleep(2000);
            }
        }

        // Lets go of the Claude keys if the phone drops off Wi-Fi mid-question, or after two minutes.
        static void WatchdogLoop()
        {
            while (true)
            {
                Thread.Sleep(500);
                if (Talk.On && (Now() - Interlocked.Read(ref lastSeen) > 4000 || Now() - Talk.Since > 120000)) Talk.Set(false);
                Talk.MakeSure();
            }
        }

        // Holds Right Ctrl + Right Shift, the "speak a request" keys of Claude Desktop's Quick write.
        static class Talk
        {
            public static volatile bool On;
            public static long Since; static long releasedAt;
            static readonly object l = new object();
            public static void Set(bool on)
            {
                lock (l)
                {
                    if (on == On) return;
                    if (on) { Since = Now(); Native.Key(0xA3, 0x1D, true, false); Thread.Sleep(30); Native.Key(0xA1, 0x36, true, false); }
                    else { Native.Key(0xA1, 0x36, true, true); Native.Key(0xA3, 0x1D, true, true); releasedAt = Now(); }
                    On = on;
                }
            }
            // Windows ignores the release while an administrator window (Afterburner, say) is in front, which would
            // leave Ctrl and Shift stuck down. Keep trying until both are really up.
            public static void MakeSure()
            {
                lock (l)
                {
                    if (On || releasedAt == 0 || Now() - releasedAt < 400) return;
                    bool ctrl = Native.Down(0xA3), shift = Native.Down(0xA1);
                    if (shift) Native.Key(0xA1, 0x36, true, true);
                    if (ctrl) Native.Key(0xA3, 0x1D, true, true);
                    if (!ctrl && !shift && Now() - releasedAt > 5000) releasedAt = 0;
                }
            }
        }
    }

    // RivaTuner Statistics Server lists every program it is attached to, with its frame counter, in RTSSSharedMemoryV2.
    public static class RivaTuner
    {
        public class Reading { public float? fps, ms; public uint pid; }
        static uint last;

        public static Reading Read()
        {
            using (var f = MemoryMappedFile.OpenExisting("RTSSSharedMemoryV2", MemoryMappedFileRights.Read))
            using (var v = f.CreateViewAccessor(0, 0, MemoryMappedFileAccess.Read))
            {
                var h = new byte[32]; v.ReadArray(0, h, 0, 32);
                long need = BitConverter.ToUInt32(h, 12) + (long)BitConverter.ToUInt32(h, 8) * BitConverter.ToUInt32(h, 16);
                if (need < 32 || need > 64000000 || need > v.Capacity) return null;
                var d = new byte[need]; v.ReadArray(0, d, 0, d.Length);
                var r = Parse(d, unchecked((uint)Environment.TickCount), Native.ForegroundProcess(), last);
                if (r != null) last = r.pid;
                return r;
            }
        }

        // Prefers the program in front, then the one shown last (you may have switched windows), then the busiest.
        public static Reading Parse(byte[] d, uint now, uint front, uint previous)
        {
            if (d.Length < 32 || BitConverter.ToUInt32(d, 0) != 0x52545353) return null; // 'RTSS'
            int size = (int)BitConverter.ToUInt32(d, 8), at = (int)BitConverter.ToUInt32(d, 12), count = (int)BitConverter.ToUInt32(d, 16);
            if (size < 284) return null;
            Reading best = null; int bestRank = -1;
            for (int i = 0; i < count; i++)
            {
                int o = at + i * size; if (o + 284 > d.Length) break;
                uint pid = BitConverter.ToUInt32(d, o); if (pid == 0) continue;
                uint t0 = BitConverter.ToUInt32(d, o + 268), t1 = BitConverter.ToUInt32(d, o + 272), frames = BitConverter.ToUInt32(d, o + 276), us = BitConverter.ToUInt32(d, o + 280);
                uint span = unchecked(t1 - t0); int age = unchecked((int)(now - t1));
                if (frames == 0 || span == 0 || span > 60000 || age > 3000) continue; // not drawing any more
                var r = new Reading { pid = pid, fps = 1000f * frames / span };
                if (us > 0 && us < 5000000) r.ms = us / 1000f;
                int rank = pid == front ? 2 : pid == previous ? 1 : 0;
                if (rank > bestRank || (rank == bestRank && r.fps > best.fps)) { best = r; bestRank = rank; }
            }
            return best;
        }
    }

    // MSI Afterburner publishes its readings in a block of shared memory named MAHMSharedMemory.
    public static class Afterburner
    {
        public class Reading { public float? fps, low, ms, cpuT, gpu, gpuT, watts; }

        public static Reading Read()
        {
            using (var f = MemoryMappedFile.OpenExisting("MAHMSharedMemory", MemoryMappedFileRights.Read))
            using (var v = f.CreateViewStream(0, 0, MemoryMappedFileAccess.Read))
            {
                var h = new byte[32];
                if (v.Read(h, 0, 32) < 32) return null;
                long size = BitConverter.ToUInt32(h, 8) + (long)BitConverter.ToUInt32(h, 12) * BitConverter.ToUInt32(h, 16);
                if (size < 32 || size > 8000000) return null;
                var all = new byte[size];
                v.Position = 0;
                int got = 0, n;
                while (got < all.Length && (n = v.Read(all, got, all.Length - got)) > 0) got += n;
                return Parse(all);
            }
        }

        public static Reading Parse(byte[] d)
        {
            if (d.Length < 32 || BitConverter.ToUInt32(d, 0) != 0x4D41484D) return null; // 'MAHM'
            int head = (int)BitConverter.ToUInt32(d, 8), count = (int)BitConverter.ToUInt32(d, 12), size = (int)BitConverter.ToUInt32(d, 16);
            if (size < 1304) return null;
            var r = new Reading();
            for (int i = 0; i < count; i++)
            {
                int o = head + i * size; if (o + 1304 > d.Length) break;
                int z = Array.IndexOf(d, (byte)0, o, 260); if (z < 0) continue;
                string name = Encoding.ASCII.GetString(d, o, z - o);
                float v = BitConverter.ToSingle(d, o + 1300);
                if (float.IsNaN(v) || v < 0 || v > 100000) continue; // Afterburner marks "no reading" with a huge number
                // "GPU" or "GPU1" is the main card; a second one is usually the graphics built into the processor
                if (name == "Framerate") { if (v > 0) r.fps = v; }
                else if (name == "Framerate 1% Low") { if (v > 0) r.low = v; }
                else if (name == "Frametime") { if (v > 0) r.ms = v; }
                else if (name == "CPU temperature") r.cpuT = v;
                else if (name == "GPU temperature" || name == "GPU1 temperature") r.gpuT = v;
                else if (name == "GPU usage" || name == "GPU1 usage") r.gpu = v;
                else if (name == "GPU power" || name == "GPU1 power") r.watts = v;
            }
            return r;
        }
    }

    // Pictures for the launch keys: Steam cover art, or the icon Windows shows for a program.
    static class Artwork
    {
        static readonly Dictionary<string, byte[]> cache = new Dictionary<string, byte[]>();
        public static byte[] Get(string target, out string type)
        {
            var id = Regex.Match(target, @"^steam://(?:rungameid|run)/(\d+)");
            type = id.Success ? "image/jpeg" : "image/png";
            lock (cache)
            {
                byte[] b;
                if (cache.TryGetValue(target, out b)) return b;
                try { b = id.Success ? Cover(id.Groups[1].Value) : File.Exists(target) ? ShellIcon(target) : null; } catch { }
                cache[target] = b;
                return b;
            }
        }
        static byte[] Cover(string id)
        {
            var root = Microsoft.Win32.Registry.GetValue(@"HKEY_CURRENT_USER\Software\Valve\Steam", "SteamPath", null) as string;
            return root == null ? null : CoverIn(Path.Combine(root, "appcache", "librarycache"), id);
        }
        public static byte[] CoverIn(string lib, string id)
        {
            string d = Path.Combine(lib, id); // the wide cover first: the keys on the panel have its shape
            if (Directory.Exists(d))
                foreach (var pat in new[] { "library_header.jpg", "header.jpg", "library_hero.jpg", "library_600x900.jpg", "library_capsule.jpg" })
                    foreach (var f in Directory.GetFiles(d, pat, SearchOption.AllDirectories)) return File.ReadAllBytes(f);
            foreach (var end in new[] { "_header.jpg", "_library_600x900.jpg" }) // where older versions of Steam keep them
                if (File.Exists(Path.Combine(lib, id + end))) return File.ReadAllBytes(Path.Combine(lib, id + end));
            return null;
        }

        [StructLayout(LayoutKind.Sequential)] struct SIZE { public int w, h; }
        [ComImport, Guid("bcc18b79-ba16-442f-80c4-8a59c30c463b"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        interface IShellItemImageFactory { void GetImage(SIZE size, int flags, out IntPtr bitmap); }
        [DllImport("shell32.dll", CharSet = CharSet.Unicode, PreserveSig = false)]
        static extern void SHCreateItemFromParsingName(string path, IntPtr ctx, ref Guid iid, [MarshalAs(UnmanagedType.Interface)] out IShellItemImageFactory item);
        [DllImport("gdi32.dll")] static extern bool DeleteObject(IntPtr h);

        static byte[] ShellIcon(string path)
        {
            byte[] big = ShellIcon(path, 256);
            using (var m = new MemoryStream(big)) using (var b = new Bitmap(m)) if (!OnlyASpeck(b)) return big;
            return ShellIcon(path, 48);
        }
        // For a program without a large icon, Windows puts the small one in the middle of an empty frame.
        static bool OnlyASpeck(Bitmap b)
        {
            int half = b.Width / 2, speck = b.Width / 6, frame = b.Width * 3 / 8;
            for (int y = half - frame; y < half + frame; y++)
                for (int x = half - frame; x < half + frame; x++)
                    if ((Math.Abs(x - half) > speck || Math.Abs(y - half) > speck) && b.GetPixel(x, y).A > 24) return false;
            return true;
        }
        static byte[] ShellIcon(string path, int size)
        {
            Guid iid = typeof(IShellItemImageFactory).GUID; IShellItemImageFactory f;
            SHCreateItemFromParsingName(path, IntPtr.Zero, ref iid, out f);
            IntPtr h; f.GetImage(new SIZE { w = size, h = size }, 4, out h); // 4 = icon only
            try
            {
                using (var raw = Image.FromHbitmap(h))
                {
                    // FromHbitmap forgets transparency, so read the same pixels again as premultiplied ARGB
                    var d = raw.LockBits(new Rectangle(0, 0, raw.Width, raw.Height), ImageLockMode.ReadOnly, raw.PixelFormat);
                    try
                    {
                        using (var argb = new Bitmap(raw.Width, raw.Height, d.Stride, PixelFormat.Format32bppPArgb, d.Scan0))
                        using (var m = new MemoryStream()) { argb.Save(m, ImageFormat.Png); return m.ToArray(); }
                    }
                    finally { raw.UnlockBits(d); }
                }
            }
            finally { DeleteObject(h); }
        }
    }

    // Lists Steam games and Start Menu programs for the setup page.
    static class Finder
    {
        public static List<AppItem> Find()
        {
            var list = new List<AppItem>();
            try { Steam(list); } catch { }
            foreach (var sf in new[] { Environment.SpecialFolder.Programs, Environment.SpecialFolder.CommonPrograms })
                try { Walk(Environment.GetFolderPath(sf), list, 0); } catch { }
            return list.GroupBy(a => a.name.ToLowerInvariant()).Select(g => g.First()).OrderBy(a => a.name, StringComparer.OrdinalIgnoreCase).ToList();
        }
        static void Walk(string d, List<AppItem> list, int depth)
        {
            if (string.IsNullOrEmpty(d) || depth > 4) return;
            foreach (var f in Directory.GetFiles(d))
            {
                string e = Path.GetExtension(f).ToLowerInvariant(), n = Path.GetFileNameWithoutExtension(f);
                if ((e == ".lnk" || e == ".url") && !Regex.IsMatch(n, "uninstall|readme|help|manual|website|license", RegexOptions.IgnoreCase))
                    list.Add(new AppItem { name = n, target = f });
            }
            foreach (var x in Directory.GetDirectories(d)) try { Walk(x, list, depth + 1); } catch { }
        }
        static void Steam(List<AppItem> list)
        {
            var root = Microsoft.Win32.Registry.GetValue(@"HKEY_CURRENT_USER\Software\Valve\Steam", "SteamPath", null) as string;
            if (root == null) return;
            SteamLibraries(root, list);
        }
        public static void SteamLibraries(string root, List<AppItem> list)
        {
            var libs = new List<string> { root };
            string vdf = Path.Combine(root, "steamapps", "libraryfolders.vdf");
            if (File.Exists(vdf))
                foreach (Match m in Regex.Matches(File.ReadAllText(vdf), "\"path\"\\s+\"([^\"]+)\"")) libs.Add(m.Groups[1].Value.Replace(@"\\", @"\"));
            foreach (var l in libs)
            {
                string sa = Path.Combine(l, "steamapps"); if (!Directory.Exists(sa)) continue;
                foreach (var f in Directory.GetFiles(sa, "appmanifest_*.acf"))
                {
                    string t = File.ReadAllText(f);
                    var id = Regex.Match(t, "\"appid\"\\s+\"(\\d+)\""); var n = Regex.Match(t, "\"name\"\\s+\"([^\"]+)\"");
                    if (id.Success && n.Success && !Regex.IsMatch(n.Groups[1].Value, "Redistributable|Proton |Steam Linux"))
                        list.Add(new AppItem { name = n.Groups[1].Value, target = "steam://rungameid/" + id.Groups[1].Value });
                }
            }
        }
    }

    static class Native
    {
        [DllImport("kernel32.dll")] public static extern bool FreeConsole();
        [DllImport("kernel32.dll")] public static extern bool GetSystemTimes(out long idle, out long kernel, out long user);
        [DllImport("kernel32.dll")] public static extern bool GlobalMemoryStatusEx(ref MEMORYSTATUSEX m);
        [DllImport("user32.dll")] static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
        [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
        [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr w, out uint pid);
        public static uint ForegroundProcess() { uint p; GetWindowThreadProcessId(GetForegroundWindow(), out p); return p; }
        [DllImport("user32.dll")] static extern short GetAsyncKeyState(int vk);
        public static bool Down(int vk) { return (GetAsyncKeyState(vk) & 0x8000) != 0; }
        public static void Tap(byte vk) { Key(vk, 0, true, false); Key(vk, 0, true, true); }
        public static void Key(byte vk, byte scan, bool extended, bool up) { keybd_event(vk, scan, (extended ? 1u : 0u) | (up ? 2u : 0u), UIntPtr.Zero); }

        [StructLayout(LayoutKind.Sequential)]
        public struct MEMORYSTATUSEX
        {
            public uint dwLength, dwMemoryLoad;
            public ulong a, b, c, d, e, f, g;
        }
    }

    static class Audio
    {
        [ComImport, Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")] class MMDeviceEnumerator { }

        [ComImport, Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        interface IMMDeviceEnumerator
        {
            void EnumAudioEndpoints(int flow, int mask, out IntPtr devices);
            void GetDefaultAudioEndpoint(int flow, int role, out IMMDevice device);
        }
        [ComImport, Guid("D666063F-1587-4E43-81F1-B948E807363F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        interface IMMDevice
        {
            void Activate(ref Guid iid, int ctx, IntPtr p, [MarshalAs(UnmanagedType.IUnknown)] out object o);
        }
        [ComImport, Guid("5CDF2C82-841E-4546-9722-0CF74078229A"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        interface IAudioEndpointVolume
        {
            void RegisterControlChangeNotify(IntPtr p);
            void UnregisterControlChangeNotify(IntPtr p);
            void GetChannelCount(out uint n);
            void SetMasterVolumeLevel(float db, IntPtr ctx);
            void SetMasterVolumeLevelScalar(float v, IntPtr ctx);
            void GetMasterVolumeLevel(out float db);
            void GetMasterVolumeLevelScalar(out float v);
            void SetChannelVolumeLevel(uint ch, float db, IntPtr ctx);
            void SetChannelVolumeLevelScalar(uint ch, float v, IntPtr ctx);
            void GetChannelVolumeLevel(uint ch, out float db);
            void GetChannelVolumeLevelScalar(uint ch, out float v);
            void SetMute([MarshalAs(UnmanagedType.Bool)] bool m, IntPtr ctx);
            void GetMute([MarshalAs(UnmanagedType.Bool)] out bool m);
        }

        static IAudioEndpointVolume Get(int flow, int role)
        {
            var e = (IMMDeviceEnumerator)new MMDeviceEnumerator();
            IMMDevice d; e.GetDefaultAudioEndpoint(flow, role, out d);
            Guid id = typeof(IAudioEndpointVolume).GUID; object o;
            d.Activate(ref id, 23, IntPtr.Zero, out o);
            return (IAudioEndpointVolume)o;
        }
        public static bool? MicMuted() { bool m; Get(1, 0).GetMute(out m); return m; }
        public static void ToggleMic()
        {
            bool m; var a = Get(1, 0); a.GetMute(out m); a.SetMute(!m, IntPtr.Zero);
            // Voice chat may use a different "communications" microphone, so keep both in step.
            try { Get(1, 2).SetMute(!m, IntPtr.Zero); } catch { }
        }
        public static void Speakers(out float? v, out bool? m)
        {
            float x; bool y; var a = Get(0, 0); a.GetMasterVolumeLevelScalar(out x); a.GetMute(out y); v = x; m = y;
        }
        public static void ToggleSpeakers() { bool m; var a = Get(0, 0); a.GetMute(out m); a.SetMute(!m, IntPtr.Zero); }
        public static void Step(float by)
        {
            float v; var a = Get(0, 0); a.GetMasterVolumeLevelScalar(out v);
            a.SetMasterVolumeLevelScalar(Math.Max(0, Math.Min(1, v + by)), IntPtr.Zero);
            if (by > 0) a.SetMute(false, IntPtr.Zero);
        }
    }
}
