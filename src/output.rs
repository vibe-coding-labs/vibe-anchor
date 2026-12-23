//! PNG 渲染：用 pyte 把 tmux 捕获的屏幕解成网格，再画成图片。
//! 零 Rust 依赖（不引 image crate），依赖本机 python3 + pyte；缺失时给出装法提示。

use std::io::Write;
use std::process::{Command, Stdio};

use crate::tmux::PaneInfo;

pub fn render_png(
    pane: &PaneInfo,
    screen_text: &str,
    output_path: &std::path::Path,
) -> Result<(), String> {
    let dir = if !pane.va_dir.is_empty() {
        pane.va_dir.clone()
    } else {
        pane.current_path.clone()
    };
    let script = include_str!("render_png.py");
    let now = crate::util::fmt_time(crate::util::now_secs());
    let mut child = Command::new("python3")
        .args(["-c", script])
        .arg("--out")
        .arg(output_path)
        .arg("--dir")
        .arg(&dir)
        .arg("--launcher")
        .arg(&pane.va_launcher)
        .arg("--session")
        .arg(&pane.session)
        .arg("--cols")
        .arg(pane.width.to_string())
        .arg("--rows")
        .arg(pane.height.to_string())
        .arg("--time")
        .arg(&now)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("启动渲染脚本失败：{e}"))?;
    child
        .stdin
        .as_mut()
        .ok_or("无法写入渲染脚本 stdin")?
        .write_all(screen_text.as_bytes())
        .map_err(|e| format!("写入渲染脚本失败：{e}"))?;
    let out = child
        .wait_with_output()
        .map_err(|e| format!("等待渲染脚本失败：{e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "渲染失败：{}",
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}
