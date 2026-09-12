# pr4daVPN

<p align="center">
  <a href="https://microsoft.com/windows"><img src="https://img.shields.io/badge/Platform-Windows%2010%20%7C%2011-0078D6.svg?logo=windows&logoColor=white" alt="Platform - Windows"/></a>
  <a href="https://ubuntu.com"><img src="https://img.shields.io/badge/Server-Linux%20x86__64-E95420.svg?logo=linux&logoColor=white" alt="Server - Linux"/></a>
  <a href="https://dotnet.microsoft.com"><img src="https://img.shields.io/badge/.NET-9.0-512BD4.svg?logo=dotnet&logoColor=white" alt="Runtime - .NET 9"/></a>
  <a href="https://go.dev"><img src="https://img.shields.io/badge/Go-1.22+-00ADD8.svg?logo=go&logoColor=white" alt="Relay - Go"/></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-7BB661.svg" alt="License - MIT"/></a>
</p>

<p align="center">
  A lightweight, no-bullshit anti-censorship tunnel built with <b>Go</b>, <b>.NET 9</b>, <b>Wintun</b>, and <b>ChaCha20-Poly1305</b>. Access anywhere, bypass everything.
</p>

---

### A Word From Me: Why Did I Build This Shit?

Look, nobody wakes up and decides to write a virtual network driver and a UDP tunnel from scratch for fun. 

I built this because I was genuinely fed up with how the internet in Vietnam is throttled, censored, and blocked.

If you live here, you know the drill. You try to launch Roblox, browse Steam, read Medium, or access an international service, and you get slapped with *“Connection reset by peer”*. Your local ISP sits in the middle with DPI boxes, sniffing SNI headers, poisoning DNS queries, and dropping your packets at will.

So what are your options? Commercial VPNs. Bloated clients loaded with telemetry, pop-up ads, slow bandwidth throttles, or a \$12/month paywall just to use the connection you already pay for. Worst of all, they hijack your entire operating system. Turn one on, and suddenly your local banking apps lock you out, YouTube buffers to death, and your Discord voice cuts out.

> *“Why the fuck do I have to nuke my entire connection just to access what I want?”*

This isn't a corporate product, and it's definitely not a fake “ping booster.” **pr4daVPN** is a self-hosted, borderless access tunnel. It punches a clean, ChaCha20-encrypted hole through ISP censorship so you and your homies can access anything, anywhere, without restrictions.

No ads. No subscriptions. No bullshit.

---

### Two Dead-Simple Modes

I designed this with zero fluff. You only get two choices, and they do exactly what they say on the tin:

```
┌─────────────────────────────────────────────────────────────────────────┐
│                              THE TWO MODES                              │
├────────────────────────────────────┬────────────────────────────────────┤
│ 1. FULL TUNNEL (UNBLOCK EVERYTHING)│ 2. CUSTOM APP TUNNEL (SELECTIVE)   │
├────────────────────────────────────┼────────────────────────────────────┤
│ Want your entire machine uncensored│ Don't want your whole PC affected? │
│ • Flips a switch, routes 0.0.0.0/0 │ • Pick the exact .exe you want     │
│ • Completely bypasses ISP DPI,     │   (Roblox, Steam, specific browser)│
│   SNI filtering, and DNS poisoning.│ • Only that app's traffic goes     │
│ • Access any blocked website, game,│   through the encrypted tunnel.    │
│   or international service freely. │ • Everything else stays on your    │
│                                    │   normal domestic connection.      │
└────────────────────────────────────┴────────────────────────────────────┘
```

---

### Key Sharing: Built For You and Your Homies

I didn't want to spend 20 minutes in an SSH terminal every time a friend asked me: *"Bro, can you unblock this for me?"*

So I built a full management system right inside the Windows client:
- **My Master Key:** When I paste my Admin Key into the app, it unlocks a private **Admin Dashboard** tab.
- **1-Click Keys for Friends:** I click `Create Key`, type in my friend's name, hit enter, and click `Copy`. I send them the key over Discord or Messenger, they paste it into their app, and boom—they have unrestricted internet.
- **Instant Control:** If someone starts abusing bandwidth or being annoying, I hit `Revoke` on the dashboard, and their tunnel is cut off in under a second.
- **Zero Confusion for Them:** When they open the app, they don't see any server jargon or complex configs. They just get a big button: **CONNECT**.

---

### What I Learned Along the Way

Building a low-level network tunnel from scratch forces you to unlearn high-level web assumptions and stare directly into the raw plumbing of the internet:

