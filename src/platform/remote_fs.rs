use crate::model::{RemoteEntry, RemoteProtocol};
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

const CREATE_NO_WINDOW_FLAG: u32 = 0x0800_0000;
const IO_TIMEOUT: Duration = Duration::from_secs(12);

/// Unified remote directory listing for FTP and SFTP connections.
pub fn remote_list(
    protocol: RemoteProtocol,
    host: &str,
    port: u16,
    username: &str,
    password: &str,
    remote_dir: &str,
) -> Result<Vec<RemoteEntry>, String> {
    match protocol {
        RemoteProtocol::Ftp => ftp_list(host, port, username, password, remote_dir),
        RemoteProtocol::Sftp => sftp_list(host, port, username, remote_dir),
        RemoteProtocol::Smb | RemoteProtocol::WebDav => {
            Err("SMB/WebDAV shares open natively in the file pane".to_string())
        }
    }
}

/// Downloads a remote file to `local_dest` over FTP or SFTP.
pub fn remote_download(
    protocol: RemoteProtocol,
    host: &str,
    port: u16,
    username: &str,
    password: &str,
    remote_file: &str,
    local_dest: &Path,
) -> Result<u64, String> {
    match protocol {
        RemoteProtocol::Ftp => ftp_download(host, port, username, password, remote_file, local_dest),
        RemoteProtocol::Sftp => sftp_download(host, port, username, remote_file, local_dest),
        RemoteProtocol::Smb | RemoteProtocol::WebDav => {
            Err("Use standard file transfer for SMB/WebDAV paths".to_string())
        }
    }
}

/// Uploads `local_file` to `remote_dest` over FTP or SFTP.
pub fn remote_upload(
    protocol: RemoteProtocol,
    host: &str,
    port: u16,
    username: &str,
    password: &str,
    local_file: &Path,
    remote_dest: &str,
) -> Result<u64, String> {
    match protocol {
        RemoteProtocol::Ftp => ftp_upload(host, port, username, password, local_file, remote_dest),
        RemoteProtocol::Sftp => sftp_upload(host, port, username, local_file, remote_dest),
        RemoteProtocol::Smb | RemoteProtocol::WebDav => {
            Err("Use standard file transfer for SMB/WebDAV paths".to_string())
        }
    }
}

/// Creates a directory on a remote FTP or SFTP server.
pub fn remote_mkdir(
    protocol: RemoteProtocol,
    host: &str,
    port: u16,
    username: &str,
    password: &str,
    remote_path: &str,
) -> Result<(), String> {
    match protocol {
        RemoteProtocol::Ftp => ftp_mkdir(host, port, username, password, remote_path),
        RemoteProtocol::Sftp => sftp_mkdir(host, port, username, remote_path),
        RemoteProtocol::Smb | RemoteProtocol::WebDav => {
            Err("Use standard folder creation for SMB/WebDAV".to_string())
        }
    }
}

/// Deletes a file or empty directory on a remote FTP or SFTP server.
pub fn remote_delete(
    protocol: RemoteProtocol,
    host: &str,
    port: u16,
    username: &str,
    password: &str,
    remote_path: &str,
    is_dir: bool,
) -> Result<(), String> {
    match protocol {
        RemoteProtocol::Ftp => ftp_delete(host, port, username, password, remote_path, is_dir),
        RemoteProtocol::Sftp => sftp_delete(host, port, username, remote_path, is_dir),
        RemoteProtocol::Smb | RemoteProtocol::WebDav => {
            Err("Use standard delete for SMB/WebDAV".to_string())
        }
    }
}

/// Opens an interactive SSH terminal session to `user@host:port`.
pub fn open_ssh_terminal(host: &str, port: u16, username: &str) -> Result<(), String> {
    let eff_port = if port == 0 { 22 } else { port };
    let target = if username.trim().is_empty() {
        host.trim().to_string()
    } else {
        format!("{}@{}", username.trim(), host.trim())
    };
    let port_s = eff_port.to_string();
    if Command::new("wt.exe")
        .args(["ssh", "-p", &port_s, &target])
        .spawn()
        .is_ok()
    {
        return Ok(());
    }
    Command::new("powershell.exe")
        .args([
            "-NoExit",
            "-Command",
            &format!("ssh -p {port_s} '{target}'"),
        ])
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Failed to launch SSH terminal: {e}"))
}

// ============================================================================
// Pure-Rust Passive FTP Client
// ============================================================================

struct FtpClient {
    reader: BufReader<TcpStream>,
    writer: TcpStream,
    host: String,
}

