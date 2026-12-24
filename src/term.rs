//! 终端辅助：termios（CFMakeraw + VMIN/VTIME 轮询）+ 窗口大小。

use std::fs::File;
use std::io::Read as _;
use std::os::fd::AsRawFd;
use std::time::Duration;

pub struct RawMode {
    saved: libc::termios,
}

fn tty() -> Result<File, String> {
    File::options()
        .read(true)
        .write(true)
        .open("/dev/tty")
        .map_err(|e| format!("打开 /dev/tty 失败：{e}"))
}

impl RawMode {
    pub fn enter() -> Result<Self, String> {
        let f = tty()?;
        let fd = f.as_raw_fd();
        let mut saved: libc::termios = unsafe { std::mem::zeroed() };
        if unsafe { libc::tcgetattr(fd, &mut saved) } != 0 {
            return Err("tcgetattr 失败（不是终端？）".into());
        }
        let mut raw = saved;
        unsafe { libc::cfmakeraw(&mut raw) };
        raw.c_cc[libc::VMIN] = 0;
        raw.c_cc[libc::VTIME] = 0;
        if unsafe { libc::tcsetattr(fd, libc::TCSANOW, &raw) } != 0 {
            return Err("tcsetattr 失败".into());
        }
        Ok(Self { saved })
    }

    pub fn restore(&self) {
        if let Ok(f) = tty() {
            unsafe { libc::tcsetattr(f.as_raw_fd(), libc::TCSANOW, &self.saved) };
        }
    }
}

impl Drop for RawMode {
    fn drop(&mut self) {
        self.restore();
    }
}

/// 非阻塞读一个按键；超时返回 None。方向键/翻页键返回完整转义序列（如 "\x1b[A"、"\x1b[5~"）。
pub fn read_key(tty: &mut File, timeout_ms: u64) -> Result<Option<String>, String> {
    let mut buf = [0u8; 1];
    let start = std::time::Instant::now();
    loop {
        match tty.read(&mut buf) {
            Ok(0) => {
                if start.elapsed() >= Duration::from_millis(timeout_ms) {
                    return Ok(None);
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Ok(_) => {
                let b = buf[0];
                if b == 0x1b {
                    // 可能是 CSI/SS3 序列，等后续字节（30ms 内没有就当作单独 Esc）
                    let mut seq = vec![b];
                    let more = std::time::Instant::now();
                    while more.elapsed() < Duration::from_millis(30) {
                        let mut b2 = [0u8; 1];
                        match tty.read(&mut b2) {
                            Ok(n) if n > 0 => {
                                seq.push(b2[0]);
                                let last = *seq.last().unwrap();
                                if seq.len() >= 2 {
                                    let second = seq[1];
                                    if second == b'[' {
                                        // CSI：直到 final byte 0x40..=0x7e
                                        if (0x40..=0x7e).contains(&last) && seq.len() >= 3 {
                                            break;
                                        }
                                    } else if second == b'O' {
                                        if seq.len() >= 3 {
                                            break;
                                        }
                                    } else {
                                        break;
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                    return Ok(Some(String::from_utf8_lossy(&seq).into_owned()));
                }
                if b >= 0x80 {
                    // UTF-8 多字节字符：按首字节确定长度
                    let need = if b >= 0xf0 {
                        4
                    } else if b >= 0xe0 {
                        3
                    } else {
                        2
                    };
                    let mut bytes = vec![b];
                    let more = std::time::Instant::now();
                    while bytes.len() < need && more.elapsed() < Duration::from_millis(30) {
                        let mut b2 = [0u8; 1];
                        if let Ok(n) = tty.read(&mut b2) {
                            if n > 0 {
                                bytes.push(b2[0]);
                            }
                        }
                    }
                    return Ok(Some(String::from_utf8_lossy(&bytes).into_owned()));
                }
                return Ok(Some((b as char).to_string()));
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                if start.elapsed() >= Duration::from_millis(timeout_ms) {
                    return Ok(None);
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(e) => return Err(format!("读终端失败：{e}")),
        }
    }
}

pub fn tty_file() -> Result<File, String> {
    tty()
}

/// 终端尺寸 (cols, rows)。
pub fn size() -> (usize, usize) {
    let mut ws: libc::winsize = unsafe { std::mem::zeroed() };
    if let Ok(f) = File::open("/dev/tty") {
        if unsafe { libc::ioctl(f.as_raw_fd(), libc::TIOCGWINSZ, &mut ws) } == 0
            && ws.ws_col > 0
            && ws.ws_row > 0
        {
            return (ws.ws_col as usize, ws.ws_row as usize);
        }
    }
    (80, 24)
}
