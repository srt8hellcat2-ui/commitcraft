use std::{io, path::Path};

use tokio::process::Command;

pub fn open(root: &Path) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        for terminal in ["gnome-terminal", "x-terminal-emulator"] {
            match Command::new(terminal).current_dir(root).spawn() {
                Ok(_) => return Ok(()),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
        Err(io::Error::new(
            io::ErrorKind::NotFound,
            "No supported terminal found",
        ))
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .args(["-a", "Terminal"])
            .arg(root)
            .current_dir(root)
            .spawn()?;
        Ok(())
    }
    #[cfg(target_os = "windows")]
    {
        const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
        Command::new("cmd.exe")
            .creation_flags(CREATE_NEW_CONSOLE)
            .current_dir(root)
            .spawn()?;
        Ok(())
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        let _ = root;
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Opening a terminal is unavailable on this platform",
        ))
    }
}