impl FtpClient {
    fn connect(host: &str, port: u16, username: &str, password: &str) -> Result<Self, String> {
        let clean_host = host
            .trim()
            .strip_prefix("ftp://")
            .unwrap_or(host.trim())
            .trim_end_matches('/');
        let eff_port = if port == 0 { 21 } else { port };
        let addr = format!("{clean_host}:{eff_port}");
        let stream = TcpStream::connect(&addr)
            .map_err(|e| format!("FTP connect to {addr} failed: {e}"))?;
        let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
        let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
        let writer = stream
            .try_clone()
            .map_err(|e| format!("FTP socket clone failed: {e}"))?;
        let mut client = Self {
            reader: BufReader::new(stream),
            writer,
            host: clean_host.to_string(),
        };

        let (code, msg) = client.read_reply()?;
        if code / 100 != 2 {
            return Err(format!("FTP greeting error ({code}): {msg}"));
        }

        let user = if username.trim().is_empty() {
            "anonymous"
        } else {
            username.trim()
        };
        let (u_code, u_msg) = client.command(&format!("USER {user}"))?;
        if u_code == 331 {
            let pass = if password.is_empty() && user == "anonymous" {
                "velofm@localhost"
            } else {
                password
            };
            let (p_code, p_msg) = client.command(&format!("PASS {pass}"))?;
            if p_code / 100 != 2 {
                return Err(format!("FTP authentication failed ({p_code}): {p_msg}"));
            }
        } else if u_code / 100 != 2 {
            return Err(format!("FTP USER rejected ({u_code}): {u_msg}"));
        }

        let _ = client.command("TYPE I");
        Ok(client)
    }

    fn read_reply(&mut self) -> Result<(u16, String), String> {
        let mut line = String::new();
        self.reader
            .read_line(&mut line)
            .map_err(|e| format!("FTP read failed: {e}"))?;
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.len() < 3 {
            return Err(format!("Invalid FTP response: '{trimmed}'"));
        }
        let code: u16 = trimmed[..3]
            .parse()
            .map_err(|_| format!("Invalid FTP reply code: '{trimmed}'"))?;
        let mut full = trimmed.to_string();

        if trimmed.as_bytes().get(3) == Some(&b'-') {
            let end_prefix = format!("{code:03} ");
            loop {
                line.clear();
                let n = self
                    .reader
                    .read_line(&mut line)
                    .map_err(|e| format!("FTP multiline read failed: {e}"))?;
                if n == 0 {
                    break;
                }
                let next_trimmed = line.trim_end_matches(['\r', '\n']);
                full.push('\n');
                full.push_str(next_trimmed);
                if next_trimmed.starts_with(&end_prefix) {
                    break;
                }
            }
        }
        Ok((code, full))
    }

    fn command(&mut self, cmd: &str) -> Result<(u16, String), String> {
        let payload = format!("{cmd}\r\n");
        self.writer
            .write_all(payload.as_bytes())
            .map_err(|e| format!("FTP write failed: {e}"))?;
        self.writer
            .flush()
            .map_err(|e| format!("FTP flush failed: {e}"))?;
        self.read_reply()
    }

    fn open_pasv_data(&mut self) -> Result<TcpStream, String> {
        let (code, msg) = self.command("PASV")?;
        if code != 227 {
            return Err(format!("FTP PASV failed ({code}): {msg}"));
        }
        let (ip, data_port) = parse_pasv_response(&msg)?;
        let connect_host = if ip == "0.0.0.0" {
            self.host.clone()
        } else {
            ip
        };
        let data = TcpStream::connect(format!("{connect_host}:{data_port}"))
            .map_err(|e| format!("FTP data connect to {connect_host}:{data_port} failed: {e}"))?;
        let _ = data.set_read_timeout(Some(IO_TIMEOUT));
        let _ = data.set_write_timeout(Some(IO_TIMEOUT));
        Ok(data)
    }

    fn cwd(&mut self, dir: &str) -> Result<(), String> {
        let target = if dir.trim().is_empty() { "/" } else { dir.trim() };
        let (code, msg) = self.command(&format!("CWD {target}"))?;
        if code / 100 != 2 {
            return Err(format!("FTP CWD '{target}' failed ({code}): {msg}"));
        }
        Ok(())
    }

    fn quit(mut self) {
        let _ = self.command("QUIT");
    }
}

