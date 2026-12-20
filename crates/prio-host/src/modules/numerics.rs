//! Operator-pinned, single-use numerical workers. No guest-controlled commands.
use super::{Context, Module};
use crate::{HostError, Limits, host::kill_run, sandbox};
use command_fds::{CommandFdExt, FdMapping};
use rustix::fs::{MemfdFlags, memfd_create};
use serde_json::{Value as Json, json};
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::fs::File;
use std::io::{Read, Seek, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const ELEMENTS: usize = 65536;
const WORK: usize = 1 << 24;
const IMAGE_BYTES: u64 = 16 << 20;
const HEADER: &str = "1 matmul_f64\n";
const OK: &str = "1 ok\n";
type Result<T> = std::result::Result<T, HostError>;

fn invalid() -> HostError {
    HostError::new(
        "numerics.invalid",
        "expected compatible dense binary64 matrices",
    )
}
fn limit() -> HostError {
    HostError::new(
        "numerics.limit",
        "matrix, run budget or worker deadline exceeded",
    )
}
fn unavailable() -> HostError {
    HostError::new(
        "numerics.unavailable",
        "verified numerical worker or isolation unavailable",
    )
}
fn failed() -> HostError {
    HostError::new(
        "numerics.worker",
        "numerical worker failed or returned an invalid response",
    )
}

struct Matrix<'a> {
    rows: usize,
    cols: usize,
    data: &'a [Json],
}

impl<'a> Matrix<'a> {
    fn parse(value: &'a Json) -> Result<Self> {
        if value.as_object().map(|m| m.len()) != Some(2) {
            return Err(invalid());
        }
        let [rows, cols] = value["shape"].as_array().ok_or_else(invalid)?.as_slice() else {
            return Err(invalid());
        };
        let dim = |d: &Json| {
            let n = d.as_u64().filter(|n| *n != 0).ok_or_else(invalid)?;
            if n > ELEMENTS as u64 {
                return Err(limit());
            }
            Ok(n as usize)
        };
        let (rows, cols) = (dim(rows)?, dim(cols)?);
        if rows.checked_mul(cols).ok_or_else(limit)? > ELEMENTS {
            return Err(limit());
        }
        let data = value["data"].as_array().ok_or_else(invalid)?;
        if data.len() != rows * cols || !data.iter().all(Json::is_f64) {
            return Err(invalid());
        }
        Ok(Self { rows, cols, data })
    }
}

struct Product<'a> {
    a: Matrix<'a>,
    b: Matrix<'a>,
    work: usize,
}

impl<'a> Product<'a> {
    fn new(args: &'a [Json]) -> Result<Self> {
        let [a, b] = args else {
            return Err(invalid());
        };
        let (a, b) = (Matrix::parse(a)?, Matrix::parse(b)?);
        if a.cols != b.rows {
            return Err(invalid());
        }
        let size = a.rows.checked_mul(b.cols).ok_or_else(limit)?;
        let work = size.checked_mul(a.cols).ok_or_else(limit)?;
        if size > ELEMENTS || work > WORK {
            return Err(limit());
        }
        Ok(Self { a, b, work })
    }

    fn encode(&self) -> String {
        let mut input = format!(
            "{HEADER}{:08X}\n{:08X}\n{:08X}\n",
            self.a.rows, self.a.cols, self.b.cols
        );
        for x in self.a.data.iter().chain(self.b.data) {
            writeln!(
                input,
                "{:016X}",
                x.as_f64().expect("checked float").to_bits()
            )
            .unwrap();
        }
        input
    }

    fn response_bytes(&self) -> usize {
        OK.len() + 18 + 17 * self.a.rows * self.b.cols
    }

    fn decode(&self, bytes: &[u8]) -> Result<Json> {
        if bytes == b"1 numerical\n" {
            return Err(HostError::new(
                "numerics.nonfinite",
                "matrix product is not finite",
            ));
        }
        let (m, n) = (self.a.rows, self.b.cols);
        let prefix = format!("{OK}{m:08X}\n{n:08X}\n");
        if bytes.len() != self.response_bytes() || !bytes.starts_with(prefix.as_bytes()) {
            return Err(failed());
        }
        let mut data = Vec::with_capacity(m * n);
        for row in bytes[prefix.len()..].chunks_exact(17) {
            if row[16] != b'\n'
                || !row[..16]
                    .iter()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'A'..=b'F'))
            {
                return Err(failed());
            }
            let bits =
                u64::from_str_radix(std::str::from_utf8(&row[..16]).map_err(|_| failed())?, 16)
                    .map_err(|_| failed())?;
            let x = f64::from_bits(bits);
            if !x.is_finite() {
                return Err(failed());
            }
            data.push(x);
        }
        Ok(json!({"shape":[m,n],"data":data}))
    }
}

