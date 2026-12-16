// Windows shared-mode capture, using the OS audio engine; no driver or package install.
// API reference: https://learn.microsoft.com/windows/win32/coreaudio/loopback-recording
using System;
using System.IO;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Threading;
using System.Collections.Generic;

namespace ScreenAudio {
    [ComImport, Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")] class Enumerator { }
    [ComImport, Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IDevices {
        void EnumAudioEndpoints(int flow, uint mask, out IntPtr devices);
        void GetDefaultAudioEndpoint(int flow, int role, out IDevice device);
    }
    [ComImport, Guid("D666063F-1587-4E43-81F1-B948E807363F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IDevice {
        void Activate(ref Guid iid, uint context, IntPtr parameters, [MarshalAs(UnmanagedType.IUnknown)] out object service);
    }
    [ComImport, Guid("1CB9AD4C-DBFA-4C32-B178-C2F568A703B2"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IClient {
        void Initialize(int mode, uint flags, long duration, long periodicity, IntPtr format, IntPtr session);
        void GetBufferSize(out uint frames);
        void GetStreamLatency(out long latency);
        void GetCurrentPadding(out uint frames);
        [PreserveSig] int IsFormatSupported(int mode, IntPtr format, out IntPtr closest);
        void GetMixFormat(out IntPtr format);
        void GetDevicePeriod(out long normal, out long minimum);
        void Start();
        void Stop();
        void Reset();
        void SetEventHandle(IntPtr handle);
        void GetService(ref Guid iid, [MarshalAs(UnmanagedType.IUnknown)] out object service);
    }
    [ComImport, Guid("C8ADBD64-E71E-48A0-A4DE-185C395CD317"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IPackets {
        void GetBuffer(out IntPtr data, out uint frames, out uint flags, out ulong position, out ulong qpc);
        void ReleaseBuffer(uint frames);
        void GetNextPacketSize(out uint frames);
    }
    sealed class Endpoint : IDisposable {
        IDevices devices;
        IDevice device;
        IClient client;
        IPackets packets;
        BinaryWriter writer;
        long framesWritten;
        bool started;
        readonly byte[] zeros = new byte[8192];
        public Endpoint(bool loopback, string path) {
            try {
                devices = (IDevices)new Enumerator();
                devices.GetDefaultAudioEndpoint(loopback ? 0 : 1, 0, out device);
                Guid iid = typeof(IClient).GUID;
                object service;
                device.Activate(ref iid, 23, IntPtr.Zero, out service);
                client = (IClient)service;
                // PCM16 stereo 48 kHz, with Windows format/channel conversion.
                IntPtr format = Marshal.AllocHGlobal(18);
                try {
                    byte[] wave = new byte[18];
                    using (var stream = new MemoryStream(wave)) using (var w = new BinaryWriter(stream)) {
                        w.Write((ushort)1); w.Write((ushort)2); w.Write(48000); w.Write(192000);
                        w.Write((ushort)4); w.Write((ushort)16); w.Write((ushort)0);
                    }
                    Marshal.Copy(wave, 0, format, wave.Length);
                    client.Initialize(0, 0x88000000U | (loopback ? 0x20000U : 0U), 1000000, 0, format, IntPtr.Zero);
                } finally { Marshal.FreeHGlobal(format); }
                iid = typeof(IPackets).GUID;
                client.GetService(ref iid, out service);
                packets = (IPackets)service;
                writer = new BinaryWriter(new FileStream(path, FileMode.CreateNew, FileAccess.Write, FileShare.Read));
                writer.Write(System.Text.Encoding.ASCII.GetBytes("RIFF")); writer.Write(0);
                writer.Write(System.Text.Encoding.ASCII.GetBytes("WAVEfmt ")); writer.Write(16);
                writer.Write((ushort)1); writer.Write((ushort)2); writer.Write(48000); writer.Write(192000);
                writer.Write((ushort)4); writer.Write((ushort)16);
                writer.Write(System.Text.Encoding.ASCII.GetBytes("data")); writer.Write(0);
            } catch { Dispose(); throw; }
        }
        public void Start() { client.Start(); started = true; }
        void Pad(long target) {
            if (target * 4 > UInt32.MaxValue - 44) throw new IOException("Audio WAV exceeds 4 GB; stop sooner.");
            while (framesWritten < target) {
                int count = (int)Math.Min(zeros.Length / 4, target - framesWritten);
                writer.Write(zeros, 0, count * 4); framesWritten += count;
            }
        }
        public void Drain(double epoch) {
            uint count;
            packets.GetNextPacketSize(out count);
            while (count != 0) {
                IntPtr data; uint frames, flags; ulong position, qpc;
                packets.GetBuffer(out data, out frames, out flags, out position, out qpc);
                try {
                    // Packet QPC timestamps are in 100 ns units. Preserve quiet loopback gaps.
                    long target = Math.Max(0, (long)Math.Round((qpc / 10000000.0 - epoch) * 48000));
                    if ((flags & 4) == 0 && target > framesWritten + 480) Pad(target);
                    if ((flags & 2) != 0) Pad(framesWritten + frames);
                    else {
                        if ((framesWritten + frames) * 4 > UInt32.MaxValue - 44)
                            throw new IOException("Audio WAV exceeds 4 GB; stop sooner.");
                        byte[] bytes = new byte[checked((int)frames * 4)];
                        Marshal.Copy(data, bytes, 0, bytes.Length);
                        writer.Write(bytes); framesWritten += frames;
                    }
                } finally { packets.ReleaseBuffer(frames); }
                packets.GetNextPacketSize(out count);
            }
        }
        public void Finish(double seconds) { Pad((long)Math.Ceiling(seconds * 48000)); }
        public void Dispose() {
            try { if (started) client.Stop(); }
            finally {
                if (writer != null) {
                    long size = writer.BaseStream.Length;
                    writer.Seek(4, SeekOrigin.Begin); writer.Write((uint)(size - 8));
                    writer.Seek(40, SeekOrigin.Begin); writer.Write((uint)(size - 44));
                    writer.Dispose(); writer = null;
                }
                if (packets != null) { Marshal.ReleaseComObject(packets); packets = null; }
                if (client != null) { Marshal.ReleaseComObject(client); client = null; }
                if (device != null) { Marshal.ReleaseComObject(device); device = null; }
                if (devices != null) { Marshal.ReleaseComObject(devices); devices = null; }
            }
        }
    }
    public static class Capture {
        static double Now() { return Stopwatch.GetTimestamp() / (double)Stopwatch.Frequency; }
        public static void Run(string work, string mode, int ownerId, double duration) {
            var endpoints = new List<Endpoint>();
            using (var owner = Process.GetProcessById(ownerId)) {
                try {
                    if (mode == "system" || mode == "both") endpoints.Add(new Endpoint(true, Path.Combine(work, "system.wav")));
                    if (mode == "microphone" || mode == "both") endpoints.Add(new Endpoint(false, Path.Combine(work, "microphone.wav")));
                    File.WriteAllText(Path.Combine(work, "ready"), "ready");
                    double waiting = Now();
                    while (!File.Exists(Path.Combine(work, "start"))) {
                        if (owner.HasExited || File.Exists(Path.Combine(work, "stop")) || Now() - waiting > 30) return;
                        Thread.Sleep(5);
                    }
                    double epoch = Now();
                    foreach (var endpoint in endpoints) endpoint.Start();
                    while (!owner.HasExited && !File.Exists(Path.Combine(work, "stop")) && (duration <= 0 || Now() - epoch < duration)) {
                        foreach (var endpoint in endpoints) endpoint.Drain(epoch);
                        Thread.Sleep(5);
                    }
                    foreach (var endpoint in endpoints) { endpoint.Drain(epoch); endpoint.Finish(Now() - epoch); }
                } finally { foreach (var endpoint in endpoints) endpoint.Dispose(); }
            }
        }
    }
}
