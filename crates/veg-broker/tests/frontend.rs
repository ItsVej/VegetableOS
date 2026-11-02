//! Early denials must remain valid HTTP when the request body arrives separately.
#![allow(clippy::unwrap_used)]
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::mpsc,
    thread,
    time::Duration,
};
use veg_broker::frontend::Request;

#[test]
fn early_denial_with_unread_post_body_is_not_reset() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let (headers_tx, headers_rx) = mpsc::channel();
    let (body_tx, body_rx) = mpsc::channel();
    let server = thread::spawn(move || {
        let (socket, _) = listener.accept().unwrap();
        let request = Request::read(socket, Duration::from_secs(2)).unwrap();
        headers_tx.send(()).unwrap();
        body_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        request
            .respond(tiny_http::Response::from_string("denied").with_status_code(401))
            .unwrap();
    });
    let mut client = TcpStream::connect(address).unwrap();
    client
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    client
        .write_all(
            b"POST /v1/responses HTTP/1.1\r\nHost: localhost\r\nContent-Length: 65536\r\n\r\n",
        )
        .unwrap();
    headers_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    client.write_all(&vec![b'x'; 65536]).unwrap();
    body_tx.send(()).unwrap();
    let mut response = Vec::new();
    let read = client.read_to_end(&mut response);
    server.join().unwrap();
    assert!(read.is_ok(), "early HTTP denial was reset: {read:?}");
    assert!(response.starts_with(b"HTTP/1.1 401 "));
    assert!(response.ends_with(b"denied"));
}

#[test]
fn early_denial_does_not_wait_for_a_stalled_post_body() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        let (socket, _) = listener.accept().unwrap();
        let request = Request::read(socket, Duration::from_secs(2)).unwrap();
        request
            .respond(tiny_http::Response::from_string("denied").with_status_code(401))
            .unwrap();
    });
    let mut client = TcpStream::connect(address).unwrap();
    client
        .set_read_timeout(Some(Duration::from_millis(250)))
        .unwrap();
    client
        .write_all(
            b"POST /v1/responses HTTP/1.1\r\nHost: localhost\r\nContent-Length: 1048576\r\n\r\n",
        )
        .unwrap();
    let mut response = Vec::new();
    let read = client.read_to_end(&mut response);
    server.join().unwrap();
    assert!(
        read.is_ok(),
        "early denial waited for untrusted body: {read:?}"
    );
    assert!(response.starts_with(b"HTTP/1.1 401 "));
    assert!(response.ends_with(b"denied"));
}
