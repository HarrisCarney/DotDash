//! A made-up GitHub on this PC, for the tests.
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;

/// A throwaway key. The real one is only in the repository's secrets.
pub const PRIVATE: [u8; 32] = [42; 32];

#[derive(Clone)]
struct Reply {
    body: Vec<u8>,
    /// The length it claims to be, when that is not true.
    claims: Option<usize>,
}

pub struct FakeGitHub {
    pub address: String,
    files: Arc<Mutex<Vec<(String, Reply)>>>,
}

impl FakeGitHub {
    pub fn start() -> FakeGitHub {
        let files: Arc<Mutex<Vec<(String, Reply)>>> = Default::default();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let shared = files.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let files = shared.clone();
                thread::spawn(move || {
                    let mut lines = BufReader::new(stream.try_clone().unwrap()).lines().map_while(Result::ok);
                    let path = lines.next().unwrap_or_default().split(' ').nth(1).unwrap_or_default().to_string();
                    let head: Vec<String> = lines.take_while(|line| !line.is_empty()).collect();
                    // Nothing about the person or the PC may be in there. An unexpected header gets no answer.
                    let expected = |line: &String| {
                        ["Host: ", "Connection: ", "Accept: "].iter().any(|name| line.starts_with(name)) || line == "User-Agent: dotdash-updater"
                    };
                    assert!(head.iter().all(expected), "{head:?}");
                    // The newest one wins.
                    let reply = files.lock().unwrap().iter().rev().find(|(name, _)| *name == path).map(|(_, reply)| reply.clone());
                    let (status, reply) = match reply {
                        Some(reply) => ("200 OK", reply),
                        None => ("404 Not Found", Reply { body: b"{}".to_vec(), claims: None }),
                    };
                    let length = reply.claims.unwrap_or(reply.body.len());
                    let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n");
                    let _ = stream.write_all(&reply.body);
                });
            }
        });
        FakeGitHub { address, files }
    }

    pub fn put(&self, path: &str, body: impl Into<Vec<u8>>) {
        self.files.lock().unwrap().push((path.into(), Reply { body: body.into(), claims: None }));
    }

    pub fn publish(&self, version: &str, file: impl Into<Vec<u8>>, signature: [u8; 64]) {
        self.put("/latest", format!(r#"{{"tag_name":"v{version}"}}"#));
        self.put(&format!("/download/v{version}/Dotdash.exe"), file);
        self.put(&format!("/download/v{version}/Dotdash.exe.sig"), sign::to_hex(&signature));
    }

    pub fn publish_real(&self, version: &str, file: impl Into<Vec<u8>>) {
        let file = file.into();
        let signature = sign::sign(&PRIVATE, version, &file);
        self.publish(version, file, signature);
    }

    /// Breaks the connection off halfway through the program.
    pub fn cut_short(&self) {
        let mut files = self.files.lock().unwrap();
        let (_, exe) = files.iter_mut().rev().find(|(name, _)| name.ends_with(".exe")).unwrap();
        exe.claims = Some(exe.body.len());
        exe.body.truncate(exe.body.len() / 2);
    }
}
