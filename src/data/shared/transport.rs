use std::{
    fs::{self, File, OpenOptions},
    io::{self, BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, SocketAddrV4, TcpStream},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

use ring::{
    hmac,
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

pub(super) const IO_TIMEOUT: Duration = Duration::from_secs(2);
pub(super) const POLL: Duration = Duration::from_millis(40);
const MAX_FRAME: u64 = 16 * 1024 * 1024;

#[derive(Deserialize, Serialize)]
pub(super) struct Endpoint {
    pub port: u16,
    pub key: [u8; 32],
}

impl Endpoint {
    pub fn connect(&self) -> io::Result<Wire> {
        let address = SocketAddrV4::new(Ipv4Addr::LOCALHOST, self.port);
        let mut wire = Wire::new(TcpStream::connect_timeout(&address.into(), IO_TIMEOUT)?)?;
        let challenge = random()?;
        wire.write(&challenge)?;
        let (reply, signature): ([u8; 32], [u8; 32]) = wire.required()?;
        let key = hmac::Key::new(hmac::HMAC_SHA256, &self.key);
        hmac::verify(&key, &proof(b'S', challenge), &signature).map_err(|_| auth_error())?;
        wire.write(&hmac::sign(&key, &proof(b'C', reply)).as_ref())?;
        Ok(wire)
    }

    pub fn authenticate(&self, wire: &mut Wire) -> io::Result<()> {
        let challenge: [u8; 32] = wire.required()?;
        let reply = random()?;
        let key = hmac::Key::new(hmac::HMAC_SHA256, &self.key);
        wire.write(&(reply, hmac::sign(&key, &proof(b'S', challenge)).as_ref()))?;
        let signature: [u8; 32] = wire.required()?;
        hmac::verify(&key, &proof(b'C', reply), &signature).map_err(|_| auth_error())
    }
}

fn proof(role: u8, challenge: [u8; 32]) -> [u8; 33] {
    let mut proof = [role; 33];
    proof[1..].copy_from_slice(&challenge);
    proof
}

fn auth_error() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "共有プロセスの認証に失敗しました",
    )
}

pub(super) fn random() -> io::Result<[u8; 32]> {
    let mut bytes = [0; 32];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| io::Error::other("共有プロセスの認証鍵を生成できません"))?;
    Ok(bytes)
}

pub(super) struct Wire {
    socket: BufReader<TcpStream>,
    input: Vec<u8>,
}

impl Wire {
    pub fn new(stream: TcpStream) -> io::Result<Self> {
        stream.set_nonblocking(false)?;
        stream.set_nodelay(true)?;
        stream.set_read_timeout(Some(IO_TIMEOUT))?;
        stream.set_write_timeout(Some(IO_TIMEOUT))?;
        Ok(Self {
            socket: BufReader::new(stream),
            input: Vec::new(),
        })
    }

    pub fn read_timeout(&self, duration: Duration) -> io::Result<()> {
        self.socket.get_ref().set_read_timeout(Some(duration))
    }

    pub fn read<T: DeserializeOwned>(&mut self) -> io::Result<Option<T>> {
        let limit = MAX_FRAME.saturating_sub(self.input.len() as u64);
        match (&mut self.socket)
            .take(limit)
            .read_until(b'\n', &mut self.input)
        {
            Ok(_) if self.input.last() == Some(&b'\n') => {
                let result = serde_json::from_slice(&self.input);
                self.input.clear();
                Ok(Some(result?))
            }
            Ok(_) if self.input.len() as u64 >= MAX_FRAME => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "共有メッセージが大きすぎます",
            )),
            Ok(_) => Err(io::ErrorKind::UnexpectedEof.into()),
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                ) =>
            {
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    pub fn required<T: DeserializeOwned>(&mut self) -> io::Result<T> {
        self.read()?.ok_or(io::ErrorKind::TimedOut.into())
    }

    pub fn write(&mut self, message: &impl Serialize) -> io::Result<()> {
        self.socket.get_mut().write_all(&encode(message)?)
    }

    pub fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.socket.get_mut().write_all(bytes)
    }
}

pub(super) fn encode(message: &impl Serialize) -> io::Result<Vec<u8>> {
    let mut bytes = serde_json::to_vec(message)?;
    if bytes.len() as u64 >= MAX_FRAME {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "共有メッセージが大きすぎます",
        ));
    }
    bytes.push(b'\n');
    Ok(bytes)
}

pub(super) fn directory() -> io::Result<PathBuf> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, MetadataExt};
        // SAFETY: geteuid has no arguments and does not borrow any memory.
        let uid = unsafe { libc::geteuid() };
        let runtime = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .unwrap_or_else(std::env::temp_dir);
        let path = runtime.join(format!("tuiquake-live-v1-{uid}"));
        match fs::DirBuilder::new().mode(0o700).create(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
        let own = fs::symlink_metadata(&path)?;
        if own.is_dir() && own.uid() == uid && own.mode() & 0o077 == 0 {
            return Ok(path);
        }
        Err(io::ErrorKind::PermissionDenied.into())
    }
    #[cfg(windows)]
    {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::NotFound, "LOCALAPPDATAが見つかりません")
            })?;
        let path = base.join("TuiQuake").join("live-v1");
        fs::create_dir_all(&path)?;
        Ok(path)
    }
}

pub(super) fn try_lock(path: &Path) -> io::Result<Option<File>> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        // SAFETY: The file owns a valid descriptor for the lifetime of the lock.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
            return Ok(Some(file));
        }
        let error = io::Error::last_os_error();
        if error.kind() == io::ErrorKind::WouldBlock {
            return Ok(None);
        }
        Err(error)
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::{
            Foundation::{ERROR_IO_PENDING, ERROR_LOCK_VIOLATION},
            Storage::FileSystem::{LOCKFILE_EXCLUSIVE_LOCK, LOCKFILE_FAIL_IMMEDIATELY, LockFileEx},
            System::IO::OVERLAPPED,
        };
        let mut offset = OVERLAPPED::default();
        // SAFETY: The file handle and synchronous byte-range lock offset are valid.
        let locked = unsafe {
            LockFileEx(
                file.as_raw_handle(),
                LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY,
                0,
                1,
                0,
                &mut offset,
            )
        };
        if locked != 0 {
            return Ok(Some(file));
        }
        let error = io::Error::last_os_error();
        if matches!(
            error.raw_os_error().map(|code| code as u32),
            Some(ERROR_LOCK_VIOLATION | ERROR_IO_PENDING)
        ) {
            return Ok(None);
        }
        Err(error)
    }
}

pub(super) fn spawn_helper() -> io::Result<()> {
    let mut command = Command::new(std::env::current_exe()?);
    command
        .arg(super::HELPER_ARG)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // SAFETY: setsid is the only operation before exec besides reporting errno.
        unsafe {
            command.pre_exec(|| {
                if libc::setsid() < 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::{CREATE_NEW_PROCESS_GROUP, DETACHED_PROCESS};
        command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
    let mut child = command.spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