pub fn parse_pasv_response(msg: &str) -> Result<(String, u16), String> {
    let start = msg
        .find('(')
        .ok_or_else(|| format!("Malformed PASV response: {msg}"))?;
    let end = msg[start + 1..]
        .find(')')
        .map(|i| start + 1 + i)
        .ok_or_else(|| format!("Malformed PASV response: {msg}"))?;
    let nums: Vec<u16> = msg[start + 1..end]
        .split(',')
        .filter_map(|p| p.trim().parse::<u16>().ok())
        .collect();
    if nums.len() != 6 {
        return Err(format!("Unexpected PASV tuple count in '{msg}'"));
    }
    let ip = format!("{}.{}.{}.{}", nums[0], nums[1], nums[2], nums[3]);
    let port = (nums[4] << 8) | nums[5];
    Ok((ip, port))
}

pub fn parse_ftp_list_output(raw: &str, base_dir: &str) -> Vec<RemoteEntry> {
    let base = normalize_remote_dir(base_dir);
    let mut entries = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim_end_matches('\r').trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(entry) = parse_ftp_list_line(trimmed, &base) {
            if entry.name != "." && entry.name != ".." {
                entries.push(entry);
            }
        }
    }
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });
    entries
}

fn parse_ftp_list_line(line: &str, base_dir: &str) -> Option<RemoteEntry> {
    // Unix `ls -l`: `drwxr-xr-x 2 user group 4096 Dec 03 14:20 dirname`
    let first = line.chars().next()?;
    if matches!(first, 'd' | '-' | 'l') && line.len() >= 10 {
        let is_dir = first == 'd';
        let parts: Vec<&str> = split_n_whitespace(line, 9);
        if parts.len() == 9 {
            let size = if is_dir {
                0
            } else {
                parts[4].parse::<u64>().unwrap_or(0)
            };
            let modified = format!("{} {} {}", parts[5], parts[6], parts[7]);
            let name = parts[8]
                .split(" -> ")
                .next()
                .unwrap_or(parts[8])
                .trim()
                .to_string();
            if name.is_empty() {
                return None;
            }
            let full_path = join_remote_path(base_dir, &name);
            return Some(RemoteEntry {
                name,
                full_path,
                is_dir,
                size,
                modified,
            });
        }
    }

    // Windows / IIS DOS format: `12-03-26  02:15PM       <DIR>          folder`
    let dos_parts: Vec<&str> = split_n_whitespace(line, 4);
    if dos_parts.len() == 4 {
        let modified = format!("{} {}", dos_parts[0], dos_parts[1]);
        let (is_dir, size) = if dos_parts[2].eq_ignore_ascii_case("<DIR>") {
            (true, 0)
        } else if let Ok(sz) = dos_parts[2].parse::<u64>() {
            (false, sz)
        } else {
            return None;
        };
        let name = dos_parts[3].trim().to_string();
        if name.is_empty() {
            return None;
        }
        let full_path = join_remote_path(base_dir, &name);
        return Some(RemoteEntry {
            name,
            full_path,
            is_dir,
            size,
            modified,
        });
    }

    None
}

fn split_n_whitespace(s: &str, n: usize) -> Vec<&str> {
    let mut out = Vec::with_capacity(n);
    let mut rest = s.trim_start();
    for idx in 0..n {
        if rest.is_empty() {
            break;
        }
        if idx + 1 == n {
            out.push(rest);
            break;
        }
        match rest.find(char::is_whitespace) {
            Some(pos) => {
                out.push(&rest[..pos]);
                rest = rest[pos..].trim_start();
            }
            None => {
                out.push(rest);
                break;
            }
        }
    }
    out
}

pub fn normalize_remote_dir(dir: &str) -> String {
    let t = dir.trim();
    if t.is_empty() || t == "/" {
        "/".to_string()
    } else {
        format!("/{}", t.trim_matches('/'))
    }
}

pub fn join_remote_path(base: &str, name: &str) -> String {
    let b = normalize_remote_dir(base);
    let n = name.trim_start_matches('/');
    if b == "/" {
        format!("/{n}")
    } else {
        format!("{b}/{n}")
    }
}

pub fn ftp_list(
    host: &str,
    port: u16,
    username: &str,
    password: &str,
    remote_dir: &str,
) -> Result<Vec<RemoteEntry>, String> {
    let mut client = FtpClient::connect(host, port, username, password)?;
    let dir = normalize_remote_dir(remote_dir);
    client.cwd(&dir)?;
    let mut data = client.open_pasv_data()?;
    let (code, msg) = client.command("LIST")?;
    if code != 150 && code != 125 {
        return Err(format!("FTP LIST failed ({code}): {msg}"));
    }
    let mut raw = Vec::new();
    data.read_to_end(&mut raw)
        .map_err(|e| format!("FTP LIST data read failed: {e}"))?;
    drop(data);
    let _ = client.read_reply();
    client.quit();
    let text = String::from_utf8_lossy(&raw);
    Ok(parse_ftp_list_output(&text, &dir))
}

