use std::{
    io::{Read, Write},
    net::TcpListener,
    process::{Command, Stdio},
};

#[test]
fn reports_a_bad_command_and_exits_when_stdin_closes() {
    let cache = tempfile::tempdir().unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_music-player"))
        .arg(cache.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"{\"cmd\":\"dance\"}\n")
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        stderr.starts_with(r#"{"event":"error","message":"command: "#),
        "{stderr}"
    );
}

/// Máy chủ chỉ trả lời một lần.
fn serve_once(status: &'static str, body: &'static [u8]) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let _ = stream.read(&mut [0; 4096]);
        let length = body.len();
        write!(
            stream,
            "HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
        stream.write_all(body).unwrap();
    });
    format!("http://{address}/a.jpg")
}

#[test]
fn saves_one_picture_as_raw_pixels_and_exits() {
    const JPEG: &[u8] = include_bytes!("fixtures/cover.jpg"); // phần vuông ở giữa màu đỏ
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("7.bgr");
    let run = |url: String| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_music-player"));
        command.arg("--picture").arg(url).arg(&path);
        command.output().unwrap().status.success()
    };
    assert!(!run(serve_once("404 Not Found", b"")));
    assert!(!run(serve_once("200 OK", b"<html>")));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);

    assert!(run(serve_once("200 OK", JPEG)));
    let pixels = std::fs::read(&path).unwrap();
    assert_eq!(pixels.len(), 720 * 720 * 3);
    let middle = &pixels[(360 * 720 + 360) * 3..][..3];
    assert!(
        middle[0] < 40 && middle[1] < 40 && middle[2] > 215,
        "{middle:?}"
    );
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}