- **DPI censorship isn't magic, it's just lazy packet sniffing:** ISPs don't decrypt your traffic. They just inspect the plaintext `ClientHello` during the TLS handshake to read the SNI (Server Name Indication). If they see `roblox.com` or `steampowered.com`, they forge a `TCP RST` packet. Encapsulating raw IP packets inside a ChaCha20-Poly1305 UDP tunnel completely blinds them.
- **The old TAP driver is dead; Wintun is black magic:** Old-school VPNs still rely on the legacy OpenVPN TAP adapter, which context-switches like crazy. WireGuard's Wintun driver operates directly inside kernel ring buffers, processing packets with near zero-copy overhead and fractional millisecond latency.
- **The two-route `/1` trick beats overwriting `0.0.0.0/0`:** If you overwrite the default gateway (`0.0.0.0/0`) and your app crashes, your entire PC loses internet until reboot. By injecting two `/1` routes (`0.0.0.0/1` and `128.0.0.0/1`) with a higher metric, you override all IPv4 traffic without touching the physical gateway. If the tunnel dies, traffic falls back instantly with zero bricked connectivity.
- **ChaCha20 runs circles around AES on consumer PCs:** While modern server CPUs have hardware AES-NI instructions, on varied client hardware ChaCha20-Poly1305 provides blisteringly fast, constant-time software encryption without timing-attack vulnerabilities.
- **IPv6 Leaks bypass your VPN through Happy Eyeballs:** If your ISP provides dual-stack IPv6 (common with VNPT, Viettel, FPT), browsers race IPv4 vs IPv6 via RFC 8305. If you only tunnel IPv4, your browser happily leaks your ISP identity over IPv6. Dynamically unbinding `ms_tcpip6` on active physical adapters during Full Tunnel forces 100% of traffic through the encrypted IPv4 tunnel with zero leaks, and automatically restores it upon disconnect.
- **Windows Console QuickEdit will freeze your daemon if you touch it:** Windows Console Host enters text selection mode when clicked, suspending any thread calling `Console.WriteLine()`. Hooking Win32 `SetConsoleMode` to disable QuickEdit and moving logging to asynchronous background tasks makes the tunnel completely immune to terminal lockups.
- **Process privilege isolation matters:** Running a full GUI app as Administrator is sloppy and dangerous. Splitting the architecture into a Windows Service (LocalSystem for Wintun/IP Helper) and a standard-user WPF app via Named Pipes eliminates annoying UAC prompts and guarantees UI crashes don't bring down active tunnels.
- **Geographic distance != Network latency:** A server in Singapore isn't automatically faster. If your local ISP routes your traffic through Hong Kong transit (NTT) before heading to Singapore, you get hit with a 70ms detour. Direct peering and clean BGP routing dictate real-world performance far more than raw physical distance.

---

### Technical Blueprint

```
[ Client: Windows 10 / 11 ]
   │
   ├─► Desktop UI (WPF / .NET 9)
   │     ├─► Circular glowing connect button with pulse ring
   │     ├─► Role-based access (pr4da-master-* unlocks Admin Panel, pr4da-live-* user mode)
   │     └─► Real-time telemetry (Ping ms, Throughput MB/s, Virtual IP)
   │
   ├─► Background Engine (Pr4daVPN.Service)
   │     ├─► Wintun Ring Buffer Driver (Layer 3 IP interface)
   │     ├─► Dual /1 Route Manager (0.0.0.0/1 & 128.0.0.0/1 via Wintun + host route)
   │     ├─► Dynamic IPv6 Leak Protection (Unbinds ms_tcpip6 on active adapters)
   │     ├─► Console QuickEdit Immunity (Win32 SetConsoleMode anti-freeze)
   │     └─► Process Watcher (Automated executable / socket filtering)
   │
   └─► ChaCha20-Poly1305 Encrypted UDP Stream (Port 51820)
         │
         ▼ (Stealth Anti-DPI Transport)
         │
[ Server: Linux VPS (Go Relay Daemon) ]
   ├─► UDP Packet Multiplexer & Session State Machine
   ├─► Linux Virtual TUN Interface (pr4da0: 10.77.0.1/24)
   ├─► Automated Kernel IP Forwarding & iptables NAT Masquerade
   └─► Admin REST API (Port 51821) with Bearer Token Protection
```

---

### Detailed Technical Guides

For in-depth architectural specifications and deployment manuals, check the documentation in [`docs/`](docs/):

- [**Architecture & Protocol Design**](docs/ARCHITECTURE.md) — Binary packet wire format, sequence-based nonces, Wintun internals, and IPv6 leak prevention.
- [**Admin REST API Reference**](docs/API.md) — Complete endpoint schemas, authentication headers, and JSON contracts.
- [**Server Deployment Guide**](docs/DEPLOYMENT.md) — Automated script walkthrough, Linux sysctl network tuning, systemd setup, and client build pipeline.
- [**Testing & Verification Suite**](docs/TESTING.md) — Test cases, unit testing commands (13/13 passing), and zero-bug acceptance criteria.

---

### Quick Start

#### Requirements
- **Client Workstation:** Windows 10 (1903+) or Windows 11 (x64), .NET 9 Runtime.
- **Relay Server:** Linux VPS (Ubuntu 22.04 / 24.04), 1 vCPU, 512 MB RAM, 1 Public IPv4.

#### Building from Source (1-Click)
Run the automated unified build script to run all tests and publish binaries:
```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\build.ps1
```
Outputs are compiled to `dist/app/` (`Pr4daVPN.App.exe` + `wintun.dll`), `dist/service/`, and `dist/server/`.

#### Connecting in 30 Seconds
1. Run `dist\app\Pr4daVPN.App.exe`.
2. Enter your **Access Key**:
   - Master Key (`pr4da-master-...`) unlocks the full application including the **Admin Management Dashboard**.
   - User Key (`pr4da-live-...`) connects directly in standard user mode.
3. Select your mode:
   - Click **Full Tunnel** (`Toàn Bộ Máy`) to unblock everything with zero IPv6 leaks.
   - Click **Custom App** (`Chỉ Ứng Dụng Đã Chọn`) and select the specific app's `.exe` file to route only that app.
4. Click **CONNECT** (`KẾT NỐI BẢO MẬT`).

---

### License

This project is licensed under the [MIT License](LICENSE).