// Hash the same private snapshot bubblewrap copies into the read-only jail.
fn image(path: &PathBuf, digest: &str) -> std::io::Result<File> {
    use std::io::{Error, ErrorKind};
    let mut bytes = Vec::new();
    let source = File::options()
        .read(true)
        .custom_flags(rustix::fs::OFlags::NONBLOCK.bits() as i32)
        .open(path)?;
    if !source.metadata()?.is_file() {
        return Err(ErrorKind::InvalidInput.into());
    }
    source.take(IMAGE_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > IMAGE_BYTES || format!("{:x}", Sha256::digest(&bytes)) != digest {
        return Err(Error::from(ErrorKind::InvalidData));
    }
    let mut fd = File::from(memfd_create("prio-numerics", MemfdFlags::CLOEXEC)?);
    fd.write_all(&bytes)?;
    fd.rewind()?;
    Ok(fd)
}

fn exchange(
    mut command: Command,
    input: String,
    max: usize,
    cancel: &AtomicBool,
    timeout: Duration,
) -> Result<Vec<u8>> {
    let mut child = command
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| unavailable())?;
    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    std::thread::scope(|scope| {
        let writer = scope.spawn(move || stdin.write_all(input.as_bytes()));
        let reader = scope.spawn(move || {
            let mut bytes = Vec::new();
            stdout.take(max as u64 + 1).read_to_end(&mut bytes)?;
            Ok::<_, std::io::Error>(bytes)
        });
        let start = Instant::now();
        let error = loop {
            if cancel.load(Ordering::SeqCst) {
                break HostError::new("cancelled", "the run was cancelled");
            }
            if start.elapsed() >= timeout {
                break limit();
            }
            match child.try_wait() {
                Ok(Some(status)) => {
                    if !status.success() {
                        return Err(failed());
                    }
                    writer.join().map_err(|_| failed())?.map_err(|_| failed())?;
                    let bytes = reader.join().map_err(|_| failed())?.map_err(|_| failed())?;
                    if bytes.len() > max {
                        return Err(failed());
                    }
                    return Ok(bytes);
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(1)),
                Err(_) => break failed(),
            }
        };
        kill_run(&mut child);
        let _ = child.wait();
        Err(error)
    })
}

#[derive(Default)]
pub struct Numerics {
    binding: Option<(PathBuf, String)>,
    calls: usize,
    work: usize,
}

impl Numerics {
    pub fn from_env() -> Self {
        Self {
            binding: std::env::var_os("PRIO_NUMERICS_WORKER")
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .zip(std::env::var("PRIO_NUMERICS_SHA256").ok()),
            ..Self::default()
        }
    }
}

