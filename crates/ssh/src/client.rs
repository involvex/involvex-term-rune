//! russh client handler: host-key verification by UI prompt only.

use russh::client::{self, Handler};
use russh::keys::{HashAlg, PublicKeyOrCertificate};
use tokio::sync::{mpsc, oneshot};

use crate::{ExpectedHostKey, SshEvent};

pub struct PromptHandler {
    pub events: mpsc::UnboundedSender<SshEvent>,
    pub expected: Option<ExpectedHostKey>,
}

impl Handler for PromptHandler {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        server_public_key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let key = server_public_key.public_key();
        let fingerprint = key.fingerprint(HashAlg::Sha256).to_string();
        let algorithm = key.algorithm().to_string();
        if let Some(expected) = &self.expected
            && expected.algorithm == algorithm
            && expected.fingerprint == fingerprint
        {
            return Ok(true);
        }
        let changed = self.expected.is_some();
        let (tx, rx) = oneshot::channel();
        let _ = self.events.send(SshEvent::HostKeyPrompt {
            algorithm,
            fingerprint,
            changed,
            responder: tx,
        });
        match rx.await {
            Ok(accepted) => Ok(accepted),
            Err(_) => Ok(false),
        }
    }

    async fn auth_banner(
        &mut self,
        banner: &str,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        let text = banner.trim();
        if !text.is_empty() {
            let _ = self.events.send(SshEvent::Status(text.to_string()));
        }
        Ok(())
    }
}
