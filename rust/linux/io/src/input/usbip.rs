//! USB/IP client side: the kernel's own `vhci_hcd` through the `usbip` tool.
use anyhow::{Context, Result, bail};
use std::{path::PathBuf, process::Command};

pub struct UsbipDriver {
    tool: PathBuf,
}
const ATTACH: &str = "/sys/devices/platform/vhci_hcd.0/attach";

impl UsbipDriver {
    /// None unless `usbip` is installed, `vhci_hcd` is loaded and this user may attach to it.
    pub fn find() -> Option<Self> {
        let tool = crate::process::find_program("usbip")?;
        let path = std::ffi::CString::new(ATTACH).ok()?;
        // SAFETY: the path is terminated.
        (unsafe { libc::access(path.as_ptr(), libc::W_OK) } == 0).then_some(Self { tool })
    }
    fn ports() -> Vec<(u32, String)> {
        let mut ports = vec![];
        for index in 0.. {
            let name = if index == 0 {
                "status".to_owned()
            } else {
                format!("status.{index}")
            };
            let Ok(text) = std::fs::read_to_string(format!("/sys/devices/platform/vhci_hcd.0/{name}"))
            else {
                break;
            };
            // hub port sta spd dev sockfd local_busid
            for line in text.lines().skip(1) {
                let fields: Vec<_> = line.split_whitespace().collect();
                if let [_, port, state, .., bus] = fields[..]
                    && state == "006"
                    && let Ok(port) = port.parse()
                {
                    ports.push((port, bus.to_owned()));
                }
            }
        }
        ports
    }
    /// Attaches `busid`, served on 127.0.0.1:`tcp_port`; returns the hub port.
    pub fn attach(&self, tcp_port: u16, busid: &str) -> Result<u32> {
        let before = Self::ports();
        let output = Command::new(&self.tool)
            .args(["--tcp-port", &tcp_port.to_string()])
            .args(["attach", "--remote", "127.0.0.1", "--busid", busid])
            .output()
            .context("running usbip")?;
        if !output.status.success() {
            bail!(
                "usbip could not attach the device: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
        for _ in 0..100 {
            let new = Self::ports()
                .into_iter()
                .find(|(port, _)| !before.iter().any(|(old, _)| old == port));
            if let Some((port, _)) = new {
                return Ok(port);
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        bail!("the attached USB device did not appear")
    }
    pub fn detach(&self, port: u32, _tcp_port: u16, _busid: &str) -> Result<()> {
        let output = Command::new(&self.tool)
            .args(["detach", "--port", &port.to_string()])
            .output()
            .context("running usbip")?;
        if output.status.success() || !Self::ports().iter().any(|(up, _)| *up == port) {
            return Ok(());
        }
        bail!(
            "usbip could not detach port {port}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )
    }
    /// The kernel does not attach a device again by itself.
    pub fn stop(&self, _tcp_port: u16, _busid: &str) -> Result<()> {
        Ok(())
    }
    /// Whether the connection from `peer` to the USB/IP server at `server` is the driver's: here
    /// that of the `usbip` tool root runs, which hands its socket to the kernel. Any process on
    /// the PC could reach a loopback port first.
    pub fn connected(peer: std::net::SocketAddr, server: std::net::SocketAddr) -> Result<bool> {
        let (std::net::SocketAddr::V4(peer), std::net::SocketAddr::V4(server)) = (peer, server)
        else {
            bail!("the USB/IP server listens on IPv4 only, not {server} from {peer}");
        };
        let Some(owner) = crate::net::tcp_owner(peer, server)? else {
            tracing::warn!(%peer, "no TCP connection from this peer to the USB/IP server");
            return Ok(false);
        };
        let tool = crate::process::find_program("usbip").and_then(|p| p.canonicalize().ok());
        let image = crate::process::image_path(owner).map(PathBuf::from);
        Ok(tool.is_some() && image == tool)
    }
}
pub fn invalidate_usbip_cache() {}
