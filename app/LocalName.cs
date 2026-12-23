// Answers "who is panel.local?" on the home network (multicast DNS), so the panel has an address people can type.
// Plain C# 5, like Deck.cs.
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Net;
using System.Net.NetworkInformation;
using System.Net.Sockets;
using System.Text;
using System.Threading;

namespace Dotdash
{
    public static class LocalName
    {
        public const string Host = "panel.local";
        static readonly IPEndPoint Group = new IPEndPoint(IPAddress.Parse("224.0.0.251"), 5353);
        static readonly object gate = new object();
        static readonly Dictionary<string, Socket> open = new Dictionary<string, Socket>(); // by this PC's address on each network

        /// True once at least one network card is being answered on.
        public static bool Running { get { lock (gate) return open.Count > 0; } }

        public static void Start()
        {
            var t = new Thread(Watch); t.IsBackground = true; t.Start();
        }

        // Networks come and go (sleep, Wi-Fi changes, VPNs), so look again every few seconds.
        static void Watch()
        {
            while (true)
            {
                try { Refresh(); } catch { }
                Thread.Sleep(5000);
            }
        }

        static void Refresh()
        {
            var now = new HashSet<string>();
            foreach (var n in NetworkInterface.GetAllNetworkInterfaces())
            {
                if (n.OperationalStatus != OperationalStatus.Up || !n.SupportsMulticast) continue;
                if (n.NetworkInterfaceType == NetworkInterfaceType.Loopback || n.NetworkInterfaceType == NetworkInterfaceType.Tunnel) continue;
                // Only networks with a router: VPNs and virtual machines would hand out addresses the iPad cannot reach.
                if (!n.GetIPProperties().GatewayAddresses.Any(g => g.Address.AddressFamily == AddressFamily.InterNetwork && !g.Address.Equals(IPAddress.Any))) continue;
                foreach (var a in n.GetIPProperties().UnicastAddresses)
                    if (a.Address.AddressFamily == AddressFamily.InterNetwork) now.Add(a.Address.ToString());
            }
            lock (gate)
                foreach (var gone in open.Keys.Where(k => !now.Contains(k)).ToList()) { open[gone].Close(); open.Remove(gone); }
            foreach (var ip in now)
            {
                lock (gate) if (open.ContainsKey(ip)) continue;
                Socket s = null;
                try
                {
                    var me = IPAddress.Parse(ip);
                    s = new Socket(AddressFamily.InterNetwork, SocketType.Dgram, ProtocolType.Udp);
                    s.SetSocketOption(SocketOptionLevel.Socket, SocketOptionName.ReuseAddress, true); // browsers and Bonjour listen here too
                    s.Bind(new IPEndPoint(IPAddress.Any, 5353));
                    s.SetSocketOption(SocketOptionLevel.IP, SocketOptionName.AddMembership, new MulticastOption(Group.Address, me));
                    s.SetSocketOption(SocketOptionLevel.IP, SocketOptionName.MulticastInterface, me.GetAddressBytes());
                    s.SetSocketOption(SocketOptionLevel.IP, SocketOptionName.MulticastTimeToLive, 255);
                    lock (gate) open[ip] = s;
                    var sock = s; var addr = me;
                    var t = new Thread(delegate() { Listen(sock, addr); }); t.IsBackground = true; t.Start();
                    s.SendTo(Answer(0, null, me, true, false), Group); // tells everyone straight away, replacing an old address
                }
                catch (SocketException) { if (s != null) s.Close(); lock (gate) open.Remove(ip); }
            }
        }

        static void Listen(Socket s, IPAddress me)
        {
            var buf = new byte[9000];
            while (true)
            {
                try
                {
                    EndPoint from = new IPEndPoint(IPAddress.Any, 0);
                    int len = s.ReceiveFrom(buf, ref from);
                    var who = (IPEndPoint)from;
                    if (!SameNetwork(who.Address, me)) continue; // each network gets the address that works on it
                    bool a, other, direct; byte[] question;
                    if (!Asks(buf, len, out a, out other, out direct, out question)) continue;
                    bool legacy = who.Port != 5353; // a plain DNS client: reply to it alone, in ordinary DNS form
                    var reply = Answer(legacy ? (buf[0] << 8) | buf[1] : 0, legacy ? question : null, me, a, other);
                    if (legacy || direct) s.SendTo(reply, who);
                    if (!legacy) s.SendTo(reply, Group);
                }
                catch (ObjectDisposedException) { return; }
                catch (SocketException e)
                {
                    if (e.SocketErrorCode == SocketError.ConnectionReset || e.SocketErrorCode == SocketError.MessageSize) continue;
                    lock (gate) { string k = me.ToString(); Socket cur; if (open.TryGetValue(k, out cur) && cur == s) open.Remove(k); }
                    s.Close(); return; // Watch opens it again
                }
                catch (Exception) { } // a malformed packet from someone else is not our problem
            }
        }