pub fn ftp_download(
    host: &str,
    port: u16,
    username: &str,
    password: &str,
    remote_file: &str,
    local_dest: &Path,
) -> Result<u64, String> {
    let mut client = FtpClient::connect(host, port, username, password)?;
    let mut data = client.open_pasv_data()?;
    let (code, msg) = client.command(&format!("RETR {remote_file}"))?;
    if code != 150 && code != 125 {
        return Err(format!("FTP RETR failed ({code}): {msg}"));
    }
    if let Some(parent) = local_dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut out = File::create(local_dest)
        .map_err(|e| format!("Failed to create '{}': {e}", local_dest.display()))?;
    let bytes = std::io::copy(&mut data, &mut out)
        .map_err(|e| format!("FTP download transfer failed: {e}"))?;
    out.flush().map_err(|e| e.to_string())?;
    drop(data);
    let _ = client.read_reply();
    client.quit();
    Ok(bytes)
}

pub fn ftp_upload(
    host: &str,
    port: u16,
    username: &str,
    password: &str,
    local_file: &Path,
    remote_dest: &str,
) -> Result<u64, String> {
    let mut src = File::open(local_file)
        .map_err(|e| format!("Cannot open '{}': {e}", local_file.display()))?;
    let mut client = FtpClient::connect(host, port, username, password)?;
    let mut data = client.open_pasv_data()?;
    let (code, msg) = client.command(&format!("STOR {remote_dest}"))?;
    if code != 150 && code != 125 {
        return Err(format!("FTP STOR failed ({code}): {msg}"));
    }
    let bytes = std::io::copy(&mut src, &mut data)
        .map_err(|e| format!("FTP upload transfer failed: {e}"))?;
    data.flush().map_err(|e| e.to_string())?;
    drop(data);
    let (done_code, done_msg) = client.read_reply()?;
    client.quit();
    if done_code / 100 != 2 {
        return Err(format!("FTP STOR finalize failed ({done_code}): {done_msg}"));
    }
    Ok(bytes)
}

pub fn ftp_mkdir(
    host: &str,
    port: u16,
    username: &str,
    password: &str,
    remote_path: &str,
) -> Result<(), String> {
    let mut client = FtpClient::connect(host, port, username, password)?;
    let (code, msg) = client.command(&format!("MKD {remote_path}"))?;
    client.quit();
    if code / 100 != 2 {
        return Err(format!("FTP MKD failed ({code}): {msg}"));
    }
    Ok(())
}

pub fn ftp_delete(
    host: &str,
    port: u16,
    username: &str,
    password: &str,
    remote_path: &str,
    is_dir: bool,
) -> Result<(), String> {
    let mut client = FtpClient::connect(host, port, username, password)?;
    let cmd = if is_dir {
        format!("RMD {remote_path}")
    } else {
        format!("DELE {remote_path}")
    };
    let (code, msg) = client.command(&cmd)?;
    client.quit();
    if code / 100 != 2 {
        return Err(format!("FTP delete failed ({code}): {msg}"));
    }
    Ok(())
}

// ============================================================================
// Windows OpenSSH SFTP Client (`sftp.exe -b -`)
// ============================================================================

