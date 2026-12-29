//! Localhost russh-server spike: password auth + PTY shell echo.

use std::sync::Arc;
use std::time::{Duration, Instant};

use russh::keys::{Algorithm, PrivateKey};
use russh::server::{self, Auth, Handler, Server, Session};
use russh::{ChannelId, Pty};
use ssh::{AuthParams, ConnectParams, SshEvent, SshHandle};
use tokio::net::TcpListener;

#[derive(Clone)]
struct EchoServer;

impl Server for EchoServer {
    type Handler = Self;

    fn new_client(&mut self, _: Option<std::net::SocketAddr>) -> Self {
        self.clone()
    }
}

impl Handler for EchoServer {
    type Error = russh::Error;

    async fn auth_password(&mut self, _user: &str, password: &str) -> Result<Auth, Self::Error> {
        if password == "secret" {
            Ok(Auth::Accept)
        } else {
            Ok(Auth::reject())
        }
    }

    async fn channel_open_session(
        &mut self,
        channel: russh::Channel<server::Msg>,
        reply: server::ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        let _ = channel;
        reply.accept().await;
        Ok(())
    }

    async fn pty_request(
        &mut self,
        channel: ChannelId,
        _term: &str,
        _col_width: u32,
        _row_height: u32,
        _pix_width: u32,
        _pix_height: u32,
        _modes: &[(Pty, u32)],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        let _ = session.channel_success(channel);
        Ok(())
    }

    async fn shell_request(
        &mut self,
        channel: ChannelId,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        let _ = session.channel_success(channel);
        Ok(())
    }

    async fn data(
        &mut self,
        channel: ChannelId,
        data: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.data(channel, data.to_vec())?;
        Ok(())
    }
}

#[tokio::test(flavor = "current_thread")]
async fn password_connect_and_shell_echo() {
    let mut config = server::Config::default();
    config
        .keys
        .push(PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap());
    let config = Arc::new(config);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let port = addr.port();
    tokio::spawn(async move {
        let _ = EchoServer.run_on_socket(config, &listener).await;
    });

    let handle = SshHandle::connect(ConnectParams {
        host: "127.0.0.1".into(),
        port,
        user: "tester".into(),
        auth: AuthParams::Password("secret".into()),
        expected_host_key: None,
        open_shell: true,
        cols: 80,
        rows: 24,
        term: "xterm-256color".into(),
        wake: None,
    });

    let deadline = Instant::now() + Duration::from_secs(15);
    let mut output: Vec<u8> = Vec::new();
    let mut sent = false;
    let mut failed: Option<String> = None;
    while Instant::now() < deadline {
        for event in handle.drain_events() {
            match event {
                SshEvent::HostKeyPrompt { responder, .. } => {
                    let _ = responder.send(true);
                }
                SshEvent::SecretPrompt { responder, .. } => {
                    let _ = responder.send(Some("secret".into()));
                }
                SshEvent::KeyboardPrompt {
                    responder, prompts, ..
                } => {
                    let n = prompts.len();
                    let _ = responder.send(vec!["secret".into(); n]);
                }
                SshEvent::Data(bytes) => output.extend_from_slice(&bytes),
                SshEvent::Status(text) => {
                    if text.starts_with("Connected") && !sent {
                        handle.write_input(b"hello-spike\n");
                        sent = true;
                    }
                }
                SshEvent::Failed(message) => failed = Some(message),
                SshEvent::Closed => {}
                _ => {}
            }
        }
        if String::from_utf8_lossy(&output).contains("hello-spike") {
            break;
        }
        if failed.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    handle.disconnect();
    assert!(
        String::from_utf8_lossy(&output).contains("hello-spike"),
        "echo output missing; failed={failed:?} output={:?}",
        String::from_utf8_lossy(&output)
    );
}
