# pr4daVPN 🛡️⚡

> **Next-Generation Gaming Ping Booster & Anti-Censorship Bypass VPN**  
> Engineered with Go, .NET 9 (WPF), Wintun driver, and ChaCha20-Poly1305 encryption.

[![Platform - Windows](https://img.shields.io/badge/Platform-Windows%2010%20%7C%2011-blue.svg?logo=windows)](https://microsoft.com/windows)
[![Server - Linux](https://img.shields.io/badge/Server-Linux%20x86__64-orange.svg?logo=linux)](https://ubuntu.com)
[![Runtime - .NET 9](https://img.shields.io/badge/.NET-9.0-purple.svg?logo=dotnet)](https://dotnet.microsoft.com)
[![Relay - Go](https://img.shields.io/badge/Go-1.22+-00ADD8.svg?logo=go)](https://go.dev)
[![License - MIT](https://img.shields.io/badge/License-MIT-green.svg)](LICENSE)

---

## 📖 Overview

**pr4daVPN** is a modern, lightweight, dual-mode VPN and network optimization tool designed specifically for gamers and power users in restricted network environments. 

Traditional VPNs force 100% of your computer's internet traffic through an overseas server, causing high latency, bandwidth hogging, and lagging voice chats. **pr4daVPN** solves this by offering two purpose-built modes:

1. **🌐 Full VPN (Anti-Censorship / Unblock Mode):**
   - Routes 100% of network traffic (`0.0.0.0/0`) through an encrypted overseas relay.
   - Completely bypasses ISP-level DNS poisoning, IP blacklists, and Deep Packet Inspection (DPI / SNI blocking).
   - Designed to seamlessly unblock **Roblox International**, **Steam Store & Community**, **Medium**, and censored web services.

2. **🎯 Custom App Selector (Gaming Split-Tunnel Mode):**
   - Allows users to pick any target executable (`.exe`) or game (e.g. **VALORANT**, **PUBG**, **Apex Legends**).
   - Only network packets belonging to the selected application are encrypted and routed through the low-latency relay.
   - Web browsing, YouTube, Discord, and file downloads continue running directly over your domestic ISP at full speed.

3. **👑 In-App Admin Management Dashboard:**
   - Role-based authentication using **Access Keys**.
   - Admins who log in with their **Admin Master Key** unlock a dedicated in-app management tab to create keys, copy invite codes for friends, view real-time data usage, and revoke/enable access with 1 click.
   - Regular users only see the streamlined connection dashboard.

---

## 🏗️ Architecture

```
+-----------------------------------------------------------------------------------------+
|                                    CLIENT (WINDOWS)                                     |
|                                                                                         |
|   +---------------------------------------------------------------------------------+   |
|   |                       Modern WPF Desktop UI (Pr4daVPN.App)                      |   |
|   |   - Dark Cyberpunk Theme with real-time Ping/Throughput Graph                   |   |
|   |   - Mode Switcher: [ Full VPN (Unblock) ] <---> [ Custom App Selector ]         |   |
|   |   - Role-Based View: Regular Mode vs [ 👑 Admin Management Dashboard ]          |   |
|   +----------------------------------------+----------------------------------------+   |
|                                            | Named Pipe IPC (\pipe\pr4daVPN)            |
|   +----------------------------------------v----------------------------------------+   |
|   |                   Windows Core Service (Pr4daVPN.Service)                       |   |
|   |   - Wintun Virtual Adapter Driver (pr4daVPN)                                    |   |
|   |   - Dynamic IP Helper Route Manager (0.0.0.0/0 or selective CIDRs)             |   |
|   |   - Process Watcher & ETW Application Filter                                    |   |
|   |   - ChaCha20-Poly1305 UDP Tunnel Engine                                         |   |
|   +----------------------------------------+----------------------------------------+   |
+--------------------------------------------|--------------------------------------------+
                                             |
                                             | Encrypted UDP (Port 51820)
                                             | Stealth Anti-DPI Protocol
                                             v
+-----------------------------------------------------------------------------------------+
|                               RELAY SERVER (LINUX VPS - GO)                             |
|                                                                                         |
|   +---------------------------------------------------------------------------------+   |
|   |                             pr4da-relay Daemon                                  |   |
|   |   - UDP Tunnel Listener (:51820) & Session State Router                         |   |
|   |   - Linux Virtual TUN Interface (pr4da0 - 10.77.0.1/24)                         |   |
|   |   - Automated iptables NAT Masquerading                                         |   |
|   |   - Admin REST Management API (:51821) with Bearer Token Authorization          |   |
|   |   - JSON-backed Access Key Database (keys.json)                                 |   |
|   +---------------------------------------------------------------------------------+   |
+-----------------------------------------------------------------------------------------+
```

---

## 🚀 Key Features

- **⚡ Zero Overhead:** Powered by Go for the server and C# .NET 9 with AOT-friendly structures for the client.
- **🛡️ Military-Grade Confidentiality:** ChaCha20-Poly1305 authenticated encryption guarantees no eavesdropping or packet tampering.
- **🔌 Official Wintun Integration:** Employs WireGuard's high-speed Wintun ring-buffer driver for ultra-low latency and maximum throughput.
- **👥 Seamless Key Sharing:** No complicated username/passwords. Share a single string `pr4da-live-xxxx` with a friend to grant access.
- **🛑 Real-Time Revocation:** Revoke access instantly from your Admin UI with 1 click; the target device is immediately disconnected.

---

## 📚 Technical Documentation

Explore the comprehensive technical guides in [`docs/`](docs/):

- 🏛️ [**Architecture & Protocol Design**](docs/ARCHITECTURE.md) - Deep-dive into packet layouts, crypto handshake, and routing mechanics.
- 📡 [**Admin REST API Specification**](docs/API.md) - Detailed HTTP endpoints, schema contracts, and authentication gates.
- 🐧 [**Server Deployment Guide**](docs/DEPLOYMENT.md) - Step-by-step VPS setup, systemd configuration, firewall rules, and kernel tuning.
- 🧪 [**Testing & Quality Assurance Guide**](docs/TESTING.md) - Comprehensive verification suites, unit tests, and integration test cases.

---

## 🛠️ Quick Start

### 1. Requirements
- **Client:** Windows 10 (1903+) or Windows 11 (x64), .NET 9 Runtime.
- **Relay Server:** Linux VPS (Ubuntu 22.04 / 24.04 recommended), 1 vCPU, 512MB RAM, public IPv4.

### 2. Running the Client
1. Launch `Pr4daVPN.App.exe`.
2. Enter your **Access Key**:
   - If you enter the **Admin Master Key**, the **[ 👑 Quản Trị ]** tab will unlock automatically.
   - If you enter a **Regular User Key**, you will be directed straight to the connection screen.
3. Choose your mode:
   - Click **Full VPN** to unblock international Roblox or blocked websites.
   - Or click **Custom App** and browse for your game's `.exe` file.
4. Press **CONNECT**.

---

## 📄 License

This project is licensed under the MIT License - see the [LICENSE](LICENSE) file for details.