        static bool SameNetwork(IPAddress who, IPAddress me)
        {
            foreach (var n in NetworkInterface.GetAllNetworkInterfaces())
                foreach (var u in n.GetIPProperties().UnicastAddresses)
                    if (u.Address.Equals(me))
                    {
                        byte[] m = u.IPv4Mask.GetAddressBytes(), x = who.GetAddressBytes(), y = me.GetAddressBytes();
                        for (int i = 0; i < 4; i++) if ((x[i] & m[i]) != (y[i] & m[i])) return false;
                        return true;
                    }
            return false;
        }

        /// Reads a DNS question packet. `a`: wants the IPv4 address. `other`: wants something about the name we do not have.
        public static bool Asks(byte[] d, int len, out bool a, out bool other, out bool direct, out byte[] question)
        {
            a = other = direct = false; question = null;
            if (len < 12 || (d[2] & 0x80) != 0) return false; // answers from others
            int count = (d[4] << 8) | d[5], at = 12;
            for (int i = 0; i < count; i++)
            {
                int start = at; string name = Name(d, len, ref at);
                if (name == null || at + 4 > len) break;
                int type = (d[at] << 8) | d[at + 1], cls = (d[at + 2] << 8) | d[at + 3]; at += 4;
                if (!name.Equals(Host, StringComparison.OrdinalIgnoreCase) || ((cls & 0x7FFF) != 1 && (cls & 0x7FFF) != 255)) continue;
                if (type == 1 || type == 255) a = true; else other = true;
                if ((cls & 0x8000) != 0) direct = true;
                if (question == null) { question = Encode(Host).Concat(new byte[] { (byte)(type >> 8), (byte)type, 0, 1 }).ToArray(); }
            }
            return a || other;
        }

        static string Name(byte[] d, int len, ref int at)
        {
            var parts = new List<string>(); int p = at, jumps = 0; bool jumped = false;
            while (p < len)
            {
                int n = d[p];
                if (n == 0) { if (!jumped) at = p + 1; return string.Join(".", parts); }
                if ((n & 0xC0) == 0xC0)
                {
                    if (p + 1 >= len || ++jumps > 10) return null;
                    if (!jumped) at = p + 2;
                    jumped = true; p = ((n & 0x3F) << 8) | d[p + 1]; continue;
                }
                if (n > 63 || p + 1 + n > len) return null;
                parts.Add(Encoding.ASCII.GetString(d, p + 1, n)); p += n + 1;
            }
            return null;
        }

        static byte[] Encode(string name)
        {
            var m = new MemoryStream();
            foreach (var p in name.Split('.')) { m.WriteByte((byte)p.Length); m.Write(Encoding.ASCII.GetBytes(p), 0, p.Length); }
            m.WriteByte(0); return m.ToArray();
        }

        /// Our IPv4 address, plus a note (NSEC) that there is no IPv6 one. Without the note, phones wait for it before loading.
        public static byte[] Answer(int id, byte[] question, IPAddress me, bool a, bool other)
        {
            var m = new MemoryStream(); bool legacy = question != null;
            Action<int> w16 = delegate(int v) { m.WriteByte((byte)(v >> 8)); m.WriteByte((byte)v); };
            var name = Encode(Host); int cls = legacy ? 1 : 0x8001, ttl = legacy ? 10 : 120;
            w16(id); w16(0x8400); w16(legacy ? 1 : 0); w16((a ? 1 : 0) + (other ? 1 : 0)); w16(0); w16(a && !other ? 1 : 0);
            if (legacy) m.Write(question, 0, question.Length);
            if (a)
            {
                m.Write(name, 0, name.Length); w16(1); w16(cls); w16(0); w16(ttl);
                w16(4); m.Write(me.GetAddressBytes(), 0, 4);
            }
            m.Write(name, 0, name.Length); w16(47); w16(cls); w16(0); w16(ttl);
            w16(name.Length + 3); m.Write(name, 0, name.Length); m.WriteByte(0); m.WriteByte(1); m.WriteByte(0x40); // only type 1 (A) exists
            return m.ToArray();
        }
    }
}
