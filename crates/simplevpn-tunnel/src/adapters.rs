use std::net::Ipv4Addr;

#[derive(Debug, Clone)]
pub(crate) struct AdapterInfo {
    pub if_index: u32,
    pub friendly_name: String,
    pub description: String,
    pub is_up: bool,
    pub is_loopback: bool,
    pub gateways: Vec<Ipv4Addr>,
}

pub(crate) fn is_tunnel_adapter(adapter: &AdapterInfo, adapter_name: &str) -> bool {
    let target = adapter_name.to_ascii_lowercase();
    let name_lower = adapter.friendly_name.to_ascii_lowercase();
    let desc_lower = adapter.description.to_ascii_lowercase();
    name_lower == target
        || name_lower.contains(&target)
        || desc_lower.contains(&target)
        || desc_lower.contains("wintun")
        || name_lower.contains("pr4davpn")
        || desc_lower.contains("pr4davpn")
}

pub(crate) fn find_wintun_if_index(adapters: &[AdapterInfo], adapter_name: &str) -> Option<u32> {
    let target = adapter_name.to_ascii_lowercase();
    adapters
        .iter()
        .find(|a| {
            a.friendly_name.eq_ignore_ascii_case(adapter_name)
                || a.description.to_ascii_lowercase().contains(&target)
        })
        .map(|a| a.if_index)
}

pub(crate) fn find_physical_gateway(
    adapters: &[AdapterInfo],
    adapter_name: &str,
) -> Option<(Ipv4Addr, u32)> {
    for adapter in adapters {
        if !adapter.is_up || adapter.is_loopback || is_tunnel_adapter(adapter, adapter_name) {
            continue;
        }
        for &gw in &adapter.gateways {
            if !gw.is_unspecified() && !gw.is_loopback() {
                return Some((gw, adapter.if_index));
            }
        }
    }
    None
}

pub(crate) fn active_physical_if_indices(adapters: &[AdapterInfo], adapter_name: &str) -> Vec<u32> {
    adapters
        .iter()
        .filter(|a| a.is_up && !a.is_loopback && !is_tunnel_adapter(a, adapter_name))
        .map(|a| a.if_index)
        .collect()
}

#[cfg(windows)]
pub(crate) fn enumerate_adapters() -> Vec<AdapterInfo> {
    use windows_sys::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_SUCCESS};
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GAA_FLAG_INCLUDE_GATEWAYS, GetAdaptersAddresses, IP_ADAPTER_ADDRESSES_LH,
    };
    use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows_sys::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};

    const IF_TYPE_SOFTWARE_LOOPBACK: u32 = 24;

    unsafe fn pwstr_to_string(ptr: *const u16) -> String {
        if ptr.is_null() {
            return String::new();
        }
        let mut len = 0usize;
        while unsafe { *ptr.add(len) } != 0 {
            len += 1;
        }
        String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(ptr, len) })
    }

    let mut size: u32 = 16 * 1024;
    let mut buffer = vec![0u8; size as usize];

    for _ in 0..4 {
        let res = unsafe {
            GetAdaptersAddresses(
                AF_INET as u32,
                GAA_FLAG_INCLUDE_GATEWAYS,
                std::ptr::null(),
                buffer.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>(),
                &mut size,
            )
        };
        if res == ERROR_BUFFER_OVERFLOW {
            buffer.resize(size as usize, 0);
            continue;
        }
        if res != ERROR_SUCCESS {
            return Vec::new();
        }

        let mut list = Vec::new();
        let mut cur = buffer.as_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        while !cur.is_null() {
            let item = unsafe { &*cur };
            let if_index = unsafe { item.Anonymous1.Anonymous.IfIndex };
            let friendly_name = unsafe { pwstr_to_string(item.FriendlyName) };
            let description = unsafe { pwstr_to_string(item.Description) };
            let is_up = item.OperStatus == IfOperStatusUp;
            let is_loopback = item.IfType == IF_TYPE_SOFTWARE_LOOPBACK;

            let mut gateways = Vec::new();
            let mut gw_ptr = item.FirstGatewayAddress;
            while !gw_ptr.is_null() {
                let gw = unsafe { &*gw_ptr };
                if !gw.Address.lpSockaddr.is_null() {
                    let sa = unsafe { &*gw.Address.lpSockaddr };
                    if sa.sa_family == AF_INET {
                        let sa_in = unsafe { &*gw.Address.lpSockaddr.cast::<SOCKADDR_IN>() };
                        let b = unsafe { sa_in.sin_addr.S_un.S_un_b };
                        gateways.push(Ipv4Addr::new(b.s_b1, b.s_b2, b.s_b3, b.s_b4));
                    }
                }
                gw_ptr = gw.Next;
            }

            list.push(AdapterInfo {
                if_index,
                friendly_name,
                description,
                is_up,
                is_loopback,
                gateways,
            });

            cur = item.Next;
        }
        return list;
    }

    Vec::new()
}

#[cfg(not(windows))]
pub(crate) fn enumerate_adapters() -> Vec<AdapterInfo> {
    Vec::new()
}
