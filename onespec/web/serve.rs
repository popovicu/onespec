//! Serves a playground on this machine: its page, its WebAssembly, and an
//! example program to start from.
//!
//! Usage: serve <title> <page.html> <playground.wasm> [example] [port]

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let read = |path: &String| std::fs::read(path).unwrap_or_else(|e| panic!("cannot read {path}: {e}"));
    let (title, page, wasm) = (&args[0], read(&args[1]), read(&args[2]));
    let page = String::from_utf8_lossy(&page).replace("{{TITLE}}", title).into_bytes();
    let example = args.get(3).filter(|p| !p.is_empty()).map(read).unwrap_or_default();
    let port = args.get(4).map_or("8000", |p| p);
    let listener = TcpListener::bind(format!("127.0.0.1:{port}")).expect("cannot listen");
    println!("The {title} playground is at http://127.0.0.1:{port}/ (Ctrl-C stops it)");
    for mut stream in listener.incoming().flatten() {
        let mut request = String::new();
        let _ = BufReader::new(&stream).read_line(&mut request);
        let (kind, body) = match request.split_whitespace().nth(1).unwrap_or("/") {
            "/playground.wasm" => ("application/wasm", &wasm),
            "/example" => ("text/plain; charset=utf-8", &example),
            _ => ("text/html; charset=utf-8", &page),
        };
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let _ = stream.write_all(head.as_bytes()).and_then(|_| stream.write_all(body));
    }
}