fn run_sftp_batch(host: &str, port: u16, username: &str, batch_cmds: &str) -> Result<String, String> {
    let eff_port = if port == 0 { 22 } else { port };
    let clean_host = host
        .trim()
        .strip_prefix("sftp://")
        .unwrap_or(host.trim())
        .trim_end_matches('/');
    let target = if username.trim().is_empty() {
        clean_host.to_string()
    } else {
        format!("{}@{clean_host}", username.trim())
    };

    let mut child = Command::new("sftp.exe")
        .args([
            "-b",
            "-",
            "-P",
            &eff_port.to_string(),
            "-o",
            "BatchMode=yes",
            "-o",
            "ConnectTimeout=8",
            "-o",
            "StrictHostKeyChecking=accept-new",
            &target,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW_FLAG)
        .spawn()
        .map_err(|e| format!("Failed to launch Windows OpenSSH sftp.exe: {e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(batch_cmds.as_bytes());
    }

    let output = child
        .wait_with_output()
        .map_err(|e| format!("sftp.exe failed: {e}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();

    if output.status.success() {
        Ok(stdout)
    } else {
        let detail = if stderr.trim().is_empty() {
            stdout.trim().to_string()
        } else {
            stderr.trim().to_string()
        };
        if detail.to_ascii_lowercase().contains("permission denied") {
            Err(format!(
                "SFTP key/agent authentication failed ({detail}). Add your SSH key to ssh-agent or open an interactive SSH terminal."
            ))
        } else {
            Err(format!("SFTP error: {detail}"))
        }
    }
}

fn quote_sftp_arg(s: &str) -> String {
    let esc = s.replace('"', "\\\"");
    format!("\"{esc}\"")
}

pub fn sftp_list(
    host: &str,
    port: u16,
    username: &str,
    remote_dir: &str,
) -> Result<Vec<RemoteEntry>, String> {
    let dir = normalize_remote_dir(remote_dir);
    let batch = format!("cd {}\nls -l\n", quote_sftp_arg(&dir));
    let out = run_sftp_batch(host, port, username, &batch)?;
    Ok(parse_ftp_list_output(&out, &dir))
}

pub fn sftp_download(
    host: &str,
    port: u16,
    username: &str,
    remote_file: &str,
    local_dest: &Path,
) -> Result<u64, String> {
    if let Some(parent) = local_dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let local_s = local_dest.to_string_lossy();
    let batch = format!(
        "get {} {}\n",
        quote_sftp_arg(remote_file),
        quote_sftp_arg(&local_s)
    );
    run_sftp_batch(host, port, username, &batch)?;
    Ok(std::fs::metadata(local_dest).map(|m| m.len()).unwrap_or(0))
}

pub fn sftp_upload(
    host: &str,
    port: u16,
    username: &str,
    local_file: &Path,
    remote_dest: &str,
) -> Result<u64, String> {
    let size = std::fs::metadata(local_file).map(|m| m.len()).unwrap_or(0);
    let local_s = local_file.to_string_lossy();
    let batch = format!(
        "put {} {}\n",
        quote_sftp_arg(&local_s),
        quote_sftp_arg(remote_dest)
    );
    run_sftp_batch(host, port, username, &batch)?;
    Ok(size)
}

pub fn sftp_mkdir(host: &str, port: u16, username: &str, remote_path: &str) -> Result<(), String> {
    let batch = format!("mkdir {}\n", quote_sftp_arg(remote_path));
    run_sftp_batch(host, port, username, &batch).map(|_| ())
}

pub fn sftp_delete(
    host: &str,
    port: u16,
    username: &str,
    remote_path: &str,
    is_dir: bool,
) -> Result<(), String> {
    let cmd = if is_dir { "rmdir" } else { "rm" };
    let batch = format!("{cmd} {}\n", quote_sftp_arg(remote_path));
    run_sftp_batch(host, port, username, &batch).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_pasv_extracts_ip_and_port() {
        let (ip, port) =
            parse_pasv_response("227 Entering Passive Mode (192,168,1,20,195,80).").unwrap();
        assert_eq!(ip, "192.168.1.20");
        assert_eq!(port, 195 * 256 + 80);
    }

    #[test]
    fn parse_ftp_list_handles_unix_and_dos_formats() {
        let unix_sample = "\
drwxr-xr-x 2 root root 4096 Dec 03 10:00 projects\r\n\
-rw-r--r-- 1 root root 12345 Dec 03 10:05 readme.txt\r\n\
lrwxrwxrwx 1 root root 7 Dec 03 10:06 link -> target\r\n";
        let entries = parse_ftp_list_output(unix_sample, "/home");
        assert_eq!(entries.len(), 3);
        assert!(entries[0].is_dir);
        assert_eq!(entries[0].name, "projects");
        assert_eq!(entries[0].full_path, "/home/projects");
        assert_eq!(entries[1].name, "link");
        assert_eq!(entries[2].name, "readme.txt");
        assert_eq!(entries[2].size, 12345);

        let dos_sample = "\
12-03-26  02:15PM       <DIR>          backups\r\n\
12-03-26  02:16PM                40960 report.pdf\r\n";
        let dos_entries = parse_ftp_list_output(dos_sample, "/");
        assert_eq!(dos_entries.len(), 2);
        assert!(dos_entries[0].is_dir);
        assert_eq!(dos_entries[0].full_path, "/backups");
        assert_eq!(dos_entries[1].size, 40960);
    }
}
