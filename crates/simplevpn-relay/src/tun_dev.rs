#[cfg(target_os = "linux")]
mod linux {
    use std::ffi::CString;
    use std::fs::{File, OpenOptions};
    use std::io::{self, Read, Write};
    use std::os::fd::AsRawFd;
    use std::process::Command;

    const DEFAULT_MTU: u32 = 1400;
    const IFF_TUN: libc::c_short = 0x0001;
    const IFF_NO_PI: libc::c_short = 0x1000;
    const TUNSETIFF: libc::c_ulong = 0x4004_54ca;

    #[repr(C)]
    struct IfReq {
        ifr_name: [u8; libc::IFNAMSIZ],
        ifr_flags: libc::c_short,
        _pad: [u8; 22],
    }

    pub struct TunDevice {
        file: File,
        name: String,
        mtu: u32,
    }

    impl TunDevice {
        pub fn open(name: &str, subnet: &str) -> io::Result<Self> {
            let file = OpenOptions::new()
                .read(true)
                .write(true)
                .open("/dev/net/tun")?;

            let mut req = IfReq {
                ifr_name: [0u8; libc::IFNAMSIZ],
                ifr_flags: IFF_TUN | IFF_NO_PI,
                _pad: [0u8; 22],
            };
            let name_bytes = name.as_bytes();
            let copy_len = name_bytes.len().min(libc::IFNAMSIZ - 1);
            req.ifr_name[..copy_len].copy_from_slice(&name_bytes[..copy_len]);

            let rc = unsafe { libc::ioctl(file.as_raw_fd(), TUNSETIFF as _, &mut req) };
            if rc < 0 {
                return Err(io::Error::last_os_error());
            }

            let nul_pos = req
                .ifr_name
                .iter()
                .position(|&b| b == 0)
                .unwrap_or(libc::IFNAMSIZ);
            let actual_name = CString::new(&req.ifr_name[..nul_pos])
                .map(|c| c.to_string_lossy().into_owned())
                .unwrap_or_else(|_| name.to_string());

            let dev = Self {
                file,
                name: actual_name,
                mtu: DEFAULT_MTU,
            };
            dev.configure(subnet)?;
            Ok(dev)
        }

        fn configure(&self, subnet: &str) -> io::Result<()> {
            let mtu_str = self.mtu.to_string();
            let link_out = Command::new("ip")
                .args(["link", "set", "dev", &self.name, "up", "mtu", &mtu_str])
                .output()?;
            if !link_out.status.success() {
                return Err(io::Error::other(format!(
                    "ip link set failed: {}",
                    String::from_utf8_lossy(&link_out.stderr)
                )));
            }

            if !subnet.is_empty() {
                let addr_out = Command::new("ip")
                    .args(["addr", "add", subnet, "dev", &self.name])
                    .output()?;
                if !addr_out.status.success() {
                    let stderr = String::from_utf8_lossy(&addr_out.stderr);
                    if !stderr.contains("File exists") {
                        return Err(io::Error::other(format!("ip addr add failed: {stderr}")));
                    }
                }
            }
            Ok(())
        }

        pub fn try_clone(&self) -> io::Result<Self> {
            Ok(Self {
                file: self.file.try_clone()?,
                name: self.name.clone(),
                mtu: self.mtu,
            })
        }

        pub fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let mut pfd = libc::pollfd {
                fd: self.file.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            let rc = unsafe { libc::poll(&mut pfd, 1, 250) };
            if rc < 0 {
                return Err(io::Error::last_os_error());
            }
            if rc == 0 {
                return Err(io::Error::new(io::ErrorKind::TimedOut, "tun poll timeout"));
            }
            self.file.read(buf)
        }

        pub fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.file.write(buf)
        }

        pub fn name(&self) -> &str {
            &self.name
        }

        pub fn mtu(&self) -> u32 {
            self.mtu
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod generic {
    use std::io;

    pub struct TunDevice {
        name: String,
    }

    impl TunDevice {
        pub fn open(_name: &str, _subnet: &str) -> io::Result<Self> {
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "TUN interface is only supported natively on Linux (relay daemon)",
            ))
        }

        pub fn try_clone(&self) -> io::Result<Self> {
            Ok(Self {
                name: self.name.clone(),
            })
        }

        pub fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::new(io::ErrorKind::Unsupported, "unsupported"))
        }

        pub fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
            Err(io::Error::new(io::ErrorKind::Unsupported, "unsupported"))
        }

        pub fn name(&self) -> &str {
            &self.name
        }

        pub fn mtu(&self) -> u32 {
            1400
        }
    }
}

#[cfg(target_os = "linux")]
pub use linux::TunDevice;

#[cfg(not(target_os = "linux"))]
pub use generic::TunDevice;