impl Module for Numerics {
    fn namespaces(&self) -> &'static [&'static str] {
        &["numerics"]
    }
    fn call(
        &mut self,
        function: &str,
        args: &[Json],
        context: &mut Context<'_>,
    ) -> Result<Vec<Json>> {
        if function != "numerics.matmul_f64" {
            return Err(invalid());
        }
        context
            .authority
            .require("numerics.run", Some("matmul_f64"))?;
        let product = Product::new(args)?;
        if self.calls >= 32 || self.work + product.work > 4 * WORK {
            return Err(limit());
        }
        let (path, digest) = self.binding.as_ref().ok_or_else(unavailable)?;
        let worker = image(path, digest).map_err(|_| unavailable())?;
        let limits = Limits {
            wall_seconds: 10,
            cpu_seconds: 5,
            memory_bytes: 64 << 20,
        };
        let mut command = sandbox::worker(&limits).map_err(|_| unavailable())?;
        command
            .fd_mappings(vec![FdMapping {
                parent_fd: worker.into(),
                child_fd: 3,
            }])
            .map_err(|_| unavailable())?;
        let input = product.encode();
        if context.cancel.load(Ordering::SeqCst) {
            return Err(HostError::new("cancelled", "the run was cancelled"));
        }
        self.calls += 1;
        self.work += product.work;
        let bytes = exchange(
            command,
            input,
            product.response_bytes(),
            context.cancel,
            Duration::from_secs(limits.wall_seconds),
        )?;
        Ok(vec![product.decode(&bytes)?])
    }
    fn run_note(&self) -> Option<String> {
        let (_, digest) = self.binding.as_ref()?;
        (self.calls > 0).then(|| {
            format!(
                "numerics protocol 1 sha256 {digest} attempts {}",
                self.calls
            )
        })
    }
    fn finish(&mut self) {
        self.calls = 0;
        self.work = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Authority, Capabilities};
    use std::sync::Arc;

    fn scalar() -> Json {
        json!({"shape":[1,1],"data":[1.0]})
    }

    #[test]
    fn exact_authority_and_validation_precede_launch() {
        let exact = "numerics.run:matmul_f64";
        let mut service = Numerics::default();
        let cancel = Arc::new(AtomicBool::new(false));
        let mut invoke = |request: &str, grant: &str, a: Json, b: Json| {
            let authority = Authority {
                requested: Capabilities::parse(&[request]),
                granted: Capabilities::parse(&[grant]),
            };
            let mut context = Context {
                authority: &authority,
                manifest: &Json::Null,
                run_id: "test",
                out_dir: None,
                open_transactions: &mut 0,
                cancel: &cancel,
                document: None,
            };
            service
                .call("numerics.matmul_f64", &[a, b], &mut context)
                .unwrap_err()
                .kind
        };
        for scope in ["", "numerics.run", "numerics.run:*", "numerics.run:other"] {
            assert_eq!(
                invoke(scope, exact, scalar(), scalar()),
                "capability.denied"
            );
            assert_eq!(
                invoke(exact, scope, scalar(), scalar()),
                "capability.denied"
            );
        }
        for a in [
            json!({"shape":[0,1],"data":[]}),
            json!({"shape":[1,1],"data":[1]}),
            json!({"shape":[1,2],"data":[1.0,null]}),
            json!({"shape":[1,2],"data":[1.0,2.0]}),
            json!({"shape":[1,1],"data":[1.0],"extra":true}),
        ] {
            assert_eq!(invoke(exact, exact, a, scalar()), "numerics.invalid");
        }
        assert_eq!(
            invoke(
                exact,
                exact,
                json!({"shape":[u64::MAX,1],"data":[]}),
                scalar()
            ),
            "numerics.limit"
        );
        assert_eq!(
            invoke(
                exact,
                exact,
                json!({"shape":[257,1],"data":vec![1.0;257]}),
                json!({"shape":[1,256],"data":vec![1.0;256]})
            ),
            "numerics.limit"
        );
        assert_eq!(
            invoke(exact, exact, scalar(), scalar()),
            "numerics.unavailable"
        );
        assert_eq!(service.calls, 0);
    }

    #[test]
    fn response_is_bound_to_the_original_shape_and_exact_frame() {
        let args = [scalar(), scalar()];
        let p = Product::new(&args).unwrap();
        let ok = "1 ok\n00000001\n00000001\n3FF0000000000000\n";
        for bad in [
            ok.replacen('1', "2", 1),
            ok.replace("00000001", "00000002"),
            ok.trim_end().to_owned(),
            format!("{ok}0\n"),
            ok.replace("3FF", "7FF"),
            ok.replace("3FF", "XYZ"),
        ] {
            assert_eq!(
                p.decode(bad.as_bytes()).unwrap_err().kind,
                "numerics.worker"
            );
        }
        assert_eq!(p.decode(ok.as_bytes()).unwrap(), scalar());
    }

    #[test]
    fn interrupted_children_are_reaped_and_next_exchange_succeeds() {
        let cancel = AtomicBool::new(false);
        let run = |program: &str, args: &[&str], timeout| {
            let mut cmd = Command::new(sandbox::find_program(program).unwrap());
            cmd.args(args);
            exchange(cmd, String::new(), 4, &cancel, timeout)
        };
        let normal = Duration::from_secs(2);
        assert_eq!(
            run("false", &[], normal).unwrap_err().kind,
            "numerics.worker"
        );
        assert_eq!(
            run("printf", &["12345"], normal).unwrap_err().kind,
            "numerics.worker"
        );
        assert_eq!(
            run("sleep", &["30"], Duration::from_millis(20))
                .unwrap_err()
                .kind,
            "numerics.limit"
        );
        std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(Duration::from_millis(20));
                cancel.store(true, Ordering::SeqCst);
            });
            assert_eq!(run("sleep", &["30"], normal).unwrap_err().kind, "cancelled");
        });
        cancel.store(false, Ordering::SeqCst);
        assert_eq!(run("printf", &["ok"], normal).unwrap(), b"ok");
    }
}
