use std::net::Ipv4Addr;
use std::process::Command;
use std::sync::Mutex;
use std::time::Duration;

use tracing::{info, warn};

use crate::adapters::{
    active_physical_if_indices, enumerate_adapters, find_physical_gateway, find_wintun_if_index,
};
use crate::error::TunnelError;

#[derive(Debug, Clone)]
struct InstalledRoute {
    dest: String,
    mask: String,
    gateway: String,
}

#[derive(Debug)]
struct RouteState {
    installed_routes: Vec<InstalledRoute>,
    disabled_ipv6_if_indices: Vec<u32>,
}

pub struct RouteManager {
    adapter_name: String,
    state: Mutex<RouteState>,
}

impl RouteManager {
    pub fn new(adapter_name: impl Into<String>) -> Self {
        Self {
            adapter_name: adapter_name.into(),
            state: Mutex::new(RouteState {
                installed_routes: Vec::new(),
                disabled_ipv6_if_indices: Vec::new(),
            }),
        }
    }

    pub fn active_route_count(&self) -> usize {
        self.state
            .lock()
            .map(|s| s.installed_routes.len())
            .unwrap_or(0)
    }

    pub fn configure_interface(
        &self,
        ip: Ipv4Addr,
        mask: Ipv4Addr,
        mtu: u32,
    ) -> Result<(), TunnelError> {
        let mut configured = false;
        let ip_str = ip.to_string();
        let mask_str = mask.to_string();

        // Wait up to ~3 seconds for Wintun adapter to register in the Windows stack.
        for _ in 0..15 {
            let status = run_hidden(
                "netsh",
                &[
                    "interface",
                    "ip",
                    "set",
                    "address",
                    &format!("name=\"{}\"", self.adapter_name),
                    "static",
                    &ip_str,
                    &mask_str,
                    "none",
                ],
            );
            if status.is_ok_and(|(code, _, _)| code == 0) {
                configured = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }

        if !configured {
            return Err(TunnelError::Routing(format!(
                "failed to configure IP {ip_str}/{mask_str} on adapter '{}'",
                self.adapter_name
            )));
        }

        let mtu_arg = format!("mtu={mtu}");
        let name_arg = format!("name=\"{}\"", self.adapter_name);

        let _ = run_hidden(
            "netsh",
            &[
                "interface",
                "ipv4",
                "set",
                "subinterface",
                &format!("\"{}\"", self.adapter_name),
                &mtu_arg,
                "store=active",
            ],
        );
        let _ = run_hidden(
            "netsh",
            &[
                "interface",
                "ip",
                "set",
                "dns",
                &name_arg,
                "static",
                "1.1.1.1",
                "validate=no",
            ],
        );
        let _ = run_hidden(
            "netsh",
            &[
                "interface",
                "ip",
                "add",
                "dns",
                &name_arg,
                "8.8.8.8",
                "index=2",
                "validate=no",
            ],
        );

        Ok(())
    }

    pub fn install_full_tunnel(&self, server_ip: Ipv4Addr, assigned_ip: Ipv4Addr) {
        self.clear_routes();

        let adapters = enumerate_adapters();
        let wintun_if = find_wintun_if_index(&adapters, &self.adapter_name);
        let physical_gw = find_physical_gateway(&adapters, &self.adapter_name);

        info!(
            wintun_if = ?wintun_if,
            physical_gw = ?physical_gw,
            "installing full tunnel routes"
        );

        // 1. Host route /32 for the relay endpoint via physical gateway (loop prevention)
        if let Some((gw_ip, phys_if)) = physical_gw {
            self.install_route(
                &server_ip.to_string(),
                "255.255.255.255",
                &gw_ip.to_string(),
                1,
                Some(phys_if),
            );
        }

        // 2. Dual /1 routes trick: 0.0.0.0/1 and 128.0.0.0/1 via Wintun
        let wintun_gw = assigned_ip.to_string();
        self.install_route("0.0.0.0", "128.0.0.0", &wintun_gw, 1, wintun_if);
        self.install_route("128.0.0.0", "128.0.0.0", &wintun_gw, 1, wintun_if);

        // 3. IPv6 leak protection: unbind ms_tcpip6 on active physical adapters by numeric ifIndex
        for if_idx in active_physical_if_indices(&adapters, &self.adapter_name) {
            let cmd = format!(
                "Get-NetAdapter -InterfaceIndex {if_idx} | Disable-NetAdapterBinding -ComponentID ms_tcpip6 -Confirm:$false -ErrorAction Stop"
            );
            match run_hidden(
                "powershell",
                &["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &cmd],
            ) {
                Ok((0, _, _)) => {
                    if let Ok(mut guard) = self.state.lock()
                        && !guard.disabled_ipv6_if_indices.contains(&if_idx)
                    {
                        guard.disabled_ipv6_if_indices.push(if_idx);
                    }
                    info!(
                        if_index = if_idx,
                        "IPv6 leak guard enabled (ms_tcpip6 unbound)"
                    );
                }
                Ok((_, _, stderr)) => {
                    warn!(if_index = if_idx, err = %stderr.trim(), "failed to disable ms_tcpip6");
                }
                Err(err) => {
                    warn!(if_index = if_idx, %err, "failed to invoke powershell for IPv6 guard");
                }
            }
        }
    }

    pub fn install_cidr(&self, cidr: &str, gateway_ip: Ipv4Addr) {
        let Some((ip, prefix_str)) = cidr.split_once('/') else {
            return;
        };
        let Ok(prefix) = prefix_str.parse::<u32>() else {
            return;
        };
        if prefix > 32 {
            return;
        }
        let mask = prefix_to_mask(prefix);
        let adapters = enumerate_adapters();
        let wintun_if = find_wintun_if_index(&adapters, &self.adapter_name);

        self.install_route(ip, &mask.to_string(), &gateway_ip.to_string(), 1, wintun_if);
    }

    fn install_route(
        &self,
        dest: &str,
        mask: &str,
        gateway: &str,
        metric: u32,
        if_index: Option<u32>,
    ) {
        let metric_str = metric.to_string();
        let mut args = vec!["add", dest, "mask", mask, gateway, "metric", &metric_str];
        let if_str;
        if let Some(idx) = if_index
            && idx > 0
        {
            if_str = idx.to_string();
            args.push("IF");
            args.push(&if_str);
        }

        match run_hidden("route", &args) {
            Ok((0, _, _)) => {
                if let Ok(mut guard) = self.state.lock() {
                    guard.installed_routes.push(InstalledRoute {
                        dest: dest.to_string(),
                        mask: mask.to_string(),
                        gateway: gateway.to_string(),
                    });
                }
                info!(dest, mask, gateway, if_index = ?if_index, "installed IPv4 route");
            }
            Ok((_, _, stderr)) => {
                warn!(dest, mask, err = %stderr.trim(), "route add failed");
            }
            Err(err) => {
                warn!(dest, mask, %err, "failed to execute route add");
            }
        }
    }

    pub fn clear_routes(&self) {
        let (routes, if_indices) = {
            let Ok(mut guard) = self.state.lock() else {
                return;
            };
            (
                std::mem::take(&mut guard.installed_routes),
                std::mem::take(&mut guard.disabled_ipv6_if_indices),
            )
        };

        for if_idx in if_indices {
            let cmd = format!(
                "Get-NetAdapter -InterfaceIndex {if_idx} | Enable-NetAdapterBinding -ComponentID ms_tcpip6 -Confirm:$false -ErrorAction SilentlyContinue"
            );
            let _ = run_hidden(
                "powershell",
                &["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &cmd],
            );
            info!(if_index = if_idx, "restored IPv6 binding (ms_tcpip6)");
        }

        for r in routes {
            let _ = run_hidden("route", &["delete", &r.dest, "mask", &r.mask, &r.gateway]);
        }
    }
}

impl Drop for RouteManager {
    fn drop(&mut self) {
        self.clear_routes();
    }
}

fn prefix_to_mask(prefix: u32) -> Ipv4Addr {
    let mask = if prefix == 0 {
        0u32
    } else {
        u32::MAX << (32 - prefix)
    };
    Ipv4Addr::from(mask)
}

fn run_hidden(program: &str, args: &[&str]) -> std::io::Result<(i32, String, String)> {
    let mut cmd = Command::new(program);
    cmd.args(args);

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let output = cmd.output()?;
    Ok((
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    ))
}
