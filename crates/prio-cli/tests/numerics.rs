mod common;
use serde_json::{Value as Json, json};
use sha2::{Digest, Sha256};
use std::process::Command;

#[test]
#[ignore = "requires PRIO_NUMERICS_WORKER built by the optional Nix output"]
fn sandboxed_fortran() {
    let path = std::env::var("PRIO_NUMERICS_WORKER").unwrap();
    let digest = format!("{:x}", Sha256::digest(std::fs::read(&path).unwrap()));
    let dir = common::scratch("numerics");
    let source = common::workspace().join("numerics/matmul.prio");
    let run = |input: Json, grant: bool, hash: &str| {
        let report = dir.join("report.json");
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_prio"));
        cmd.env("PRIO_NUMERICS_WORKER", &path)
            .env("PRIO_NUMERICS_SHA256", hash)
            .arg("run")
            .arg(&source)
            .arg("--out-dir")
            .arg(&dir)
            .arg("--report")
            .arg(&report)
            .arg("--input")
            .arg(input.to_string());
        if grant {
            cmd.args(["--grant", "numerics.run:matmul_f64"]);
        }
        let output = cmd.output().unwrap();
        let data: Json =
            serde_json::from_slice(&std::fs::read(report).unwrap_or_else(|_| panic!("{output:?}")))
                .unwrap();
        assert_eq!(
            output.status.success(),
            data["status"] == "completed",
            "{output:?}"
        );
        data
    };
    for (input, grant, hash, kind) in [
        (json!({}), false, digest.as_str(), "capability.denied"),
        (json!({}), true, "wrong", "numerics.unavailable"),
        (
            json!({"a":{"shape":[2,3],"data":[1]}}),
            true,
            &digest,
            "numerics.invalid",
        ),
    ] {
        let r = run(input, grant, hash);
        assert_eq!(r["detail"]["error"]["kind"], kind, "{r}");
        assert!(!r["notes"].to_string().contains("attempts"), "{r}");
    }
    let r = run(json!({}), true, &digest);
    assert_eq!(
        r["detail"]["values"][0],
        json!({"shape":[2,2],"data":[58.0,139.0,64.0,154.0]}),
        "{r}"
    );
    assert!(r["notes"].to_string().contains(&digest));
    for (m, k, n) in [(1, 1, 1), (3, 2, 4), (2, 5, 1), (1, 3, 7)] {
        let a: Vec<_> = (0..m * k).map(|i| (i * 7 % 11) as f64 - 4.0).collect();
        let b: Vec<_> = (0..k * n).map(|i| (i * 3 % 13) as f64 - 6.0).collect();
        let expected: Vec<_> = (0..m * n)
            .map(|i| {
                (0..k)
                    .map(|j| a[i % m + m * j] * b[j + k * (i / m)])
                    .sum::<f64>()
            })
            .collect();
        let r = run(
            json!({"a":{"shape":[m,k],"data":a},"b":{"shape":[k,n],"data":b}}),
            true,
            &digest,
        );
        assert_eq!(
            r["detail"]["values"][0],
            json!({"shape":[m,n],"data":expected}),
            "{r}"
        );
    }
    let dot = |a: Vec<f64>, b: Vec<f64>| {
        run(
            json!({"a":{"shape":[1,a.len()],"data":a},"b":{"shape":[b.len(),1],"data":b}}),
            true,
            &digest,
        )
    };
    let r = dot(vec![f64::MAX], vec![2.0]);
    assert_eq!(r["detail"]["error"]["kind"], "numerics.nonfinite", "{r}");
    for x in [-0.0, f64::from_bits(1), f64::MIN_POSITIVE] {
        let r = dot(vec![x], vec![1.0]);
        assert_eq!(r["detail"]["values"][0]["data"][0].as_f64(), Some(x), "{r}");
    }
    // Exact integer oracle for a dot product that rounds before cancellation.
    let a = [134217729_i128, -134217728, 1];
    let b = [134217729_i128, 134217730, 1];
    let products = std::array::from_fn::<_, 3, _>(|i| a[i] * b[i]);
    let exact = products.iter().sum::<i128>() as f64;
    let scale = products.iter().map(|x| x.abs()).sum::<i128>() as f64;
    let r = dot(a.map(|x| x as f64).to_vec(), b.map(|x| x as f64).to_vec());
    let actual = r["detail"]["values"][0]["data"][0].as_f64().unwrap();
    assert!((actual - exact).abs() <= 3.0 * f64::EPSILON * scale);
}

#[test]
fn reading_indexing_and_building_never_open_the_worker() {
    use rustix::fs::inotify;
    let dir = common::scratch("numerics-inert");
    let source = common::workspace().join("numerics/matmul.prio");
    let image = dir.join("worker");
    let bytes = b"no executable needed";
    std::fs::write(&image, bytes).unwrap();
    let events = inotify::init(inotify::CreateFlags::NONBLOCK).unwrap();
    inotify::add_watch(&events, &image, inotify::WatchFlags::OPEN).unwrap();
    let mut buffer = [std::mem::MaybeUninit::uninit(); 512];
    let mut reader = inotify::Reader::new(events, &mut buffer);
    for command in ["check", "inspect", "agents", "fmt", "build"] {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_prio"));
        cmd.env("PRIO_NUMERICS_WORKER", &image)
            .env(
                "PRIO_NUMERICS_SHA256",
                format!("{:x}", Sha256::digest(bytes)),
            )
            .arg(command)
            .arg(&source);
        if command == "fmt" {
            cmd.arg("--check");
        }
        if command == "build" {
            cmd.arg("--out-dir").arg(dir.join("out"));
        }
        let output = cmd.output().unwrap();
        assert!(output.status.success(), "{command}: {output:?}");
    }
    let text = std::fs::read_to_string(source).unwrap();
    let extraction = prio_host::index::extract::extract("prio", "matmul.prio", &text).unwrap();
    assert_eq!(extraction.outcome.status(), "ok");
    assert!(matches!(reader.next(), Err(rustix::io::Errno::AGAIN)));
    // A positive control proves that the watch is active.
    std::fs::read(image).unwrap();
    assert!(reader.next().is_ok());
}

#[test]
#[ignore = "requires PRIO_NUMERICS_WORKER built by the optional Nix output"]
fn worker_rejects_bad_frames() {
    use std::io::Write;
    use std::process::Stdio;
    let path = std::env::var("PRIO_NUMERICS_WORKER").unwrap();
    let frame = "1 matmul_f64\n00000001\n00000001\n00000001\n3FF0000000000000\n4000000000000000\n";
    for (bad, expected_exit) in [
        (frame.replacen('1', "2", 1), 2),
        (frame.replace("00000001", "FFFFFFFF"), 3),
        (frame.replace("00000001", "00000101"), 3),
        (frame.replace("3FF", "7FF"), 2),
        (frame.replace("3FF", "XYZ"), 2),
        (frame[..frame.len() - 17].to_owned(), 2),
        (format!("{frame}extra\n"), 2),
    ] {
        let mut cmd = prio_host::sandbox::launch(
            std::path::Path::new(&path),
            prio_host::Isolation::Bwrap,
            &prio_host::Limits::default(),
            false,
        )
        .unwrap()
        .command;
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(bad.as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert_eq!(out.status.code(), Some(expected_exit), "{bad}");
        assert!(out.stdout.is_empty());
    }
}
